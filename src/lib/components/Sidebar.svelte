<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    Search,
    Plus,
    LayoutGrid,
    Pin,
    FolderPlus,
    Bell,
    AppWindow,
    Pencil,
    Copy,
    CopyPlus,
    EyeOff,
    Trash2,
    Gauge,
    Users,
    Settings,
    SlidersHorizontal,
    Keyboard,
    MoreHorizontal,
    Archive,
    ArchiveRestore,
    Hash,
    Crown,
    CheckCircle2,
    CircleDot,
    RotateCcw,
    GitBranch,
    Folder,
    Sparkles,
    Zap,
    ChevronLeft,
    ChevronRight,
    Layers,
    Bot as BotIcon,
    AlertTriangle,
    Circle,
    ArrowRight,
    Cloud,
    Laptop
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import { navHistory } from '../navigation.svelte';
  import { stripAcpActivityMarkers } from '../markdown';
  import { store } from '../stores/app.svelte';
  import {
    findQuotaBucket,
    formatQuotaPct,
    formatResetCountdown,
    quotaFillColor,
    shortQuotaGroupName
  } from '../usage';
  import type { Bot, Project, Team, Thread } from '../types';

  let {
    onNavBack,
    onNavForward
  }: {
    onNavBack?: () => void;
    onNavForward?: () => void;
  } = $props();

  let hoveredAgentId = $state<string | null>(null);
  let hoverPos = $state<{ top: number; left: number }>({ top: 160, left: 286 });
  let hoverLeaveTimer: ReturnType<typeof setTimeout> | null = null;

  function openAgentHover(botId: string, el: HTMLElement | null) {
    if (hoverLeaveTimer) {
      clearTimeout(hoverLeaveTimer);
      hoverLeaveTimer = null;
    }
    hoveredAgentId = botId;
    if (el) {
      const rect = el.getBoundingClientRect();
      const maxTop = typeof window !== 'undefined' ? window.innerHeight - 280 : 520;
      const maxLeft = typeof window !== 'undefined' ? window.innerWidth - 312 : 800;
      hoverPos = {
        top: Math.max(58, Math.min(rect.top - 12, maxTop)),
        left: Math.min(rect.right + 10, maxLeft)
      };
    }
  }

  function scheduleCloseHover() {
    if (hoverLeaveTimer) clearTimeout(hoverLeaveTimer);
    hoverLeaveTimer = setTimeout(() => {
      hoveredAgentId = null;
      hoverLeaveTimer = null;
    }, 150);
  }

  function cancelCloseHover() {
    if (hoverLeaveTimer) {
      clearTimeout(hoverLeaveTimer);
      hoverLeaveTimer = null;
    }
  }

  onDestroy(() => {
    if (hoverLeaveTimer) clearTimeout(hoverLeaveTimer);
  });

  let plusMenuOpen = $state(false);
  let userMenuOpen = $state(false);
  let botContextMenu = $state<{ bot: Bot; x: number; y: number } | null>(null);
  let threadContextMenu = $state<{ thread: Thread; x: number; y: number } | null>(null);
  let teamContextMenu = $state<{ team: Team; x: number; y: number } | null>(null);
  let projectContextMenu = $state<{ project: Project; x: number; y: number } | null>(null);

  let renamingBotId = $state<string | null>(null);
  let renameBotValue = $state('');

  let renamingThreadId = $state<string | null>(null);
  let renameThreadValue = $state('');

  let sectionPopover = $state<{ bot: Bot; x: number; y: number } | null>(null);
  let sectionDraft = $state('');
  let confirmDeleteTeamId = $state<string | null>(null);
  let confirmDeleteProjectId = $state<string | null>(null);

  function focusOnMount(node: HTMLElement) {
    node.focus();
  }

  let showArchivedThreads = $state(false);
  let startingQuickTask = $state(false);

  async function runQuickTask() {
    if (startingQuickTask) return;
    closeMenus();
    startingQuickTask = true;
    try {
      await store.startQuickTeamTask();
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to start quick task');
    } finally {
      startingQuickTask = false;
    }
  }

  const chief = $derived(store.chiefOfStaffBot);
  const specialistBuckets = $derived.by(() => {
    const pinned: Bot[] = [];
    const unsectioned: Bot[] = [];
    const groups = new Map<string, Bot[]>();
    for (const bot of store.specialistBots) {
      if (bot.pinned) {
        pinned.push(bot);
        continue;
      }
      const sec = bot.section?.trim();
      if (!sec) {
        unsectioned.push(bot);
      } else {
        const existing = groups.get(sec);
        if (existing) existing.push(bot);
        else groups.set(sec, [bot]);
      }
    }
    return {
      pinned,
      unsectioned,
      sectioned: Array.from(groups.entries()).map(([name, bots]) => ({ name, bots }))
    };
  });
  const pinnedSpecialists = $derived(specialistBuckets.pinned);
  const unsectionedSpecialists = $derived(specialistBuckets.unsectioned);
  const sectionedSpecialists = $derived(specialistBuckets.sectioned);

  const threadBuckets = $derived.by(() => {
    const active: Thread[] = [];
    const archived: Thread[] = [];
    for (const t of store.threads) {
      if (t.parent_thread_id) continue;
      if (t.status === 'archived') archived.push(t);
      else active.push(t);
    }
    return { active, archived };
  });
  const activeThreads = $derived(threadBuckets.active);
  const archivedThreads = $derived(threadBuckets.archived);
  const visibleThreads = $derived(showArchivedThreads ? archivedThreads : activeThreads);
  const antigravityGroups = $derived(store.antigravityUsage?.groups ?? []);

  const cloudProvider = $derived(store.settings.cloud_computer_provider || 'none');
  const cloudStatus = $derived(store.cloudComputerStatus);
  const cloudLabel = $derived(cloudProvider === 'gcp_vm' ? 'GCP VM' : 'Home Mac');
  const cloudState = $derived(cloudStatus?.state || 'asleep');
  const cloudStateLabel = $derived(
    cloudState === 'awake'
      ? 'Awake'
      : cloudState === 'unreachable'
        ? 'Offline'
        : cloudState === 'unconfigured'
          ? 'Setup'
          : 'Asleep'
  );
  const cloudMonthHours = $derived(cloudStatus?.usage?.month_hours ?? 0);
  const cloudEstimatedCost = $derived(cloudStatus?.usage?.estimated_cost_usd ?? 0);
  const cloudBudget = $derived(
    cloudStatus?.usage?.budget_usd ?? store.settings.cloud_monthly_budget_usd ?? 40
  );
  const cloudBudgetPct = $derived(
    cloudBudget > 0 ? Math.min(100, Math.max(0, (cloudEstimatedCost / cloudBudget) * 100)) : 0
  );
  const cloudBarColor = $derived(
    cloudProvider === 'remote_host'
      ? cloudState === 'awake'
        ? '#3be08d'
        : 'rgba(255,255,255,0.22)'
      : cloudBudgetPct >= 85
        ? '#f04d58'
        : cloudBudgetPct >= 60
          ? '#fbbf24'
          : '#3be08d'
  );

  function openCloudComputerSettings() {
    closeMenus();
    store.settingsTab = 'computer';
    store.settingsOpen = true;
  }

  function clampMenuPos(rawX: number, rawY: number, menuW = 230, menuH = 340) {
    const maxW = typeof window !== 'undefined' ? window.innerWidth : 1200;
    const maxH = typeof window !== 'undefined' ? window.innerHeight : 800;
    return {
      x: Math.max(8, Math.min(rawX, maxW - menuW)),
      y: Math.max(8, Math.min(rawY, maxH - menuH))
    };
  }

  function openBotContextAt(rawX: number, rawY: number, bot: Bot) {
    closeMenus();
    const { x, y } = clampMenuPos(rawX, rawY, 230, 390);
    botContextMenu = { bot, x, y };
  }

  function openBotContext(e: MouseEvent, bot: Bot) {
    e.preventDefault();
    openBotContextAt(e.clientX, e.clientY, bot);
  }

  function openBotContextFromButton(e: MouseEvent, bot: Bot) {
    e.stopPropagation();
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    openBotContextAt(rect.right - 214, rect.bottom + 4, bot);
  }

  function openThreadContext(e: MouseEvent, thread: Thread) {
    e.preventDefault();
    closeMenus();
    const { x, y } = clampMenuPos(e.clientX, e.clientY, 230, 320);
    threadContextMenu = { thread, x, y };
  }

  function openTeamContext(e: MouseEvent, team: Team) {
    e.preventDefault();
    closeMenus();
    const { x, y } = clampMenuPos(e.clientX, e.clientY, 224, 170);
    teamContextMenu = { team, x, y };
  }

  function openProjectContext(e: MouseEvent, project: Project) {
    e.preventDefault();
    closeMenus();
    const { x, y } = clampMenuPos(e.clientX, e.clientY, 224, 190);
    projectContextMenu = { project, x, y };
  }

  function closeMenus() {
    plusMenuOpen = false;
    userMenuOpen = false;
    botContextMenu = null;
    threadContextMenu = null;
    teamContextMenu = null;
    projectContextMenu = null;
    sectionPopover = null;
    confirmDeleteTeamId = null;
    confirmDeleteProjectId = null;
  }

  function hasOpenMenu(): boolean {
    return Boolean(
      plusMenuOpen ||
        userMenuOpen ||
        botContextMenu ||
        threadContextMenu ||
        teamContextMenu ||
        projectContextMenu ||
        sectionPopover
    );
  }

  function handleWindowKeydownCapture(e: KeyboardEvent) {
    if (e.key === 'Escape' && hasOpenMenu()) {
      e.preventDefault();
      e.stopPropagation();
      closeMenus();
    }
  }

  function shortenPath(rawPath: string): string {
    const clean = (rawPath || '').trim();
    if (!clean) return '';
    return clean.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
  }

  function getPathBasename(rawPath: string): string {
    const clean = (rawPath || '').trim().replace(/[\\/]+$/, '');
    if (!clean) {
      return (rawPath || '').trim() ? '/' : '';
    }
    const parts = clean.split(/[\\/]/).filter(Boolean);
    return parts[parts.length - 1] ?? clean;
  }

  function getThreadProjectLabel(
    thread: Thread
  ): { label: string; title: string; extraCount: number } | null {
    const projects = thread.projects ?? [];
    if (projects.length > 0) {
      const primary = projects[0];
      const label = primary.name?.trim() || getPathBasename(primary.path);
      if (!label) return null;
      const extraCount = projects.length - 1;
      const title = projects
        .map((p) => {
          const pName = p.name?.trim() || getPathBasename(p.path);
          const pPath = (p.path || '').trim();
          return pPath ? `${pName}: ${pPath}` : pName;
        })
        .join('\n');
      return { label, title, extraCount };
    }

    const workingDir = thread.acp_working_dir?.trim();
    if (workingDir) {
      const basename = getPathBasename(workingDir);
      if (!basename) return null;
      return {
        label: basename,
        title: workingDir,
        extraCount: 0
      };
    }

    return null;
  }

  const threadTeamLabelById = $derived.by(() => {
    const teams = store.teams;
    const teamById = new Map<string, Team>();
    const teamByName = new Map<string, Team>();
    for (const t of teams) {
      teamById.set(t.id, t);
      const norm = t.name.trim().toLowerCase();
      if (norm) teamByName.set(norm, t);
    }

    const out = new Map<string, { name: string; title: string } | null>();
    for (const thread of visibleThreads) {
      let label: { name: string; title: string } | null = null;
      const wf = thread.workflow;
      if (wf?.team_applied && (wf.recommended_team_id || wf.recommended_team_name?.trim())) {
        const recId = wf.recommended_team_id?.trim() || '';
        const recName = wf.recommended_team_name?.trim() || '';
        const matched =
          (recId ? teamById.get(recId) : undefined) ??
          (recName ? teamByName.get(recName.toLowerCase()) : undefined);
        if (matched && matched.name.trim()) {
          const name = matched.name.trim();
          const members = matched.members.map((m) => m.name).filter(Boolean);
          label = { name, title: members.join(', ') || name };
        } else if (recName) {
          label = { name: recName, title: recName };
        }
      }

      if (!label) {
        const participants = thread.participants ?? [];
        if (participants.length >= 2 && teams.length > 0) {
          const participantIds = new Set(participants.map((p) => p.bot_id));
          let bestTeam: Team | null = null;
          let bestExact = false;
          let bestSize = 0;

          for (const team of teams) {
            if (team.members.length < 2 || !team.name.trim()) continue;
            if (!team.members.every((m) => participantIds.has(m.bot_id))) continue;
            const isExact = team.members.length === participantIds.size;
            const size = team.members.length;
            if (
              !bestTeam ||
              (isExact && !bestExact) ||
              (isExact === bestExact && size > bestSize)
            ) {
              bestTeam = team;
              bestExact = isExact;
              bestSize = size;
            }
          }

          if (bestTeam) {
            const name = bestTeam.name.trim();
            const members = bestTeam.members.map((m) => m.name).filter(Boolean);
            label = { name, title: members.join(', ') || name };
          }
        }
      }
      out.set(thread.id, label);
    }
    return out;
  });

  function startRenameBot(bot: Bot) {
    botContextMenu = null;
    renamingBotId = bot.id;
    renameBotValue = bot.name;
  }

  async function commitRenameBot(bot: Bot) {
    const trimmed = renameBotValue.trim();
    renamingBotId = null;
    if (trimmed && trimmed !== bot.name) {
      await store.updateBot(bot.id, { name: trimmed });
    }
  }

  function startRenameThread(thread: Thread) {
    threadContextMenu = null;
    renamingThreadId = thread.id;
    renameThreadValue = thread.title;
  }

  async function commitRenameThread(thread: Thread) {
    const trimmed = renameThreadValue.trim();
    renamingThreadId = null;
    if (trimmed && trimmed !== thread.title) {
      await store.updateThread(thread.id, { title: trimmed });
    }
  }

  function openSectionPopover(bot: Bot) {
    const rawX = botContextMenu ? botContextMenu.x : 24;
    const rawY = botContextMenu ? botContextMenu.y : 120;
    botContextMenu = null;
    const { x, y } = clampMenuPos(rawX, rawY, 260, 170);
    sectionDraft = bot.section || '';
    sectionPopover = { bot, x, y };
  }

  async function saveSection(bot: Bot, value: string) {
    sectionPopover = null;
    await store.updateBot(bot.id, { section: value.trim() || null });
  }

  function openManageBots() {
    closeMenus();
    store.settingsTab = 'bots';
    store.settingsOpen = true;
  }

  async function openBotSettings(bot: Bot) {
    botContextMenu = null;
    if (store.activeView !== 'bot' || store.activeBot?.id !== bot.id) {
      await store.selectBot(bot.id);
    }
    store.botSettingsTab = 'general';
    store.botSettingsOpen = true;
  }
</script>

<svelte:window onclick={closeMenus} onkeydowncapture={handleWindowKeydownCapture} />

<aside class="sidebar">
  <!-- Top drag header with native macOS traffic light inset -->
  <div class="sidebar-header">
    <div class="history-nav" role="group" aria-label="Navigation history">
      <button
        type="button"
        class="hist-btn"
        title="Back (Mouse Back / ⌘[)"
        aria-label="Go back"
        disabled={!navHistory.canGoBack}
        onclick={() => onNavBack?.()}
      >
        <ChevronLeft size={14} strokeWidth={2.2} />
      </button>
      <button
        type="button"
        class="hist-btn"
        title="Forward (Mouse Forward / ⌘])"
        aria-label="Go forward"
        disabled={!navHistory.canGoForward}
        onclick={() => onNavForward?.()}
      >
        <ChevronRight size={14} strokeWidth={2.2} />
      </button>
    </div>

    <div class="header-actions">
      <button
        type="button"
        class="quick-task-btn"
        disabled={startingQuickTask}
        title="Start a simple task with all workspace agents"
        aria-label="Start a simple task with all workspace agents"
        onclick={(e) => {
          e.stopPropagation();
          runQuickTask();
        }}
      >
        <Zap size={12} strokeWidth={2.2} />
        <span>{startingQuickTask ? 'Starting…' : 'Quick Task'}</span>
      </button>

      <button
        class="icon-circle"
        title="Search (⌘K)"
        aria-label="Search"
        onclick={(e) => {
          e.stopPropagation();
          closeMenus();
          store.searchOpen = true;
        }}
      >
        <Search size={15} strokeWidth={1.9} />
      </button>

      <div class="plus-wrap">
        <button
          class="icon-circle"
          title="New Bot or Thread"
          aria-label="New Bot or Thread"
          onclick={(e) => {
            e.stopPropagation();
            const next = !plusMenuOpen;
            closeMenus();
            plusMenuOpen = next;
          }}
        >
          <Plus size={16} strokeWidth={1.9} />
        </button>

        {#if plusMenuOpen}
          <div
            class="dropdown-menu plus-dropdown"
            role="menu"
            tabindex="-1"
            onclick={(e) => e.stopPropagation()}
            onkeydown={(e) => e.key === 'Escape' && closeMenus()}
          >
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.openCreateThread();
              }}
            >
              <Hash size={15} />
              <span>New Thread</span>
            </button>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.openCreateTeam();
              }}
            >
              <Users size={15} />
              <span>New Team</span>
            </button>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.openCreateProject();
              }}
            >
              <Folder size={15} />
              <span>New Project</span>
            </button>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.createBotOpen = true;
              }}
            >
              <Plus size={15} />
              <span>Create a Bot</span>
            </button>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.teamBotsOpen = true;
              }}
            >
              <Users size={15} />
              <span>Browse Team Bots</span>
            </button>
            <button
              class="menu-item"
              onclick={openManageBots}
            >
              <SlidersHorizontal size={15} />
              <span>Manage Bots</span>
            </button>
            <div class="menu-divider"></div>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.connectAppsOpen = true;
              }}
            >
              <LayoutGrid size={15} />
              <span>Connect Apps & Integrations</span>
            </button>
          </div>
        {/if}
      </div>
    </div>
  </div>

  <!-- Main Scrollable Navigation -->
  <div class="bot-list">
    <!-- Global Workspace Views -->
    <div class="section-header-row global-hdr">
      <span class="section-label">Global</span>
    </div>

    <button
      type="button"
      class="global-nav-row"
      class:selected={store.activeView === 'action_cards' && !store.botSettingsOpen}
      onclick={() => store.openActionCards()}
    >
      <span class="global-nav-ico is-cards"><Layers size={14} /></span>
      <span class="global-nav-label">Action Cards</span>
      {#if store.openGlobalActionCards.length > 0}
        <span class="global-count-pill is-warn">{store.openGlobalActionCards.length}</span>
      {:else if store.globalActionCards.length > 0}
        <span class="global-done-ico" title="All caught up">
          <CheckCircle2 size={13} />
        </span>
      {/if}
    </button>

    <button
      type="button"
      class="global-nav-row"
      class:selected={(store.activeView === 'all_agents' || (store.botSettingsOpen && store.botSettingsReturnView === 'all_agents'))}
      onclick={() => store.openAllAgents(null)}
    >
      <span class="global-nav-ico is-agents"><BotIcon size={14} /></span>
      <span class="global-nav-label">All Agents</span>
      <span class="global-nav-right">
        {#if store.isAnyBotWorking}
          <TypingDots size={4} color="#f59e0b" />
        {/if}
        <span class="global-count-muted">{store.bots.length}</span>
      </span>
    </button>

    <!-- Threads Section (Primary) -->
    <div class="section-header-row threads-hdr">
      <span class="section-label">
        {showArchivedThreads ? 'Archived Threads' : 'Threads'}
      </span>
      <div class="section-hdr-actions">
        {#if archivedThreads.length > 0 || showArchivedThreads}
          <button
            class="archive-filter-btn"
            class:active={showArchivedThreads}
            title={showArchivedThreads ? 'Show active threads' : `Show archived threads (${archivedThreads.length})`}
            onclick={() => (showArchivedThreads = !showArchivedThreads)}
          >
            <Archive size={11} />
            <span>{showArchivedThreads ? 'Active' : archivedThreads.length}</span>
          </button>
        {/if}
        <button
          class="section-plus"
          class:active={store.activeView === 'new_thread' && !store.botSettingsOpen}
          aria-pressed={store.activeView === 'new_thread' && !store.botSettingsOpen}
          title="New Thread"
          onclick={() => store.openCreateThread()}
          aria-label="Create new thread"
        >
          <Plus size={13} strokeWidth={2.2} />
        </button>
      </div>
    </div>

    {#if activeThreads.length === 0 && archivedThreads.length === 0}
      <button class="empty-threads-btn" onclick={() => store.openCreateThread()}>
        <Hash size={13} />
        <span>Start your first thread</span>
      </button>
    {:else if visibleThreads.length === 0}
      <div class="empty-filter-note">
        {showArchivedThreads ? 'No archived threads.' : 'All threads are archived.'}
      </div>
    {:else}
      {#each visibleThreads as thread (thread.id)}
        {@const tWorking = store.getThreadWorkingBots(thread.id)}
        {@const tBusy = store.isThreadStreaming(thread.id) || tWorking.length > 0}
        {@const tProject = getThreadProjectLabel(thread)}
        {@const tTeam = threadTeamLabelById.get(thread.id) ?? null}
        {@const hasBotsOrTeam = Boolean(tTeam || tWorking.length > 0 || thread.participants.length > 0)}
        <div
          class="thread-row"
          class:selected={store.activeView === 'thread' && !store.botSettingsOpen && store.activeThread?.id === thread.id}
          class:resolved={thread.status === 'resolved' || thread.status === 'archived'}
          class:working={tBusy}
          role="button"
          tabindex="0"
          onclick={() => store.selectThread(thread.id)}
          oncontextmenu={(e) => openThreadContext(e, thread)}
          onkeydown={(e) => {
            if (renamingThreadId === thread.id) return;
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              store.selectThread(thread.id);
            }
          }}
        >
          <div class="thread-top">
            <span class="thread-hash"><Hash size={13} strokeWidth={2.2} /></span>
            {#if renamingThreadId === thread.id}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="rename-input"
                autofocus
                bind:value={renameThreadValue}
                onclick={(e) => e.stopPropagation()}
                onblur={() => commitRenameThread(thread)}
                onkeydown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    e.stopPropagation();
                    commitRenameThread(thread);
                  } else if (e.key === 'Escape') {
                    e.preventDefault();
                    e.stopPropagation();
                    renamingThreadId = null;
                  }
                }}
              />
            {:else}
              <span class="thread-slug-text" title={`#${thread.slug}`}>{thread.slug}</span>
            {/if}

            <div class="thread-top-right">
              {#if tBusy}
                <span
                  class="thread-working-indicator"
                  class:multi={tWorking.length > 1}
                  title={tWorking.length > 0
                    ? `Working: ${tWorking.map((b) => b.name).join(', ')}`
                    : 'Working…'}
                >
                  {#if tWorking.length > 1}
                    <span class="twi-count">{tWorking.length}</span>
                  {/if}
                  <TypingDots size={4} color="#f59e0b" />
                </span>
              {:else if (thread.open_decision_count ?? 0) > 0}
                <span
                  class="decision-count-pill"
                  title="{thread.open_decision_count} {thread.open_decision_count === 1 ? 'decision needs' : 'decisions need'} your input"
                >
                  <CircleDot size={10} />
                  <span>{thread.open_decision_count}</span>
                </span>
              {:else if thread.status === 'resolved'}
                <span class="resolved-pill" title="Resolved">
                  <CheckCircle2 size={12} />
                </span>
              {:else if thread.status === 'archived'}
                <span class="archived-pill" title="Archived">
                  <Archive size={12} />
                </span>
              {/if}

              {#if thread.unread_count > 0 && !(store.activeView === 'thread' && store.activeThread?.id === thread.id)}
                <span class="unread-dot"></span>
              {/if}
            </div>
          </div>

          {#if tBusy || thread.last_message_preview || thread.title || (thread.side_thread_count ?? 0) > 0}
            <div class="thread-sub">
              {#if tBusy}
                <div class="thread-preview is-working-preview">
                  {#if tWorking.length > 0}
                    Working: {tWorking.map((b) => b.name).join(', ')}
                  {:else}
                    Working…
                  {/if}
                </div>
              {:else}
                <div class="thread-preview">
                  {thread.last_message_preview || thread.title}
                </div>
              {/if}

              {#if (thread.side_thread_count ?? 0) > 0}
                <div class="thread-meta-right">
                  <span
                    class="side-count-pill"
                    title="{thread.side_thread_count} side {thread.side_thread_count === 1 ? 'thread' : 'threads'}"
                  >
                    <GitBranch size={9.5} />
                    <span>{thread.side_thread_count}</span>
                  </span>
                </div>
              {/if}
            </div>
          {/if}

          {#if tProject || hasBotsOrTeam}
            <div class="thread-project-row">
              {#if tProject}
                <span
                  class="thread-project-tag"
                  title={tProject.title}
                  aria-label={tProject.extraCount > 0
                    ? `Project: ${tProject.label} and ${tProject.extraCount} more`
                    : `Project: ${tProject.label}`}
                >
                  <span class="thread-project-name">{tProject.label}</span>
                  {#if tProject.extraCount > 0}
                    <span class="thread-project-extra">+{tProject.extraCount}</span>
                  {/if}
                </span>
              {/if}

              {#if tProject && hasBotsOrTeam}
                <span class="thread-subtext-sep" aria-hidden="true">·</span>
              {/if}

              {#if tTeam}
                <span
                  class="thread-team-tag"
                  title={tWorking.length > 0
                    ? `${tTeam.title !== tTeam.name ? `${tTeam.name}: ${tTeam.title}` : tTeam.name} — Working: ${tWorking.map((b) => b.name).join(', ')}`
                    : tTeam.title !== tTeam.name
                      ? `${tTeam.name}: ${tTeam.title}`
                      : tTeam.name}
                  aria-label={`Team: ${tTeam.name}`}
                >
                  <span class="thread-team-name">{tTeam.name}</span>
                  {#if tWorking.length > 0}
                    <span class="thread-team-working-dot" aria-hidden="true"></span>
                  {/if}
                </span>
              {:else if tWorking.length > 0}
                <div
                  class="mini-stack thread-bots-stack"
                  aria-label={`Working bots: ${tWorking.map((b) => b.name).join(', ')}`}
                >
                  {#each tWorking.slice(0, 3) as wb (wb.id)}
                    <span class="mini-av is-working" title={`${wb.name} is working`}>
                      <BotAvatar shape={wb.shape} color={wb.color} size={13} outlined={true} animate="think" />
                    </span>
                  {/each}
                </div>
              {:else if thread.participants.length > 0}
                <div
                  class="mini-stack thread-bots-stack"
                  aria-label={`Bots: ${thread.participants.map((p) => p.name).join(', ')}`}
                >
                  {#each thread.participants.slice(0, 3) as p (p.bot_id)}
                    <span class="mini-av" title={p.name}>
                      <BotAvatar shape={p.shape} color={p.color} size={13} outlined={true} />
                    </span>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    {/if}

    <!-- Thread Agents Section (contextual to active thread) -->
    {#if store.activeView === 'thread' && !store.botSettingsOpen && store.activeThread && store.activeThread.participants.length > 0}
      {@const activeThread = store.activeThread}
      <div class="section-header-row thread-agents-hdr">
        <span class="section-label">Thread Agents</span>
        <span class="section-count-badge">{activeThread.participants.length}</span>
      </div>

      {#each activeThread.participants as p (p.bot_id)}
        {@const botWorkCtx = store.getBotWorkingContext(p.bot_id)}
        {@const latestTask = store.globalAgentTasks.find(
          (t) => t.bot_id === p.bot_id && t.thread_id === activeThread.id
        )}
        <div
          class="thread-agent-row"
          class:working={botWorkCtx !== null}
          class:hovered={hoveredAgentId === p.bot_id}
          role="button"
          tabindex="0"
          onclick={() => store.openAllAgents(p.bot_id)}
          onkeydown={(e) => e.key === 'Enter' && store.openAllAgents(p.bot_id)}
          onmouseenter={(e) => openAgentHover(p.bot_id, e.currentTarget as HTMLElement)}
          onmouseleave={scheduleCloseHover}
          onfocus={(e) => openAgentHover(p.bot_id, e.currentTarget as HTMLElement)}
          onblur={scheduleCloseHover}
        >
          <span class="lead-slot">
            <BotAvatar
              shape={p.shape}
              color={p.color}
              size={20}
              animate={botWorkCtx ? 'think' : 'none'}
            />
          </span>
          <span class="ta-name">{p.name}</span>
          {#if botWorkCtx}
            <span class="ta-state is-working">
              <TypingDots size={4} color="#f59e0b" />
            </span>
          {:else if latestTask?.status === 'blocked' || latestTask?.status === 'needs_input'}
            <span class="ta-state is-blocked" title="Needs decision">
              <AlertTriangle size={11} />
            </span>
          {:else}
            <span class="ta-state is-idle">idle</span>
          {/if}
        </div>
      {/each}
    {/if}

    <!-- Teams Section -->
    <div class="section-header-row teams-hdr">
      <span class="section-label">Teams</span>
      <div class="section-hdr-actions">
        <button
          class="section-plus"
          title="New Team"
          onclick={() => store.openCreateTeam()}
          aria-label="Create new team"
        >
          <Plus size={13} strokeWidth={2.2} />
        </button>
      </div>
    </div>

    {#if store.teams.length === 0}
      <button class="empty-threads-btn" onclick={() => store.openCreateTeam()}>
        <Users size={13} />
        <span>Create your first team</span>
      </button>
    {:else}
      {#each store.teams as team (team.id)}
        <div
          class="team-row"
          role="group"
          oncontextmenu={(e) => openTeamContext(e, team)}
        >
          <button
            type="button"
            class="team-row-main"
            title={team.description || `Start thread with ${team.name}`}
            onclick={() => store.openCreateThread(team.id)}
          >
            <span class="lead-slot"><span class="team-dot" style:background={team.color}></span></span>
            <span class="team-name">{team.name}</span>

            {#if team.members.length > 0}
              <div class="mini-stack team-stack">
                {#each team.members.slice(0, 3) as m (m.bot_id)}
                  <span class="mini-av">
                    <BotAvatar shape={m.shape} color={m.color} size={16} outlined={true} />
                  </span>
                {/each}
              </div>
            {/if}

            {#if (team.projects?.length ?? 0) > 0}
              <span
                class="team-proj-badge"
                title={(team.projects ?? []).map((p) => `${p.name}: ${p.path}`).join('\n')}
              >
                <Folder size={10} />
                <span>{team.projects?.length}</span>
              </span>
            {/if}

            <span class="team-count">{team.members.length}</span>
          </button>

          <button
            type="button"
            class="team-edit-btn"
            title="Edit team"
            aria-label="Edit {team.name}"
            onclick={(e) => {
              e.stopPropagation();
              store.openEditTeam(team);
            }}
          >
            <Pencil size={12} />
          </button>
        </div>
      {/each}
    {/if}

    <!-- Projects Section -->
    <div class="section-header-row teams-hdr">
      <span class="section-label">Projects</span>
      <div class="section-hdr-actions">
        <button
          class="section-plus"
          title="New Project"
          onclick={() => store.openCreateProject()}
          aria-label="Create new project"
        >
          <Plus size={13} strokeWidth={2.2} />
        </button>
      </div>
    </div>

    {#if store.projects.length === 0}
      <button class="empty-threads-btn" onclick={() => store.openCreateProject()}>
        <Folder size={13} />
        <span>Add a project folder</span>
      </button>
    {:else}
      {#each store.projects as project (project.id)}
        <div
          class="team-row"
          role="group"
          oncontextmenu={(e) => openProjectContext(e, project)}
        >
          <button
            type="button"
            class="team-row-main"
            title={`Start thread with ${project.name} (${project.path})`}
            onclick={() => store.openCreateThread(null, project.id)}
          >
            <span class="proj-row-ico" style:color={project.color}><Folder size={13} /></span>
            <div class="proj-row-copy">
              <span class="team-name">{project.name}</span>
              <span class="proj-row-path">{shortenPath(project.path)}</span>
            </div>
          </button>
          <button
            type="button"
            class="team-edit-btn"
            title="Edit project"
            aria-label="Edit {project.name}"
            onclick={(e) => {
              e.stopPropagation();
              store.openEditProject(project);
            }}
          >
            <Pencil size={12} />
          </button>
        </div>
      {/each}
    {/if}

    <!-- Bots Section (All Workspace Bots) -->
    <div class="section-header-row bots-hdr">
      <span class="section-label">Bots</span>
      <div class="section-hdr-actions">
        <button
          class="section-plus"
          title="Manage Bots"
          onclick={openManageBots}
          aria-label="Manage bots"
        >
          <SlidersHorizontal size={12} strokeWidth={2.1} />
        </button>
        <button
          class="section-plus"
          title="Create a Bot"
          onclick={() => (store.createBotOpen = true)}
          aria-label="Create new bot"
        >
          <Plus size={13} strokeWidth={2.2} />
        </button>
      </div>
    </div>

    {#if store.bots.length === 0}
      <div class="empty-bots-box">
        <div class="empty-bots-text">No bots yet</div>
        <div class="empty-bots-actions">
          <button class="empty-bots-btn primary" onclick={() => (store.createBotOpen = true)}>
            <Plus size={13} />
            <span>Create a Bot</span>
          </button>
          <button class="empty-bots-btn" onclick={() => (store.teamBotsOpen = true)}>
            <Users size={13} />
            <span>Templates</span>
          </button>
        </div>
      </div>
    {:else}
      {#if chief}
        {@render botRow(chief)}
      {/if}

      {#if pinnedSpecialists.length > 0}
        {#each pinnedSpecialists as bot (bot.id)}
          {@render botRow(bot)}
        {/each}
      {/if}

      {#each unsectionedSpecialists as bot (bot.id)}
        {@render botRow(bot)}
      {/each}

      {#each sectionedSpecialists as group (group.name)}
        <div class="section-label sub-sec">{group.name}</div>
        {#each group.bots as bot (bot.id)}
          {@render botRow(bot)}
        {/each}
      {/each}
    {/if}
  </div>

  <!-- Antigravity 5h & Weekly Quota Strip -->
  <div class="ag-usage-strip">
    {#if store.antigravityUsage?.available && antigravityGroups.length > 0}
      <button
        type="button"
        class="ag-usage-card"
        title="Open Antigravity 5h & Weekly usage details"
        onclick={() => {
          closeMenus();
          store.settingsTab = 'usage';
          store.settingsOpen = true;
        }}
      >
        <div class="ag-usage-head">
          <span class="ag-usage-brand"><Sparkles size={11} /> Antigravity</span>
          <span class="ag-usage-sub">5h · Weekly</span>
        </div>
        {#each antigravityGroups as group (group.name)}
          {@const b5h = findQuotaBucket(group, '5h')}
          {@const bWeekly = findQuotaBucket(group, 'weekly')}
          <div class="ag-usage-row">
            <span class="ag-usage-grp">{shortQuotaGroupName(group.name)}</span>
            <div class="ag-usage-pills">
              {#if b5h}
                {@const r5h = formatResetCountdown(b5h.reset_time)}
                <span
                  class="ag-pill"
                  title="{group.name} 5h: {formatQuotaPct(b5h.remaining_pct)} remaining{r5h ? ` (resets in ${r5h})` : ''}"
                >
                  <span class="ag-win">5h</span>
                  <span class="ag-mini-bar">
                    <span
                      class="ag-mini-fill"
                      style:width="{b5h.remaining_pct}%"
                      style:background={quotaFillColor(b5h.remaining_pct)}
                    ></span>
                  </span>
                  <span class="ag-pct">{formatQuotaPct(b5h.remaining_pct)}</span>
                </span>
              {/if}
              {#if bWeekly}
                {@const rWk = formatResetCountdown(bWeekly.reset_time)}
                <span
                  class="ag-pill"
                  title="{group.name} Weekly: {formatQuotaPct(bWeekly.remaining_pct)} remaining{rWk ? ` (resets in ${rWk})` : ''}"
                >
                  <span class="ag-win">7d</span>
                  <span class="ag-mini-bar">
                    <span
                      class="ag-mini-fill"
                      style:width="{bWeekly.remaining_pct}%"
                      style:background={quotaFillColor(bWeekly.remaining_pct)}
                    ></span>
                  </span>
                  <span class="ag-pct">{formatQuotaPct(bWeekly.remaining_pct)}</span>
                </span>
              {/if}
            </div>
          </div>
        {/each}
      </button>
    {:else if store.antigravityUsageLoading}
      <div class="ag-usage-muted">Loading Antigravity usage…</div>
    {:else if store.antigravityUsage?.error}
      <button
        type="button"
        class="ag-usage-muted clickable"
        title={store.antigravityUsage.error}
        onclick={() => {
          closeMenus();
          store.settingsTab = 'usage';
          store.settingsOpen = true;
        }}
      >
        Antigravity quota unavailable
      </button>
    {/if}

    {#if cloudProvider !== 'none'}
      <button
        type="button"
        class="ag-usage-card cloud-usage-card"
        aria-label="{cloudLabel} computer status: {cloudStateLabel}. {cloudProvider === 'gcp_vm'
          ? `${cloudMonthHours.toFixed(1)} hours, $${cloudEstimatedCost.toFixed(2)} of $${cloudBudget.toFixed(0)} monthly budget used.`
          : 'Home Mac remote host, $0.'} Open Computer settings."
        title="Open Cloud / Remote Computer settings"
        onclick={openCloudComputerSettings}
      >
        <div class="ag-usage-head">
          <span class="ag-usage-brand">
            {#if cloudProvider === 'gcp_vm'}
              <Cloud size={11} />
            {:else}
              <Laptop size={11} />
            {/if}
            <span>{cloudLabel}</span>
          </span>
          <span class="cloud-state-pill state-{cloudState}">
            <span class="cloud-dot" aria-hidden="true"></span>
            <span>{cloudStateLabel}</span>
          </span>
        </div>
        <div class="cloud-metric-row">
          {#if cloudProvider === 'gcp_vm'}
            <span class="cloud-metric-text">
              {cloudMonthHours.toFixed(1)}h · ${cloudEstimatedCost.toFixed(2)} / ${cloudBudget.toFixed(0)}
            </span>
          {:else}
            <span class="cloud-metric-text">
              Home Mac · $0{cloudMonthHours > 0 ? ` · ${cloudMonthHours.toFixed(1)}h` : ''}
            </span>
          {/if}
        </div>
        <div
          class="cloud-progress-track"
          role="progressbar"
          aria-label={cloudProvider === 'gcp_vm' ? 'Monthly GCP VM credit used' : 'Home Mac status'}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.round(cloudProvider === 'gcp_vm' ? cloudBudgetPct : cloudState === 'awake' ? 100 : 0)}
        >
          <span
            class="cloud-progress-fill"
            style:width="{cloudProvider === 'gcp_vm' ? Math.max(cloudEstimatedCost > 0 ? 4 : 0, cloudBudgetPct) : cloudState === 'awake' ? 100 : 12}%"
            style:background={cloudBarColor}
          ></span>
        </div>
      </button>
    {:else}
      <button
        type="button"
        class="cloud-setup-pill"
        aria-label="Set up Cloud or Remote Computer in Settings"
        title="Configure Shared GCP VM or Home MacBook remote computer"
        onclick={openCloudComputerSettings}
      >
        <span class="cloud-setup-left">
          <Cloud size={11} />
          <span>Cloud Computer</span>
        </span>
        <span class="cloud-setup-cta">Set up</span>
      </button>
    {/if}
  </div>

  <!-- Bottom User & Apps Bar -->
  <div class="sidebar-footer">
    <div class="user-wrap">
      <button
        class="user-btn"
        onclick={(e) => {
          e.stopPropagation();
          const next = !userMenuOpen;
          closeMenus();
          userMenuOpen = next;
          if (userMenuOpen) {
            void store.refreshAntigravityUsage(false);
          }
        }}
      >
        <span class="user-avatar">{store.settings.user_initials}</span>
        <span class="user-name">{store.settings.user_name}</span>
      </button>

      {#if userMenuOpen}
        <div
          class="dropdown-menu user-popover"
          role="menu"
          tabindex="-1"
          onclick={(e) => e.stopPropagation()}
          onkeydown={(e) => e.key === 'Escape' && closeMenus()}
        >
          <div class="pop-usage-wrap">
            <div class="pop-usage-head">
              <span class="item-left"><Gauge size={14} /> Antigravity quota</span>
              <button
                type="button"
                class="pop-refresh-btn"
                title="Refresh Antigravity usage"
                disabled={store.antigravityUsageLoading}
                onclick={(e) => {
                  e.stopPropagation();
                  void store.refreshAntigravityUsage(true);
                }}
              >
                <span class:spin={store.antigravityUsageLoading}><RotateCcw size={12} /></span>
              </button>
            </div>

            {#if store.antigravityUsage?.available && antigravityGroups.length > 0}
              <div class="pop-usage-groups">
                {#each antigravityGroups as group (group.name)}
                  <div class="pop-usage-group">
                    <div class="pop-usage-gname">{group.name}</div>
                    {#each ['5h', 'weekly'] as const as win (win)}
                      {@const bucket = findQuotaBucket(group, win)}
                      {#if bucket}
                        {@const resetLabel = formatResetCountdown(bucket.reset_time)}
                        <div class="pop-bucket">
                          <div class="pop-bucket-top">
                            <span>{win === '5h' ? '5h limit' : 'Weekly limit'}</span>
                            <span class="pop-bucket-val">
                              {formatQuotaPct(bucket.remaining_pct)} left
                              {#if resetLabel}
                                · {resetLabel}
                              {/if}
                            </span>
                          </div>
                          <div class="pop-bar-bg">
                            <div
                              class="pop-bar-fill"
                              style:width="{bucket.remaining_pct}%"
                              style:background={quotaFillColor(bucket.remaining_pct)}
                            ></div>
                          </div>
                        </div>
                      {/if}
                    {/each}
                  </div>
                {/each}
              </div>
            {:else if store.antigravityUsageLoading}
              <div class="pop-usage-empty">Checking Antigravity quota…</div>
            {:else}
              <div class="pop-usage-empty">
                {store.antigravityUsage?.error || 'Antigravity quota unavailable'}
              </div>
            {/if}

            <button
              type="button"
              class="menu-item between pop-usage-link"
              onclick={() => {
                userMenuOpen = false;
                store.settingsTab = 'usage';
                store.settingsOpen = true;
              }}
            >
              <span>Usage &amp; billing</span>
              <span class="item-meta">{store.settings.messages_sent} msgs</span>
            </button>
          </div>

          <div class="menu-divider"></div>

          <button class="menu-item" onclick={openManageBots}>
            <SlidersHorizontal size={15} />
            <span>Manage Bots</span>
          </button>
          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.shortcutsOpen = true;
            }}
          >
            <Keyboard size={15} />
            <span>Keyboard Shortcuts</span>
          </button>
          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.settingsTab = 'general';
              store.settingsOpen = true;
            }}
          >
            <Settings size={15} />
            <span>Settings</span>
          </button>
          {#if store.hiddenBots.length > 0}
            <button
              class="menu-item"
              onclick={openManageBots}
            >
              <EyeOff size={15} />
              <span>Hidden Bots ({store.hiddenBots.length})</span>
            </button>
          {/if}

          <div class="menu-divider"></div>

          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.connectAppsOpen = true;
            }}
          >
            <LayoutGrid size={15} />
            <span>Connect Apps & Integrations</span>
          </button>
        </div>
      {/if}
    </div>

    <button
      class="icon-circle"
      title="Connect apps & integrations"
      onclick={(e) => {
        e.stopPropagation();
        closeMenus();
        store.connectAppsOpen = true;
      }}
    >
      <LayoutGrid size={16} strokeWidth={1.85} />
    </button>
  </div>
</aside>

<!-- Right-click / Actions Bot Context Menu -->
{#if botContextMenu}
  {@const bot = botContextMenu.bot}
  <div
    class="dropdown-menu ctx-menu"
    role="menu"
    tabindex="-1"
    use:focusOnMount
    style:left="{botContextMenu.x}px"
    style:top="{botContextMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeMenus();
      }
    }}
  >
    <button class="menu-item" onclick={() => startRenameBot(bot)}>
      <Pencil size={15} />
      <span>Rename</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.updateBot(target.id, { pinned: !target.pinned });
      }}
    >
      <Pin size={15} />
      <span>{bot.pinned ? 'Unpin' : 'Pin'}</span>
    </button>
    <button class="menu-item" onclick={() => openSectionPopover(bot)}>
      <FolderPlus size={15} />
      <span>Move to section</span>
    </button>
    <button class="menu-item" onclick={() => openBotSettings(bot)}>
      <Settings size={15} />
      <span>Bot settings</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.duplicateBot(target);
      }}
    >
      <CopyPlus size={15} />
      <span>Duplicate</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.updateBot(target.id, { unread_count: target.unread_count > 0 ? 0 : 1 });
      }}
    >
      <Bell size={15} />
      <span>{bot.unread_count > 0 ? 'Mark as read' : 'Mark as unread'}</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        if (window.clankers?.openNewWindow) {
          window.clankers.openNewWindow(target.id);
        } else {
          window.open(`?botId=${encodeURIComponent(target.id)}`, '_blank');
        }
      }}
    >
      <AppWindow size={15} />
      <span>New window</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.copyText(target.id, 'Conversation ID copied');
      }}
    >
      <Copy size={15} />
      <span>Copy conversation ID</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.updateBot(target.id, { hidden: true });
      }}
    >
      <EyeOff size={15} />
      <span>Hide from sidebar</span>
    </button>
    <button
      class="menu-item danger"
      onclick={() => {
        const target = bot;
        botContextMenu = null;
        store.deleteTarget = target;
      }}
    >
      <Trash2 size={15} />
      <span>Delete</span>
    </button>
  </div>
{/if}

<!-- Inline Section Popover -->
{#if sectionPopover}
  {@const bot = sectionPopover.bot}
  <div
    class="dropdown-menu section-popover"
    role="dialog"
    tabindex="-1"
    style:left="{sectionPopover.x}px"
    style:top="{sectionPopover.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === 'Escape' && (sectionPopover = null)}
  >
    <div class="sec-pop-title">Move "{bot.name}" to section</div>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      class="sec-pop-input selectable"
      autofocus
      placeholder="Section name (empty to clear)"
      bind:value={sectionDraft}
      onkeydown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          e.stopPropagation();
          saveSection(bot, sectionDraft);
        } else if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          sectionPopover = null;
        }
      }}
    />
    <div class="sec-pop-actions">
      {#if bot.section}
        <button class="sec-btn ghost" onclick={() => saveSection(bot, '')}>Clear</button>
      {/if}
      <button class="sec-btn ghost" onclick={() => (sectionPopover = null)}>Cancel</button>
      <button class="sec-btn primary" onclick={() => saveSection(bot, sectionDraft)}>Save</button>
    </div>
  </div>
{/if}

<!-- Right-click Thread Context Menu -->
{#if threadContextMenu}
  {@const thread = threadContextMenu.thread}
  <div
    class="dropdown-menu ctx-menu"
    role="menu"
    tabindex="-1"
    use:focusOnMount
    style:left="{threadContextMenu.x}px"
    style:top="{threadContextMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeMenus();
      }
    }}
  >
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        store.updateThread(target.id, { pinned: !target.pinned });
      }}
    >
      <Pin size={15} />
      <span>{thread.pinned ? 'Unpin' : 'Pin'}</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        store.updateThread(target.id, { unread_count: target.unread_count > 0 ? 0 : 1 });
      }}
    >
      <Bell size={15} />
      <span>{thread.unread_count > 0 ? 'Mark as read' : 'Mark as unread'}</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        const nextStatus = target.status === 'resolved' ? 'active' : 'resolved';
        store.updateThread(target.id, { status: nextStatus });
      }}
    >
      {#if thread.status === 'resolved'}
        <RotateCcw size={15} />
        <span>Reopen thread</span>
      {:else}
        <CheckCircle2 size={15} />
        <span>Mark resolved</span>
      {/if}
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        const nextStatus = target.status === 'archived' ? 'active' : 'archived';
        store.updateThread(target.id, { status: nextStatus });
      }}
    >
      {#if thread.status === 'archived'}
        <ArchiveRestore size={15} />
        <span>Unarchive thread</span>
      {:else}
        <Archive size={15} />
        <span>Archive thread</span>
      {/if}
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        if (window.clankers?.openNewWindow) {
          window.clankers.openNewWindow({ threadId: target.id });
        } else {
          window.open(`?threadId=${encodeURIComponent(target.id)}`, '_blank');
        }
      }}
    >
      <AppWindow size={15} />
      <span>Open in new window</span>
    </button>

    <div class="menu-divider"></div>

    <button class="menu-item" onclick={() => startRenameThread(thread)}>
      <Pencil size={15} />
      <span>Rename thread</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        store.copyText(target.id, 'Thread ID copied');
      }}
    >
      <Copy size={15} />
      <span>Copy thread ID</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item danger"
      onclick={() => {
        const target = thread;
        threadContextMenu = null;
        store.deleteThreadTarget = target;
      }}
    >
      <Trash2 size={15} />
      <span>Delete</span>
    </button>
  </div>
{/if}

<!-- Right-click Team Context Menu -->
{#if teamContextMenu}
  {@const team = teamContextMenu.team}
  <div
    class="dropdown-menu ctx-menu"
    role="menu"
    tabindex="-1"
    use:focusOnMount
    style:left="{teamContextMenu.x}px"
    style:top="{teamContextMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeMenus();
      }
    }}
  >
    <button
      class="menu-item"
      onclick={() => {
        const target = team;
        teamContextMenu = null;
        store.openCreateThread(target.id);
      }}
    >
      <Hash size={15} />
      <span>Start thread with team</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = team;
        teamContextMenu = null;
        store.openEditTeam(target);
      }}
    >
      <Pencil size={15} />
      <span>Edit team</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item danger"
      onclick={() => {
        const target = team;
        if (confirmDeleteTeamId !== target.id) {
          confirmDeleteTeamId = target.id;
          return;
        }
        closeMenus();
        store.deleteTeam(target.id);
      }}
    >
      <Trash2 size={15} />
      <span>{confirmDeleteTeamId === team.id ? 'Click again to delete' : 'Delete team'}</span>
    </button>
  </div>
{/if}

{#if projectContextMenu}
  {@const project = projectContextMenu.project}
  <div
    class="dropdown-menu ctx-menu"
    role="menu"
    tabindex="-1"
    use:focusOnMount
    style:left="{projectContextMenu.x}px"
    style:top="{projectContextMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeMenus();
      }
    }}
  >
    <button
      class="menu-item"
      onclick={() => {
        const target = project;
        projectContextMenu = null;
        store.openCreateThread(null, target.id);
      }}
    >
      <Hash size={15} />
      <span>Start thread with project</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = project;
        projectContextMenu = null;
        store.openEditProject(target);
      }}
    >
      <Pencil size={15} />
      <span>Edit project</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        const target = project;
        projectContextMenu = null;
        store.copyText(target.path, 'Folder path copied');
      }}
    >
      <Copy size={15} />
      <span>Copy folder path</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item danger"
      onclick={() => {
        const target = project;
        if (confirmDeleteProjectId !== target.id) {
          confirmDeleteProjectId = target.id;
          return;
        }
        closeMenus();
        store.deleteProject(target.id);
      }}
    >
      <Trash2 size={15} />
      <span>{confirmDeleteProjectId === project.id ? 'Click again to remove' : 'Remove project'}</span>
    </button>
  </div>
{/if}

{#snippet botRow(bot: Bot)}
  {@const workCtx = store.getBotWorkingContext(bot.id)}
  {@const isWorking = workCtx !== null}
  <div
    class="bot-row"
    class:selected={store.activeView === 'bot' && !store.botSettingsOpen && store.activeBot?.id === bot.id}
    class:working={isWorking}
    role="group"
    oncontextmenu={(e) => openBotContext(e, bot)}
  >
    {#if renamingBotId === bot.id}
      <div class="bot-row-main is-renaming">
        <div class="avatar-col">
          <BotAvatar
            shape={bot.shape}
            color={bot.color}
            size={34}
            pulsing={store.onboardingBotId === bot.id}
            animate={isWorking && store.onboardingBotId !== bot.id ? 'think' : 'none'}
            expression={store.happyBotId === bot.id ? 'happy' : 'neutral'}
          />
        </div>
        <div class="bot-meta">
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="rename-input"
            autofocus
            bind:value={renameBotValue}
            onclick={(e) => e.stopPropagation()}
            onblur={() => commitRenameBot(bot)}
            onkeydown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                e.stopPropagation();
                commitRenameBot(bot);
              } else if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                renamingBotId = null;
              }
            }}
          />
        </div>
      </div>
    {:else}
      <button
        type="button"
        class="bot-row-main"
        onclick={() => store.selectBot(bot.id)}
      >
        <div class="avatar-col">
          <BotAvatar
            shape={bot.shape}
            color={bot.color}
            size={34}
            pulsing={store.onboardingBotId === bot.id}
            animate={isWorking && store.onboardingBotId !== bot.id ? 'think' : 'none'}
            expression={store.happyBotId === bot.id ? 'happy' : 'neutral'}
          />
          {#if isWorking}
            <span class="bot-working-badge" title={workCtx.activity || workCtx.label}></span>
          {/if}
        </div>

        <div class="bot-meta">
          <div class="name-line">
            <span class="bot-name">{bot.name}</span>
            {#if bot.role === 'chief_of_staff'}
              <span class="chief-badge" title="Chief of Staff">
                <Crown size={11} />
              </span>
            {/if}
            {#if isWorking}
              <span class="bot-working-pill" title={workCtx.activity || workCtx.label}>Working</span>
            {/if}
          </div>
          {#if isWorking}
            <div class="bot-preview is-working-preview" title={workCtx.activity || workCtx.label}>
              {workCtx.label}
            </div>
          {:else if bot.last_message_preview}
            <div class="bot-preview">{bot.last_message_preview}</div>
          {/if}
        </div>
      </button>
    {/if}

    <button
      type="button"
      class="row-more-btn"
      title="Bot actions"
      aria-label="Actions for {bot.name}"
      onclick={(e) => openBotContextFromButton(e, bot)}
    >
      <MoreHorizontal size={15} />
    </button>

    {#if bot.unread_count > 0 && !(store.activeView === 'bot' && store.activeBot?.id === bot.id)}
      <span class="unread-dot"></span>
    {/if}
  </div>
{/snippet}

{#if hoveredAgentId}
  {@const hoverBot = store.bots.find((b) => b.id === hoveredAgentId) ?? null}
  {#if hoverBot}
    {@const hoverWorkCtx = store.getBotWorkingContext(hoverBot.id)}
    {@const activeThreadTasks = store.activeThread
      ? store.globalAgentTasks.filter(
          (t) => t.bot_id === hoverBot.id && t.thread_id === store.activeThread?.id
        )
      : []}
    {@const hoverTasks = (activeThreadTasks.length > 0
      ? activeThreadTasks
      : store.globalAgentTasks.filter((t) => t.bot_id === hoverBot.id)
    ).slice(0, 4)}
    <div
      class="agent-hover-card"
      role="dialog"
      aria-label="{hoverBot.name} tasks"
      tabindex="-1"
      style:top="{hoverPos.top}px"
      style:left="{hoverPos.left}px"
      onmouseenter={cancelCloseHover}
      onmouseleave={scheduleCloseHover}
    >
      <div class="ahc-head">
        <BotAvatar
          shape={hoverBot.shape}
          color={hoverBot.color}
          size={28}
          animate={hoverWorkCtx ? 'think' : 'none'}
        />
        <div class="ahc-title-col">
          <div class="ahc-name-row">
            <span class="ahc-name">{hoverBot.name}</span>
            {#if hoverWorkCtx}
              <span class="ahc-status is-working">
                <TypingDots size={4} color="#f59e0b" />
                <span>Working</span>
              </span>
            {:else}
              <span class="ahc-status is-idle">Idle</span>
            {/if}
          </div>
          <span class="ahc-role">{hoverBot.role === 'chief_of_staff' ? 'Chief of Staff' : 'Specialist'}</span>
        </div>
      </div>

      {#if hoverWorkCtx}
        <div class="ahc-live-box">
          <span class="ahc-live-label">Current focus</span>
          <span class="ahc-live-text">
            {stripAcpActivityMarkers(hoverWorkCtx.activity || hoverWorkCtx.label)}
          </span>
        </div>
      {/if}

      <div class="ahc-tasks">
        <div class="ahc-tasks-hdr">Recent Tasks</div>
        {#if hoverTasks.length === 0}
          <div class="ahc-empty">No recent tasks recorded in this thread yet.</div>
        {:else}
          {#each hoverTasks as task (task.id)}
            <div class="ahc-task-row">
              <span class="ahc-task-ico is-{task.status}">
                {#if task.status === 'working' || task.status === 'in_progress'}
                  <TypingDots size={3} color="#f59e0b" />
                {:else if task.status === 'blocked' || task.status === 'needs_input'}
                  <AlertTriangle size={12} />
                {:else if task.status === 'done'}
                  <CheckCircle2 size={12} />
                {:else}
                  <Circle size={11} />
                {/if}
              </span>
              <div class="ahc-task-body">
                <div class="ahc-task-title">{stripAcpActivityMarkers(task.title)}</div>
                <div class="ahc-task-meta">#{task.thread_slug} · {task.status.replace('_', ' ')}</div>
              </div>
            </div>
          {/each}
        {/if}
      </div>

      <div class="ahc-footer">
        <button
          type="button"
          class="ahc-btn"
          onclick={() => {
            const id = hoverBot.id;
            hoveredAgentId = null;
            store.openAllAgents(id);
          }}
        >
          <span>All Agents</span>
          <ArrowRight size={12} />
        </button>
        <button
          type="button"
          class="ahc-btn is-settings"
          onclick={() => {
            const id = hoverBot.id;
            hoveredAgentId = null;
            store.openBotSettingsFrom(id, store.activeView === 'thread' ? 'thread' : 'bot');
          }}
        >
          <Settings size={12} />
          <span>Settings</span>
        </button>
      </div>
    </div>
  {/if}
{/if}

<style>
  .sidebar {
    width: 292px;
    min-width: 292px;
    height: 100%;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-sidebar);
    display: flex;
    flex-direction: column;
    position: relative;
    z-index: 20;
  }

  .sidebar-header {
    height: 54px;
    padding: 0 12px 0 70px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    -webkit-app-region: drag;
    flex-shrink: 0;
  }

  .history-nav {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    -webkit-app-region: no-drag;
    flex-shrink: 0;
  }

  .hist-btn {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .hist-btn:hover:not(:disabled) {
    background: var(--sidebar-row-hover);
    border-color: var(--border-subtle);
    color: var(--text-strong);
  }

  .hist-btn:disabled {
    opacity: 0.3;
    cursor: default;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    -webkit-app-region: no-drag;
  }

  .quick-task-btn {
    height: 28px;
    padding: 0 8.5px;
    border-radius: 999px;
    background: rgba(99, 102, 241, 0.14);
    border: 1px solid rgba(129, 140, 248, 0.28);
    color: #c7d2fe;
    display: inline-flex;
    align-items: center;
    gap: 3.5px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .quick-task-btn:hover:not(:disabled) {
    background: rgba(99, 102, 241, 0.24);
    border-color: rgba(129, 140, 248, 0.45);
    color: #ffffff;
  }

  .quick-task-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  :global([data-theme='light']) .quick-task-btn {
    background: rgba(79, 70, 229, 0.1);
    border-color: rgba(79, 70, 229, 0.24);
    color: #4338ca;
  }

  :global([data-theme='light']) .quick-task-btn:hover:not(:disabled) {
    background: rgba(79, 70, 229, 0.18);
    border-color: rgba(79, 70, 229, 0.38);
    color: #312e81;
  }

  .icon-circle {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--glass-pill-bg);
    backdrop-filter: blur(12px);
    border: 1px solid var(--glass-pill-border);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .icon-circle:hover {
    background: var(--glass-pill-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .plus-wrap,
  .user-wrap {
    position: relative;
  }

  .bot-list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 10px 16px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .section-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 13px 10px 5px 10px;
  }

  .section-header-row.threads-hdr {
    padding-top: 10px;
  }

  .section-header-row.teams-hdr,
  .section-header-row.bots-hdr {
    padding-top: 13px;
  }

  .lead-slot {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    letter-spacing: 0.03em;
    text-transform: uppercase;
  }

  .section-label.sub-sec {
    padding: 8px 10px 3px;
    text-transform: none;
    font-weight: 500;
  }

  .section-hdr-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .archive-filter-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 6px;
    border-radius: 6px;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-muted);
    background: rgba(255, 255, 255, 0.05);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .archive-filter-btn:hover,
  .archive-filter-btn.active {
    background: rgba(255, 255, 255, 0.11);
    color: var(--text-strong);
  }

  .archived-pill {
    color: var(--text-muted);
    display: inline-flex;
    flex-shrink: 0;
  }

  .empty-filter-note {
    padding: 8px 10px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .empty-bots-box {
    margin: 4px 2px 8px;
    padding: 12px;
    border-radius: 12px;
    border: 1px dashed rgba(255, 255, 255, 0.12);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .empty-bots-text {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .empty-bots-actions {
    display: flex;
    gap: 6px;
  }

  .empty-bots-btn {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
    transition: background 0.12s ease;
  }

  .empty-bots-btn:hover {
    background: rgba(255, 255, 255, 0.11);
  }

  .empty-bots-btn.primary {
    background: rgba(24, 132, 252, 0.2);
    color: #7cc0ff;
  }

  .empty-bots-btn.primary:hover {
    background: rgba(24, 132, 252, 0.3);
  }

  .row-more-btn {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    opacity: 0;
    transition: opacity 0.12s ease, background 0.12s ease, color 0.12s ease;
  }

  .bot-row:hover .row-more-btn,
  .bot-row:focus-within .row-more-btn,
  .row-more-btn:focus-visible {
    opacity: 1;
  }

  .row-more-btn:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-strong);
  }

  .section-plus {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .section-plus:hover {
    background: rgba(255, 255, 255, 0.08);
    color: #ffffff;
  }

  .section-plus.active {
    background: var(--accent-soft, rgba(77, 155, 255, 0.16));
    color: var(--accent-color, #4d9bff);
  }

  .team-row {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px 0 0;
    border-radius: 12px;
    transition: background 0.12s ease;
    position: relative;
  }

  .team-row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 4px 7px 10px;
    border-radius: 12px;
    text-align: left;
    color: inherit;
    cursor: pointer;
  }

  .team-row:hover {
    background: var(--sidebar-row-hover);
  }

  .team-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex-shrink: 0;
    box-shadow: 0 0 0 2px rgba(255, 255, 255, 0.06);
  }

  .team-name {
    font-size: 13.2px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1;
    min-width: 0;
  }

  .team-stack {
    margin-right: 2px;
  }

  .team-count {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
    min-width: 14px;
    text-align: right;
    flex-shrink: 0;
  }

  .team-edit-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    opacity: 0;
    transition: opacity 0.12s ease, background 0.12s ease, color 0.12s ease;
  }

  .team-row:hover .team-edit-btn,
  .team-row:focus-within .team-edit-btn,
  .team-edit-btn:focus-visible {
    opacity: 1;
  }

  .team-edit-btn:hover {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .chief-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 17px;
    height: 17px;
    border-radius: 999px;
    background: rgba(246, 148, 18, 0.16);
    color: #f5a623;
    flex-shrink: 0;
  }

  .empty-threads-btn {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 12px;
    border: 1px dashed rgba(255, 255, 255, 0.1);
    color: var(--text-secondary);
    font-size: 12.5px;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .empty-threads-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .thread-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 7px 10px;
    border-radius: 12px;
    cursor: pointer;
    transition: background 0.12s ease, box-shadow 0.12s ease;
  }

  .thread-row:hover {
    background: var(--sidebar-row-hover);
  }

  .thread-row.selected {
    background: var(--bg-selected);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .thread-row.resolved {
    opacity: 0.72;
  }

  .thread-top {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }

  .thread-hash {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: var(--sidebar-slot-bg);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .thread-row.selected .thread-hash {
    color: var(--accent-color);
    background: var(--accent-soft);
  }

  .thread-slug-text {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    flex: 1;
    min-width: 0;
  }

  .thread-top-right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .thread-project-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 33px;
    margin-top: 2px;
    min-width: 0;
  }

  .thread-project-tag {
    display: inline-flex;
    align-items: center;
    gap: 3.5px;
    max-width: 100%;
    min-width: 0;
    flex: 0 1 auto;
    padding: 0;
    border-radius: 0;
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 400;
    line-height: 1.25;
  }

  .thread-row.selected .thread-project-tag,
  .thread-row.selected .thread-team-tag {
    color: var(--text-muted);
  }

  .thread-project-name,
  .thread-team-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .thread-project-extra {
    flex-shrink: 0;
    font-size: 10px;
    font-weight: 400;
    color: var(--text-muted);
    opacity: 0.85;
    font-variant-numeric: tabular-nums;
  }

  .thread-subtext-sep {
    flex-shrink: 0;
    color: var(--text-muted);
    opacity: 0.55;
    font-size: 10.5px;
    line-height: 1;
    user-select: none;
  }

  .thread-team-tag {
    display: inline-flex;
    align-items: center;
    gap: 3.5px;
    max-width: 100%;
    min-width: 0;
    flex: 0 1 auto;
    padding: 0;
    border-radius: 0;
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 400;
    line-height: 1.25;
  }

  .thread-team-working-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: #f59e0b;
    flex-shrink: 0;
    margin-left: 1px;
    animation: sidebar-work-pulse 1.3s ease-in-out infinite;
  }

  .thread-bots-stack {
    flex-shrink: 0;
  }

  .thread-bots-stack .mini-av {
    margin-left: -4px;
  }

  .thread-bots-stack .mini-av:first-child {
    margin-left: 0;
  }

  .thread-sub {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-left: 33px;
    min-width: 0;
  }

  .thread-meta-right {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .resolved-pill {
    color: #5ce07f;
    display: inline-flex;
    flex-shrink: 0;
  }

  .mini-stack {
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .mini-av {
    display: inline-flex;
    margin-left: -5px;
  }

  .mini-av:first-child {
    margin-left: 0;
  }

  .thread-preview {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .bot-row {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px 0 0;
    border-radius: 12px;
    transition: background 0.12s ease, box-shadow 0.12s ease;
    position: relative;
  }

  .bot-row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 4px 7px 10px;
    border-radius: 12px;
    text-align: left;
    color: inherit;
    cursor: pointer;
  }

  .bot-row-main.is-renaming {
    cursor: default;
  }

  .bot-row:hover {
    background: var(--sidebar-row-hover);
  }

  .bot-row.selected {
    background: var(--bg-selected);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .avatar-col {
    position: relative;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .bot-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .name-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .bot-name {
    font-size: 13.8px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.3;
  }

  .bot-preview {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.35;
  }

  .rename-input {
    width: 100%;
    background: #141414;
    border: 1px solid rgba(255, 255, 255, 0.2);
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 13px;
    color: #ffffff;
    outline: none;
  }

  .unread-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--unread-dot);
    flex-shrink: 0;
    margin-left: 4px;
  }

  .ag-usage-strip {
    padding: 8px 10px 6px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-top: 1px solid var(--border-sidebar);
    position: relative;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ag-usage-strip:empty {
    display: none;
  }

  .ag-usage-card {
    width: 100%;
    text-align: left;
    padding: 9px 11px;
    border-radius: 14px;
    background: var(--glass-card-bg);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .ag-usage-card:hover {
    background: var(--glass-card-hover);
    border-color: var(--border-medium);
  }

  .ag-usage-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .ag-usage-brand {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .ag-usage-sub {
    font-size: 10px;
  }

  .ag-usage-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    font-size: 11px;
  }

  .ag-usage-grp {
    color: var(--text-secondary);
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .ag-usage-pills {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .ag-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .ag-win {
    color: var(--text-muted);
    font-size: 10px;
  }

  .ag-mini-bar {
    width: 24px;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
    display: inline-flex;
  }

  .ag-mini-fill {
    height: 100%;
    border-radius: 999px;
  }

  .ag-pct {
    color: var(--text-primary);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    min-width: 26px;
    text-align: right;
  }

  .ag-usage-muted {
    font-size: 11px;
    color: var(--text-muted);
    padding: 4px 6px;
    text-align: left;
    width: 100%;
  }

  .ag-usage-muted.clickable:hover {
    color: var(--text-secondary);
  }

  .cloud-usage-card {
    gap: 5px;
    padding: 8px 11px;
  }

  .cloud-usage-card:focus-visible,
  .cloud-setup-pill:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .cloud-state-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .cloud-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .cloud-state-pill.state-awake {
    color: #3be08d;
  }

  .cloud-state-pill.state-awake .cloud-dot {
    background: #3be08d;
  }

  .cloud-state-pill.state-unreachable {
    color: #fbbf24;
  }

  .cloud-state-pill.state-unreachable .cloud-dot {
    background: #fbbf24;
  }

  .cloud-metric-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
  }

  .cloud-metric-text {
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cloud-progress-track {
    width: 100%;
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
    display: flex;
  }

  .cloud-progress-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 0.2s ease;
  }

  .cloud-setup-pill {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 6px 10px;
    border-radius: 10px;
    background: var(--glass-card-bg);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .cloud-setup-pill:hover {
    background: var(--glass-card-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .cloud-setup-left {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
  }

  .cloud-setup-cta {
    font-size: 10.5px;
    color: var(--accent-color);
    font-weight: 500;
  }

  .pop-usage-wrap {
    padding: 4px 6px 2px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .pop-usage-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    padding: 2px 2px 0;
  }

  .pop-refresh-btn {
    color: var(--text-muted);
    padding: 4px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .pop-refresh-btn:hover:not(:disabled) {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.08);
  }

  .pop-refresh-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .pop-usage-groups {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 0 2px;
  }

  .pop-usage-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pop-usage-gname {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .pop-bucket {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .pop-bucket-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .pop-bucket-val {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .pop-bar-bg {
    height: 4px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }

  .pop-bar-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 0.2s ease;
  }

  .pop-usage-empty {
    font-size: 11.5px;
    color: var(--text-muted);
    padding: 2px;
  }

  .pop-usage-link {
    margin-top: 2px;
    font-size: 12px;
    padding: 6px 8px;
  }

  .spin {
    display: inline-flex;
    animation: spin-rot 0.9s linear infinite;
  }

  @keyframes spin-rot {
    to {
      transform: rotate(360deg);
    }
  }

  .sidebar-footer {
    height: 54px;
    padding: 2px 10px 8px 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .user-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 4px 10px 4px 4px;
    border-radius: 999px;
    transition: background 0.12s ease;
  }

  .user-btn:hover {
    background: var(--sidebar-row-hover);
  }

  .user-avatar {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: var(--glass-pill-bg);
    border: 1px solid var(--glass-pill-border);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .user-name {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .dropdown-menu {
    position: absolute;
    background: var(--bg-elevated, #1d1d1f);
    backdrop-filter: blur(16px);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.55);
    z-index: 100;
    animation: fade-in 0.12s ease-out;
  }

  .plus-dropdown {
    top: 44px;
    right: 0;
    width: 236px;
  }

  .user-popover {
    bottom: 48px;
    left: 0;
    width: 268px;
  }

  .ctx-menu {
    position: fixed;
    width: 214px;
    z-index: 200;
  }

  .menu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 9px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
    transition: background 0.1s ease;
  }

  .menu-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .menu-item.between {
    justify-content: space-between;
  }

  .item-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .item-meta {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .menu-item.danger {
    color: #f04d58;
  }

  .menu-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .menu-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 5px 4px;
  }

  .section-popover {
    position: fixed;
    width: 244px;
    padding: 10px;
    z-index: 210;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sec-pop-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .sec-pop-input {
    width: 100%;
    height: 32px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 8px;
    padding: 0 10px;
    font-size: 13px;
    color: var(--text-primary);
    outline: none;
  }

  .sec-pop-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .sec-btn {
    padding: 5px 10px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 500;
  }

  .sec-btn.ghost {
    color: var(--text-secondary);
  }

  .sec-btn.ghost:hover {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-strong);
  }

  .sec-btn.primary {
    background: #1884fc;
    color: #ffffff;
  }

  .sec-btn.primary:hover {
    background: #146ed4;
  }

  .decision-count-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.16);
    border: 1px solid rgba(245, 158, 11, 0.36);
    color: #f59e0b;
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .team-proj-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 5px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .proj-row-ico {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: var(--sidebar-slot-bg);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .proj-row-copy {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
    gap: 1px;
  }

  .proj-row-path {
    font-size: 10.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .side-count-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .thread-working-indicator {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .thread-working-indicator.multi {
    gap: 4px;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.34);
    color: #f59e0b;
    font-size: 10.5px;
    font-weight: 650;
    line-height: 1.3;
  }

  .twi-count {
    font-variant-numeric: tabular-nums;
  }

  .global-hdr {
    padding-top: 4px;
  }

  .global-nav-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    border: none;
    border-radius: 12px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13.2px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: background 0.12s ease, color 0.12s ease, box-shadow 0.12s ease;
  }

  .global-nav-row:hover {
    background: var(--sidebar-row-hover);
  }

  .global-nav-row.selected {
    background: var(--bg-selected);
    color: var(--text-strong);
    box-shadow: inset 0 0 0 1px var(--border-subtle);
  }

  .global-nav-ico {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: var(--sidebar-slot-bg);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .global-nav-ico.is-cards {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.12);
  }

  .global-nav-ico.is-agents {
    color: var(--accent-color);
    background: var(--accent-soft);
  }

  .global-nav-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .global-nav-right {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .global-count-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 700;
  }

  .global-count-pill.is-warn {
    background: rgba(245, 158, 11, 0.18);
    border: 1px solid rgba(245, 158, 11, 0.35);
    color: #f59e0b;
  }

  .global-done-ico {
    display: inline-flex;
    color: #22c55e;
  }

  .global-count-muted {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .thread-agents-hdr {
    padding-top: 12px;
  }

  .section-count-badge {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .thread-agent-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 10px;
    border-radius: 12px;
    cursor: pointer;
    transition: background 0.12s ease;
  }

  .thread-agent-row:hover,
  .thread-agent-row.hovered {
    background: var(--sidebar-row-hover);
  }

  .ta-name {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .thread-agent-row.working .ta-name {
    color: var(--text-strong);
  }

  .ta-state {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .ta-state.is-blocked {
    color: #f59e0b;
  }

  .agent-hover-card {
    position: fixed;
    z-index: 95;
    width: 296px;
    border-radius: 16px;
    background: var(--bg-elevated, #1c1d22);
    backdrop-filter: blur(16px);
    border: 1px solid var(--border-medium);
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.48);
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .ahc-head {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .ahc-title-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .ahc-name-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .ahc-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ahc-role {
    font-size: 11px;
    color: var(--text-muted);
  }

  .ahc-status {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .ahc-status.is-working {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
  }

  .ahc-status.is-idle {
    color: var(--text-muted);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .ahc-live-box {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 7px 9px;
    border-radius: 9px;
    background: rgba(245, 158, 11, 0.08);
    border: 1px solid rgba(245, 158, 11, 0.24);
  }

  .ahc-live-label {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: #f59e0b;
  }

  .ahc-live-text {
    font-size: 12px;
    color: var(--text-primary);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .ahc-tasks {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .ahc-tasks-hdr {
    font-size: 10.5px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .ahc-empty {
    font-size: 11.5px;
    color: var(--text-muted);
    padding: 4px 0;
  }

  .ahc-task-row {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding: 4px 6px;
    border-radius: 7px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .ahc-task-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    margin-top: 2px;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .ahc-task-ico.is-blocked,
  .ahc-task-ico.is-needs_input {
    color: #f59e0b;
  }

  .ahc-task-ico.is-done {
    color: #22c55e;
  }

  .ahc-task-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .ahc-task-title {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ahc-task-meta {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .ahc-footer {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .ahc-btn {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 5px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .ahc-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .mini-av.is-working {
    border-radius: 50%;
    box-shadow: 0 0 0 1.5px rgba(245, 158, 11, 0.78);
  }

  .is-working-preview {
    color: #f59e0b !important;
    font-weight: 500;
  }

  .bot-working-badge {
    position: absolute;
    right: -1px;
    bottom: -1px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: #f59e0b;
    border: 2px solid var(--bg-sidebar);
    animation: sidebar-work-pulse 1.3s ease-in-out infinite;
  }

  .bot-working-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
    flex-shrink: 0;
  }

  @keyframes sidebar-work-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.42;
      transform: scale(0.78);
    }
  }
</style>
