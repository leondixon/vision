<script module lang="ts">
  import type { LinearIssue, SlackMessage } from '../types';

  interface ChatDrawerTabState {
    linearQuery: string;
    linearStatus: string;
    selectedIssue: LinearIssue | null;
    selectedChannel: string;
    selectedThreadTs: string | null;
    threadMessages: SlackMessage[];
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
    RefreshCw,
    Search,
    Paperclip,
    GitBranch,
    Hash,
    Ticket,
    MessageSquare,
    ExternalLink,
    KeyRound,
    Settings,
    AlertCircle,
    ArrowRightLeft,
    Network,
    ChevronRight,
    MessagesSquare,
    Users,
    FileText,
    Maximize2,
    Minimize2,
    Terminal,
    Globe
  } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { api } from '../api';
  import { formatSwarmStatusLabel } from '../clankCard';
  import { guideFiles } from '../changeGuide';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import { store } from '../stores/app.svelte';
  import { swarmStore } from '../stores/swarm.svelte';
  import { teamStore } from '../stores/team.svelte';
  import { terminalStore } from '../stores/terminal.svelte';
  import BrowserPanel from './BrowserPanel.svelte';
  import ChangesPanel from './ChangesPanel.svelte';
  import MarkdownDocViewer from './MarkdownDocViewer.svelte';
  import TerminalPanel from './TerminalPanel.svelte';
  import { DRAWER_DEFAULT_WIDTH, DRAWER_MIN_WIDTH } from '../panelResize';
  import SideChatPanel from './SideChatPanel.svelte';
  import SwarmPanel from './swarm/SwarmPanel.svelte';
  import type { SlackChannel } from '../types';

  type PanelTab = 'sidechat' | 'terminal' | 'docs' | 'browser' | 'linear' | 'slack' | 'diff' | 'swarm';
  const TABS: { id: PanelTab; label: string }[] = [
    { id: 'sidechat', label: 'Side Chat' },
    { id: 'terminal', label: 'Terminal' },
    { id: 'docs', label: 'Docs' },
    { id: 'browser', label: 'Browser' },
    { id: 'linear', label: 'Linear' },
    { id: 'slack', label: 'Slack' },
    { id: 'diff', label: 'Changes' },
    { id: 'swarm', label: 'Clank' }
  ];

  // Eight labelled tabs plus the back/expand/close chrome need ~685px of drawer.
  const COMPACT_TABS_WIDTH = 685;
  // Measured, not the stored width: CSS clamps the drawer below its persisted width in narrow or overlay layouts.
  let renderedWidth = $state(store.contextDrawerWidth);

  let tablistEl = $state<HTMLDivElement | null>(null);
  let tabsOverflowStart = $state(false);
  let tabsOverflowEnd = $state(false);
  const compactTabs = $derived(renderedWidth < COMPACT_TABS_WIDTH);

  // Linear state
  let linearQuery = $state('');
  let linearStatus = $state('');
  let linearLoading = $state(false);
  let linearIssues = $state<LinearIssue[]>([]);
  let linearError = $state<string | null>(null);
  let selectedIssue = $state<LinearIssue | null>(null);
  let loadingIssueDetail = $state(false);
  let linearLoadedVersion = $state(-1);
  let linearKeyInput = $state('');
  let savingLinearKey = $state(false);

  // Slack state
  let slackLoading = $state(false);
  let slackChannels = $state<SlackChannel[]>([]);
  let selectedChannel = $state('');
  let slackMessages = $state<SlackMessage[]>([]);
  let slackError = $state<string | null>(null);
  let selectedThreadTs = $state<string | null>(null);
  let threadMessages = $state<SlackMessage[]>([]);
  let loadingThread = $state(false);
  let slackLoadedVersion = $state(-1);
  let slackTokenInput = $state('');
  let savingSlackToken = $state(false);

  // Monotonic request ids: a slower, older response must never overwrite a newer one.
  let linearSeq = 0;
  let issueSeq = 0;
  let slackChanSeq = 0;
  let slackHistSeq = 0;
  let slackThreadSeq = 0;

  const activeTab = $derived(store.contextDrawerTab);

  function updateTabsOverflow() {
    const el = tablistEl;
    if (!el) return;
    const maxScroll = el.scrollWidth - el.clientWidth;
    tabsOverflowStart = el.scrollLeft > 1;
    tabsOverflowEnd = el.scrollLeft < maxScroll - 1;
  }

  $effect(() => {
    const el = tablistEl;
    if (!el) return;
    updateTabsOverflow();
    const ro = new ResizeObserver(updateTabsOverflow);
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    const el = tablistEl;
    const tab = activeTab;
    void compactTabs;
    if (!el || tab === 'home') return;
    el.querySelector<HTMLElement>(`#ctx-tab-${tab}`)?.scrollIntoView({
      inline: 'nearest',
      block: 'nearest'
    });
    updateTabsOverflow();
  });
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

  const drawerExpanded = $derived(
    store.contextDrawerWidth >= availableWidth - EXPANDED_TOLERANCE
  );

  $effect(() => {
    if (!drawerExpanded) widthBeforeExpand = null;
  });

  // Expand/restore is a temporary reading mode: only drag-resizes persist the user's width.
  function toggleDrawerExpanded() {
    if (drawerExpanded) {
      const previous = widthBeforeExpand;
      widthBeforeExpand = null;
      const target =
        previous !== null && previous < availableWidth - EXPANDED_TOLERANCE
          ? previous
          : DRAWER_DEFAULT_WIDTH;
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

  // Swarm card on the home launcher: strictly the swarm linked to the active chat.
  const homeSwarm = $derived(swarmStore.linkedSwarmForChat(store.activeChatId));
  const homeSwarmLive = $derived(homeSwarm?.status === 'live');

  let activeSessionKey = $state<string | null>(null);
  let lastNewChatVersion = $state<number>(store.newChatSessionVersion);

  function snapshotTabState(): ChatDrawerTabState {
    return {
      linearQuery,
      linearStatus,
      selectedIssue,
      selectedChannel,
      selectedThreadTs,
      threadMessages: [...threadMessages]
    };
  }

  function applyTabState(saved: ChatDrawerTabState | undefined) {
    // Responses still in flight belong to the previous chat; drop them so they can't
    // overwrite (and then persist into) this chat's state.
    linearSeq++;
    issueSeq++;
    slackHistSeq++;
    slackThreadSeq++;
    linearLoading = false;
    loadingIssueDetail = false;
    slackLoading = false;
    loadingThread = false;
    linearQuery = saved?.linearQuery ?? '';
    linearStatus = saved?.linearStatus ?? '';
    selectedIssue = saved?.selectedIssue ?? null;
    selectedChannel = saved?.selectedChannel ?? '';
    selectedThreadTs = saved?.selectedThreadTs ?? null;
    threadMessages = saved ? [...saved.threadMessages] : [];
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
        const prevLinearQuery = linearQuery;
        const prevLinearStatus = linearStatus;
        const prevSlackChannel = selectedChannel;
        applyTabState(chatDrawerTabStates.get(nextKey));

        if (store.contextDrawerOpen) {
          if (
            store.contextDrawerTab === 'linear' &&
            (linearQuery !== prevLinearQuery || linearStatus !== prevLinearStatus)
          ) {
            void loadLinear();
          } else if (store.contextDrawerTab === 'slack' && selectedChannel !== prevSlackChannel) {
            if (selectedChannel) {
              void loadSlackHistory(selectedChannel);
            } else if (slackChannels.length > 0) {
              selectedChannel = slackChannels[0].id || slackChannels[0].name;
              void loadSlackHistory(selectedChannel);
            }
          }
        }
      }
    });
  });

  $effect(() => {
    // Persist current chat's tab state when inputs/selections change or before unmount.
    const key = store.activeChatId ?? '__new__';
    const state: ChatDrawerTabState = {
      linearQuery,
      linearStatus,
      selectedIssue,
      selectedChannel,
      selectedThreadTs,
      threadMessages: [...threadMessages]
    };
    if (activeSessionKey === key) {
      rememberTabState(key, state);
    }
  });

  const linearNeedsSetup = $derived(
    Boolean(
      (store.externalStatus && !store.externalStatus.linear.configured) ||
        (linearError && /not configured|LINEAR_API_KEY/i.test(linearError))
    )
  );

  const slackNeedsSetup = $derived(
    Boolean(
      (store.externalStatus && !store.externalStatus.slack.configured) ||
        (slackError && /not configured|SLACK_BOT_TOKEN/i.test(slackError))
    )
  );

  $effect(() => {
    if (!store.contextDrawerOpen) return;
    const configVersion = store.externalConfigVersion;
    if (activeTab === 'linear' && linearLoadedVersion !== configVersion && !linearLoading) {
      linearLoadedVersion = configVersion;
      void loadLinear();
    } else if (activeTab === 'slack' && slackLoadedVersion !== configVersion && !slackLoading) {
      slackLoadedVersion = configVersion;
      void loadSlackChannels();
    } else if (activeTab === 'diff') {
      void store.refreshActiveDiff();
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

  function selectTab(tab: 'home' | PanelTab) {
    const changed = store.contextDrawerTab !== tab;
    store.contextDrawerTab = tab;
    if (changed && (tab === 'docs' || tab === 'browser')) void store.refreshChatMarkdownFiles();
  }

  function openHandoff() {
    if (!store.activeChat) return;
    store.handoffModalOpen = true;
  }

  function handleTabKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % TABS.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + TABS.length) % TABS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = TABS.length - 1;
    else return;

    e.preventDefault();
    selectTab(TABS[nextIdx].id);
    const tabs = tablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }

  function issueCode(issue: LinearIssue): string {
    return issue.identifier || issue.id;
  }

  function issueStateText(issue: LinearIssue): string {
    if (typeof issue.status === 'string' && issue.status) return issue.status;
    if (typeof issue.state === 'string' && issue.state) return issue.state;
    if (issue.state && typeof issue.state === 'object' && issue.state.name) return issue.state.name;
    return '';
  }

  function issueAssigneeText(issue: LinearIssue): string {
    if (!issue.assignee) return '';
    if (typeof issue.assignee === 'string') return issue.assignee;
    return issue.assignee.name || '';
  }

  async function loadLinear() {
    const seq = ++linearSeq;
    linearLoading = true;
    linearError = null;
    try {
      const res = await api.listLinearIssues({
        q: linearQuery.trim() || undefined,
        status: linearStatus || undefined
      });
      if (seq !== linearSeq) return;
      linearIssues = res.issues ?? [];
    } catch (e: any) {
      if (seq !== linearSeq) return;
      linearIssues = [];
      selectedIssue = null;
      linearError = e?.message || 'Failed to load Linear issues';
    } finally {
      if (seq === linearSeq) linearLoading = false;
    }
  }

  async function saveInlineLinearKey(e: SubmitEvent) {
    e.preventDefault();
    const key = linearKeyInput.trim();
    if (!key) return;
    savingLinearKey = true;
    try {
      await store.patchSettings({ linear_api_key: key });
      linearKeyInput = '';
      store.showToast('Linear API key saved', { variant: 'success' });
    } finally {
      savingLinearKey = false;
    }
  }

  async function saveInlineSlackToken(e: SubmitEvent) {
    e.preventDefault();
    const token = slackTokenInput.trim();
    if (!token) return;
    savingSlackToken = true;
    try {
      await store.patchSettings({ slack_bot_token: token });
      slackTokenInput = '';
      store.showToast('Slack Bot token saved', { variant: 'success' });
    } finally {
      savingSlackToken = false;
    }
  }

  async function openIssueDetail(issue: LinearIssue) {
    const seq = ++issueSeq;
    const code = issueCode(issue);
    if (selectedIssue && issueCode(selectedIssue) === code) {
      selectedIssue = null;
      loadingIssueDetail = false;
      return;
    }
    selectedIssue = issue;
    loadingIssueDetail = true;
    try {
      const detail = await api.getLinearIssue(code);
      if (seq !== issueSeq) return;
      selectedIssue = detail.issue;
    } catch {
      // Detail is an enhancement; the summary row already shown stays usable.
    } finally {
      if (seq === issueSeq) loadingIssueDetail = false;
    }
  }

  function attachLinearIssue(issue: LinearIssue) {
    const code = issueCode(issue);
    const state = issueStateText(issue);
    const commentsSnippet = (issue.comments ?? [])
      .slice(-3)
      .map((c) => `${c.author || c.user || 'User'}: ${c.body}`)
      .join('\n');
    const snippetParts = [
      `${code}: ${issue.title}`,
      state ? `Status: ${state}` : '',
      issue.description ? issue.description : '',
      commentsSnippet ? `Recent comments:\n${commentsSnippet}` : ''
    ].filter(Boolean);

    store.attachContextItem({
      id: `linear:${code}`,
      kind: 'linear',
      ref_id: code,
      title: `${code} ${issue.title}`,
      subtitle: state || 'Linear issue',
      url: issue.url ?? null,
      snippet: snippetParts.join('\n\n'),
      metadata: {
        status: state,
        priority: issue.priority_label ?? issue.priority,
        assignee: issueAssigneeText(issue)
      }
    });
  }

  async function loadSlackChannels() {
    const seq = ++slackChanSeq;
    slackLoading = true;
    slackError = null;
    // Once history loading starts, loadSlackHistory owns slackLoading (a channel switch may supersede it).
    let delegated = false;
    try {
      const res = await api.listSlackChannels();
      if (seq !== slackChanSeq) return;
      slackChannels = res.channels ?? [];
      if (!selectedChannel && slackChannels.length > 0) {
        selectedChannel = slackChannels[0].id || slackChannels[0].name;
      }
      if (selectedChannel) {
        delegated = true;
        await loadSlackHistory(selectedChannel);
      }
    } catch (e: any) {
      if (seq !== slackChanSeq) return;
      slackChannels = [];
      selectedChannel = '';
      slackMessages = [];
      slackError = e?.message || 'Failed to load Slack channels';
    } finally {
      if (!delegated && seq === slackChanSeq) slackLoading = false;
    }
  }

  async function loadSlackHistory(channel: string) {
    const seq = ++slackHistSeq;
    slackThreadSeq++;
    selectedChannel = channel;
    selectedThreadTs = null;
    threadMessages = [];
    loadingThread = false;
    if (!channel) return;
    slackLoading = true;
    slackError = null;
    try {
      const res = await api.getSlackHistory(channel, { limit: 25 });
      if (seq !== slackHistSeq) return;
      slackMessages = res.messages ?? [];
    } catch (e: any) {
      if (seq !== slackHistSeq) return;
      slackError = e?.message || 'Failed to load Slack history';
    } finally {
      if (seq === slackHistSeq) slackLoading = false;
    }
  }

  async function loadSlackThread(msg: SlackMessage) {
    const seq = ++slackThreadSeq;
    const ts = msg.thread_ts || msg.ts;
    if (selectedThreadTs === ts) {
      selectedThreadTs = null;
      threadMessages = [];
      loadingThread = false;
      return;
    }
    selectedThreadTs = ts;
    threadMessages = [];
    loadingThread = true;
    try {
      const res = await api.getSlackHistory(selectedChannel, { thread_ts: ts, limit: 25 });
      if (seq !== slackThreadSeq) return;
      threadMessages = res.messages ?? [];
    } catch {
      if (seq !== slackThreadSeq) return;
      threadMessages = [msg];
    } finally {
      if (seq === slackThreadSeq) loadingThread = false;
    }
  }

  function channelLabel(idOrName: string): string {
    const ch = slackChannels.find((c) => c.id === idOrName || c.name === idOrName);
    return ch ? `#${ch.name}` : `#${idOrName}`;
  }

  function attachSlackChannel() {
    if (!selectedChannel) return;
    const label = channelLabel(selectedChannel);
    const snippet = slackMessages
      .slice(0, 10)
      .map((m) => `${m.username || m.author || m.user || 'user'}: ${m.text}`)
      .join('\n');

    store.attachContextItem({
      id: `slack:${selectedChannel}`,
      kind: 'slack',
      ref_id: selectedChannel,
      title: `Slack ${label}`,
      subtitle: `${slackMessages.length} recent messages`,
      url: null,
      snippet: snippet || `Channel ${label}`,
      metadata: { channel: selectedChannel }
    });
  }

  function attachSlackMessage(msg: SlackMessage, replies?: SlackMessage[]) {
    const label = channelLabel(selectedChannel);
    const ts = msg.thread_ts || msg.ts;
    const list = replies && replies.length > 0 ? replies : [msg];
    const snippet = list
      .map((m) => `${m.username || m.author || m.user || 'user'}: ${m.text}`)
      .join('\n');

    store.attachContextItem({
      id: `slack:${selectedChannel}:${ts}`,
      kind: 'slack',
      ref_id: `${selectedChannel}:${ts}`,
      title: `${label} thread`,
      subtitle: msg.text.slice(0, 60),
      url: null,
      snippet,
      metadata: { channel: selectedChannel, thread_ts: ts }
    });
  }
</script>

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
      <button
        type="button"
        class="drawer-close"
        onclick={() => (store.contextDrawerOpen = false)}
        aria-label="Close workspace panel"
        title="Close panel (Cmd+\)"
      >
        <X size={15} />
      </button>
    </header>
  {:else}
    <header class="drawer-hdr">
      <button
        type="button"
        class="drawer-back"
        onclick={() => selectTab('home')}
        aria-label="Back to workspace panel home"
        title="Back to workspace panel home"
      >
        <ChevronLeft size={15} />
      </button>

      <div
        bind:this={tablistEl}
        class="drawer-tabs"
        class:compact={compactTabs}
        class:fade-start={tabsOverflowStart}
        class:fade-end={tabsOverflowEnd}
        role="tablist"
        aria-label="Workspace panel tools"
        onscroll={updateTabsOverflow}
      >
        {#each TABS as tab, idx (tab.id)}
          {@const selected = activeTab === tab.id}
          <button
            type="button"
            role="tab"
            id={`ctx-tab-${tab.id}`}
            aria-selected={selected}
            aria-controls={selected ? `ctx-panel-${tab.id}` : undefined}
            tabindex={selected ? 0 : -1}
            title={compactTabs ? tab.label : undefined}
            class="drawer-tab"
            class:active={selected}
            onclick={() => selectTab(tab.id)}
            onkeydown={(e) => handleTabKeydown(e, idx)}
          >
            {#if tab.id === 'linear'}
              <Ticket size={12} />
            {:else if tab.id === 'slack'}
              <Hash size={12} />
            {:else if tab.id === 'swarm'}
              <Network size={12} />
            {:else if tab.id === 'sidechat'}
              <MessagesSquare size={12} />
            {:else if tab.id === 'terminal'}
              <Terminal size={12} />
            {:else if tab.id === 'docs'}
              <FileText size={12} />
            {:else if tab.id === 'browser'}
              <Globe size={12} />
            {:else}
              <GitBranch size={12} />
            {/if}
            <span class:sr-only={compactTabs}>{tab.label}</span>
            {#if tab.id === 'diff' && diffFileCount > 0}
              <span class="tab-badge">{diffFileCount}</span>
            {:else if tab.id === 'sidechat' && sideChatCount > 0}
              <span class="tab-badge">{sideChatCount}</span>
            {:else if tab.id === 'terminal' && terminalRunningCount > 0}
              <span class="tab-live-dot" aria-hidden="true"></span>
              {#if terminalRunningCount > 1}
                <span class="tab-badge live">{terminalRunningCount}</span>
              {/if}
              <span class="sr-only">
                ({terminalRunningCount} running {terminalRunningCount === 1 ? 'terminal' : 'terminals'})
              </span>
            {:else if tab.id === 'docs' && docOpenCommentCount > 0}
              <span class="tab-badge" aria-hidden="true">{docOpenCommentCount}</span>
              <span class="sr-only">
                ({docOpenCommentCount} draft {docOpenCommentCount === 1 ? 'comment' : 'comments'})
              </span>
            {:else if tab.id === 'docs' && docFileCount > 0}
              <span class="tab-badge muted" aria-hidden="true">{docFileCount}</span>
              <span class="sr-only">({docFileCount} {docFileCount === 1 ? 'file' : 'files'})</span>
            {:else if tab.id === 'swarm' && swarmStore.hasLiveSwarm}
              <ChatStatusIcon status="running" size={11} seed={swarmStore.selectedSwarmId ?? 'swarm'} decorative />
              {#if swarmStore.liveSwarmCount > 1}
                <span class="tab-badge live">{swarmStore.liveSwarmCount}</span>
              {/if}
              <span class="sr-only">
                ({swarmStore.liveSwarmCount} live {swarmStore.liveSwarmCount === 1 ? 'clank' : 'clanks'})
              </span>
            {/if}
          </button>
        {/each}
      </div>

      <button
        type="button"
        class="drawer-close"
        onclick={toggleDrawerExpanded}
        aria-pressed={drawerExpanded}
        aria-label={drawerExpanded ? 'Restore panel width' : 'Expand panel width'}
        title={drawerExpanded ? 'Restore panel width' : 'Expand panel for comfortable reading'}
      >
        {#if drawerExpanded}
          <Minimize2 size={14} />
        {:else}
          <Maximize2 size={14} />
        {/if}
      </button>

      <button
        type="button"
        class="drawer-close"
        onclick={() => (store.contextDrawerOpen = false)}
        aria-label="Close workspace panel"
        title="Close workspace panel (Cmd+\)"
      >
        <X size={15} />
      </button>
    </header>
  {/if}

  <div
    class="drawer-body"
    class:home-body={activeTab === 'home'}
    class:swarm-body={activeTab === 'swarm' || activeTab === 'sidechat' || activeTab === 'docs' || activeTab === 'terminal' || activeTab === 'browser'}
  >
    {#if activeTab === 'home'}
      <div class="launcher-shell">
        <div class="launcher-inner">
          <h2 class="launcher-heading">Open something</h2>

          <div class="launcher-grid" role="group" aria-label="Available panels and tools">
            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('sidechat')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <MessagesSquare size={16} />
              </span>
              <span class="launcher-label">
                Side Chat{#if sideChatCount > 0} ({sideChatCount}){/if}
              </span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('terminal')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <Terminal size={16} />
              </span>
              <span class="launcher-label">
                Terminal
                {#if terminalRunningCount > 0}
                  <span class="launcher-count">{terminalRunningCount}</span>
                {/if}
              </span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('docs')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <FileText size={16} />
              </span>
              <span class="launcher-label">
                Docs
                {#if docFileCount > 0}
                  <span class="launcher-count">{docFileCount}</span>
                {/if}
              </span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('browser')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <Globe size={16} />
              </span>
              <span class="launcher-label">Browser</span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('linear')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <Ticket size={16} />
              </span>
              <span class="launcher-label">Linear</span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('slack')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <Hash size={16} />
              </span>
              <span class="launcher-label">Slack</span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={openHandoff}
              disabled={!store.activeChat}
              title={store.activeChat
                ? 'Hand off current thread to another agent'
                : 'Open a chat to hand off'}
            >
              <span class="launcher-icon" aria-hidden="true">
                <ArrowRightLeft size={16} />
              </span>
              <span class="launcher-label">Hand off</span>
            </button>

            <button
              type="button"
              class="launcher-item"
              onclick={() => selectTab('diff')}
            >
              <span class="launcher-icon" aria-hidden="true">
                <GitBranch size={16} />
              </span>
              <span class="launcher-label">
                Changes
                {#if diffFileCount > 0}
                  <span class="launcher-count">{diffFileCount}</span>
                {/if}
              </span>
            </button>
          </div>

          <button
            type="button"
            class="launcher-swarm"
            onclick={() => store.openTeam('all')}
            aria-label={teamStore.pendingCount > 0
              ? `Open Bots workspace (${teamStore.pendingCount} pending ${teamStore.pendingCount === 1 ? 'suggestion' : 'suggestions'})`
              : 'Open Bots workspace'}
          >
            <span class="launcher-icon" aria-hidden="true">
              <Users size={16} />
            </span>
            <span class="swarm-card-text">
              <span class="swarm-card-title">
                Bots
                {#if teamStore.pendingCount > 0}
                  <span class="swarm-card-status live">
                    <span class="swarm-live-dot" aria-hidden="true"></span>
                    {teamStore.pendingCount} new
                  </span>
                {/if}
              </span>
              <span class="swarm-card-sub">
                AI bots suggesting work & one-click chats
              </span>
            </span>
            <ChevronRight size={14} class="swarm-card-chev" aria-hidden="true" />
          </button>

          <button
            type="button"
            class="launcher-swarm"
            class:live={homeSwarmLive}
            onclick={() => selectTab('swarm')}
            aria-label={homeSwarm
              ? `Open Clank: ${homeSwarm.title || homeSwarm.id}, ${formatSwarmStatusLabel(String(homeSwarm.status))}, ${homeSwarm.active_members} active`
              : 'Open Clank. Launch a multi-agent clank with /clank'}
          >
            <span class="launcher-icon" aria-hidden="true">
              <Network size={16} />
            </span>
            <span class="swarm-card-text">
              <span class="swarm-card-title">
                Clank
                {#if homeSwarm}
                  <span class="swarm-card-status" class:live={homeSwarmLive}>
                    {#if homeSwarmLive}<ChatStatusIcon status="running" size={10} seed={homeSwarm.id} decorative />{/if}
                    {formatSwarmStatusLabel(String(homeSwarm.status))}
                  </span>
                {/if}
              </span>
              <span class="swarm-card-sub">
                {#if homeSwarm}
                  {homeSwarm.title || homeSwarm.id}{homeSwarm.active_members > 0
                    ? ` · ${homeSwarm.active_members} active`
                    : ''}
                {:else}
                  Launch a multi-agent clank with <code>/clank</code>
                {/if}
              </span>
            </span>
            <ChevronRight size={14} class="swarm-card-chev" aria-hidden="true" />
          </button>

          <p class="launcher-caption">
            Open a Linear issue, Slack thread, git diff, or clank to see it here.
          </p>
        </div>
      </div>
    {:else if activeTab === 'linear'}
      <div
        id="ctx-panel-linear"
        role="tabpanel"
        aria-labelledby="ctx-tab-linear"
        class="tab-panel"
      >
        <form
          class="search-bar"
          onsubmit={(e) => {
            e.preventDefault();
            void loadLinear();
          }}
        >
          <div class="search-input-wrap">
            <Search size={13} />
            <input
              type="search"
              placeholder="Search Linear issues…"
              aria-label="Search Linear issues"
              bind:value={linearQuery}
            />
          </div>
          <select
            aria-label="Filter by Linear status"
            bind:value={linearStatus}
            onchange={() => void loadLinear()}
          >
            <option value="">All</option>
            <option value="Todo">Todo</option>
            <option value="In Progress">In Progress</option>
            <option value="In Review">In Review</option>
            <option value="Done">Done</option>
          </select>
          <button
            type="button"
            class="icon-action"
            onclick={() => void loadLinear()}
            disabled={linearLoading}
            aria-label="Refresh Linear issues"
            title="Refresh"
          >
            <RefreshCw size={13} />
          </button>
        </form>

        {#if linearNeedsSetup}
          <section class="setup-card" aria-label="Configure Linear integration">
            <div class="setup-head">
              <KeyRound size={15} />
              <h3>Linear API key not configured</h3>
            </div>
            <p class="setup-desc">
              Add your Linear personal API key to load and attach live issues.
            </p>
            <form class="setup-form" onsubmit={saveInlineLinearKey}>
              <label for="drawer-linear-key" class="setup-label">Linear API Key</label>
              <input
                id="drawer-linear-key"
                type="password"
                class="setup-input"
                placeholder="lin_api_..."
                autocomplete="off"
                bind:value={linearKeyInput}
              />
              <button
                type="submit"
                class="setup-primary-btn"
                disabled={savingLinearKey || !linearKeyInput.trim()}
              >
                {savingLinearKey ? 'Saving…' : 'Save & Load Issues'}
              </button>
            </form>
            <div class="setup-actions">
              <button
                type="button"
                class="setup-secondary-btn"
                onclick={() => store.openSettings('integrations')}
              >
                <Settings size={12} />
                <span>Open Settings</span>
              </button>
            </div>
          </section>
        {:else if linearError}
          <section class="setup-card error-card" role="alert">
            <div class="setup-head error-head">
              <AlertCircle size={15} />
              <h3>Couldn't load Linear issues</h3>
            </div>
            <p class="setup-desc selectable">{linearError}</p>
            <div class="setup-actions">
              <button
                type="button"
                class="setup-primary-btn"
                onclick={() => void loadLinear()}
                disabled={linearLoading}
              >
                Retry
              </button>
              <button
                type="button"
                class="setup-secondary-btn"
                onclick={() => store.openSettings('integrations')}
              >
                <Settings size={12} />
                <span>Check API Key</span>
              </button>
            </div>
          </section>
        {:else if linearLoading && linearIssues.length === 0}
          <p class="panel-empty">Loading issues…</p>
        {:else if linearIssues.length === 0}
          <p class="panel-empty">No Linear issues found.</p>
        {:else}
          <ul class="item-list" role="list">
            {#each linearIssues as issue (issue.id)}
              {@const code = issueCode(issue)}
              {@const state = issueStateText(issue)}
              {@const expanded = selectedIssue !== null && issueCode(selectedIssue) === code}
              <li class="list-card" class:expanded>
                <div class="card-top">
                  <button
                    type="button"
                    class="card-main-btn"
                    aria-expanded={expanded}
                    onclick={() => void openIssueDetail(issue)}
                  >
                    <span class="card-meta">
                      <span class="code-pill">{code}</span>
                      {#if state}
                        <span class="state-pill">{state}</span>
                      {/if}
                    </span>
                    <span class="card-title">{issue.title}</span>
                  </button>
                  <button
                    type="button"
                    class="attach-btn"
                    onclick={() => attachLinearIssue(expanded && selectedIssue ? selectedIssue : issue)}
                    aria-label={`Attach ${code} to chat`}
                    title="Attach to next message"
                  >
                    <Paperclip size={12} />
                    <span>Attach</span>
                  </button>
                </div>

                {#if expanded && selectedIssue}
                  <div class="card-detail">
                    {#if selectedIssue.description}
                      <p class="detail-desc selectable">{selectedIssue.description}</p>
                    {/if}
                    {#if selectedIssue.url}
                      <a
                        class="ext-link"
                        href={selectedIssue.url}
                        target="_blank"
                        rel="noopener noreferrer"
                      >
                        <ExternalLink size={11} />
                        <span>Open in Linear</span>
                      </a>
                    {/if}
                    {#if loadingIssueDetail}
                      <p class="detail-muted">Loading comments…</p>
                    {:else if selectedIssue.comments && selectedIssue.comments.length > 0}
                      <div class="comments-box">
                        <div class="comments-title">
                          Comments ({selectedIssue.comments.length})
                        </div>
                        {#each selectedIssue.comments as c (c.id)}
                          <div class="comment-item">
                            <span class="comment-author">{c.author || c.user || 'User'}</span>
                            <p class="comment-body selectable">{c.body}</p>
                          </div>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {:else if activeTab === 'slack'}
      <div
        id="ctx-panel-slack"
        role="tabpanel"
        aria-labelledby="ctx-tab-slack"
        class="tab-panel"
      >
        <div class="slack-bar">
          <label for="drawer-slack-channel" class="sr-only">Slack channel</label>
          <select
            id="drawer-slack-channel"
            value={selectedChannel}
            onchange={(e) => void loadSlackHistory((e.currentTarget as HTMLSelectElement).value)}
          >
            {#each slackChannels as ch (ch.id)}
              <option value={ch.id}>#{ch.name}</option>
            {/each}
          </select>

          <button
            type="button"
            class="attach-btn"
            disabled={!selectedChannel || slackMessages.length === 0}
            onclick={attachSlackChannel}
            title="Attach channel messages to chat"
          >
            <Paperclip size={12} />
            <span>Attach channel</span>
          </button>

          <button
            type="button"
            class="icon-action"
            onclick={() => void loadSlackChannels()}
            disabled={slackLoading}
            aria-label="Refresh Slack channels"
            title="Refresh"
          >
            <RefreshCw size={13} />
          </button>
        </div>

        {#if slackNeedsSetup}
          <section class="setup-card" aria-label="Configure Slack integration">
            <div class="setup-head">
              <KeyRound size={15} />
              <h3>Slack Bot token not configured</h3>
            </div>
            <p class="setup-desc">
              Add your Slack Bot User OAuth token (<code>xoxb-...</code>) to browse channels and attach messages.
            </p>
            <form class="setup-form" onsubmit={saveInlineSlackToken}>
              <label for="drawer-slack-token" class="setup-label">Slack Bot Token</label>
              <input
                id="drawer-slack-token"
                type="password"
                class="setup-input"
                placeholder="xoxb-..."
                autocomplete="off"
                bind:value={slackTokenInput}
              />
              <button
                type="submit"
                class="setup-primary-btn"
                disabled={savingSlackToken || !slackTokenInput.trim()}
              >
                {savingSlackToken ? 'Saving…' : 'Save & Load Channels'}
              </button>
            </form>
            <div class="setup-actions">
              <button
                type="button"
                class="setup-secondary-btn"
                onclick={() => store.openSettings('integrations')}
              >
                <Settings size={12} />
                <span>Open Settings</span>
              </button>
            </div>
          </section>
        {:else if slackError}
          <section class="setup-card error-card" role="alert">
            <div class="setup-head error-head">
              <AlertCircle size={15} />
              <h3>Couldn't load Slack messages</h3>
            </div>
            <p class="setup-desc selectable">{slackError}</p>
            <div class="setup-actions">
              <button
                type="button"
                class="setup-primary-btn"
                onclick={() => void loadSlackChannels()}
                disabled={slackLoading}
              >
                Retry
              </button>
              <button
                type="button"
                class="setup-secondary-btn"
                onclick={() => store.openSettings('integrations')}
              >
                <Settings size={12} />
                <span>Check Bot Token</span>
              </button>
            </div>
          </section>
        {:else if slackLoading && slackMessages.length === 0}
          <p class="panel-empty">Loading Slack messages…</p>
        {:else if slackChannels.length === 0}
          <p class="panel-empty">No Slack channels found.</p>
        {:else if slackMessages.length === 0}
          <p class="panel-empty">No messages in this channel.</p>
        {:else}
          <ul class="item-list" role="list">
            {#each slackMessages as msg (msg.ts)}
              {@const ts = msg.thread_ts || msg.ts}
              {@const isThreadOpen = selectedThreadTs === ts}
              <li class="list-card" class:expanded={isThreadOpen}>
                <div class="slack-msg-head">
                  <span class="slack-author">{msg.username || msg.author || msg.user || 'user'}</span>
                  <div class="slack-msg-actions">
                    {#if (msg.reply_count ?? 0) > 0}
                      <button
                        type="button"
                        class="thread-btn"
                        aria-expanded={isThreadOpen}
                        aria-label={`Open thread (${msg.reply_count} ${msg.reply_count === 1 ? 'reply' : 'replies'})`}
                        onclick={() => void loadSlackThread(msg)}
                      >
                        <MessageSquare size={11} aria-hidden="true" />
                        <span aria-hidden="true">{msg.reply_count}</span>
                      </button>
                    {/if}
                    <button
                      type="button"
                      class="attach-btn"
                      onclick={() => attachSlackMessage(msg, isThreadOpen ? threadMessages : undefined)}
                      aria-label="Attach Slack message"
                    >
                      <Paperclip size={11} />
                      <span>Attach</span>
                    </button>
                  </div>
                </div>
                <p class="slack-text selectable">{msg.text}</p>

                {#if isThreadOpen}
                  <div class="thread-replies">
                    {#if loadingThread}
                      <p class="detail-muted">Loading thread…</p>
                    {:else}
                      {#each threadMessages as reply (reply.ts)}
                        <div class="comment-item">
                          <span class="comment-author">
                            {reply.username || reply.author || reply.user || 'user'}
                          </span>
                          <p class="comment-body selectable">{reply.text}</p>
                        </div>
                      {/each}
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {:else if activeTab === 'sidechat'}
      <div
        id="ctx-panel-sidechat"
        role="tabpanel"
        aria-labelledby="ctx-tab-sidechat"
        class="swarm-tab-panel"
      >
        <SideChatPanel />
      </div>
    {:else if activeTab === 'terminal'}
      <div
        id="ctx-panel-terminal"
        role="tabpanel"
        aria-labelledby="ctx-tab-terminal"
        class="swarm-tab-panel"
      >
        <TerminalPanel />
      </div>
    {:else if activeTab === 'docs'}
      <div
        id="ctx-panel-docs"
        role="tabpanel"
        aria-labelledby="ctx-tab-docs"
        class="swarm-tab-panel"
      >
        <MarkdownDocViewer />
      </div>
    {:else if activeTab === 'browser'}
      <div
        id="ctx-panel-browser"
        role="tabpanel"
        aria-labelledby="ctx-tab-browser"
        class="swarm-tab-panel"
      >
        <BrowserPanel />
      </div>
    {:else if activeTab === 'swarm'}
      <div
        id="ctx-panel-swarm"
        role="tabpanel"
        aria-labelledby="ctx-tab-swarm"
        class="swarm-tab-panel"
      >
        <SwarmPanel />
      </div>
    {:else}
      <div
        id="ctx-panel-diff"
        role="tabpanel"
        aria-labelledby="ctx-tab-diff"
        class="tab-panel"
      >
        <ChangesPanel />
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
    display: flex;
    align-items: center;
    gap: 3px;
    flex: 1;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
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

  .drawer-tabs.compact .drawer-tab {
    padding: 6px 8px;
    min-width: 32px;
    min-height: 28px;
    justify-content: center;
  }

  .drawer-tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .drawer-tab {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
  }

  .drawer-tab:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .drawer-tab.active {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .tab-badge {
    font-size: 10px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #fff;
  }

  .tab-badge.muted {
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .tab-badge.live {
    background: var(--success);
  }

  .tab-live-dot,
  .swarm-live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--success);
    flex-shrink: 0;
    animation: pulse-dot 1.6s ease-in-out infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .tab-live-dot,
    .swarm-live-dot {
      animation: none;
    }
  }

  .drawer-body.swarm-body {
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .swarm-tab-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .launcher-swarm {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    padding: 10px 10px;
    border-radius: 11px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .launcher-swarm:hover {
    background: var(--bg-surface-hover);
  }

  .launcher-swarm.live {
    border-color: rgba(63, 185, 80, 0.35);
  }

  .launcher-swarm:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .launcher-swarm :global(.swarm-card-chev) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .swarm-card-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .swarm-card-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 14px;
    font-weight: 450;
    color: var(--text-primary);
  }

  .swarm-card-status {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .swarm-card-status.live {
    background: rgba(63, 185, 80, 0.14);
    color: var(--success);
  }

  .swarm-card-sub {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .swarm-card-sub code {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 0 4px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }



  .drawer-back,
  .drawer-close,
  .icon-action {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .drawer-back:hover,
  .drawer-close:hover,
  .icon-action:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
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

  .launcher-shell {
    width: 100%;
    max-width: 300px;
  }

  .launcher-inner {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .launcher-heading {
    margin: 0;
    font-size: 13px;
    font-weight: 450;
    color: var(--text-secondary);
    letter-spacing: -0.01em;
  }

  .launcher-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 20px;
  }

  .launcher-item {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 6px 8px;
    margin: -6px -8px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background-color 120ms ease, opacity 120ms ease;
  }

  .launcher-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .launcher-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .launcher-item:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }

  /* One neutral tile for every launcher entry; colour is reserved for real status (counts, live, errors). */
  .launcher-icon {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .launcher-item:hover:not(:disabled) .launcher-icon,
  .launcher-item:focus-visible .launcher-icon,
  .launcher-swarm:hover .launcher-icon,
  .launcher-swarm:focus-visible .launcher-icon {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }









  .launcher-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 14px;
    font-weight: 450;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .launcher-count {
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .launcher-caption {
    margin: 8px 0 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .tab-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .search-bar,
  .slack-bar {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .search-input-wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    height: 30px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-secondary);
  }

  /* The inner input drops its outline, so the wrapper carries the focus indicator. */
  .search-input-wrap:focus-within {
    border-color: var(--focus-ring);
    box-shadow: 0 0 0 2px var(--focus-ring);
  }

  .search-input-wrap input {
    width: 100%;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .search-bar select,
  .slack-bar select {
    height: 30px;
    padding: 0 8px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
  }

  .slack-bar select {
    flex: 1;
    min-width: 0;
  }

  .setup-card {
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .setup-card.error-card {
    border-color: rgba(229, 72, 77, 0.45);
    background: rgba(229, 72, 77, 0.08);
  }

  .setup-head {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-strong);
  }

  .setup-head.error-head {
    color: var(--danger);
  }

  .setup-head h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .setup-desc {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .setup-desc code {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .setup-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .setup-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .setup-input {
    width: 100%;
    height: 32px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    box-sizing: border-box;
  }

  .setup-input:focus {
    outline: none;
    border-color: var(--focus-ring);
    box-shadow: 0 0 0 1px var(--focus-ring);
  }

  .setup-primary-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 31px;
    padding: 0 11px;
    border-radius: 7px;
    border: none;
    background: var(--accent-color);
    color: #fff;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .setup-primary-btn:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .setup-primary-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .setup-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .setup-secondary-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .setup-secondary-btn:hover {
    background: var(--bg-surface-hover);
  }

  .panel-empty {
    margin: 12px 0;
    font-size: 12.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .item-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .list-card {
    padding: 9px 10px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .list-card.expanded {
    border-color: var(--accent-border);
  }

  .card-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .card-main-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    text-align: left;
    background: transparent;
    border: none;
    color: var(--text-primary);
    cursor: pointer;
  }

  .card-meta {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .code-pill {
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-text);
  }

  .state-pill {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .card-title {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-strong);
    line-height: 1.35;
  }

  .attach-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
  }

  .attach-btn:hover:not(:disabled) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .attach-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .card-detail,
  .thread-replies {
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .detail-desc {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: pre-wrap;
    line-height: 1.45;
  }

  .ext-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--accent-text);
    text-decoration: none;
  }

  .ext-link:hover {
    text-decoration: underline;
  }

  .comments-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .comments-title {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .comment-item {
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .comment-author,
  .slack-author {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .comment-body,
  .slack-text {
    margin: 0;
    font-size: 12px;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    line-height: 1.4;
  }

  .slack-msg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .slack-msg-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .thread-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px 6px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .thread-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }







  .detail-muted {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }
</style>
