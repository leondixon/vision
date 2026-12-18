<script module lang="ts">
  import type { LinearTabSnapshot, SlackTabSnapshot } from './drawer/integrationState.svelte';

  interface ChatDrawerTabState {
    linear: LinearTabSnapshot;
    slack: SlackTabSnapshot;
  }

  // Deleted chats never report back, so cap the map LRU-style instead of tracking deletions.
  const MAX_CHAT_DRAWER_TAB_STATES = 100;
  const chatDrawerTabStates = new Map<string, ChatDrawerTabState>();

  /** Width to return to from the expanded state; module-level so it survives the drawer unmounting. */
  let widthBeforeExpand: number | null = null;

  function rememberTabState(key: string, entry: ChatDrawerTabState): void {
    chatDrawerTabStates.delete(key);
    chatDrawerTabStates.set(key, entry);
    while (chatDrawerTabStates.size > MAX_CHAT_DRAWER_TAB_STATES) {
      const oldest = chatDrawerTabStates.keys().next().value;
      if (oldest === undefined) break;
      chatDrawerTabStates.delete(oldest);
    }
  }
</script>

<script lang="ts">
  import {
    X,
    ChevronLeft,
    GitBranch,
    Hash,
    Ticket,
    Network,
    MessagesSquare,
    FileText,
    Maximize2,
    Minimize2,
    Terminal,
    Globe,
    Layers
  } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { guideFiles } from '../changeGuide';
  import { store } from '../stores/app.svelte';
  import { swarmStore } from '../stores/swarm.svelte';
  import { terminalStore } from '../stores/terminal.svelte';
  import { workStore } from '../stores/work.svelte';
  import type { ContextDrawerTab } from '../uiState';
  import BrowserPanel from './BrowserPanel.svelte';
  import ChangesPanel from './ChangesPanel.svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import MarkdownDocViewer from './MarkdownDocViewer.svelte';
  import TerminalPanel from './TerminalPanel.svelte';
  import { DRAWER_DEFAULT_WIDTH, DRAWER_MIN_WIDTH } from '../panelResize';
  import SideChatPanel from './SideChatPanel.svelte';
  import SwarmPanel from './swarm/SwarmPanel.svelte';
  import DrawerLauncherHome from './drawer/DrawerLauncherHome.svelte';
  import LinearTabPanel from './drawer/LinearTabPanel.svelte';
  import SlackTabPanel from './drawer/SlackTabPanel.svelte';
  import WorkBoardPanel from './drawer/WorkBoardPanel.svelte';
  import { LinearTabState, SlackTabState } from './drawer/integrationState.svelte';
  import { IconButton, Tabs, tabId, tabPanelId, type TabItem } from './ui';

  type PanelTab = Exclude<ContextDrawerTab, 'home'>;

  const TAB_ID_PREFIX = 'ctx';
  // Eight labelled tabs plus the back/expand/close chrome need ~685px of drawer.
  const COMPACT_TABS_WIDTH = 685;
  // Measured, not the stored width: CSS clamps the drawer below its persisted width in narrow or overlay layouts.
  let renderedWidth = $state(store.contextDrawerWidth);

  let tabsWrapEl = $state<HTMLDivElement | null>(null);
  let tabsOverflowStart = $state(false);
  let tabsOverflowEnd = $state(false);
  const compactTabs = $derived(renderedWidth < COMPACT_TABS_WIDTH);

  const linear = new LinearTabState();
  const slack = new SlackTabState();

  const activeTab = $derived(store.contextDrawerTab);

  // Match ChangesPanel: the guide's scoped file list wins over the unscoped working-tree diff.
  const diffFileCount = $derived(
    store.activeChangeGuide?.available
      ? guideFiles(store.activeChangeGuide).length
      : (store.activeGitDiff?.files?.length ?? 0)
  );
  const sideChatCount = $derived(store.activeChatSideChats.length);
  const terminalRunningCount = $derived(terminalStore.runningCountForChat(store.activeChatId));
  const docFileCount = $derived(store.chatMarkdownFiles.length);
  const docOpenCommentCount = $derived(store.totalOpenDocCommentCount);

  function plural(n: number, one: string, many: string): string {
    return `${n} ${n === 1 ? one : many}`;
  }

  const tabs = $derived.by<TabItem<PanelTab>[]>(() => {
    const liveSwarms = swarmStore.hasLiveSwarm ? swarmStore.liveSwarmCount : 0;
    const activeWork = workStore.activeCount;
    const docsBadge =
      docOpenCommentCount > 0
        ? { badge: docOpenCommentCount, badgeTone: 'accent' as const, title: `Docs (${plural(docOpenCommentCount, 'draft comment', 'draft comments')})` }
        : docFileCount > 0
          ? { badge: docFileCount, title: `Docs (${plural(docFileCount, 'file', 'files')})` }
          : {};
    const items: TabItem<PanelTab>[] = [
      {
        id: 'sidechat',
        label: 'Side Chat',
        icon: sidechatIcon,
        ...(sideChatCount > 0 ? { badge: sideChatCount, badgeTone: 'accent' as const } : {})
      },
      {
        id: 'terminal',
        label: 'Terminal',
        icon: terminalIcon,
        ...(terminalRunningCount > 0
          ? {
              badge: terminalRunningCount,
              badgeTone: 'live' as const,
              title: `Terminal (${plural(terminalRunningCount, 'running terminal', 'running terminals')})`
            }
          : {})
      },
      { id: 'docs', label: 'Docs', icon: docsIcon, ...docsBadge },
      { id: 'browser', label: 'Browser', icon: browserIcon },
      {
        id: 'work',
        label: 'Work',
        icon: workIcon,
        ...(activeWork > 0
          ? {
              badge: activeWork,
              badgeTone: 'accent' as const,
              title: `Work Board (${plural(activeWork, 'item in flight', 'items in flight')})`
            }
          : {})
      },
      { id: 'linear', label: 'Linear', icon: linearIcon },
      { id: 'slack', label: 'Slack', icon: slackIcon },
      {
        id: 'diff',
        label: 'Changes',
        icon: diffIcon,
        ...(diffFileCount > 0 ? { badge: diffFileCount, badgeTone: 'accent' as const } : {})
      },
      {
        id: 'swarm',
        label: 'Clank',
        icon: swarmIcon,
        ...(liveSwarms > 0
          ? { badge: liveSwarms, badgeTone: 'live' as const, title: `Clank (${plural(liveSwarms, 'live clank', 'live clanks')})` }
          : {})
      }
    ];
    return items.map((t) => ({ ...t, title: t.title ?? (compactTabs ? t.label : undefined) }));
  });

  function tablistEl(): HTMLElement | null {
    return tabsWrapEl?.querySelector<HTMLElement>('[role="tablist"]') ?? null;
  }

  function updateTabsOverflow() {
    const el = tablistEl();
    if (!el) return;
    const maxScroll = el.scrollWidth - el.clientWidth;
    tabsOverflowStart = el.scrollLeft > 1;
    tabsOverflowEnd = el.scrollLeft < maxScroll - 1;
  }

  $effect(() => {
    const el = tabsWrapEl && tablistEl();
    if (!el) return;
    updateTabsOverflow();
    const ro = new ResizeObserver(updateTabsOverflow);
    ro.observe(el);
    return () => ro.disconnect();
  });

  // Tabs scrolls the active tab into view itself; re-measure the edge fades afterwards.
  $effect(() => {
    void activeTab;
    void compactTabs;
    requestAnimationFrame(updateTabsOverflow);
  });

  // Specs read poorly in a 360px column, so the Docs tab widens a narrow drawer and offers a wide mode.
  const DOCS_COMFORT_WIDTH = 560;
  // Expanded is derived from the actual width, so manual resizes and remounts can't desync the toggle.
  const EXPANDED_TOLERANCE = 8;
  let drawerEl = $state<HTMLElement | null>(null);
  let availableWidth = $state(DRAWER_DEFAULT_WIDTH);

  function availableDrawerWidth(): number {
    const containerW = drawerEl?.parentElement?.clientWidth ?? window.innerWidth;
    return Math.max(DRAWER_MIN_WIDTH, containerW);
  }

  $effect(() => {
    const container = drawerEl?.parentElement;
    if (!container) return;
    availableWidth = availableDrawerWidth();
    const ro = new ResizeObserver(() => {
      const wasExpanded = store.contextDrawerWidth >= availableWidth - EXPANDED_TOLERANCE;
      const next = availableDrawerWidth();
      availableWidth = next;
      if (wasExpanded && next !== store.contextDrawerWidth) {
        store.setContextDrawerWidth(next, false);
      }
    });
    ro.observe(container);
    return () => ro.disconnect();
  });

  const drawerExpanded = $derived(store.contextDrawerWidth >= availableWidth - EXPANDED_TOLERANCE);

  $effect(() => {
    if (!drawerExpanded) widthBeforeExpand = null;
  });

  // Expand/restore is a temporary reading mode: only drag-resizes persist the user's width.
  function toggleDrawerExpanded() {
    if (drawerExpanded) {
      const previous = widthBeforeExpand;
      widthBeforeExpand = null;
      const target =
        previous !== null && previous < availableWidth - EXPANDED_TOLERANCE ? previous : DRAWER_DEFAULT_WIDTH;
      store.setContextDrawerWidth(target, false);
      return;
    }
    widthBeforeExpand = store.contextDrawerWidth;
    store.setContextDrawerWidth(availableWidth, false);
  }

  let docsWidened = false;
  $effect(() => {
    const onWideTab = store.contextDrawerOpen && (activeTab === 'docs' || activeTab === 'terminal');
    if (!onWideTab) {
      docsWidened = false;
      return;
    }
    if (docsWidened || !drawerEl) return;
    docsWidened = true;
    untrack(() => {
      if (store.contextDrawerWidth >= DOCS_COMFORT_WIDTH) return;
      const target = Math.min(DOCS_COMFORT_WIDTH, availableDrawerWidth());
      if (target > store.contextDrawerWidth) store.setContextDrawerWidth(target, false);
    });
  });

  let activeSessionKey = $state<string | null>(null);
  let lastNewChatVersion = $state<number>(store.newChatSessionVersion);

  function snapshotTabState(): ChatDrawerTabState {
    return { linear: linear.snapshot(), slack: slack.snapshot() };
  }

  function applyTabState(saved: ChatDrawerTabState | undefined) {
    linear.restore(saved?.linear);
    slack.restore(saved?.slack);
  }

  // Keep Linear and Slack tab state bespoke per chat session.
  $effect(() => {
    const nextKey = store.activeChatId ?? '__new__';
    const nextVersion = store.newChatSessionVersion;
    untrack(() => {
      if (activeSessionKey === null) {
        activeSessionKey = nextKey;
        lastNewChatVersion = nextVersion;
        applyTabState(chatDrawerTabStates.get(nextKey));
        return;
      }

      if (nextKey === '__new__' && nextVersion !== lastNewChatVersion) {
        if (activeSessionKey !== '__new__') {
          rememberTabState(activeSessionKey, snapshotTabState());
        }
        chatDrawerTabStates.delete('__new__');
        activeSessionKey = '__new__';
        lastNewChatVersion = nextVersion;
        applyTabState(undefined);
        return;
      }

      if (nextKey !== activeSessionKey) {
        const currentState = snapshotTabState();
        if (activeSessionKey === '__new__' && !chatDrawerTabStates.has(nextKey)) {
          // Brand-new chat just got its persisted ID: carry over its tab state.
          chatDrawerTabStates.delete('__new__');
          rememberTabState(nextKey, currentState);
          activeSessionKey = nextKey;
          lastNewChatVersion = nextVersion;
          return;
        }
        rememberTabState(activeSessionKey, currentState);
        activeSessionKey = nextKey;
        lastNewChatVersion = nextVersion;
        const prevLinearQuery = linear.query;
        const prevLinearStatus = linear.status;
        const prevSlackChannel = slack.selectedChannel;
        applyTabState(chatDrawerTabStates.get(nextKey));

        if (store.contextDrawerOpen) {
          if (
            store.contextDrawerTab === 'linear' &&
            (linear.query !== prevLinearQuery || linear.status !== prevLinearStatus)
          ) {
            void linear.load();
          } else if (store.contextDrawerTab === 'slack' && slack.selectedChannel !== prevSlackChannel) {
            slack.reloadSelectedChannel();
          }
        }
      }
    });
  });

  // Persist current chat's tab state when inputs/selections change or before unmount.
  $effect(() => {
    const key = store.activeChatId ?? '__new__';
    const state = snapshotTabState();
    if (activeSessionKey === key) {
      rememberTabState(key, state);
    }
  });

  $effect(() => {
    if (!store.contextDrawerOpen) return;
    const configVersion = store.externalConfigVersion;
    if (activeTab === 'linear' && linear.loadedVersion !== configVersion && !linear.loading) {
      linear.loadedVersion = configVersion;
      void linear.load();
    } else if (activeTab === 'slack' && slack.loadedVersion !== configVersion && !slack.loading) {
      slack.loadedVersion = configVersion;
      void slack.loadChannels();
    } else if (activeTab === 'diff') {
      void store.refreshActiveDiff();
    } else if (activeTab === 'work') {
      untrack(() => {
        void workStore.refresh();
      });
    } else if (activeTab === 'swarm') {
      untrack(() => {
        void swarmStore.refreshSwarms().then(() => {
          if (swarmStore.selectedSwarmId) {
            void swarmStore.refreshSnapshot(swarmStore.selectedSwarmId, { quiet: true });
          }
        });
      });
    }
  });

  function selectTab(tab: ContextDrawerTab) {
    const changed = store.contextDrawerTab !== tab;
    store.contextDrawerTab = tab;
    if (changed && (tab === 'docs' || tab === 'browser')) void store.refreshChatMarkdownFiles();
  }

  function closeDrawer() {
    store.contextDrawerOpen = false;
  }
</script>

{#snippet sidechatIcon()}<MessagesSquare size={12} />{/snippet}
{#snippet terminalIcon()}<Terminal size={12} />{/snippet}
{#snippet docsIcon()}<FileText size={12} />{/snippet}
{#snippet browserIcon()}<Globe size={12} />{/snippet}
{#snippet workIcon()}<Layers size={12} />{/snippet}
{#snippet linearIcon()}<Ticket size={12} />{/snippet}
{#snippet slackIcon()}<Hash size={12} />{/snippet}
{#snippet diffIcon()}<GitBranch size={12} />{/snippet}
{#snippet swarmIcon()}
  {#if swarmStore.hasLiveSwarm}
    <ChatStatusIcon status="running" size={11} seed={swarmStore.selectedSwarmId ?? 'swarm'} decorative />
  {:else}
    <Network size={12} />
  {/if}
{/snippet}

<aside
  bind:this={drawerEl}
  bind:clientWidth={renderedWidth}
  class="context-drawer"
  style:width={`${store.contextDrawerWidth}px`}
  aria-label="Workspace panel"
>
  {#if activeTab === 'home'}
    <header class="drawer-hdr home-hdr">
      <span class="drawer-home-title">Workspace</span>
      <IconButton ariaLabel="Close workspace panel" title="Close panel (Cmd+\)" onclick={closeDrawer}>
        <X size={15} />
      </IconButton>
    </header>
  {:else}
    <header class="drawer-hdr">
      <IconButton ariaLabel="Back to workspace panel home" onclick={() => selectTab('home')}>
        <ChevronLeft size={15} />
      </IconButton>

      <div
        bind:this={tabsWrapEl}
        class="drawer-tabs"
        class:compact={compactTabs}
        class:fade-start={tabsOverflowStart}
        class:fade-end={tabsOverflowEnd}
        onscrollcapture={updateTabsOverflow}
      >
        <Tabs
          {tabs}
          active={activeTab}
          onSelect={selectTab}
          ariaLabel="Workspace panel tools"
          idPrefix={TAB_ID_PREFIX}
          variant="segmented"
          size="sm"
          scrollable
        />
      </div>

      <IconButton
        ariaLabel={drawerExpanded ? 'Restore panel width' : 'Expand panel width'}
        title={drawerExpanded ? 'Restore panel width' : 'Expand panel for comfortable reading'}
        aria-pressed={drawerExpanded}
        onclick={toggleDrawerExpanded}
      >
        {#if drawerExpanded}
          <Minimize2 size={14} />
        {:else}
          <Maximize2 size={14} />
        {/if}
      </IconButton>

      <IconButton ariaLabel="Close workspace panel" title="Close workspace panel (Cmd+\)" onclick={closeDrawer}>
        <X size={15} />
      </IconButton>
    </header>
  {/if}

  <div
    class="drawer-body"
    class:home-body={activeTab === 'home'}
    class:flush-body={activeTab !== 'home' && activeTab !== 'linear' && activeTab !== 'slack' && activeTab !== 'diff'}
  >
    {#if activeTab === 'home'}
      <DrawerLauncherHome
        {sideChatCount}
        {terminalRunningCount}
        {docFileCount}
        {diffFileCount}
        onSelectTab={selectTab}
      />
    {:else}
      <div
        id={tabPanelId(TAB_ID_PREFIX, activeTab)}
        role="tabpanel"
        aria-labelledby={tabId(TAB_ID_PREFIX, activeTab)}
        class="tab-panel"
      >
        {#if activeTab === 'work'}
          <WorkBoardPanel />
        {:else if activeTab === 'linear'}
          <LinearTabPanel {linear} />
        {:else if activeTab === 'slack'}
          <SlackTabPanel {slack} />
        {:else if activeTab === 'sidechat'}
          <SideChatPanel />
        {:else if activeTab === 'terminal'}
          <TerminalPanel />
        {:else if activeTab === 'docs'}
          <MarkdownDocViewer />
        {:else if activeTab === 'browser'}
          <BrowserPanel />
        {:else if activeTab === 'swarm'}
          <SwarmPanel />
        {:else}
          <ChangesPanel />
        {/if}
      </div>
    {/if}
  </div>
</aside>

<style>
  .context-drawer {
    width: 360px;
    min-width: 280px;
    max-width: 100%;
    flex-shrink: 0;
    height: 100%;
    border-left: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .drawer-hdr {
    height: 44px;
    padding: 0 10px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-shrink: 0;
  }

  .drawer-hdr.home-hdr {
    padding: 0 10px 0 14px;
  }

  .drawer-home-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: -0.01em;
  }

  .drawer-tabs {
    flex: 1;
    min-width: 0;
    --fade-start: 0px;
    --fade-end: 0px;
    -webkit-mask-image: linear-gradient(
      to right,
      transparent 0,
      #000 var(--fade-start),
      #000 calc(100% - var(--fade-end)),
      transparent 100%
    );
    mask-image: linear-gradient(
      to right,
      transparent 0,
      #000 var(--fade-start),
      #000 calc(100% - var(--fade-end)),
      transparent 100%
    );
  }

  /* The scrollbar stays hidden to keep the 44px header clean; edge fades are the overflow cue. */
  .drawer-tabs.fade-start {
    --fade-start: 24px;
  }

  .drawer-tabs.fade-end {
    --fade-end: 24px;
  }

  .drawer-tabs.compact :global(.ui-tab) {
    min-width: 28px;
    padding: 0 7px;
    justify-content: center;
  }

  /* Icon-only tabs below COMPACT_TABS_WIDTH; the label stays for screen readers. */
  .drawer-tabs.compact :global(.ui-tab-label) {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .drawer-body {
    flex: 1;
    overflow-y: auto;
    padding: 12px;
  }

  .drawer-body.home-body {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 28px 24px;
  }

  .drawer-body.flush-body {
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .tab-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .flush-body .tab-panel {
    flex: 1;
    min-height: 0;
    gap: 0;
  }
</style>
