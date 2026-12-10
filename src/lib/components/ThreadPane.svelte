<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import {
    Hash,
    CheckCircle2,
    CircleDot,
    Archive,
    Users,
    Sparkles,
    PanelRight,
    Plus,
    X,
    Smile,
    Reply,
    Copy,
    MoreHorizontal,
    FileText,
    ArrowUpRight,
    ArrowDown,
    UserMinus,
    Upload,
    RefreshCw,
    Pencil,
    Trash2,
    Square,
    GitBranch,
    GitMerge,
    GitPullRequest,
    ChevronDown,
    ChevronRight,
    MessageSquare,
    MessagesSquare,
    AlertTriangle,
    Folder,
    Globe,
    ThumbsUp,
    ThumbsDown,
    RotateCcw,
    Check,
    ExternalLink,
    Ticket,
    AtSign,
    FileCode2,
    Send,
    BookOpen
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import ThreadComposer from './ThreadComposer.svelte';
  import SideThreadPane from './SideThreadPane.svelte';
  import CardFocusView from './CardFocusView.svelte';
  import ThreadDecisionsView from './ThreadDecisionsView.svelte';
  import PrGuideView from './PrGuideView.svelte';
  import MessageSummaryCard from './MessageSummaryCard.svelte';
  import StatusUpdateCard from './StatusUpdateCard.svelte';
  import DecisionNeededCard from './DecisionNeededCard.svelte';
  import GoalCard from './GoalCard.svelte';
  import SwarmSuggestionCard from './SwarmSuggestionCard.svelte';
  import DecisionStageCard from './DecisionStageCard.svelte';
  import GranularRefinementCard from './GranularRefinementCard.svelte';
  import SpecReviewCard from './SpecReviewCard.svelte';
  import ThreadSummaryCard from './ThreadSummaryCard.svelte';
  import ThreadTasksCard from './ThreadTasksCard.svelte';
  import ArtifactCard from './ArtifactCard.svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
  import { store } from '../stores/app.svelte';
  import { api, resolveAttachmentUrl, type ContextUsageResponse } from '../api';
  import {
    estimateActiveContextTokens,
    formatCompactTokens,
    getContextHealth,
    CONTEXT_BUDGET_TOOLTIP
  } from '../contextBudget';
  import { isLargeMessage } from '../messageSummary';
  import { deriveThreadTasks, type ThreadTaskItem } from '../threadTasks';
  import {
    formatClockTime,
    formatMessageTimestamp,
    renderThreadMarkdown,
    renderThreadMarkdownWithContextRefs,
    parseTicketRefLabel,
    handleMarkdownClickEvent,
    stripAcpActivityMarkers,
    isTrivialStatusText
  } from '../markdown';
  import { formatModelBadge, type ModelBadge } from '../models';
  import type { ContextRef, MessageSkillRef, ThreadDecision, ThreadMessage, ThreadWorktreeStatus } from '../types';

  let scrollEl: HTMLDivElement | undefined = $state();
  let streamEl: HTMLDivElement | undefined = $state();
  let syncingLinearSolution = $state(false);
  let mergingLinearDone = $state(false);
  let askTeamOpen = $state(false);
  let askTeamQuestion = $state('');
  let askTeamMentionIds = $state<string[]>([]);
  let askingTeam = $state(false);
  let checkingAwaitingId = $state<string | null>(null);
  let cancellingAwaitingId = $state<string | null>(null);

  const activeWaitingInputs = $derived(
    store.activeThread ? store.getWaitingInputsForThread(store.activeThread.id) : []
  );
  const linearTeammates = $derived(
    (store.linearWorkspace?.users ?? []).filter((u) => u.active !== false)
  );

  $effect(() => {
    const _tid = store.activeThread?.id;
    untrack(() => {
      askTeamOpen = false;
      askTeamQuestion = '';
      askTeamMentionIds = [];
    });
  });

  function toggleAskMention(userId: string) {
    if (askTeamMentionIds.includes(userId)) {
      askTeamMentionIds = askTeamMentionIds.filter((id) => id !== userId);
    } else {
      askTeamMentionIds = [...askTeamMentionIds, userId];
    }
  }

  function resolveMentionDisplayNames(raw: unknown): string[] {
    let list: string[] = [];
    if (Array.isArray(raw)) {
      list = raw.filter((v): v is string => typeof v === 'string' && v.trim().length > 0);
    } else if (typeof raw === 'string' && raw.trim().startsWith('[')) {
      try {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed)) {
          list = parsed.filter((v): v is string => typeof v === 'string' && v.trim().length > 0);
        }
      } catch {
        // ignore malformed json
      }
    }
    const users = store.linearWorkspace?.users ?? [];
    return list.map((item) => {
      const matched = users.find((u) => u.id === item);
      return matched ? matched.display_name || matched.name : item;
    });
  }

  async function handleAskTeamSubmit() {
    const q = askTeamQuestion.trim();
    if (!thread?.linear_issue_id || !q || askingTeam) return;
    askingTeam = true;
    try {
      await store.askLinearTeam(thread.linear_issue_id, {
        thread_id: thread.id,
        question: q,
        mention_user_ids: askTeamMentionIds.length > 0 ? askTeamMentionIds : undefined
      });
      askTeamQuestion = '';
      askTeamMentionIds = [];
      askTeamOpen = false;
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to post question to Linear');
    } finally {
      askingTeam = false;
    }
  }

  async function handleCheckAwaiting(id: string) {
    if (checkingAwaitingId) return;
    checkingAwaitingId = id;
    try {
      await store.checkLinearAwaiting(id);
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to check Linear replies');
    } finally {
      checkingAwaitingId = null;
    }
  }

  async function handleCancelAwaiting(id: string) {
    if (cancellingAwaitingId) return;
    cancellingAwaitingId = id;
    try {
      await store.cancelLinearAwaiting(id);
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to cancel waiting state');
    } finally {
      cancellingAwaitingId = null;
    }
  }

  async function handleHeadlessPostSolution() {
    if (!thread?.linear_issue_id || syncingLinearSolution) return;
    syncingLinearSolution = true;
    try {
      await store.syncLinearSolution(thread.linear_issue_id, {
        thread_id: thread.id,
        target_state: 'review',
        merge_worktree: false
      });
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to post solution to Linear');
    } finally {
      syncingLinearSolution = false;
    }
  }

  async function handleHeadlessMergeAndDone() {
    if (!thread?.linear_issue_id || mergingLinearDone) return;
    mergingLinearDone = true;
    try {
      await store.syncLinearSolution(thread.linear_issue_id, {
        thread_id: thread.id,
        target_state: 'completed',
        merge_worktree: true
      });
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to merge & mark done in Linear');
    } finally {
      mergingLinearDone = false;
    }
  }

  function resolveLinearExternalUrl(url?: string | null, identifier?: string | null): string | null {
    if (url && /^https?:\/\//i.test(url)) return url;
    const orgKey = store.linearWorkspace?.organization?.url_key;
    if (orgKey && identifier) {
      return `https://linear.app/${encodeURIComponent(orgKey)}/issue/${encodeURIComponent(identifier)}`;
    }
    return null;
  }

  function handleContextRefClick(ref: ContextRef) {
    store.openContextPreview(ref);
  }

  let lastAskTeamTrigger = untrack(() => store.askTeamTriggerCount);

  $effect(() => {
    const count = store.askTeamTriggerCount;
    if (count > 0 && count !== lastAskTeamTrigger) {
      lastAskTeamTrigger = count;
      if (store.activeThread?.linear_issue_id) {
        askTeamOpen = true;
      }
    }
  });

  function getMessageSkills(msg: ThreadMessage): MessageSkillRef[] {
    const raw = msg.metadata?.skills;
    if (!Array.isArray(raw)) return [];
    return raw.filter(
      (s): s is MessageSkillRef =>
        Boolean(s && typeof s === 'object' && typeof (s as any).name === 'string')
    );
  }

  function getMessageContextRefs(msg: ThreadMessage): ContextRef[] {
    const raw = msg.metadata?.context_refs;
    return Array.isArray(raw) ? (raw as ContextRef[]) : [];
  }
  let moreMenuOpen = $state(false);
  let sideThreadsOpen = $state(false);
  let creatingSideThread = $state(false);
  let newSideTitle = $state('');
  let newSideTopic = $state('');
  let creatingSideBusy = $state(false);
  let expandedMsgIds = $state<Record<string, boolean>>({});
  let cardExpandOverrides = $state<Record<string, boolean>>({});
  let mergingRefinementIds = $state<Record<string, boolean>>({});
  let recentlyAbsorbedLayer = $state<'goal' | 'product' | 'technical' | null>(null);
  let feedbackMsgId = $state<string | null>(null);
  let feedbackPolarity = $state<'positive' | 'negative'>('negative');
  let feedbackText = $state('');
  let feedbackScope = $state<'bot' | 'project' | 'all'>('bot');
  let savingFeedback = $state(false);
  let worktreeStatus = $state<ThreadWorktreeStatus | null>(null);
  let worktreeLoading = $state(false);
  let worktreeMerging = $state(false);
  let worktreeRemoving = $state(false);
  let worktreeForceConfirm = $state(false);
  let worktreeLoadSeq = 0;
  let resettingContext = $state(false);
  let contextResetDone = $state(false);
  let contextResetTimer: ReturnType<typeof setTimeout> | null = null;
  let liveContextUsage = $state<ContextUsageResponse | null>(null);
  let contextLoadSeq = 0;
  let lastContextThreadId: string | null = null;
  let wasStreamingForContext = false;

  function handleThreadSelectionQuote(selectedText: string, anchorEl: HTMLElement | null) {
    const msgId =
      anchorEl?.closest<HTMLElement>('[data-msg-id]')?.dataset.msgId ??
      anchorEl?.closest<HTMLElement>('[data-comment-msg-id]')?.dataset.commentMsgId;
    const msg = msgId
      ? (visibleMessages.find((m) => m.id === msgId) ??
        store.threadMessages.find((m) => m.id === msgId) ??
        null)
      : null;
    store.quoteIntoChat('thread', selectedText, { replyThreadMessage: msg });
  }

  function openThreadFeedback(msg: ThreadMessage, polarity: 'positive' | 'negative') {
    if (feedbackMsgId === msg.id && feedbackPolarity === polarity) {
      feedbackMsgId = null;
      return;
    }
    feedbackMsgId = msg.id;
    feedbackPolarity = polarity;
    feedbackScope = msg.sender_bot_id ? 'bot' : (thread?.projects?.length ? 'project' : 'all');
    feedbackText = '';
  }

  function cancelThreadFeedback() {
    feedbackMsgId = null;
    feedbackText = '';
  }

  async function submitThreadFeedback(msg: ThreadMessage) {
    if (!thread || savingFeedback) return;
    const trimmed = feedbackText.trim();
    if (!trimmed) return;
    savingFeedback = true;
    try {
      const primaryProject = thread.projects?.[0] ?? null;
      await store.createLesson({
        bot_id: feedbackScope === 'bot' ? msg.sender_bot_id : null,
        project_id: feedbackScope === 'project' ? (primaryProject?.id ?? null) : null,
        polarity: feedbackPolarity,
        lesson: trimmed,
        category: 'general',
        source_message_id: msg.id,
        source_thread_id: thread.id,
        source_excerpt: msg.content.slice(0, 280),
        enabled: true
      });
      feedbackMsgId = null;
      feedbackText = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save lesson');
    } finally {
      savingFeedback = false;
    }
  }
  let recentlyAbsorbedSection = $state<string | null>(null);
  let absorbClearTimer: ReturnType<typeof setTimeout> | null = null;
  let msgMenu = $state<{ msg: ThreadMessage; x: number; y: number } | null>(null);
  let topicDraft = $state('');
  let editingTopic = $state(false);
  let titleDraft = $state('');
  let editingTitle = $state(false);
  let editingMsgId = $state<string | null>(null);
  let editingMsgDraft = $state('');
  let dragOver = $state(false);
  let isNearBottom = $state(true);
  let lastThreadId: string | null = null;

  const quickEmojis = ['👍', '🔥', '✅', '👀', '🎉'];

  const thread = $derived(store.activeThread);
  const estimatedContextTokens = $derived(
    estimateActiveContextTokens(store.threadMessages, { maxTurns: 20 })
  );
  const hasLiveContextTokens = $derived(
    liveContextUsage !== null && liveContextUsage.active_tokens > 0
  );
  const activeContextTokens = $derived(
    hasLiveContextTokens ? liveContextUsage!.active_tokens : estimatedContextTokens
  );
  const contextHealth = $derived(getContextHealth(activeContextTokens));
  const contextLabel = $derived(formatCompactTokens(activeContextTokens));
  const contextSourceLabel = $derived.by(() => {
    if (hasLiveContextTokens && liveContextUsage?.source === 'claude_live') {
      return 'Measured';
    }
    if (hasLiveContextTokens && liveContextUsage?.source === 'acp_estimated') {
      return 'Session est.';
    }
    return 'Est.';
  });
  const contextTooltip = $derived(`${contextSourceLabel} · ${CONTEXT_BUDGET_TOOLTIP}`);
  const contextAriaLabel = $derived(
    `${contextSourceLabel} active context: ${contextLabel} tokens`
  );

  async function loadThreadContext(threadId: string) {
    const seq = ++contextLoadSeq;
    try {
      const usage = await api.getThreadContext(threadId);
      if (seq !== contextLoadSeq || store.activeThreadId !== threadId) return;
      liveContextUsage = usage;
    } catch {
      if (seq !== contextLoadSeq || store.activeThreadId !== threadId) return;
      liveContextUsage = null;
    }
  }

  async function handleResetThreadContext() {
    if (!thread || resettingContext) return;
    const targetThreadId = thread.id;
    resettingContext = true;
    contextLoadSeq++;
    liveContextUsage = null;
    try {
      await api.resetThreadContext(targetThreadId);
      if (store.activeThreadId === targetThreadId) {
        contextResetDone = true;
        if (contextResetTimer) clearTimeout(contextResetTimer);
        contextResetTimer = setTimeout(() => {
          contextResetDone = false;
          contextResetTimer = null;
        }, 2500);
      }
      store.showToast('Context reset');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to reset context');
    } finally {
      resettingContext = false;
    }
  }
  const isChatSubView = $derived(thread !== null && store.threadSubView === 'chat');
  const botById = $derived(new Map(store.bots.map((b) => [b.id, b])));
  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const workingBots = $derived(isChatSubView && thread ? store.getThreadWorkingBots(thread.id) : []);
  const workingBotIdSet = $derived(
    new Set(workingBots.map((b) => b.bot_id).filter((id): id is string => Boolean(id)))
  );
  const threadTasks = $derived(
    isChatSubView
      ? deriveThreadTasks(
          store.threadMessages,
          workingBots,
          thread?.participants ?? [],
          thread?.workflow,
          store.bots
        )
      : []
  );

  let isWideViewport = $state(
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(min-width: 1121px)').matches
      : true
  );

  $effect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const mql = window.matchMedia('(min-width: 1121px)');
    isWideViewport = mql.matches;
    const onChange = (e: MediaQueryListEvent) => {
      isWideViewport = e.matches;
    };
    mql.addEventListener('change', onChange);
    return () => mql.removeEventListener('change', onChange);
  });

  const hasCompetingRightPane = $derived(
    (store.threadSubView === 'chat' &&
      Boolean(store.activeSideThread || store.activeDecisionThread)) ||
      store.threadInfoOpen
  );
  const showTasksInRightRail = $derived(
    threadTasks.length > 0 && isWideViewport && !hasCompetingRightPane
  );
  const showTasksInlineDock = $derived(threadTasks.length > 0 && !showTasksInRightRail);
  const isStreaming = $derived(
    thread !== null &&
      (store.isThreadStreaming(thread.id) ||
        store.activeThreadThinkingBot !== null ||
        workingBots.length > 0)
  );

  const wtActive = $derived(
    worktreeStatus !== null ? worktreeStatus.active : Boolean(thread?.worktree_branch)
  );
  const wtBranch = $derived(
    wtActive ? (worktreeStatus?.branch || thread?.worktree_branch || null) : null
  );
  const wtBaseBranch = $derived(worktreeStatus?.base_branch || 'main');
  const wtDisplayPath = $derived.by(() => {
    if (worktreeStatus?.display_path) return worktreeStatus.display_path;
    const raw = worktreeStatus?.worktree_path;
    if (!raw) return null;
    return raw.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
  });
  const wtCopyPath = $derived(
    worktreeStatus?.worktree_path || worktreeStatus?.display_path || ''
  );
  const wtAhead = $derived(worktreeStatus?.ahead_count ?? 0);
  const wtDirty = $derived(worktreeStatus?.dirty_count ?? 0);
  const wtBusy = $derived(worktreeMerging || worktreeRemoving);
  const wtMergeDisabled = $derived(
    wtBusy || worktreeLoading || !worktreeStatus?.active || wtAhead === 0 || wtDirty > 0
  );
  const wtMergeTooltip = $derived.by(() => {
    if (worktreeMerging) return `Merging into ${wtBaseBranch}…`;
    if (worktreeRemoving) return 'Worktree operation in progress';
    if (worktreeLoading || !worktreeStatus) return 'Checking worktree status…';
    if (!worktreeStatus.active) return 'No active worktree';
    if (wtDirty > 0) {
      return `Cannot merge: ${wtDirty} uncommitted ${wtDirty === 1 ? 'file' : 'files'} in worktree. Commit or discard changes first.`;
    }
    if (wtAhead === 0) {
      return `No commits ahead of ${wtBaseBranch} to merge`;
    }
    return `Merge ${wtAhead} ${wtAhead === 1 ? 'commit' : 'commits'} from ${wtBranch ?? 'worktree'} into ${wtBaseBranch}`;
  });
  const wtShortBranch = $derived(wtBranch ? wtBranch.replace(/^clankers\//, '') : '');

  async function loadWorktreeStatus(threadId: string) {
    const seq = ++worktreeLoadSeq;
    worktreeLoading = true;
    try {
      const status = await api.getThreadWorktree(threadId);
      if (seq !== worktreeLoadSeq || store.activeThreadId !== threadId) return;
      worktreeStatus = status;
    } catch {
      if (seq !== worktreeLoadSeq) return;
      worktreeStatus = null;
    } finally {
      if (seq === worktreeLoadSeq) {
        worktreeLoading = false;
      }
    }
  }

  let lastWtThreadId: string | null = null;
  let wasStreamingForWt = false;
  $effect(() => {
    const tid = thread?.id ?? null;
    const branch = thread?.worktree_branch ?? null;
    const infoOpen = store.threadInfoOpen;
    const streaming = isStreaming;
    untrack(() => {
      if (!tid) {
        lastWtThreadId = null;
        wasStreamingForWt = false;
        worktreeStatus = null;
        worktreeForceConfirm = false;
        return;
      }
      const threadChanged = tid !== lastWtThreadId;
      if (threadChanged) {
        lastWtThreadId = tid;
        worktreeStatus = null;
        worktreeForceConfirm = false;
        worktreeMerging = false;
        worktreeRemoving = false;
      }
      const streamFinished = wasStreamingForWt && !streaming;
      wasStreamingForWt = streaming;
      if (infoOpen || (branch && (threadChanged || streamFinished || !worktreeStatus))) {
        void loadWorktreeStatus(tid);
      }
    });
  });

  $effect(() => {
    const tid = thread?.id ?? null;
    const streaming = isStreaming;
    untrack(() => {
      if (!tid) {
        lastContextThreadId = null;
        wasStreamingForContext = false;
        contextLoadSeq++;
        liveContextUsage = null;
        return;
      }
      const threadChanged = tid !== lastContextThreadId;
      const streamFinished = !threadChanged && wasStreamingForContext && !streaming;
      if (threadChanged) {
        lastContextThreadId = tid;
        liveContextUsage = null;
      }
      wasStreamingForContext = streaming;
      if (threadChanged || streamFinished) {
        void loadThreadContext(tid);
      }
    });
  });

  async function handleMergeWorktree() {
    if (!thread || wtMergeDisabled) return;
    const tid = thread.id;
    worktreeMerging = true;
    try {
      const res = await api.mergeThreadWorktree(tid);
      if (store.activeThreadId === tid) {
        worktreeStatus = res.status;
        worktreeForceConfirm = false;
      }
      store.showToast(
        res.message || `Merged ${res.merged_branch} into ${res.base_branch}`
      );
      api
        .getThread(tid)
        .then((fresh) => store.patchThreadInList(fresh))
        .catch(() => {});
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to merge worktree');
      if (store.activeThreadId === tid) {
        void loadWorktreeStatus(tid);
      }
    } finally {
      worktreeMerging = false;
    }
  }

  async function handleRemoveWorktree(force = false) {
    if (!thread || wtBusy) return;
    const tid = thread.id;
    worktreeRemoving = true;
    try {
      const res = await api.removeThreadWorktree(tid, force);
      if (store.activeThreadId === tid) {
        worktreeStatus = {
          active: false,
          worktree_path: null,
          display_path: null,
          branch: null,
          base_repo: null,
          base_branch: null,
          ahead_count: 0,
          dirty_count: 0
        };
        worktreeForceConfirm = false;
      }
      store.showToast(res.message || 'Worktree removed');
      api
        .getThread(tid)
        .then((fresh) => store.patchThreadInList(fresh))
        .catch(() => {});
    } catch (e: any) {
      const msg = e?.message || 'Failed to remove worktree';
      store.showToast(msg);
      if (!force && /uncommitted|dirty|unmerged|409|force/i.test(msg)) {
        worktreeForceConfirm = true;
      }
      if (store.activeThreadId === tid) {
        void loadWorktreeStatus(tid);
      }
    } finally {
      worktreeRemoving = false;
    }
  }
  const implementationReady = $derived.by(() => {
    if (!thread) return false;
    if (thread.workflow?.stage === 'done') return true;
    if (thread.workflow?.stage === 'implementing') return true;
    if (thread.status === 'resolved') return true;
    return store.threadMessages.some(
      (m) =>
        m.metadata?.kind === 'summary' ||
        m.metadata?.kind === 'outcome_card' ||
        m.metadata?.kind === 'outcome' ||
        (m.metadata?.kind === 'status_update' && m.metadata?.status === 'done') ||
        m.content?.startsWith('**PR Review Feedback**')
    );
  });

  const attachedProjectIds = $derived(
    new Set((thread?.projects ?? []).map((p) => p.id))
  );

  const attachableProjects = $derived(
    isChatSubView ? store.projects.filter((p) => !attachedProjectIds.has(p.id)) : []
  );

  const decisionBuckets = $derived.by(() => {
    const open: ThreadDecision[] = [];
    const refinements: ThreadDecision[] = [];
    const product: ThreadDecision[] = [];
    const technical: ThreadDecision[] = [];
    let resolvedCount = 0;
    let openProductCount = 0;
    let openTechnicalCount = 0;
    if (isChatSubView) {
      for (const d of store.threadDecisions) {
        const isResolved = d.status === 'resolved';
        if (isResolved) {
          resolvedCount++;
        } else {
          open.push(d);
          if (d.refines_layer) {
            refinements.push(d);
            continue;
          }
        }
        const isTech =
          d.refines_layer === 'technical' ||
          (d.refines_layer !== 'product' && d.category === 'technical');
        if (isTech) {
          technical.push(d);
          if (!isResolved) openTechnicalCount++;
        } else {
          product.push(d);
          if (!isResolved) openProductCount++;
        }
      }
    }
    return {
      open,
      resolvedCount,
      refinements,
      product,
      technical,
      openProductCount,
      openTechnicalCount
    };
  });
  const openDecisionsCount = $derived(decisionBuckets.open.length);
  const resolvedDecisionsCount = $derived(decisionBuckets.resolvedCount);
  const openRefinements = $derived(decisionBuckets.refinements);
  const productDecisions = $derived(decisionBuckets.product);
  const technicalDecisions = $derived(decisionBuckets.technical);

  const currentIntention = $derived.by((): {
    label: string;
    tone: 'blue' | 'amber' | 'violet' | 'green';
  } => {
    if (openRefinements.length > 0) {
      const layer = openRefinements[0].refines_layer;
      if (layer === 'technical') {
        return { label: 'Refining technical decisions', tone: 'violet' };
      }
      if (layer === 'product') {
        return { label: 'Refining product decisions', tone: 'amber' };
      }
      return { label: 'Refining the goal', tone: 'blue' };
    }
    const wfStage = thread?.workflow?.stage ?? 'intake';
    if (wfStage === 'intake') {
      return { label: 'Orientating the goal', tone: 'blue' };
    }
    if (wfStage === 'grilling') {
      if (decisionBuckets.openProductCount > 0) {
        return { label: 'Defining product decisions', tone: 'amber' };
      }
      if (decisionBuckets.openTechnicalCount > 0) {
        return { label: 'Shaping technical decisions', tone: 'violet' };
      }
      return { label: 'Ready to lock spec', tone: 'amber' };
    }
    if (wfStage === 'spec_review') {
      return { label: 'Reviewing the spec', tone: 'amber' };
    }
    if (wfStage === 'implementing') {
      if (openDecisionsCount > 0) {
        return { label: 'Resolving decision before continuing', tone: 'amber' };
      }
      return { label: 'Implementing & verifying', tone: 'green' };
    }
    if (wfStage === 'done') {
      return { label: 'Ready for PR review', tone: 'green' };
    }
    return { label: 'Orientating the goal', tone: 'blue' };
  });
  function isActionableStatusMessage(msg: ThreadMessage): boolean {
    const status = String(msg.metadata?.status ?? '').toLowerCase();
    if (status === 'blocked' || status === 'failed') return true;
    if ((msg.artifacts?.length ?? 0) > 0 || (msg.attachments?.length ?? 0) > 0) return true;
    if (status === 'in_progress') return false;
    const body = stripAcpActivityMarkers(msg.metadata?.summary || msg.content || '');
    return !isTrivialStatusText(body) && (msg.mentions?.length ?? 0) === 0;
  }

  const streamPartitions = $derived.by(() => {
    if (!isChatSubView) {
      return { visible: [] as ThreadMessage[], chatterCount: 0, byId: new Map<string, ThreadMessage>() };
    }
    const visible: ThreadMessage[] = [];
    const byId = new Map<string, ThreadMessage>();
    let chatterCount = 0;
    for (const msg of store.threadMessages) {
      const kind = msg.metadata?.kind;
      if (kind === 'agent_chatter' || kind === 'handoff_pickup' || kind === 'handoff_response') {
        chatterCount++;
        continue;
      }
      if (kind === 'decision_needed' || kind === 'workflow_resume') {
        continue;
      }
      if (
        kind === 'outcome_card' &&
        (msg.metadata?.source_kind === 'decision' || Boolean(msg.metadata?.decision_id))
      ) {
        continue;
      }
      if (kind === 'status_update') {
        if (isActionableStatusMessage(msg)) {
          visible.push(msg);
          byId.set(msg.id, msg);
        } else if (stripAcpActivityMarkers(msg.metadata?.summary || msg.content || '')) {
          chatterCount++;
        }
        continue;
      }
      if (
        msg.sender_type === 'bot' &&
        !kind &&
        (msg.artifacts?.length ?? 0) === 0 &&
        (msg.attachments?.length ?? 0) === 0 &&
        isTrivialStatusText(msg.content)
      ) {
        continue;
      }
      visible.push(msg);
      byId.set(msg.id, msg);
    }
    return { visible, chatterCount, byId };
  });
  const agentsChatterCount = $derived(streamPartitions.chatterCount);
  const visibleMessages = $derived(streamPartitions.visible);

  function isCardOnlyMessage(msg: ThreadMessage): boolean {
    const kind = msg.metadata?.kind;
    return (
      kind === 'status_update' ||
      kind === 'decision_needed' ||
      kind === 'decision_resolved' ||
      kind === 'goal_card' ||
      kind === 'spec_card' ||
      kind === 'spec_approved' ||
      kind === 'outcome_card' ||
      kind === 'summary'
    );
  }

  // Sync drafts & scroll state when active thread changes
  $effect(() => {
    const id = thread?.id ?? null;
    topicDraft = thread?.topic ?? '';
    titleDraft = thread?.title ?? '';
    editingTopic = false;
    editingTitle = false;
    if (id !== lastThreadId) {
      lastThreadId = id;
      editingMsgId = null;
      isNearBottom = true;
      moreMenuOpen = false;
      sideThreadsOpen = false;
      creatingSideThread = false;
      expandedMsgIds = {};
      cardExpandOverrides = {};
      mergingRefinementIds = {};
      recentlyAbsorbedLayer = null;
      recentlyAbsorbedSection = null;
      contextResetDone = false;
      if (contextResetTimer) {
        clearTimeout(contextResetTimer);
        contextResetTimer = null;
      }
      if (scrollEl && !store.highlightMessageId) {
        requestAnimationFrame(() => {
          if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
        });
      }
    }
  });

  function handleScroll() {
    if (!scrollEl) return;
    const distance = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    isNearBottom = distance < 80;
  }

  function scrollToBottom(smooth = true) {
    if (!scrollEl) return;
    isNearBottom = true;
    scrollEl.scrollTo({
      top: scrollEl.scrollHeight,
      behavior: smooth ? 'smooth' : 'auto'
    });
  }

  let scrollRaf: number | null = null;

  function scheduleScrollToBottom() {
    if (scrollRaf !== null) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = null;
      if (scrollEl && isNearBottom) {
        scrollEl.scrollTop = scrollEl.scrollHeight;
      }
    });
  }

  onDestroy(() => {
    if (scrollRaf !== null) cancelAnimationFrame(scrollRaf);
    if (absorbClearTimer) clearTimeout(absorbClearTimer);
    if (taskHighlightTimer) clearTimeout(taskHighlightTimer);
    if (contextResetTimer) clearTimeout(contextResetTimer);
  });

  // Auto-scroll to bottom only when user is near bottom
  $effect(() => {
    if (!isChatSubView) return;
    void visibleMessages.length;
    void store.activeThreadStreamingText;
    void store.activeThreadThinkingBot;
    void workingBots.length;
    if (scrollEl && isNearBottom && !store.highlightMessageId) {
      scheduleScrollToBottom();
    }
  });

  // Scroll to highlighted message when jumped from SearchModal
  $effect(() => {
    const targetId = store.highlightMessageId;
    void store.threadMessages.length;
    if (!targetId || !scrollEl) return;
    requestAnimationFrame(() => {
      const el = scrollEl?.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(targetId)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    });
  });

  const hasGoalCardMsg = $derived(
    visibleMessages.some((m) => m.metadata?.kind === 'goal_card')
  );
  const goalPromotedAt = $derived(thread?.workflow?.last_refined_at || null);
  const productPromotedAt = $derived(thread?.workflow?.product_promoted_at || null);
  const technicalPromotedAt = $derived(thread?.workflow?.technical_promoted_at || null);
  const goalIsPromoted = $derived(Boolean(goalPromotedAt));
  const productIsPromoted = $derived(Boolean(productPromotedAt) || !hasGoalCardMsg);
  const technicalIsPromoted = $derived(Boolean(technicalPromotedAt) || !hasGoalCardMsg);

  const promotedStageCards = $derived.by(() => {
    const items: Array<{ key: 'goal' | 'product' | 'technical'; ts: string }> = [];
    if (goalIsPromoted && thread?.workflow) {
      items.push({ key: 'goal', ts: goalPromotedAt ?? '' });
    }
    if (productIsPromoted && productDecisions.length > 0) {
      items.push({ key: 'product', ts: productPromotedAt ?? '1' });
    }
    if (technicalIsPromoted && technicalDecisions.length > 0) {
      items.push({ key: 'technical', ts: technicalPromotedAt ?? '2' });
    }
    items.sort((a, b) => a.ts.localeCompare(b.ts));
    return items;
  });

  const latestActiveCardKey = $derived.by((): 'goal' | 'product' | 'technical' | 'other' => {
    if (recentlyAbsorbedLayer) return recentlyAbsorbedLayer;

    let latestNonStageTs = '';
    for (const m of visibleMessages) {
      const k = m.metadata?.kind;
      if (k === 'outcome_card' || k === 'spec_card' || k === 'summary') {
        if (m.created_at > latestNonStageTs) latestNonStageTs = m.created_at;
      }
    }

    const promoCandidates: Array<{ key: 'goal' | 'product' | 'technical'; ts: string }> = [];
    if (goalPromotedAt) promoCandidates.push({ key: 'goal', ts: goalPromotedAt });
    if (productPromotedAt) promoCandidates.push({ key: 'product', ts: productPromotedAt });
    if (technicalPromotedAt) promoCandidates.push({ key: 'technical', ts: technicalPromotedAt });
    promoCandidates.sort((a, b) => b.ts.localeCompare(a.ts));
    if (promoCandidates.length > 0 && promoCandidates[0].ts >= latestNonStageTs) {
      return promoCandidates[0].key;
    }

    const wfStage = thread?.workflow?.stage ?? 'intake';
    if ((wfStage === 'done' || wfStage === 'spec_review') && latestNonStageTs) {
      return 'other';
    }
    if (decisionBuckets.openTechnicalCount > 0) return 'technical';
    if (decisionBuckets.openProductCount > 0) return 'product';
    if (technicalDecisions.length > 0 && wfStage === 'grilling') return 'technical';
    if (productDecisions.length > 0 && wfStage === 'grilling') return 'product';
    return 'goal';
  });

  function isStageCardExpanded(key: 'goal' | 'product' | 'technical'): boolean {
    if (key in cardExpandOverrides) {
      return cardExpandOverrides[key];
    }
    return latestActiveCardKey === key;
  }

  function toggleStageCard(key: 'goal' | 'product' | 'technical') {
    const next = !isStageCardExpanded(key);
    cardExpandOverrides = { ...cardExpandOverrides, [key]: next };
  }

  function openDecisionFocus(dec: ThreadDecision) {
    if (!thread) return;
    void store.openCardFocus({
      kind: 'decision',
      id: dec.id,
      threadId: thread.id,
      scope: 'thread',
      returnView: 'thread',
      navMode: 'actions'
    });
  }

  async function handleProposeLayerRefinement(
    layer: 'goal' | 'product' | 'technical',
    section: string,
    proposedChange: string
  ) {
    const title = `Refine ${section}`;
    const category = layer === 'technical' ? 'technical' : 'product';
    await store.createDecision(title, proposedChange, null, null, {
      category,
      refines_layer: layer,
      refines_section: section,
      proposed_change: proposedChange
    });
    scrollToBottom(true);
  }

  async function handleApplyGranularRefinement(dec: ThreadDecision, resolution: string) {
    const targetLayer =
      dec.refines_layer === 'technical'
        ? 'technical'
        : dec.refines_layer === 'product'
          ? 'product'
          : 'goal';
    mergingRefinementIds = { ...mergingRefinementIds, [dec.id]: true };
    await new Promise((r) => setTimeout(r, 260));
    try {
      await store.resolveDecision(
        dec.id,
        resolution.trim() || dec.proposed_change?.trim() || 'Applied'
      );
      recentlyAbsorbedLayer = targetLayer;
      recentlyAbsorbedSection = dec.refines_section || dec.title;
      const nextOverrides = { ...cardExpandOverrides };
      delete nextOverrides[targetLayer];
      cardExpandOverrides = nextOverrides;
      if (absorbClearTimer) clearTimeout(absorbClearTimer);
      absorbClearTimer = setTimeout(() => {
        recentlyAbsorbedLayer = null;
        recentlyAbsorbedSection = null;
      }, 1400);
      requestAnimationFrame(() => scrollToBottom(true));
    } finally {
      const nextMerging = { ...mergingRefinementIds };
      delete nextMerging[dec.id];
      mergingRefinementIds = nextMerging;
    }
  }

  async function handleDismissRefinement(dec: ThreadDecision) {
    await store.dismissDecision(dec.id);
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenFile: (path, lineStart, lineEnd) => {
        store.openFileInViewer(path, { lineStart, lineEnd });
      },
      onOpenUrl: (href, openExternal) => {
        if (openExternal) {
          void store.openExternalUrl(href);
        } else {
          store.openUrlInViewer(href);
        }
      }
    });
  }

  function handleMessageMarkdownClick(e: MouseEvent, msgRefs: ContextRef[]) {
    handleMarkdownClickEvent(e, {
      onOpenContextRef: (idx) => {
        const ref = msgRefs[idx];
        if (ref) handleContextRefClick(ref);
      },
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenFile: (path, lineStart, lineEnd) => {
        store.openFileInViewer(path, { lineStart, lineEnd });
      },
      onOpenUrl: (href, openExternal) => {
        if (openExternal) {
          void store.openExternalUrl(href);
        } else {
          store.openUrlInViewer(href);
        }
      }
    });
  }

  function getBotModelBadge(
    botId?: string | null,
    fallbackProvider?: string | null
  ): ModelBadge | null {
    const bot = botId ? botById.get(botId) : null;
    if (bot) {
      return formatModelBadge(bot, store.settings, store.providerModels);
    }
    if (fallbackProvider) {
      return formatModelBadge({ provider: fallbackProvider, model: null }, store.settings, store.providerModels);
    }
    return null;
  }

  function isCompactWithPrev(idx: number): boolean {
    if (idx === 0) return false;
    const prev = visibleMessages[idx - 1];
    const curr = visibleMessages[idx];
    if (!prev || !curr) return false;
    if (curr.sender_type === 'system' || prev.sender_type === 'system') return false;
    if (isCardOnlyMessage(curr) || isCardOnlyMessage(prev)) return false;
    if (curr.reply_to_id) return false;
    if (prev.sender_type !== curr.sender_type) return false;
    if (prev.sender_bot_id !== curr.sender_bot_id) return false;
    if (prev.sender_name !== curr.sender_name) return false;
    const diff = new Date(curr.created_at).getTime() - new Date(prev.created_at).getTime();
    return diff >= 0 && diff < 1000 * 60 * 5;
  }

  function shouldShowDaySep(idx: number): boolean {
    if (idx === 0) return true;
    const prev = visibleMessages[idx - 1];
    const curr = visibleMessages[idx];
    if (!prev || !curr) return false;
    const d1 = new Date(prev.created_at);
    const d2 = new Date(curr.created_at);
    return (
      d1.getFullYear() !== d2.getFullYear() ||
      d1.getMonth() !== d2.getMonth() ||
      d1.getDate() !== d2.getDate()
    );
  }

  function findReplySource(replyId: string | null): ThreadMessage | null {
    if (!replyId) return null;
    return streamPartitions.byId.get(replyId) ?? null;
  }

  function openMsgMenu(x: number, y: number, msg: ThreadMessage) {
    moreMenuOpen = false;
    sideThreadsOpen = false;
    msgMenu = {
      msg,
      x: Math.max(8, Math.min(x, window.innerWidth - 230)),
      y: Math.max(8, Math.min(y, window.innerHeight - 330))
    };
  }

  function toggleExpandMsg(msgId: string) {
    expandedMsgIds = { ...expandedMsgIds, [msgId]: !expandedMsgIds[msgId] };
  }

  let headerPopPos = $state<{ top: number; left: number }>({ top: 56, left: 300 });

  function positionHeaderPopover(triggerEl: HTMLElement | null, popWidth: number) {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const container = triggerEl.closest('.thread-main') as HTMLElement | null;
    const bounds = container
      ? container.getBoundingClientRect()
      : { left: 8, right: window.innerWidth - 8 };
    const effectiveWidth = Math.min(popWidth, window.innerWidth - 16);
    const minLeft = Math.max(8, bounds.left + 8);
    const maxLeft = Math.max(
      minLeft,
      Math.min(window.innerWidth - effectiveWidth - 8, bounds.right - effectiveWidth - 8)
    );
    const preferredLeft = rect.right - effectiveWidth;
    headerPopPos = {
      top: Math.min(rect.bottom + 8, window.innerHeight - 120),
      left: Math.max(minLeft, Math.min(preferredLeft, maxLeft))
    };
  }

  function closeHeaderPopovers() {
    moreMenuOpen = false;
    sideThreadsOpen = false;
    creatingSideThread = false;
    msgMenu = null;
  }

  function handleWindowKeydownCapture(e: KeyboardEvent) {
    if (e.key === 'Escape' && (moreMenuOpen || sideThreadsOpen || msgMenu)) {
      e.preventDefault();
      e.stopPropagation();
      if (creatingSideThread) {
        creatingSideThread = false;
      } else {
        closeHeaderPopovers();
      }
    }
  }

  let taskHighlightTimer: ReturnType<typeof setTimeout> | null = null;

  function openMessageCard(msg: ThreadMessage) {
    if (!thread) return;
    const decId = msg.metadata?.decision_id;
    if (decId) {
      store.openCardFocus({
        kind: 'decision',
        id: decId,
        threadId: thread.id,
        scope: 'thread',
        returnView: 'thread',
        navMode: 'all'
      });
    } else {
      store.openCardFocus({
        kind: 'message',
        id: msg.id,
        threadId: thread.id,
        scope: 'thread',
        returnView: 'thread',
        navMode: 'all',
        sideThreadId: msg.side_thread_id ?? null
      });
    }
  }

  function handleSelectThreadTask(task: ThreadTaskItem) {
    if (!thread) return;
    if (task.messageId) {
      const msg = store.threadMessages.find((m) => m.id === task.messageId);
      if (msg) {
        const hasCardDetail =
          msg.metadata?.kind === 'handoff_pickup' ||
          Boolean(msg.side_thread_id) ||
          (msg.side_thread_reply_count ?? 0) > 0;
        const isVisibleInStream = visibleMessages.some((m) => m.id === msg.id);
        if (hasCardDetail || !isVisibleInStream) {
          openMessageCard(msg);
          return;
        }
        store.highlightMessageId = msg.id;
        if (taskHighlightTimer) clearTimeout(taskHighlightTimer);
        taskHighlightTimer = setTimeout(() => {
          if (store.highlightMessageId === msg.id) {
            store.highlightMessageId = null;
          }
        }, 2400);
        requestAnimationFrame(() => {
          const el = scrollEl?.querySelector<HTMLElement>(
            `[data-msg-id="${CSS.escape(msg.id)}"]`
          );
          if (el) {
            el.scrollIntoView({ behavior: 'smooth', block: 'center' });
          }
        });
        return;
      }
    }
  }

  async function submitNewSideThread() {
    if (!thread || creatingSideBusy) return;
    const title = newSideTitle.trim();
    if (!title) return;
    creatingSideBusy = true;
    try {
      await store.createSideThread(thread.id, {
        title,
        topic: newSideTopic.trim() || undefined
      });
      newSideTitle = '';
      newSideTopic = '';
      creatingSideThread = false;
      sideThreadsOpen = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create side thread');
    } finally {
      creatingSideBusy = false;
    }
  }

  function startEditMsg(msg: ThreadMessage) {
    msgMenu = null;
    editingMsgId = msg.id;
    editingMsgDraft = msg.content;
  }

  async function saveEditMsg(msg: ThreadMessage) {
    const trimmed = editingMsgDraft.trim();
    editingMsgId = null;
    if (trimmed && trimmed !== msg.content) {
      await store.editThreadMessage(msg.id, trimmed);
    }
  }

  async function saveTitle() {
    if (!thread) return;
    editingTitle = false;
    const next = titleDraft.trim();
    if (next && next !== thread.title) {
      await store.updateThread(thread.id, { title: next });
      store.showToast('Thread title updated');
    } else {
      titleDraft = thread.title;
    }
  }

  async function saveTopic() {
    if (!thread) return;
    editingTopic = false;
    const next = topicDraft.trim();
    if (next !== thread.topic) {
      await store.updateThread(thread.id, { topic: next });
      store.showToast('Thread topic updated');
    }
  }

  async function setThreadStatus(status: 'active' | 'resolved' | 'archived') {
    if (!thread || thread.status === status) {
      moreMenuOpen = false;
      return;
    }
    moreMenuOpen = false;
    await store.updateThread(thread.id, { status });
    const label =
      status === 'resolved'
        ? 'Thread marked resolved'
        : status === 'archived'
          ? 'Thread archived'
          : 'Thread reopened';
    store.showToast(label);
  }

  function handleDragOver(e: DragEvent) {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    dragOver = true;
  }

  function handleDragLeave(e: DragEvent) {
    const current = e.currentTarget as HTMLElement | null;
    if (current && e.relatedTarget && current.contains(e.relatedTarget as Node)) return;
    dragOver = false;
  }

  async function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    if (e.dataTransfer?.files && e.dataTransfer.files.length > 0) {
      await store.uploadDroppedFiles(e.dataTransfer.files, 'thread');
    }
  }
</script>

<svelte:window
  onclick={closeHeaderPopovers}
  onkeydowncapture={handleWindowKeydownCapture}
/>

<section class="thread-shell">
  {#if thread && store.threadSubView === 'card_focus' && store.cardFocus}
    <CardFocusView />
  {:else if thread && store.threadSubView === 'decisions'}
    <ThreadDecisionsView />
  {:else if thread && store.threadSubView === 'pr_guide'}
    <PrGuideView />
  {:else if thread}
    <div
      class="thread-main"
      role="region"
      aria-label="Thread"
      ondragover={handleDragOver}
      ondragleave={handleDragLeave}
      ondrop={handleDrop}
    >
      {#if dragOver}
        <div class="drop-overlay">
          <div class="drop-box">
            <Upload size={22} />
            <span>Drop files to attach</span>
          </div>
        </div>
      {/if}
      <!-- Single-Row Frosted Header matching Bot Chat -->
      <header class="thread-header">
        <div class="header-left">
          <button
            type="button"
            class="slug-row slug-row-btn"
            onclick={(e) => {
              e.stopPropagation();
              const next = !sideThreadsOpen;
              closeHeaderPopovers();
              if (next) {
                positionHeaderPopover(e.currentTarget as HTMLElement, 320);
                sideThreadsOpen = true;
              }
            }}
            title={thread.topic ? `${thread.title} — ${thread.topic}` : 'View or start side threads'}
          >
            <span class="hash-badge"><Hash size={14} strokeWidth={2.2} /></span>
            <h2 class="thread-slug">{thread.slug}</h2>
            {#if thread.title && thread.title.toLowerCase() !== thread.slug.toLowerCase()}
              <span class="thread-title-sep">·</span>
              <span class="thread-title">{thread.title}</span>
            {/if}
            <ChevronDown size={13} class="slug-caret" />
          </button>
        </div>

        <div class="header-actions">
          {#if openDecisionsCount > 0}
            <button
              type="button"
              class="hdr-btn decisions-hdr-pill"
              onclick={() => store.openThreadDecisions(thread.id)}
              title="Review open decisions"
            >
              <span class="dec-hdr-dot" aria-hidden="true"></span>
              <span>Decisions</span>
              <span class="dec-pill-count">{openDecisionsCount}</span>
              <ChevronRight size={12} />
            </button>
          {/if}

          {#if implementationReady}
            <button
              type="button"
              class="hdr-btn"
              onclick={() => store.openThreadPrGuide(thread.id)}
              title="Review functionality added in Guide"
            >
              <GitPullRequest size={13} />
              <span>Guide</span>
            </button>
          {/if}

          {#if isStreaming}
            <button
              type="button"
              class="stop-stream-pill"
              onclick={() => store.stopStreaming(thread.id)}
              title="Stop generating"
            >
              <Square size={10} fill="currentColor" />
              <span>Stop</span>
            </button>
          {/if}

          <div class="context-budget-group" role="group" aria-label="AI context budget">
            <span
              class="context-pill health-{contextHealth}"
              role="status"
              aria-label={contextAriaLabel}
              title={contextTooltip}
            >
              <span class="context-dot" aria-hidden="true"></span>
              <span class="context-value">{contextLabel}</span>
            </span>
            <button
              type="button"
              class="context-reset-btn"
              class:is-reset={contextResetDone}
              disabled={resettingContext}
              aria-label="Start fresh AI context"
              title={contextResetDone
                ? 'Context reset — next reply starts fresh'
                : 'Start fresh AI context (clears active AI sessions, keeps thread history)'}
              onclick={handleResetThreadContext}
            >
              {#if contextResetDone}
                <Check size={12} strokeWidth={2.4} aria-hidden="true" />
                <span aria-live="polite">Context reset</span>
              {:else}
                <RotateCcw
                  size={12}
                  strokeWidth={2}
                  aria-hidden="true"
                  class={resettingContext ? 'tp-spin' : ''}
                />
                {#if !hasCompetingRightPane}
                  <span>Fresh Context</span>
                {/if}
              {/if}
            </button>
          </div>

          <button
            type="button"
            class="hdr-btn viewer-hdr-btn"
            class:active={store.viewerOpen}
            onclick={() => store.toggleViewer()}
            title="Toggle Browser & Files Viewer (⌘E)"
            aria-label="Toggle Browser and Files Viewer"
            aria-pressed={store.viewerOpen}
          >
            <Globe size={14} aria-hidden="true" />
            {#if !store.threadInfoOpen && !store.activeSideThread && !store.activeDecisionThread}
              <span>Viewer</span>
            {/if}
            {#if store.artifacts.length > 0 || store.viewerTabs.length > 0}
              <span class="viewer-hdr-badge">
                {store.viewerTabs.length || store.artifacts.length}
              </span>
            {/if}
          </button>

          {#if wtBranch}
            <button
              type="button"
              class="hdr-wt-chip"
              class:active={store.threadInfoOpen}
              onclick={() => (store.threadInfoOpen = !store.threadInfoOpen)}
              title={`Isolated worktree: ${wtBranch}${worktreeStatus?.active ? ` · ${wtAhead} ahead of ${wtBaseBranch}${wtDirty > 0 ? ` · ${wtDirty} uncommitted` : ''}` : ''}`}
              aria-label={`Worktree branch ${wtBranch}. Toggle thread info`}
              aria-pressed={store.threadInfoOpen}
            >
              <GitBranch size={12} aria-hidden="true" />
              <span class="hdr-wt-branch">{wtShortBranch}</span>
              {#if worktreeStatus?.active && wtAhead > 0}
                <span class="hdr-wt-meta">+{wtAhead}</span>
              {/if}
            </button>
          {/if}

          <button
            type="button"
            class="hdr-icon-btn"
            class:active={store.threadInfoOpen}
            onclick={() => (store.threadInfoOpen = !store.threadInfoOpen)}
            title={wtBranch ? `Thread info · Worktree ${wtBranch}` : 'Thread info'}
            aria-label="Toggle thread info drawer"
          >
            <PanelRight size={15} />
          </button>

          <div class="more-anchor">
            <button
              type="button"
              class="hdr-icon-btn"
              class:active={moreMenuOpen}
              onclick={(e) => {
                e.stopPropagation();
                const next = !moreMenuOpen;
                closeHeaderPopovers();
                if (next) {
                  positionHeaderPopover(e.currentTarget as HTMLElement, 248);
                  moreMenuOpen = true;
                }
              }}
              title="Thread options"
              aria-label="Thread options"
            >
              <MoreHorizontal size={16} />
            </button>

            {#if moreMenuOpen}
              <div
                class="more-dropdown"
                role="menu"
                tabindex="-1"
                style:top="{headerPopPos.top}px"
                style:left="{headerPopPos.left}px"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    e.stopPropagation();
                    moreMenuOpen = false;
                  }
                }}
              >
                <div class="more-sec-lbl">Thread Status</div>
                <div class="more-status-row">
                  <button
                    type="button"
                    class="status-opt"
                    class:selected={thread.status === 'active'}
                    onclick={() => setThreadStatus('active')}
                  >
                    <CircleDot size={12} />
                    <span>Active</span>
                  </button>
                  <button
                    type="button"
                    class="status-opt"
                    class:selected={thread.status === 'resolved'}
                    onclick={() => setThreadStatus('resolved')}
                  >
                    <CheckCircle2 size={12} />
                    <span>Resolved</span>
                  </button>
                  <button
                    type="button"
                    class="status-opt"
                    class:selected={thread.status === 'archived'}
                    onclick={() => setThreadStatus('archived')}
                  >
                    <Archive size={12} />
                    <span>Archived</span>
                  </button>
                </div>

                <div class="more-divider"></div>

                <button
                  type="button"
                  class="more-item"
                  onclick={(e) => {
                    e.stopPropagation();
                    const trigger = e.currentTarget as HTMLElement;
                    moreMenuOpen = false;
                    positionHeaderPopover(trigger, 320);
                    sideThreadsOpen = true;
                  }}
                >
                  <GitBranch size={14} />
                  <span>Side Threads</span>
                  {#if store.sideThreads.length > 0}
                    <span class="more-badge">{store.sideThreads.length}</span>
                  {/if}
                </button>

                {#if store.threadDecisions.length > 0}
                  <button
                    type="button"
                    class="more-item"
                    onclick={() => {
                      moreMenuOpen = false;
                      store.openThreadDecisions(thread.id);
                    }}
                  >
                    {#if openDecisionsCount > 0}
                      <AlertTriangle size={14} color="#f59e0b" />
                    {:else}
                      <CheckCircle2 size={14} color="#22c55e" />
                    {/if}
                    <span>Decisions</span>
                    <span class="more-badge">
                      {openDecisionsCount > 0 ? `${openDecisionsCount} open` : resolvedDecisionsCount}
                    </span>
                  </button>
                {/if}

                <button
                  type="button"
                  class="more-item"
                  onclick={() => {
                    moreMenuOpen = false;
                    void store.openThreadPrGuide(thread.id);
                  }}
                >
                  <GitPullRequest size={14} />
                  <span>Guide</span>
                </button>

                <button
                  type="button"
                  class="more-item"
                  disabled={store.summarizingThread}
                  onclick={() => {
                    moreMenuOpen = false;
                    void store.summarizeActiveThread();
                  }}
                >
                  {#if store.summarizingThread}
                    <RefreshCw size={14} class="tp-spin" />
                    <span>Summarizing…</span>
                  {:else}
                    <Sparkles size={14} />
                    <span>Summarize thread</span>
                  {/if}
                </button>

                {#if (thread.projects?.length ?? 0) > 0}
                  <div class="more-divider"></div>
                  <div class="more-sec-lbl">Projects</div>
                  {#each thread.projects ?? [] as proj (proj.id)}
                    <button
                      type="button"
                      class="more-item"
                      title={proj.path}
                      onclick={() => {
                        moreMenuOpen = false;
                        store.threadInfoOpen = true;
                      }}
                    >
                      <span class="proj-drawer-ico" style:color={proj.color}>
                        <Folder size={13} />
                      </span>
                      <span class="more-proj-name">{proj.name}</span>
                    </button>
                  {/each}
                {/if}
              </div>
            {/if}
          </div>
        </div>

        {#if sideThreadsOpen}
          <div
            class="side-threads-popover"
            role="dialog"
            tabindex="-1"
            style:top="{headerPopPos.top}px"
            style:left="{headerPopPos.left}px"
            onclick={(e) => e.stopPropagation()}
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                sideThreadsOpen = false;
              }
            }}
          >
            <div class="st-pop-head">
              <span class="st-pop-title">
                <GitBranch size={13} />
                <span>Side Threads ({store.sideThreads.length})</span>
              </span>
              <button
                class="st-new-btn"
                onclick={() => (creatingSideThread = !creatingSideThread)}
              >
                <Plus size={12} />
                <span>New side thread</span>
              </button>
            </div>

            {#if creatingSideThread}
              <div class="st-create-form">
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="st-input selectable"
                  autofocus
                  placeholder="Side thread title..."
                  bind:value={newSideTitle}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') submitNewSideThread();
                    if (e.key === 'Escape') {
                      e.preventDefault();
                      e.stopPropagation();
                      creatingSideThread = false;
                    }
                  }}
                />
                <input
                  class="st-input selectable"
                  placeholder="Goal or topic (optional)"
                  bind:value={newSideTopic}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') submitNewSideThread();
                    if (e.key === 'Escape') {
                      e.preventDefault();
                      e.stopPropagation();
                      creatingSideThread = false;
                    }
                  }}
                />
                <div class="st-form-actions">
                  <button class="btn-ghost" onclick={() => (creatingSideThread = false)}>Cancel</button>
                  <button
                    class="btn-primary"
                    disabled={!newSideTitle.trim() || creatingSideBusy}
                    onclick={submitNewSideThread}
                  >
                    {creatingSideBusy ? 'Creating…' : 'Create'}
                  </button>
                </div>
              </div>
            {/if}

            {#if store.sideThreads.length === 0}
              <div class="st-empty">
                No side threads yet. Click any long message or start one above.
              </div>
            {:else}
              <div class="st-list">
                {#each store.sideThreads as st (st.id)}
                  <button
                    class="st-row"
                    class:active={store.activeSideThreadId === st.id}
                    onclick={() => {
                      sideThreadsOpen = false;
                      store.openSideThread(st.id);
                    }}
                  >
                    <div class="st-row-body">
                      <span class="st-row-title">{st.title}</span>
                      {#if st.last_message_preview || st.topic}
                        <span class="st-row-sub">
                          {stripAcpActivityMarkers(st.last_message_preview || st.topic)}
                        </span>
                      {/if}
                    </div>
                    {#if store.isThreadStreaming(st.id)}
                      <TypingDots size={3.5} color="#f59e0b" />
                    {:else if (st.message_count ?? 0) > 0}
                      <span class="st-row-count">{st.message_count}</span>
                    {/if}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </header>

      {#if thread.linear_issue_identifier || thread.linear_issue_id}
        <div class="headless-linear-strip" role="region" aria-label="Linked Linear ticket actions">
          <div class="hls-left">
            <div class="hls-ticket-group">
              <button
                type="button"
                class="hls-ticket-badge"
                title="Preview linked Linear ticket"
                onclick={() => {
                  store.openContextPreview({
                    kind: 'ticket',
                    id: thread.linear_issue_id || thread.linear_issue_identifier || '',
                    label: thread.linear_issue_identifier || 'LINEAR',
                    url: thread.linear_issue_url ?? null
                  });
                }}
              >
                <Ticket size={11.5} />
                <span>{thread.linear_issue_identifier || 'LINEAR'}</span>
              </button>
              {#if resolveLinearExternalUrl(thread.linear_issue_url, thread.linear_issue_identifier)}
                {@const linearUrl = resolveLinearExternalUrl(
                  thread.linear_issue_url,
                  thread.linear_issue_identifier
                )!}
                <button
                  type="button"
                  class="hls-ext-btn"
                  title="Open ticket in Linear"
                  aria-label="Open ticket in Linear"
                  onclick={() => store.openExternalUrl(linearUrl)}
                >
                  <ExternalLink size={11} />
                </button>
              {/if}
            </div>

            {#if thread.worktree_branch}
              <span class="hls-branch" title={thread.worktree_branch}>
                <GitBranch size={11} />
                <span>{thread.worktree_branch}</span>
              </span>
            {/if}
          </div>

          <div class="hls-right">
            <button
              type="button"
              class="hls-btn"
              onclick={() => store.openThreadPrGuide(thread.id)}
              title="Open PR Guide & Diff Walkthrough"
            >
              <FileCode2 size={11.5} />
              <span>PR Guide</span>
            </button>

            <button
              type="button"
              class="hls-btn"
              class:active={store.viewerOpen}
              aria-pressed={store.viewerOpen}
              onclick={() => store.toggleViewer()}
              title="Toggle Live Preview & Workspace Files"
            >
              <PanelRight size={11.5} />
              <span>Preview</span>
            </button>

            {#if thread.linear_issue_id}
              <button
                type="button"
                class="hls-btn"
                class:active={askTeamOpen}
                aria-expanded={askTeamOpen}
                aria-haspopup="dialog"
                onclick={() => (askTeamOpen = !askTeamOpen)}
                title="Ask teammates a question on Linear and auto-resume when they reply"
              >
                <MessageSquare size={11.5} />
                <span>Ask Team</span>
              </button>

              <button
                type="button"
                class="hls-btn primary"
                disabled={syncingLinearSolution || isStreaming}
                onclick={handleHeadlessPostSolution}
                title="Post proposed solution summary to Linear & move to In Review"
              >
                <CheckCircle2 size={11.5} />
                <span>{syncingLinearSolution ? 'Posting…' : 'Post Solution to Linear'}</span>
              </button>

              {#if thread.worktree_branch}
                <button
                  type="button"
                  class="hls-btn success"
                  disabled={mergingLinearDone || isStreaming}
                  onclick={handleHeadlessMergeAndDone}
                  title="Merge worktree branch & mark Linear ticket Done"
                >
                  <GitMerge size={11.5} />
                  <span>{mergingLinearDone ? 'Merging…' : 'Merge & Mark Done'}</span>
                </button>
              {/if}
            {/if}
          </div>
        </div>

        {#if askTeamOpen && thread.linear_issue_id}
          <div
            class="ask-team-panel"
            role="dialog"
            aria-labelledby="ask-linear-heading"
            tabindex="-1"
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.stopPropagation();
                askTeamOpen = false;
              }
            }}
          >
            <div class="ask-panel-hdr">
              <div class="ask-panel-title">
                <Ticket size={12.5} />
                <span id="ask-linear-heading">
                  Ask teammates on {thread.linear_issue_identifier || 'Linear'}
                </span>
              </div>
              <button
                type="button"
                class="ask-close-btn"
                aria-label="Close Ask Team dialog"
                onclick={() => (askTeamOpen = false)}
              >
                <X size={13} />
              </button>
            </div>

            <div class="ask-field">
              <label for="ask-linear-question" class="ask-lbl">Question</label>
              <textarea
                id="ask-linear-question"
                class="ask-textarea selectable"
                rows="3"
                placeholder="What do you need from your team? Clankers will post this comment on Linear and resume automatically when they reply…"
                bind:value={askTeamQuestion}
                onkeydown={(e) => {
                  if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                    e.preventDefault();
                    void handleAskTeamSubmit();
                  }
                }}
              ></textarea>
            </div>

            {#if linearTeammates.length > 0}
              <div class="ask-field">
                <span class="ask-lbl">Mention teammates on Linear (optional)</span>
                <div class="ask-mention-chips" role="group" aria-label="Mention teammates on Linear">
                  {#each linearTeammates as u (u.id)}
                    {@const selected = askTeamMentionIds.includes(u.id)}
                    <button
                      type="button"
                      class="ask-user-chip"
                      class:selected
                      aria-pressed={selected}
                      onclick={() => toggleAskMention(u.id)}
                    >
                      <span>@{u.display_name || u.name}</span>
                    </button>
                  {/each}
                </div>
              </div>
            {/if}

            <div class="ask-panel-ftr">
              <span class="ask-hint">⌘↵ to post · Auto-resumes via Linear webhook or 25s poll</span>
              <div class="ask-ftr-actions">
                <button
                  type="button"
                  class="hls-btn"
                  disabled={askingTeam}
                  onclick={() => (askTeamOpen = false)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  class="hls-btn primary"
                  disabled={askingTeam || !askTeamQuestion.trim()}
                  onclick={handleAskTeamSubmit}
                >
                  <Send size={11} />
                  <span>{askingTeam ? 'Posting…' : 'Ask on Linear'}</span>
                </button>
              </div>
            </div>
          </div>
        {/if}
      {/if}

      {#if activeWaitingInputs.length > 0}
        <div class="linear-awaiting-stack">
          {#each activeWaitingInputs as waiting (waiting.id)}
            {@const mentions = resolveMentionDisplayNames(waiting.mentioned_users)}
            <div class="linear-awaiting-bar" role="status" aria-live="polite">
              <div class="law-left">
                <span class="law-pulse" aria-hidden="true"></span>
                <span class="law-badge">Waiting on Linear reply</span>
                {#if waiting.linear_issue_identifier}
                  <button
                    type="button"
                    class="law-ticket"
                    title="Preview Linear ticket"
                    onclick={() =>
                      store.openContextPreview({
                        kind: 'ticket',
                        id: waiting.linear_issue_id,
                        label: waiting.linear_issue_identifier,
                        url: thread?.linear_issue_url ?? null
                      })}
                  >
                    {waiting.linear_issue_identifier}
                  </button>
                {/if}
                <span class="law-question" title={waiting.question_body}>
                  {waiting.question_body}
                </span>
                {#if mentions.length > 0}
                  <span class="law-mentions">
                    {#each mentions as name (name)}
                      <span class="law-mention-pill">@{name}</span>
                    {/each}
                  </span>
                {/if}
              </div>

              <div class="law-actions">
                <button
                  type="button"
                  class="hls-btn"
                  disabled={checkingAwaitingId === waiting.id}
                  onclick={() => handleCheckAwaiting(waiting.id)}
                >
                  <RefreshCw size={11} class={checkingAwaitingId === waiting.id ? 'spin' : ''} />
                  <span>{checkingAwaitingId === waiting.id ? 'Checking…' : 'Check replies'}</span>
                </button>
                <button
                  type="button"
                  class="hls-btn law-cancel-btn"
                  disabled={cancellingAwaitingId === waiting.id}
                  aria-label="Cancel waiting for Linear reply"
                  onclick={() => handleCancelAwaiting(waiting.id)}
                >
                  <X size={11} />
                  <span>Cancel</span>
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if thread.workflow}
        {@const wf = thread.workflow}
        {@const stage = wf.stage}
        {@const skipMid = !wf.needs_grill}
        <div class="workflow-phase-bar">
          <div class="wpb-left">
            <span class="wpb-intent">
              <span class="wpb-intent-dot is-{currentIntention.tone}" aria-hidden="true"></span>
              <span class="wpb-intent-label">{currentIntention.label}</span>
            </span>
            <div class="wpb-steps">
              <span
                class="wpb-step"
                class:is-active={stage === 'intake'}
                class:is-done={stage !== 'intake'}
              >
                Goal
              </span>
              <span class="wpb-arrow">→</span>
              <span
                class="wpb-step"
                class:is-skipped={skipMid && productDecisions.length === 0}
                class:is-active={!skipMid && stage === 'grilling' && decisionBuckets.openProductCount > 0}
                class:is-done={!skipMid &&
                  stage !== 'intake' &&
                  decisionBuckets.openProductCount === 0 &&
                  (productDecisions.length > 0 ||
                    stage === 'spec_review' ||
                    stage === 'implementing' ||
                    stage === 'done')}
              >
                Product{#if decisionBuckets.openProductCount > 0} ({decisionBuckets.openProductCount}){/if}
              </span>
              <span class="wpb-arrow">→</span>
              <span
                class="wpb-step"
                class:is-skipped={skipMid && technicalDecisions.length === 0}
                class:is-active={!skipMid &&
                  stage === 'grilling' &&
                  decisionBuckets.openProductCount === 0 &&
                  decisionBuckets.openTechnicalCount > 0}
                class:is-done={!skipMid &&
                  stage !== 'intake' &&
                  decisionBuckets.openTechnicalCount === 0 &&
                  (technicalDecisions.length > 0 ||
                    stage === 'spec_review' ||
                    stage === 'implementing' ||
                    stage === 'done')}
              >
                Technical{#if decisionBuckets.openTechnicalCount > 0} ({decisionBuckets.openTechnicalCount}){/if}
              </span>
              <span class="wpb-arrow">→</span>
              <span
                class="wpb-step"
                class:is-active={stage === 'implementing' || stage === 'spec_review'}
                class:is-done={stage === 'done'}
              >
                Build
              </span>
              <span class="wpb-arrow">→</span>
              <button
                type="button"
                class="wpb-step wpb-step-btn"
                class:is-active={stage === 'done'}
                disabled={!implementationReady}
                onclick={() => store.openThreadPrGuide(thread.id)}
              >
                Guide
              </button>
            </div>
          </div>

          <div class="wpb-actions">
            {#if stage === 'grilling'}
              {#if openDecisionsCount > 0}
                <button type="button" class="wpb-btn is-warn" onclick={() => store.openThreadDecisions(thread.id)}>
                  Open Decisions ({openDecisionsCount})
                </button>
              {:else}
                <button
                  type="button"
                  class="wpb-btn is-ok"
                  aria-label="Implement now without drafting a spec"
                  disabled={isStreaming}
                  onclick={() => store.startImplementing(thread.id)}
                >
                  Implement Now
                </button>
              {/if}
              <button
                type="button"
                class="wpb-btn"
                aria-label="Draft spec before implementing"
                disabled={isStreaming}
                onclick={() => store.draftThreadSpec(thread.id)}
              >
                Draft Spec
              </button>
            {:else if stage === 'spec_review'}
              <button
                type="button"
                class="wpb-btn is-ok"
                disabled={isStreaming}
                onclick={() => store.approveThreadSpec(thread.id)}
              >
                Approve &amp; Implement
              </button>
            {:else if stage === 'implementing'}
              <button
                type="button"
                class="wpb-btn"
                onclick={() => store.openThreadPrGuide(thread.id)}
              >
                Guide
              </button>
              <span class="wpb-auto-tag">
                {#if isStreaming || workingBots.length > 0}
                  <TypingDots size={3.5} color="#22c55e" />
                {/if}
                <span>Autonomous</span>
              </span>
            {:else if stage === 'done'}
              <button
                type="button"
                class="wpb-btn"
                onclick={() => store.openThreadPrGuide(thread.id)}
              >
                Guide
              </button>
              <span class="wpb-auto-tag">
                <CheckCircle2 size={12} />
                <span>Done</span>
              </span>
            {/if}
          </div>
        </div>
      {/if}

      {#if showTasksInlineDock}
        <div class="thread-tasks-dock">
          <div class="thread-tasks-dock-inner">
            {#key thread.id}
              <ThreadTasksCard
                tasks={threadTasks}
                layout="inline"
                onSelectTask={handleSelectThreadTask}
              />
            {/key}
          </div>
        </div>
      {/if}

      <!-- Slack-style Left-Aligned Message Stream -->
      <div class="thread-scroll" bind:this={scrollEl} onscroll={handleScroll}>
        <div class="thread-stream" bind:this={streamEl}>
          <SelectionCommentBar
            container={streamEl}
            ignoreSelector="[data-selection-bar-owner]"
            label="Quote in chat"
            icon="quote"
            onCommentSelection={handleThreadSelectionQuote}
          />
          {#if visibleMessages.length === 0}
            <div class="empty-thread">
              <div class="empty-hash"><Hash size={24} /></div>
              <h3>Welcome to #{thread.slug}</h3>
              <p>
                {thread.topic || "Give your bots a goal here. You'll only see status updates and decisions that need your input."}
              </p>
            </div>
          {/if}

          {#each visibleMessages as msg, idx (msg.id)}
            {#if shouldShowDaySep(idx)}
              <div class="day-divider">
                <span>{formatMessageTimestamp(msg.created_at)}</span>
              </div>
            {/if}

            {#if msg.metadata?.kind === 'status_update'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <StatusUpdateCard
                  senderName={msg.sender_name}
                  senderShape={msg.sender_shape}
                  senderColor={msg.sender_color}
                  timestamp={formatClockTime(msg.created_at)}
                  status={msg.metadata.status}
                  summary={msg.metadata.summary || msg.content}
                  replyCount={msg.side_thread_reply_count ?? 0}
                  onOpenCard={() => openMessageCard(msg)}
                />
                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap">
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}
              </div>
            {:else if msg.metadata?.kind === 'decision_needed'}
              {@const liveDecision = store.threadDecisions.find(
                (d) => d.id === msg.metadata?.decision_id
              ) ?? null}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <DecisionNeededCard
                  metadata={msg.metadata}
                  fallbackTitle={msg.content}
                  senderName={msg.sender_name}
                  senderShape={msg.sender_shape}
                  senderColor={msg.sender_color}
                  timestamp={formatClockTime(msg.created_at)}
                  {liveDecision}
                  replyCount={liveDecision?.message_count ?? msg.side_thread_reply_count ?? 0}
                  onOpenCard={() => openMessageCard(msg)}
                />
                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap">
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}
              </div>
            {:else if msg.metadata?.kind === 'goal_card'}
              {@const cardWf = thread.workflow ?? msg.metadata.workflow}
              {#if cardWf && !goalIsPromoted}
                <div
                  class="system-card-row"
                  class:msg-highlight={store.highlightMessageId === msg.id}
                  data-msg-id={msg.id}
                >
                  <GoalCard
                    threadId={thread.id}
                    workflow={cardWf}
                    timestamp={formatClockTime(msg.created_at)}
                    openDecisionCount={openDecisionsCount}
                    streaming={isStreaming}
                    expanded={isStageCardExpanded('goal')}
                    recentlyAbsorbed={recentlyAbsorbedLayer === 'goal'}
                    onToggleExpand={() => toggleStageCard('goal')}
                    onStartGrill={openDecisionsCount > 0
                      ? () => store.openThreadDecisions(thread.id)
                      : () => store.draftThreadSpec(thread.id)}
                    onStartImplement={() => store.startImplementing(thread.id)}
                    onRefineGoal={(sec, delta) => handleProposeLayerRefinement('goal', sec, delta)}
                  />
                </div>
              {/if}
              {#if !productIsPromoted && productDecisions.length > 0}
                <div class="system-card-row">
                  <DecisionStageCard
                    category="product"
                    decisions={productDecisions}
                    expanded={isStageCardExpanded('product')}
                    recentlyAbsorbed={recentlyAbsorbedLayer === 'product'}
                    highlightedSection={recentlyAbsorbedSection}
                    onToggleExpand={() => toggleStageCard('product')}
                    onOpenDecision={openDecisionFocus}
                    onResolveDecision={(id, res) => store.resolveDecision(id, res)}
                    onProposeRefinement={(sec, delta) =>
                      handleProposeLayerRefinement('product', sec, delta)}
                    onOpenAllDecisions={() => store.openThreadDecisions(thread.id)}
                  />
                </div>
              {/if}
              {#if !technicalIsPromoted && technicalDecisions.length > 0}
                <div class="system-card-row">
                  <DecisionStageCard
                    category="technical"
                    decisions={technicalDecisions}
                    expanded={isStageCardExpanded('technical')}
                    recentlyAbsorbed={recentlyAbsorbedLayer === 'technical'}
                    highlightedSection={recentlyAbsorbedSection}
                    onToggleExpand={() => toggleStageCard('technical')}
                    onOpenDecision={openDecisionFocus}
                    onResolveDecision={(id, res) => store.resolveDecision(id, res)}
                    onProposeRefinement={(sec, delta) =>
                      handleProposeLayerRefinement('technical', sec, delta)}
                    onOpenAllDecisions={() => store.openThreadDecisions(thread.id)}
                  />
                </div>
              {/if}
            {:else if msg.metadata?.kind === 'spec_card'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <SpecReviewCard
                  specMarkdown={msg.metadata.spec_markdown || msg.content}
                  workflow={thread.workflow}
                  timestamp={formatClockTime(msg.created_at)}
                  settledDecisionCount={resolvedDecisionsCount || msg.metadata.settled_decision_count || 0}
                  busy={isStreaming}
                  onApprove={(md) => store.approveThreadSpec(thread.id, md)}
                  onSaveEdit={(md) => store.updateThreadSpecDraft(thread.id, md)}
                  onRequestChanges={(fb) => store.requestSpecChanges(thread.id, fb)}
                />
              </div>
            {:else if msg.metadata?.kind === 'spec_approved'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="decision-resolved-card">
                  <div class="drc-head">
                    <span class="drc-icon" aria-hidden="true">
                      <CheckCircle2 size={13} />
                    </span>
                    <span class="drc-label">Spec approved</span>
                    <span class="drc-title selectable">
                      {msg.metadata.goal || thread.workflow?.goal || 'Implementation started'}
                    </span>
                  </div>
                  <p class="drc-body selectable">{msg.content}</p>
                </div>
              </div>
            {:else if msg.metadata?.kind === 'decision_resolved'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="decision-resolved-card">
                  <div class="drc-head">
                    <span class="drc-icon" aria-hidden="true">
                      <CheckCircle2 size={13} />
                    </span>
                    <span class="drc-label">Resolved</span>
                    <span class="drc-title selectable">
                      {msg.metadata.decision_title || msg.metadata.title || 'Decision'}
                    </span>
                  </div>
                  {#if msg.metadata.resolution || msg.content}
                    <p class="drc-body selectable">{msg.metadata.resolution || msg.content}</p>
                  {/if}
                  {#if msg.metadata.decision_id}
                    <div class="drc-footer">
                      <button
                        type="button"
                        class="drc-btn"
                        onclick={() => openMessageCard(msg)}
                      >
                        <span>View decision</span>
                        <ChevronRight size={12} />
                      </button>
                    </div>
                  {/if}
                </div>
              </div>
            {:else if msg.metadata?.kind === 'outcome_card'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="outcome-card">
                  <div class="outcome-head">
                    <div class="outcome-actor">
                      <BotAvatar
                        shape={msg.sender_shape || 'star'}
                        color={msg.sender_color || '#22c55e'}
                        size={18}
                      />
                      <span class="outcome-sender">{msg.sender_name}</span>
                      <span class="outcome-status">
                        <span class="outcome-status-dot" aria-hidden="true"></span>
                        <span>Completed</span>
                      </span>
                      {#if msg.metadata?.source_thread_title}
                        <button
                          type="button"
                          class="outcome-source-link"
                          onclick={() => {
                            const meta = msg.metadata;
                            if (meta?.decision_id) {
                              void store.openCardFocus({
                                kind: 'decision',
                                id: meta.decision_id,
                                threadId: thread.id,
                                scope: 'thread',
                                returnView: 'thread',
                                navMode: 'actions',
                                sideThreadId: meta.source_thread_id ?? null
                              });
                            } else if (meta?.side_thread_id || meta?.source_thread_id) {
                              void store.openSideThread(meta.side_thread_id || meta.source_thread_id);
                            }
                          }}
                          title="Open originating sub-chat"
                        >
                          <GitBranch size={11} aria-hidden="true" />
                          <span>From {msg.metadata.source_thread_title}</span>
                        </button>
                      {/if}
                    </div>
                    <div class="outcome-head-right">
                      <button
                        type="button"
                        class="outcome-copy-btn"
                        onclick={() =>
                          store.copyText(stripAcpActivityMarkers(msg.content), 'Outcome copied')}
                        title="Copy outcome"
                        aria-label="Copy outcome"
                      >
                        <Copy size={11.5} aria-hidden="true" />
                        <span>Copy</span>
                      </button>
                      <span class="outcome-time">{formatClockTime(msg.created_at)}</span>
                    </div>
                  </div>
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div
                    class="outcome-body md-content selectable"
                    data-comment-msg-id={msg.id}
                    onclick={handleMarkdownClick}
                  >
                    {@html renderThreadMarkdown(
                      stripAcpActivityMarkers(msg.content),
                      knownBotNames
                    )}
                  </div>
                  {#if (msg.artifacts?.length ?? 0) > 0}
                    <div class="artifacts-wrap outcome-artifacts">
                      {#each msg.artifacts ?? [] as art (art.id)}
                        <ArtifactCard artifact={art} />
                      {/each}
                    </div>
                  {/if}
                </div>
              </div>
            {:else if msg.metadata?.kind === 'summary' || (msg.sender_type === 'system' && msg.sender_name === 'Summary')}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="summary-comment-target" data-comment-msg-id={msg.id}>
                  <ThreadSummaryCard
                    content={msg.content}
                    timestamp={formatClockTime(msg.created_at)}
                    replyCount={msg.side_thread_reply_count ?? 0}
                    onOpenCard={() => openMessageCard(msg)}
                    onCopy={() => store.copyText(stripAcpActivityMarkers(msg.content), 'Summary copied')}
                  />
                </div>
              </div>
            {:else if msg.metadata?.kind === 'linear_team_question' || msg.metadata?.kind === 'linear_team_reply'}
              {@const isLinearReply = msg.metadata.kind === 'linear_team_reply'}
              {@const qaTicketId =
                (typeof msg.metadata.linear_issue_id === 'string' && msg.metadata.linear_issue_id) ||
                thread?.linear_issue_id ||
                ''}
              {@const qaTicketIdent =
                (typeof msg.metadata.linear_issue_identifier === 'string' &&
                  msg.metadata.linear_issue_identifier) ||
                thread?.linear_issue_identifier ||
                ''}
              {@const qaAuthor =
                (typeof msg.metadata.author === 'string' && msg.metadata.author) ||
                (typeof msg.metadata.response_author === 'string' && msg.metadata.response_author) ||
                'Linear teammate'}
              {@const qaMentions = resolveMentionDisplayNames(msg.metadata.mentioned_users)}
              {@const qaBody =
                (isLinearReply &&
                  ((typeof msg.metadata.reply_body === 'string' && msg.metadata.reply_body) ||
                    (typeof msg.metadata.response_body === 'string' &&
                      msg.metadata.response_body))) ||
                (!isLinearReply && typeof msg.metadata.question === 'string' && msg.metadata.question) ||
                msg.content}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="linear-qa-card" class:is-reply={isLinearReply} class:is-question={!isLinearReply}>
                  <div class="lqa-hdr">
                    <div class="lqa-hdr-left">
                      <span class="lqa-badge">
                        <Ticket size={11.5} />
                        <span>
                          {isLinearReply ? `Linear reply from ${qaAuthor}` : 'Asked team on Linear'}
                        </span>
                      </span>
                      {#if qaTicketIdent}
                        <button
                          type="button"
                          class="lqa-ticket-btn"
                          title="Preview Linear ticket"
                          onclick={() =>
                            store.openContextPreview({
                              kind: 'ticket',
                              id: qaTicketId || qaTicketIdent,
                              label: qaTicketIdent,
                              url: thread?.linear_issue_url ?? null
                            })}
                        >
                          {qaTicketIdent}
                        </button>
                      {/if}
                      {#if !isLinearReply && qaMentions.length > 0}
                        <span class="lqa-mentions">
                          {#each qaMentions as mName (mName)}
                            <span class="lqa-mention-pill">@{mName}</span>
                          {/each}
                        </span>
                      {/if}
                    </div>
                    <span class="lqa-time">{formatClockTime(msg.created_at)}</span>
                  </div>
                  <!-- svelte-ignore a11y_click_events_have_key_events -->
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <div class="lqa-body md-content selectable" onclick={handleMarkdownClick}>
                    {@html renderThreadMarkdown(qaBody, knownBotNames)}
                  </div>
                </div>
              </div>
            {:else if msg.sender_type === 'system'}
              <div class="system-row" data-msg-id={msg.id}>
                <span class="system-pill">{msg.content}</span>
              </div>
            {:else}
              {@const compact = isCompactWithPrev(idx)}
              {@const isUser = msg.sender_type === 'user'}
              {@const replySource = findReplySource(msg.reply_to_id)}
              {@const badge =
                msg.sender_type === 'bot'
                  ? getBotModelBadge(msg.sender_bot_id, msg.sender_provider)
                  : null}
              {@const msgRefs = getMessageContextRefs(msg)}
              {@const msgSkills = getMessageSkills(msg)}
              {@const renderedMsg = msg.content
                ? renderThreadMarkdownWithContextRefs(msg.content, knownBotNames, msgRefs)
                : { html: '', matchedIndices: new Set<number>() }}
              {@const isCollapsedLarge = Boolean(
                msg.content && isLargeMessage(msg.content) && !expandedMsgIds[msg.id]
              )}
              {@const chipRowRefs = isCollapsedLarge
                ? msgRefs
                : msgRefs.filter((_, refIdx) => !renderedMsg.matchedIndices.has(refIdx))}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="msg-row"
                class:is-user={isUser}
                class:compact
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  openMsgMenu(e.clientX, e.clientY, msg);
                }}
              >
                <div class="msg-col" class:is-user={isUser}>
                  {#if !isUser && !compact}
                    <div class="speaker-line">
                      {#if msg.sender_bot_id}
                        <BotAvatar
                          shape={msg.sender_shape || 'hexagon'}
                          color={msg.sender_color || '#4d9bff'}
                          size={20}
                          expression={store.happyBotId === msg.sender_bot_id ? 'happy' : 'neutral'}
                        />
                      {:else}
                        <span class="assistant-spark-badge" aria-hidden="true">
                          <Sparkles size={11.5} />
                        </span>
                      {/if}
                      <span class="speaker-name">{msg.sender_name || 'Assistant'}</span>
                      {#if badge}
                        <span class="engine-badge" data-kind={badge.kind}>
                          {badge.label}
                        </span>
                      {/if}
                      <span class="msg-time">{formatClockTime(msg.created_at)}</span>
                    </div>
                  {/if}

                  {#if msg.metadata?.kind === 'side_thread_decision' && msg.metadata?.side_thread_id}
                    <button
                      class="decision-chip"
                      onclick={() => store.openSideThread(msg.metadata!.side_thread_id)}
                      title="Reopen side thread"
                    >
                      <GitBranch size={12} />
                      <span>Decision from "{msg.metadata.side_thread_title || 'side thread'}"</span>
                    </button>
                  {/if}

                  {#if replySource}
                    <div class="reply-quote">
                      <span class="rq-bar"></span>
                      <span class="rq-author">{replySource.sender_name}:</span>
                      <span class="rq-snippet">{replySource.content || 'Attachment'}</span>
                    </div>
                  {/if}

                  {#if msgSkills.length > 0 || chipRowRefs.length > 0}
                    <div class="msg-ctx-refs" class:is-user={isUser} role="group" aria-label="Referenced skills and context">
                      {#each msgSkills as sk (sk.id || sk.name)}
                        <span class="msg-skill-chip" title={`Skill: /${sk.name}`}>
                          <BookOpen size={10} class="ref-ico" />
                          <span>/{sk.name}</span>
                        </span>
                      {/each}
                      {#each chipRowRefs as ref (`${ref.kind}:${ref.id}`)}
                        {@const ticket = ref.kind === 'ticket' ? parseTicketRefLabel(ref) : null}
                        {@const chipTooltip =
                          ticket
                            ? `${ticket.code}${ticket.title ? ` — ${ticket.title}` : ''}`
                            : ref.subtitle
                              ? `${ref.label} — ${ref.subtitle}`
                              : ref.label}
                        <button
                          type="button"
                          class="msg-ctx-chip kind-{ref.kind}"
                          title={`Preview ${chipTooltip}`}
                          onclick={() => handleContextRefClick(ref)}
                        >
                          {#if ref.kind === 'project'}
                            <Folder size={10.5} class="ref-ico" />
                            <span class="ref-name">{ref.label}</span>
                          {:else if ticket}
                            <Ticket size={10.5} class="ref-ico" />
                            <span class="ref-id">{ticket.code}</span>
                            {#if ticket.title}
                              <span class="ref-sep" aria-hidden="true">·</span>
                              <span class="ref-title">{ticket.title}</span>
                            {/if}
                          {:else if ref.kind === 'chat'}
                            <Hash size={10.5} class="ref-ico" />
                            <span class="ref-name">{ref.subtitle || ref.label}</span>
                          {:else}
                            <AtSign size={10.5} class="ref-ico" />
                            <span class="ref-name">{ref.label}</span>
                          {/if}
                        </button>
                      {/each}
                    </div>
                  {/if}

                  {#if editingMsgId === msg.id}
                    <div class="inline-edit-box">
                      <!-- svelte-ignore a11y_autofocus -->
                      <textarea
                        class="inline-edit-textarea selectable"
                        rows="3"
                        autofocus
                        bind:value={editingMsgDraft}
                        onkeydown={(e) => {
                          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                            e.preventDefault();
                            saveEditMsg(msg);
                          }
                          if (e.key === 'Escape') editingMsgId = null;
                        }}
                      ></textarea>
                      <div class="inline-edit-actions">
                        <button class="btn-ghost" onclick={() => (editingMsgId = null)}>Cancel</button>
                        <button class="btn-primary" onclick={() => saveEditMsg(msg)}>Save</button>
                      </div>
                    </div>
                  {:else if msg.metadata?.kind === 'decision_resolved'}
                    <div class="bubble-line" class:is-user={isUser}>
                      <div class="card-msg-wrap">
                        <div class="decision-resolved-card">
                          <div class="drc-head">
                            <span class="drc-icon" aria-hidden="true">
                              <CheckCircle2 size={13} />
                            </span>
                            <span class="drc-label">Resolved</span>
                            <span class="drc-title selectable">
                              {msg.metadata.decision_title || msg.metadata.title || 'Decision'}
                            </span>
                          </div>
                          {#if msg.metadata.resolution || msg.content}
                            <p class="drc-body selectable">{msg.metadata.resolution || msg.content}</p>
                          {/if}
                          {#if msg.metadata.decision_id}
                            <div class="drc-footer">
                              <button
                                type="button"
                                class="drc-btn"
                                onclick={() => openMessageCard(msg)}
                              >
                                <span>View decision</span>
                                <ChevronRight size={12} />
                              </button>
                            </div>
                          {/if}
                        </div>
                      </div>
                      <div class="hover-actions">
                        <button
                          class="tb-btn"
                          title="React"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <Smile size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Reply"
                          onclick={() => (store.threadReplyTo = msg)}
                        >
                          <Reply size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="More"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <MoreHorizontal size={14} />
                        </button>
                      </div>
                    </div>
                  {:else if msg.content && isLargeMessage(msg.content)}
                    {@const expanded = !!expandedMsgIds[msg.id]}
                    {@const openDec = msg.open_decision_count ?? 0}
                    {@const totalDec = msg.decision_count ?? 0}
                    <div class="bubble-line" class:is-user={isUser}>
                      <div class="card-msg-wrap">
                        <MessageSummaryCard
                          content={msg.content}
                          {expanded}
                          replyCount={msg.side_thread_reply_count ?? 0}
                          openDecisionCount={openDec}
                          resolvedDecisionCount={Math.max(0, totalDec - openDec)}
                          hasSideThread={Boolean(msg.side_thread_id)}
                          onOpenSideThread={() => openMessageCard(msg)}
                          onToggleExpand={() => toggleExpandMsg(msg.id)}
                        />
                        {#if expanded}
                          <!-- svelte-ignore a11y_click_events_have_key_events -->
                          <!-- svelte-ignore a11y_no_static_element_interactions -->
                          <div
                            class="bubble selectable expanded-bubble"
                            class:user-bubble={isUser}
                            class:bot-bubble={!isUser}
                            data-comment-msg-id={!isUser ? msg.id : undefined}
                            onclick={(e) => handleMessageMarkdownClick(e, msgRefs)}
                          >
                            <div class="md-content">
                              {@html renderedMsg.html}
                            </div>
                          </div>
                        {/if}
                      </div>
                      <div class="hover-actions">
                        <button
                          class="tb-btn"
                          title="React"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <Smile size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Reply"
                          onclick={() => (store.threadReplyTo = msg)}
                        >
                          <Reply size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Side thread"
                          onclick={() => store.openSideThreadForMessage(msg)}
                        >
                          <GitBranch size={14} />
                        </button>
                        {#if msg.sender_type === 'bot'}
                          <button
                            type="button"
                            class="tb-btn"
                            class:fb-active-pos={feedbackMsgId === msg.id && feedbackPolarity === 'positive'}
                            title="Good response — reinforce a lesson"
                            aria-label="Thumbs up — reinforce a lesson from this bot message"
                            aria-pressed={feedbackMsgId === msg.id && feedbackPolarity === 'positive'}
                            onclick={() => openThreadFeedback(msg, 'positive')}
                          >
                            <ThumbsUp size={13} />
                          </button>
                          <button
                            type="button"
                            class="tb-btn"
                            class:fb-active-neg={feedbackMsgId === msg.id && feedbackPolarity === 'negative'}
                            title="Needs improvement — teach a correction"
                            aria-label="Thumbs down — teach a correction from this bot message"
                            aria-pressed={feedbackMsgId === msg.id && feedbackPolarity === 'negative'}
                            onclick={() => openThreadFeedback(msg, 'negative')}
                          >
                            <ThumbsDown size={13} />
                          </button>
                          <button
                            class="tb-btn"
                            title="Regenerate"
                            disabled={isStreaming}
                            onclick={() => store.regenerateThreadMessage(msg.id)}
                          >
                            <RefreshCw size={14} />
                          </button>
                        {/if}
                        <button
                          class="tb-btn"
                          title="Edit"
                          onclick={() => startEditMsg(msg)}
                        >
                          <Pencil size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Copy"
                          onclick={() => store.copyText(msg.content, 'Message copied')}
                        >
                          <Copy size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="More"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <MoreHorizontal size={14} />
                        </button>
                      </div>
                    </div>
                  {:else if msg.content}
                    <div class="bubble-line" class:is-user={isUser}>
                      <!-- svelte-ignore a11y_click_events_have_key_events -->
                      <!-- svelte-ignore a11y_no_static_element_interactions -->
                      <div
                        class="bubble selectable"
                        class:user-bubble={isUser}
                        class:bot-bubble={!isUser}
                        data-comment-msg-id={!isUser ? msg.id : undefined}
                        onclick={(e) => handleMessageMarkdownClick(e, msgRefs)}
                      >
                        <div class="md-content">
                          {@html renderedMsg.html}
                        </div>
                      </div>
                      <div class="hover-actions">
                        <button
                          class="tb-btn"
                          title="React"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <Smile size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Reply"
                          onclick={() => (store.threadReplyTo = msg)}
                        >
                          <Reply size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Side thread"
                          onclick={() => store.openSideThreadForMessage(msg)}
                        >
                          <GitBranch size={14} />
                        </button>
                        {#if msg.sender_type === 'bot'}
                          <button
                            type="button"
                            class="tb-btn"
                            class:fb-active-pos={feedbackMsgId === msg.id && feedbackPolarity === 'positive'}
                            title="Good response — reinforce a lesson"
                            aria-label="Thumbs up — reinforce a lesson from this bot message"
                            aria-pressed={feedbackMsgId === msg.id && feedbackPolarity === 'positive'}
                            onclick={() => openThreadFeedback(msg, 'positive')}
                          >
                            <ThumbsUp size={13} />
                          </button>
                          <button
                            type="button"
                            class="tb-btn"
                            class:fb-active-neg={feedbackMsgId === msg.id && feedbackPolarity === 'negative'}
                            title="Needs improvement — teach a correction"
                            aria-label="Thumbs down — teach a correction from this bot message"
                            aria-pressed={feedbackMsgId === msg.id && feedbackPolarity === 'negative'}
                            onclick={() => openThreadFeedback(msg, 'negative')}
                          >
                            <ThumbsDown size={13} />
                          </button>
                          <button
                            class="tb-btn"
                            title="Regenerate"
                            disabled={isStreaming}
                            onclick={() => store.regenerateThreadMessage(msg.id)}
                          >
                            <RefreshCw size={14} />
                          </button>
                        {/if}
                        <button
                          class="tb-btn"
                          title="Edit"
                          onclick={() => startEditMsg(msg)}
                        >
                          <Pencil size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="Copy"
                          onclick={() => store.copyText(msg.content, 'Message copied')}
                        >
                          <Copy size={14} />
                        </button>
                        <button
                          class="tb-btn"
                          title="More"
                          onclick={(e) => {
                            e.stopPropagation();
                            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                            openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                          }}
                        >
                          <MoreHorizontal size={14} />
                        </button>
                      </div>
                    </div>
                    {#if msg.side_thread_id}
                      {@const replyCount = msg.side_thread_reply_count ?? 0}
                      <button
                        class="side-thread-pill"
                        class:active={store.activeSideThreadId === msg.side_thread_id}
                        onclick={() => store.openSideThreadForMessage(msg)}
                      >
                        <MessageSquare size={12} />
                        <span>
                          {#if replyCount > 0}
                            {replyCount} {replyCount === 1 ? 'reply' : 'replies'} in side thread · Open
                          {:else}
                            Side thread · Open
                          {/if}
                        </span>
                      </button>
                    {/if}
                  {/if}

  
                  {#if feedbackMsgId === msg.id && msg.sender_type === 'bot'}
                    <div
                      class="thread-feedback-bar"
                      role="region"
                      aria-label={feedbackPolarity === 'positive'
                        ? 'Save positive feedback lesson'
                        : 'Save correction lesson'}
                    >
                      <div class="tfb-header">
                        <label class="tfb-label" for={`tfb-input-${msg.id}`}>
                          {feedbackPolarity === 'positive'
                            ? `What should ${msg.sender_name} keep doing?`
                            : `What should ${msg.sender_name} do differently next time?`}
                        </label>
                        <div class="tfb-scope" role="group" aria-label="Lesson scope">
                          <button
                            type="button"
                            class="tfb-scope-btn"
                            class:active={feedbackScope === 'bot'}
                            aria-pressed={feedbackScope === 'bot'}
                            disabled={!msg.sender_bot_id}
                            onclick={() => (feedbackScope = 'bot')}
                          >
                            This bot
                          </button>
                          {#if thread.projects && thread.projects.length > 0}
                            <button
                              type="button"
                              class="tfb-scope-btn"
                              class:active={feedbackScope === 'project'}
                              aria-pressed={feedbackScope === 'project'}
                              title={`Scope to project: ${thread.projects[0].name}`}
                              onclick={() => (feedbackScope = 'project')}
                            >
                              This project
                            </button>
                          {/if}
                          <button
                            type="button"
                            class="tfb-scope-btn"
                            class:active={feedbackScope === 'all'}
                            aria-pressed={feedbackScope === 'all'}
                            onclick={() => (feedbackScope = 'all')}
                          >
                            All bots
                          </button>
                        </div>
                      </div>
                      <div class="tfb-row">
                        <input
                          id={`tfb-input-${msg.id}`}
                          type="text"
                          class="tfb-input selectable"
                          placeholder={feedbackPolarity === 'positive'
                            ? 'e.g., Keep handoffs crisp with exact test output'
                            : 'e.g., Verify file paths before proposing edits'}
                          bind:value={feedbackText}
                          onkeydown={(e) => {
                            if (e.key === 'Enter') {
                              e.preventDefault();
                              void submitThreadFeedback(msg);
                            } else if (e.key === 'Escape') {
                              e.preventDefault();
                              cancelThreadFeedback();
                            }
                          }}
                        />
                        <button
                          type="button"
                          class="tfb-btn ghost"
                          disabled={savingFeedback}
                          onclick={cancelThreadFeedback}
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          class="tfb-btn primary"
                          disabled={!feedbackText.trim() || savingFeedback}
                          onclick={() => void submitThreadFeedback(msg)}
                        >
                          {savingFeedback ? 'Saving…' : 'Save'}
                        </button>
                      </div>
                    </div>
                  {/if}

                  {#if msg.attachments.length > 0}
                    <div class="attachments-wrap" class:is-user={isUser}>
                      {#each msg.attachments as att (att.id)}
                        {#if att.is_image}
                          <button
                            class="img-card"
                            onclick={() => (store.lightboxAttachment = att)}
                            title={att.original_name}
                          >
                            <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} />
                          </button>
                        {:else}
                          <button
                            type="button"
                            class="file-card"
                            onclick={() => store.openAttachmentInViewer(att)}
                          >
                            <FileText size={15} />
                            <span>{att.original_name}</span>
                          </button>
                        {/if}
                      {/each}
                    </div>
                  {/if}

                  {#if (msg.artifacts?.length ?? 0) > 0}
                    <div class="artifacts-wrap" class:is-user={isUser}>
                      {#each msg.artifacts ?? [] as art (art.id)}
                        <ArtifactCard artifact={art} />
                      {/each}
                    </div>
                  {/if}

                  {#if msg.reactions.length > 0}
                    <div class="reactions-bar" class:is-user={isUser}>
                      {#each msg.reactions as r (r.emoji)}
                        <button
                          class="reaction-pill"
                          onclick={() => store.toggleThreadReaction(msg.id, r.emoji)}
                        >
                          <span>{r.emoji}</span>
                          {#if r.count > 1}
                            <span class="r-count">{r.count}</span>
                          {/if}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>
              </div>
            {/if}
          {/each}

          {#each promotedStageCards as promoted (promoted.key)}
            {#if promoted.key === 'goal' && thread.workflow}
              <div class="system-card-row">
                <GoalCard
                  threadId={thread.id}
                  workflow={thread.workflow}
                  timestamp={formatClockTime(thread.workflow.last_refined_at || thread.workflow.updated_at)}
                  openDecisionCount={openDecisionsCount}
                  streaming={isStreaming}
                  expanded={isStageCardExpanded('goal')}
                  recentlyAbsorbed={recentlyAbsorbedLayer === 'goal'}
                  onToggleExpand={() => toggleStageCard('goal')}
                  onStartGrill={openDecisionsCount > 0
                    ? () => store.openThreadDecisions(thread.id)
                    : () => store.draftThreadSpec(thread.id)}
                  onStartImplement={() => store.startImplementing(thread.id)}
                  onRefineGoal={(sec, delta) => handleProposeLayerRefinement('goal', sec, delta)}
                />
              </div>
            {:else if promoted.key === 'product' && productDecisions.length > 0}
              <div class="system-card-row">
                <DecisionStageCard
                  category="product"
                  decisions={productDecisions}
                  expanded={isStageCardExpanded('product')}
                  recentlyAbsorbed={recentlyAbsorbedLayer === 'product'}
                  highlightedSection={recentlyAbsorbedSection}
                  onToggleExpand={() => toggleStageCard('product')}
                  onOpenDecision={openDecisionFocus}
                  onResolveDecision={(id, res) => store.resolveDecision(id, res)}
                  onProposeRefinement={(sec, delta) =>
                    handleProposeLayerRefinement('product', sec, delta)}
                  onOpenAllDecisions={() => store.openThreadDecisions(thread.id)}
                />
              </div>
            {:else if promoted.key === 'technical' && technicalDecisions.length > 0}
              <div class="system-card-row">
                <DecisionStageCard
                  category="technical"
                  decisions={technicalDecisions}
                  expanded={isStageCardExpanded('technical')}
                  recentlyAbsorbed={recentlyAbsorbedLayer === 'technical'}
                  highlightedSection={recentlyAbsorbedSection}
                  onToggleExpand={() => toggleStageCard('technical')}
                  onOpenDecision={openDecisionFocus}
                  onResolveDecision={(id, res) => store.resolveDecision(id, res)}
                  onProposeRefinement={(sec, delta) =>
                    handleProposeLayerRefinement('technical', sec, delta)}
                  onOpenAllDecisions={() => store.openThreadDecisions(thread.id)}
                />
              </div>
            {/if}
          {/each}

          {#each openRefinements as refDec (refDec.id)}
            <div class="system-card-row">
              <GranularRefinementCard
                decision={refDec}
                merging={!!mergingRefinementIds[refDec.id]}
                onApply={handleApplyGranularRefinement}
                onDiscuss={openDecisionFocus}
                onDismiss={handleDismissRefinement}
              />
            </div>
          {/each}

          {#if openDecisionsCount === 0 && thread.workflow?.stage === 'done'}
            <div class="system-card-row">
              <button
                type="button"
                class="blocker-callout"
                onclick={() => store.openThreadPrGuide(thread.id)}
              >
                <div class="bc-left">
                  <span class="bc-badge">
                    <span class="pr-ready-dot" aria-hidden="true"></span>
                    <span>Implementation done</span>
                  </span>
                  <span class="bc-preview">Review functionality added in Guide</span>
                </div>
                <span class="bc-cta">
                  <span>Open Guide</span>
                  <ChevronRight size={13} />
                </span>
              </button>
            </div>
          {/if}

          {#if thread.workflow?.swarm_suggestion?.recommended && !thread.workflow.swarm_suggestion.dismissed && !thread.workflow.swarm_suggestion.accepted && (thread.workflow.swarm_suggestion.tracks?.length ?? 0) >= 2 && (!isStageCardExpanded('goal') || (!goalIsPromoted && !visibleMessages.some((m) => m.metadata?.kind === 'goal_card')))}
            <div class="system-card-row">
              <div class="standalone-swarm-wrap">
                <SwarmSuggestionCard
                  threadId={thread.id}
                  suggestion={thread.workflow.swarm_suggestion}
                  busy={isStreaming}
                />
              </div>
            </div>
          {/if}

          {#if isStreaming || workingBots.length > 0}
            <div class="system-card-row">
              <div
                class="live-typing-row"
                role="status"
                aria-live="polite"
              >
                <div class="ltr-left">
                  <span class="ltr-status-dot" aria-hidden="true"></span>
                  {#if workingBots.length > 1}
                    <span class="ltr-names">{workingBots.length} agents working</span>
                    <div class="ltr-bots">
                      {#each workingBots as wb, i (wb.id)}
                        {#if i > 0}
                          <span class="ltr-sep" aria-hidden="true">·</span>
                        {/if}
                        <span
                          class="ltr-bot-item"
                          title={wb.activity ? `${wb.name}: ${wb.activity}` : `${wb.name} is working`}
                        >
                          <span class="ltr-avatar" aria-hidden="true">
                            <BotAvatar shape={wb.shape} color={wb.color} size={16} animate="think" />
                          </span>
                          <span class="ltr-bot-name">{wb.name}</span>
                          {#if wb.activity}
                            <span class="ltr-bot-activity">{wb.activity}</span>
                          {/if}
                        </span>
                      {/each}
                    </div>
                  {:else if workingBots.length === 1}
                    {@const wb = workingBots[0]}
                    <span class="ltr-avatar" aria-hidden="true">
                      {#if wb.bot_id && wb.bot_id !== 'harness-assistant'}
                        <BotAvatar shape={wb.shape} color={wb.color} size={16} animate="think" />
                      {:else}
                        <span class="assistant-spark-badge sm">
                          <Sparkles size={10} />
                        </span>
                      {/if}
                    </span>
                    <span class="ltr-names">{wb.name || 'Assistant'}</span>
                    <span
                      class="ltr-activity"
                      title={wb.activity || `${wb.name || 'Assistant'} is working`}
                    >{wb.activity || 'Working…'}</span>
                  {:else}
                    <span class="ltr-avatar" aria-hidden="true">
                      <span class="assistant-spark-badge sm">
                        <Sparkles size={10} />
                      </span>
                    </span>
                    <span class="ltr-names">Assistant</span>
                    <span class="ltr-activity">Working…</span>
                  {/if}
                </div>

                <span class="ltr-right" aria-hidden="true">
                  <TypingDots size={3.5} color="var(--text-muted)" />
                </span>
              </div>
            </div>
          {/if}
        </div>
      </div>

      {#if !isNearBottom && visibleMessages.length > 0}
        <button
          class="scroll-bottom-btn"
          onclick={() => scrollToBottom(true)}
          title="Scroll to bottom"
          aria-label="Scroll to bottom"
        >
          <ArrowDown size={15} />
          <span>Scroll to bottom</span>
        </button>
      {/if}

      <!-- Bottom Thread Composer -->
      <ThreadComposer />
    </div>

    <!-- Right-Hand Thread Tasks Rail (Wide Viewports when no competing right pane is open) -->
    {#if showTasksInRightRail}
      <aside class="thread-tasks-rail" aria-label="Thread tasks">
        {#key thread.id}
          <ThreadTasksCard
            tasks={threadTasks}
            layout="rail"
            onSelectTask={handleSelectThreadTask}
          />
        {/key}
      </aside>
    {/if}

    <!-- Legacy Side Thread / Decision Sub-Chat Split Pane -->
    {#if store.threadSubView === 'chat' && (store.activeSideThread || store.activeDecisionThread)}
      <SideThreadPane />
    {/if}

    <!-- Slide-in Thread Info Right Drawer -->
    {#if store.threadInfoOpen}
      <aside class="info-drawer">
        <div class="drawer-head">
          <div class="drawer-title">Thread Info</div>
          <button
            class="drawer-close"
            onclick={() => (store.threadInfoOpen = false)}
            aria-label="Close thread info"
          >
            <X size={16} />
          </button>
        </div>

        <div class="drawer-body">
          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Channel & Title</span>
              {#if !editingTitle}
                <button class="edit-link" onclick={() => { titleDraft = thread.title; editingTitle = true; }}>Edit</button>
              {/if}
            </div>
            <div class="info-slug">#{thread.slug}</div>
            {#if editingTitle}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="title-input selectable"
                autofocus
                bind:value={titleDraft}
                placeholder="Thread title..."
                onkeydown={(e) => {
                  if (e.key === 'Enter') saveTitle();
                  if (e.key === 'Escape') {
                    titleDraft = thread.title;
                    editingTitle = false;
                  }
                }}
              />
              <div class="topic-actions">
                <button class="btn-ghost" onclick={() => { titleDraft = thread.title; editingTitle = false; }}>
                  Cancel
                </button>
                <button class="btn-primary" onclick={saveTitle}>Save</button>
              </div>
            {:else}
              <div class="info-title">{thread.title}</div>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Topic / Goal</span>
              {#if !editingTopic}
                <button class="edit-link" onclick={() => (editingTopic = true)}>Edit</button>
              {/if}
            </div>
            {#if editingTopic}
              <textarea
                class="topic-input selectable"
                rows="3"
                bind:value={topicDraft}
                placeholder="Describe what this thread is trying to accomplish..."
              ></textarea>
              <div class="topic-actions">
                <button class="btn-ghost" onclick={() => { topicDraft = thread.topic; editingTopic = false; }}>
                  Cancel
                </button>
                <button class="btn-primary" onclick={saveTopic}>Save</button>
              </div>
            {:else}
              <p class="info-topic">
                {thread.topic || 'No topic set yet.'}
              </p>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label">Status</div>
            <div class="status-segmented" role="group" aria-label="Thread status">
              <button
                class="seg-btn"
                class:active={thread.status === 'active'}
                onclick={() => setThreadStatus('active')}
              >
                <CircleDot size={13} />
                <span>Active</span>
              </button>
              <button
                class="seg-btn"
                class:active={thread.status === 'resolved'}
                onclick={() => setThreadStatus('resolved')}
              >
                <CheckCircle2 size={13} />
                <span>Resolved</span>
              </button>
              <button
                class="seg-btn"
                class:active={thread.status === 'archived'}
                onclick={() => setThreadStatus('archived')}
              >
                <Archive size={13} />
                <span>Archived</span>
              </button>
            </div>
          </div>

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Projects ({thread.projects?.length ?? 0})</span>
              <div class="info-label-actions">
                <button
                  type="button"
                  class="edit-link"
                  onclick={() =>
                    store.openThreadPrGuide(
                      thread.id,
                      thread.projects?.[0]?.path ?? thread.acp_working_dir ?? null
                    )}
                  title="Open Guide for this project"
                >
                  Guide
                </button>
                <button type="button" class="edit-link" onclick={() => store.openCreateProject()}>
                  New
                </button>
              </div>
            </div>
            {#if (thread.projects?.length ?? 0) > 0}
              <div class="drawer-roster">
                {#each thread.projects ?? [] as proj, pIdx (proj.id)}
                  <div class="roster-row">
                    <span class="proj-drawer-ico" style:color={proj.color}><Folder size={16} /></span>
                    <div class="roster-meta">
                      <span class="roster-name">
                        {proj.name}
                        {#if pIdx === 0}
                          <span class="lead-tag">Primary</span>
                        {/if}
                      </span>
                      <span class="roster-sub" title={proj.path}>
                        {proj.path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')}
                      </span>
                    </div>
                    <button
                      class="pop-icon-btn danger"
                      title="Remove project from thread"
                      onclick={() => store.removeThreadProject(thread.id, proj.id)}
                    >
                      <X size={13} />
                    </button>
                  </div>
                {/each}
              </div>
            {:else}
              <p class="info-topic">No project folders attached yet.</p>
            {/if}

            {#if attachableProjects.length > 0}
              <div class="invite-wrap">
                <div class="invite-lbl">Add project</div>
                <div class="invite-chips">
                  {#each attachableProjects as proj (proj.id)}
                    <button
                      class="invite-chip"
                      title={proj.path}
                      onclick={() => store.addThreadProject(thread.id, proj.id)}
                    >
                      <span style:color={proj.color} style="display:inline-flex"><Folder size={12} /></span>
                      <span>{proj.name}</span>
                      <Plus size={12} />
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          {#if wtBranch}
            <div class="info-section">
              <div class="info-label-row">
                <span class="info-label">Worktree</span>
                <button
                  type="button"
                  class="wt-refresh-btn"
                  disabled={worktreeLoading || wtBusy}
                  onclick={() => void loadWorktreeStatus(thread.id)}
                  title="Refresh worktree status"
                  aria-label="Refresh worktree status"
                >
                  <RefreshCw
                    size={11.5}
                    class={worktreeLoading ? 'tp-spin' : ''}
                    aria-hidden="true"
                  />
                </button>
              </div>

              <div class="wt-card" role="region" aria-label="Isolated git worktree">
                <div class="wt-branch-row">
                  <span class="wt-branch-ico" aria-hidden="true">
                    <GitBranch size={13} />
                  </span>
                  <code class="wt-branch-code selectable" title={wtBranch}>{wtBranch}</code>
                </div>

                {#if wtDisplayPath}
                  <button
                    type="button"
                    class="wt-path-btn"
                    onclick={() => store.copyText(wtCopyPath, 'Worktree path copied')}
                    title={`Click to copy worktree path: ${wtCopyPath}`}
                    aria-label={`Copy worktree path ${wtDisplayPath}`}
                  >
                    <code class="wt-path-code">{wtDisplayPath}</code>
                    <Copy size={11.5} aria-hidden="true" />
                  </button>
                {/if}

                <div class="wt-stats" role="status" aria-live="polite">
                  {#if worktreeLoading && !worktreeStatus}
                    <span class="wt-stat-muted">Checking worktree status…</span>
                  {:else}
                    <span class="wt-stat-item">
                      {wtAhead} {wtAhead === 1 ? 'commit' : 'commits'} ahead of {wtBaseBranch}
                    </span>
                    <span class="wt-stat-sep" aria-hidden="true">·</span>
                    <span class="wt-stat-item" class:is-dirty={wtDirty > 0}>
                      {wtDirty} uncommitted {wtDirty === 1 ? 'file' : 'files'}
                    </span>
                  {/if}
                </div>

                <div class="wt-actions">
                  <button
                    type="button"
                    class="wt-merge-btn"
                    disabled={wtMergeDisabled}
                    onclick={() => void handleMergeWorktree()}
                    title={wtMergeTooltip}
                  >
                    <GitMerge size={13} aria-hidden="true" />
                    <span>
                      {worktreeMerging ? `Merging to ${wtBaseBranch}…` : `Merge to ${wtBaseBranch}`}
                    </span>
                  </button>

                  <button
                    type="button"
                    class="wt-remove-btn"
                    disabled={wtBusy}
                    onclick={() => void handleRemoveWorktree(false)}
                    title="Remove this thread's isolated worktree"
                  >
                    <Trash2 size={12.5} aria-hidden="true" />
                    <span>{worktreeRemoving ? 'Removing…' : 'Remove worktree'}</span>
                  </button>
                </div>

                {#if worktreeForceConfirm}
                  <div class="wt-force-bar" role="alert">
                    <span class="wt-force-text">
                      Worktree has uncommitted or unmerged changes. Force remove?
                    </span>
                    <div class="wt-force-btns">
                      <button
                        type="button"
                        class="wt-force-cancel"
                        disabled={wtBusy}
                        onclick={() => (worktreeForceConfirm = false)}
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        class="wt-force-confirm"
                        disabled={wtBusy}
                        onclick={() => void handleRemoveWorktree(true)}
                      >
                        Force remove
                      </button>
                    </div>
                  </div>
                {/if}
              </div>
            </div>
          {/if}

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Artifacts ({store.artifacts.length})</span>
              <button
                type="button"
                class="edit-link"
                onclick={() => {
                  store.setViewerMode('files');
                  store.viewerOpen = true;
                }}
              >
                Browse Files
              </button>
            </div>
            {#if store.artifacts.length > 0}
              <div class="drawer-roster">
                {#each store.artifacts as art (art.id)}
                  <button
                    type="button"
                    class="roster-row artifact-drawer-row"
                    onclick={() => store.openArtifactInViewer(art)}
                  >
                    <span class="proj-drawer-ico">
                      {#if art.kind === 'website'}
                        <Globe size={15} />
                      {:else}
                        <FileText size={15} />
                      {/if}
                    </span>
                    <div class="roster-meta">
                      <span class="roster-name">{art.title}</span>
                      <span class="roster-sub">{art.kind}</span>
                    </div>
                  </button>
                {/each}
              </div>
            {:else}
              <p class="info-topic">No artifacts yet. Open the Viewer to preview websites, specs, or workspace files.</p>
            {/if}
          </div>

          <div class="info-section actions-sec">
            <button
              class="drawer-action-btn primary"
              disabled={store.summarizingThread}
              onclick={() => store.summarizeActiveThread()}
            >
              <Sparkles size={15} />
              <span>
                {store.summarizingThread ? 'Summarizing thread…' : 'Summarize thread'}
              </span>
            </button>
          </div>
        </div>
      </aside>
    {/if}
  {:else}
    <div class="empty-thread">
      <p>Select a thread from the sidebar or start a new one.</p>
    </div>
  {/if}
</section>

<!-- Thread Message Context Menu -->
{#if msgMenu}
  {@const m = msgMenu.msg}
  <div
    class="msg-context"
    role="menu"
    tabindex="-1"
    style:left="{msgMenu.x}px"
    style:top="{msgMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === 'Escape' && (msgMenu = null)}
  >
    <div class="emoji-row">
      {#each quickEmojis as em (em)}
        <button
          class="emoji-btn"
          onclick={() => {
            const target = m;
            msgMenu = null;
            store.toggleThreadReaction(target.id, em);
          }}
        >
          {em}
        </button>
      {/each}
    </div>
    <div class="ctx-div"></div>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.threadReplyTo = target;
      }}
    >
      <Reply size={14} />
      <span>Reply</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.openSideThreadForMessage(target);
      }}
    >
      <GitBranch size={14} />
      <span>{m.side_thread_id ? 'Open side thread' : 'Start side thread'}</span>
    </button>
    {#if m.sender_type === 'bot'}
      <button
        class="ctx-item"
        disabled={isStreaming}
        onclick={() => {
          const target = m;
          msgMenu = null;
          store.regenerateThreadMessage(target.id);
        }}
      >
        <RefreshCw size={14} />
        <span>Regenerate</span>
      </button>
    {/if}
    <button
      class="ctx-item"
      onclick={() => startEditMsg(m)}
    >
      <Pencil size={14} />
      <span>Edit</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.copyText(target.content, 'Message copied');
      }}
    >
      <Copy size={14} />
      <span>Copy text</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.copyText(target.request_id, 'Request ID copied');
      }}
    >
      <Copy size={14} />
      <span>Copy request ID</span>
    </button>
    <div class="ctx-div"></div>
    <button
      class="ctx-item danger"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.deleteThreadMessage(target.id);
      }}
    >
      <Trash2 size={14} />
      <span>Delete</span>
    </button>
  </div>
{/if}

<style>
  .thread-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    background: var(--bg-chat);
    overflow: hidden;
  }

  .thread-main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    position: relative;
  }

  .drop-overlay {
    position: absolute;
    inset: 12px;
    border-radius: 18px;
    background: rgba(18, 18, 22, 0.78);
    backdrop-filter: blur(6px);
    border: 2px dashed rgba(77, 155, 255, 0.7);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 60;
    pointer-events: none;
  }

  .drop-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: #ffffff;
    font-size: 15px;
    font-weight: 600;
  }

  .thread-header {
    height: 56px;
    padding: 10px 14px 10px 16px;
    background: linear-gradient(to bottom, var(--bg-chat) 65%, transparent 100%);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: nowrap;
    gap: 10px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .header-left {
    flex: 1 1 0;
    min-width: 110px;
    overflow: hidden;
    display: flex;
    align-items: center;
    -webkit-app-region: no-drag;
  }

  .slug-row {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    overflow: hidden;
  }

  .hash-badge {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .thread-slug {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .thread-title-sep {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .thread-title {
    font-size: 13px;
    color: var(--text-secondary);
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .header-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    flex-wrap: nowrap;
    gap: 6px;
    flex-shrink: 0;
    -webkit-app-region: no-drag;
  }

  :global(.tp-spin) {
    animation: tp-spin-anim 0.85s linear infinite;
  }

  @keyframes tp-spin-anim {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .part-anchor,
  .more-anchor {
    position: relative;
  }

  .participants-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 36px;
    padding: 0 11px 0 7px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .participants-btn:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
  }

  .avatar-stack {
    display: flex;
    align-items: center;
  }

  .stack-item {
    display: inline-flex;
    margin-left: -6px;
  }

  .stack-item:first-child {
    margin-left: 0;
  }

  .part-count {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .participants-popover {
    position: fixed;
    width: 270px;
    max-width: calc(100vw - 16px);
    max-height: min(440px, calc(100vh - 80px));
    overflow-y: auto;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 14px;
    padding: 10px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.65);
    z-index: 95;
    animation: fade-in 0.1s ease-out;
  }

  .pop-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    padding: 2px 4px 8px;
  }

  .pop-subtitle {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
    padding: 2px 4px 6px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .pop-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pop-row,
  .pop-add-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 7px;
    border-radius: 9px;
    width: 100%;
    text-align: left;
  }

  .pop-add-row:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .pop-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .pop-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .lead-tag {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(246, 148, 18, 0.18);
    color: #ffbd59;
  }

  .pop-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .pop-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .pop-icon-btn.danger:hover {
    background: rgba(240, 77, 88, 0.16);
    color: #f04d58;
  }

  .add-plus {
    margin-left: auto;
    color: #7cc0ff;
    display: flex;
  }

  .pop-team-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .pop-team-rem,
  .chip-rem {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 500;
  }

  .pop-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 8px 2px;
  }

  .hdr-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .hdr-btn:hover:not(:disabled) {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
    color: var(--text-strong);
  }

  .hdr-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .hdr-icon-btn {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .hdr-icon-btn:hover,
  .hdr-icon-btn.active {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
    color: var(--text-strong);
  }

  :global(:root[data-theme='light']) .slug-row-btn,
  :global(:root[data-theme='light']) .participants-btn,
  :global(:root[data-theme='light']) .hdr-btn,
  :global(:root[data-theme='light']) .hdr-icon-btn {
    background: rgba(255, 255, 255, 0.88);
    border-color: rgba(15, 23, 42, 0.1);
    color: var(--text-primary);
  }

  :global(:root[data-theme='light']) .slug-row-btn:hover,
  :global(:root[data-theme='light']) .participants-btn:hover,
  :global(:root[data-theme='light']) .hdr-btn:hover:not(:disabled),
  :global(:root[data-theme='light']) .hdr-icon-btn:hover,
  :global(:root[data-theme='light']) .hdr-icon-btn.active {
    background: rgba(244, 245, 247, 0.96);
    border-color: rgba(15, 23, 42, 0.18);
    color: var(--text-strong);
  }

  :global(:root[data-theme='light']) .hash-badge {
    background: rgba(15, 23, 42, 0.07);
  }

  .thread-tasks-dock {
    padding: 8px 20px 4px;
    flex-shrink: 0;
  }

  .thread-tasks-dock-inner {
    max-width: 780px;
    margin: 0 auto;
    width: 100%;
  }

  .thread-tasks-rail {
    width: 320px;
    flex-shrink: 0;
    height: 100%;
    background: var(--bg-chat);
    border-left: 1px solid var(--border-subtle);
    padding: 14px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }

  @media (max-width: 1120px) {
    .thread-tasks-rail {
      display: none;
    }
  }

  .thread-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 14px 20px 14px;
  }

  .thread-stream {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .empty-thread {
    padding: 64px 24px;
    text-align: center;
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .empty-hash {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.06);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
    margin-bottom: 4px;
  }

  .empty-thread h3 {
    margin: 0;
    font-size: 17px;
    color: var(--text-strong);
  }

  .empty-thread p {
    margin: 0;
    max-width: 420px;
    font-size: 13.5px;
  }

  .day-divider {
    text-align: center;
    margin: 14px 0 14px;
  }

  .day-divider span {
    font-size: 11.5px;
    color: var(--text-secondary);
    font-weight: 400;
  }

  .system-row {
    display: flex;
    justify-content: center;
    margin: 8px 0;
  }

  .system-pill {
    font-size: 12px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.06);
    padding: 3px 12px;
    border-radius: 999px;
  }

  .msg-row {
    display: flex;
    justify-content: flex-start;
    margin-bottom: 10px;
    border-radius: 14px;
    transition: background 0.3s ease, box-shadow 0.3s ease;
  }

  .msg-row.compact {
    margin-top: -4px;
  }

  .msg-row.is-user {
    justify-content: flex-end;
  }

  .msg-row.msg-highlight {
    background: rgba(24, 132, 252, 0.14);
    box-shadow: 0 0 0 2px rgba(24, 132, 252, 0.4);
    padding: 4px 6px;
    margin: -4px -6px 6px;
  }

  .msg-col {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    max-width: 82%;
    min-width: 0;
  }

  .msg-col.is-user {
    align-items: flex-end;
  }

  .speaker-line {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 0 5px 4px;
    flex-wrap: wrap;
  }

  .speaker-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .engine-badge {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.07);
    color: #c4c4cc;
    white-space: nowrap;
  }

  .engine-badge[data-kind='agy'] {
    background: rgba(24, 132, 252, 0.16);
    color: #7cc0ff;
  }

  .engine-badge[data-kind='claude'] {
    background: rgba(217, 119, 87, 0.18);
    color: #f4b9a3;
  }

  .msg-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .bubble-line {
    position: relative;
    display: flex;
    align-items: center;
    max-width: 100%;
  }

  .bubble-line.is-user {
    flex-direction: row-reverse;
  }

  .bubble {
    padding: 11px 16px;
    border-radius: 18px;
    font-size: 14.5px;
    line-height: 1.48;
    overflow-wrap: break-word;
    word-break: normal;
    max-width: 100%;
  }

  .bot-bubble {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    border-radius: 20px;
    padding: 9px 15px;
  }

  .user-bubble :global(.md-content) {
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content a) {
    color: var(--accent-color);
    text-decoration: underline;
  }

  .user-bubble :global(.md-content a.md-file-link) {
    text-decoration: none;
  }

  .user-bubble :global(.md-content a.md-file-link:hover) {
    text-decoration: underline;
  }

  :global(.md-content a.md-file-link) {
    display: inline;
    font-family: var(--font-mono);
    font-size: 0.89em;
    font-weight: 500;
    color: var(--accent-color);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    padding: 1px 6px;
    border-radius: 5px;
    text-decoration: none;
    cursor: pointer;
    transition: background-color 0.12s ease, border-color 0.12s ease;
  }

  :global(.md-content a.md-file-link:hover) {
    text-decoration: underline;
    text-underline-offset: 2px;
    background: rgba(77, 155, 255, 0.24);
  }

  :global(.md-content a.md-file-link:focus-visible) {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  :global(.md-content a.md-file-link code) {
    background: transparent;
    padding: 0;
    color: inherit;
    font-size: inherit;
  }

  :global(:root[data-theme='light'] .md-content a.md-file-link) {
    color: #1676e3;
    background: rgba(22, 118, 227, 0.09);
    border-color: rgba(22, 118, 227, 0.24);
  }

  :global(:root[data-theme='light'] .md-content a.md-file-link:hover) {
    background: rgba(22, 118, 227, 0.16);
  }

  .user-bubble :global(.md-content code) {
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content .mention-pill) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .expanded-bubble {
    margin-top: 8px;
  }

  .reply-quote {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    margin-bottom: 4px;
    padding: 3px 8px;
    max-width: 360px;
  }

  .rq-bar {
    width: 2px;
    height: 14px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.25);
    flex-shrink: 0;
  }

  .rq-author {
    font-weight: 600;
    color: #c4c4cc;
    flex-shrink: 0;
  }

  .rq-snippet {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .attachments-wrap {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attachments-wrap.is-user {
    align-items: flex-end;
  }

  .img-card {
    border-radius: 14px;
    overflow: hidden;
    max-width: 340px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    display: block;
    transition: transform 0.15s ease;
  }

  .img-card:hover {
    transform: scale(1.01);
  }

  .img-card img {
    display: block;
    width: 100%;
    height: auto;
    max-height: 240px;
    object-fit: cover;
  }

  .file-card {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: 12px;
    background: #1f1f21;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    text-decoration: none;
    font-size: 13px;
  }

  .reactions-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }

  .reactions-bar.is-user {
    justify-content: flex-end;
  }

  .reaction-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 999px;
    background: #232325;
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 13px;
  }

  .reaction-pill:hover {
    background: #2c2c32;
  }

  .r-count {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .hover-actions {
    position: absolute;
    top: -14px;
    right: 8px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px 5px;
    border-radius: 999px;
    background: rgba(29, 29, 31, 0.95);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.12s ease;
    z-index: 12;
  }

  .bubble-line.is-user .hover-actions {
    right: auto;
    left: 8px;
  }

  :global(:root[data-theme='light']) .hover-actions {
    background: rgba(255, 255, 255, 0.96);
    border-color: rgba(15, 23, 42, 0.12);
    box-shadow: 0 6px 18px rgba(15, 23, 42, 0.12);
  }

  .msg-row:hover .hover-actions,
  .bubble-line:focus-within .hover-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .tb-btn {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .tb-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  /* Thread Info Right Drawer */
  .info-drawer {
    width: 312px;
    min-width: 312px;
    height: 100%;
    background: var(--bg-chat);
    border-left: 1px solid var(--border-sidebar);
    display: flex;
    flex-direction: column;
    animation: fade-in 0.12s ease-out;
  }

  .drawer-head {
    height: 56px;
    padding: 0 14px 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .drawer-title {
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .drawer-close {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .drawer-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .drawer-body {
    flex: 1;
    overflow-y: auto;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .info-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .info-label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .info-label-actions {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }

  .info-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .edit-link {
    font-size: 12px;
    color: #7cc0ff;
  }

  .edit-link:hover {
    text-decoration: underline;
  }

  .info-slug {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .info-title {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .info-topic {
    margin: 0;
    font-size: 13px;
    color: #d4d4d8;
    line-height: 1.45;
  }

  .topic-input {
    width: 100%;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13px;
    color: #ffffff;
    resize: vertical;
    outline: none;
  }

  .topic-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.06);
  }

  .btn-primary {
    padding: 5px 12px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: #4d9bff;
    color: #0b0b0c;
  }

  .title-input {
    width: 100%;
    height: 34px;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 9px;
    padding: 0 10px;
    font-size: 13px;
    color: #ffffff;
    outline: none;
  }

  .status-segmented {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 5px;
  }

  .seg-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    height: 32px;
    padding: 0 6px;
    border-radius: 8px;
    font-size: 11.5px;
    font-weight: 500;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .seg-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    color: var(--text-strong);
  }

  .seg-btn.active {
    background: rgba(24, 132, 252, 0.18);
    border-color: rgba(24, 132, 252, 0.42);
    color: #7cc0ff;
  }

  .more-dropdown {
    position: fixed;
    width: 248px;
    max-width: calc(100vw - 16px);
    max-height: min(460px, calc(100vh - 80px));
    overflow-y: auto;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.42);
    z-index: 95;
    animation: fade-in 0.1s ease-out;
  }

  .more-sec-lbl {
    font-size: 10.5px;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
    padding: 5px 8px 4px;
  }

  .more-status-row {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 4px;
    padding: 2px 4px 4px;
  }

  .more-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 5px 4px;
  }

  .more-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 9px;
    font-size: 13px;
    color: var(--text-primary);
    text-align: left;
    transition: background 0.1s ease;
  }

  .more-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .more-item:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  .more-badge {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
  }

  .more-proj-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status-opt {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    padding: 6px 4px;
    border-radius: 999px;
    font-size: 11.5px;
    color: var(--text-secondary);
    transition: background 0.1s ease, color 0.1s ease;
  }

  .status-opt:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .status-opt.selected {
    background: var(--accent-soft);
    color: var(--accent-color);
    font-weight: 600;
  }

  .inline-edit-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 4px;
  }

  .inline-edit-textarea {
    width: 100%;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13.5px;
    line-height: 1.45;
    color: #ffffff;
    resize: vertical;
    outline: none;
  }

  .inline-edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .stop-stream-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 9px;
    border-radius: 999px;
    background: rgba(240, 77, 88, 0.16);
    border: 1px solid rgba(240, 77, 88, 0.34);
    color: #ff6b75;
    font-size: 11.5px;
    font-weight: 500;
    margin-left: 6px;
    transition: background 0.12s ease;
  }

  .stop-stream-pill:hover {
    background: rgba(240, 77, 88, 0.26);
    color: #ff8a92;
  }

  .scroll-bottom-btn {
    position: absolute;
    bottom: 92px;
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 13px;
    border-radius: 999px;
    background: rgba(31, 31, 35, 0.94);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: #f4f4f5;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
    z-index: 20;
    transition: background 0.12s ease, transform 0.12s ease;
  }

  .scroll-bottom-btn:hover {
    background: rgba(45, 45, 50, 0.98);
    transform: translateX(-50%) translateY(-1px);
  }

  .ctx-item.danger {
    color: #f04d58;
  }

  .ctx-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .drawer-roster {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .roster-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 5px 6px;
    border-radius: 9px;
    background: rgba(255, 255, 255, 0.03);
  }

  .roster-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .roster-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .roster-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .invite-wrap {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .invite-lbl {
    font-size: 11px;
    color: var(--text-muted);
  }

  .invite-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .invite-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 12px;
    color: var(--text-primary);
  }

  .invite-chip:hover {
    background: rgba(255, 255, 255, 0.1);
  }

  .actions-sec {
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid rgba(255, 255, 255, 0.07);
  }

  .drawer-action-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border-radius: 10px;
    font-size: 13px;
    font-weight: 500;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: var(--text-primary);
    text-align: left;
  }

  .drawer-action-btn:hover:not(:disabled) {
    background: #27272c;
    color: #fff;
  }

  .drawer-action-btn.primary {
    background: rgba(246, 148, 18, 0.14);
    border-color: rgba(246, 148, 18, 0.28);
    color: #ffbd59;
  }

  .drawer-action-btn.primary:hover:not(:disabled) {
    background: rgba(246, 148, 18, 0.22);
  }

  /* Context menu */
  .msg-context {
    position: fixed;
    width: 218px;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.6);
    z-index: 250;
    animation: fade-in 0.1s ease-out;
  }

  .emoji-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 6px;
  }

  .emoji-btn {
    width: 32px;
    height: 32px;
    border-radius: 8px;
    font-size: 17px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .emoji-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    transform: scale(1.12);
  }

  .ctx-div {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 5px 4px;
  }

  .ctx-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 8px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .ctx-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  /* Side Threads Header & Popover */
  .slug-row-btn {
    height: 36px;
    padding: 0 12px 0 8px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    cursor: pointer;
    text-align: left;
    width: fit-content;
    max-width: 100%;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .slug-row-btn:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
  }

  .slug-row-btn :global(.slug-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
    opacity: 0.7;
  }

  .side-threads-popover {
    position: fixed;
    width: 320px;
    max-width: calc(100vw - 16px);
    max-height: min(460px, calc(100vh - 80px));
    overflow-y: auto;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 10px;
    box-shadow: 0 18px 46px rgba(0, 0, 0, 0.32);
    z-index: 95;
    display: flex;
    flex-direction: column;
    gap: 8px;
    animation: fade-in 0.1s ease-out;
  }

  .st-pop-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .st-pop-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .st-new-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
  }

  .st-new-btn:hover {
    filter: brightness(1.08);
  }

  .st-create-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-radius: 10px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
  }

  .st-input {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 7px;
    padding: 6px 9px;
    font-size: 12.5px;
    color: var(--text-strong);
    outline: none;
  }

  .st-input:focus {
    border-color: var(--accent-color);
  }

  .st-form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .st-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 12px 6px;
    text-align: center;
    line-height: 1.45;
  }

  .st-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 260px;
    overflow-y: auto;
  }

  .st-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 9px;
    border-radius: 9px;
    text-align: left;
    color: var(--text-primary);
  }

  .st-row:hover {
    background: var(--bg-surface-hover);
  }

  .st-row.active {
    background: var(--accent-soft);
    color: var(--text-strong);
  }

  .st-row-body {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .st-row-title {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .st-row-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .st-row-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
    padding: 2px 7px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  /* Decision Chip */
  .decision-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 2px 0 6px;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(16, 185, 129, 0.13);
    border: 1px solid rgba(16, 185, 129, 0.3);
    color: #34d399;
    font-size: 11.5px;
    font-weight: 600;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  :global(:root[data-theme="light"]) .decision-chip {
    color: #047857;
  }

  .decision-chip:hover {
    background: rgba(16, 185, 129, 0.22);
    border-color: rgba(16, 185, 129, 0.45);
  }

  /* Decisions Header Dot & Inline Notice */
  .dec-hdr-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  .dec-pill-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 600;
  }

  .card-msg-wrap {
    margin-top: 4px;
  }

  .system-card-row {
    padding: 4px 0;
  }

  /* Flat Inline Resolved Decision Note */
  .decision-resolved-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 2px 6px 12px;
    border-left: 2px solid var(--border-medium);
    background: transparent;
    color: var(--text-primary);
  }

  .drc-head {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .drc-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .drc-label {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .drc-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .drc-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .drc-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 2px;
  }

  .drc-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .drc-btn:hover {
    color: var(--text-strong);
  }

  /* Short Message Side Thread Pill */
  .side-thread-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .side-thread-pill:hover,
  .side-thread-pill.active {
    border-color: var(--accent-color);
    filter: brightness(1.06);
  }

  .live-typing-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .ltr-left {
    min-width: 0;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ltr-status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #3b82f6;
    flex-shrink: 0;
    animation: working-pulse 1.3s ease-in-out infinite;
  }

  .ltr-avatar {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .ltr-bots {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    overflow: hidden;
  }

  .ltr-bot-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    flex-shrink: 1;
  }

  .ltr-sep {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .ltr-bot-name {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ltr-bot-activity {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .ltr-names {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ltr-activity {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .ltr-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .working-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #f59e0b;
    flex-shrink: 0;
    animation: working-pulse 1.3s ease-in-out infinite;
  }

  .working-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: 5px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
    vertical-align: middle;
  }

  .participants-btn.has-working {
    border-color: rgba(245, 158, 11, 0.42);
  }

  .stack-item.is-working {
    position: relative;
    border-radius: 50%;
    box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.72);
    z-index: 2;
  }

  @keyframes working-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.78);
    }
  }

  .proj-drawer-ico {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .viewer-hdr-badge {
    font-size: 11px;
    font-weight: 700;
    padding: 0 5px;
    min-width: 17px;
    height: 17px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .artifacts-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
    align-items: flex-start;
  }

  .artifacts-wrap.is-user {
    align-items: flex-end;
  }

  .artifact-drawer-row {
    width: 100%;
    text-align: left;
    cursor: pointer;
    border-radius: 8px;
    padding: 6px 8px;
  }

  .artifact-drawer-row:hover {
    background: var(--bg-surface-hover);
  }

  .workflow-phase-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 18px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .wpb-left {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .wpb-intent {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 9px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .wpb-intent-dot {
    width: 6.5px;
    height: 6.5px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .wpb-intent-dot.is-blue {
    background: var(--accent-color);
  }

  .wpb-intent-dot.is-amber {
    background: #f59e0b;
  }

  .wpb-intent-dot.is-violet {
    background: #a78bfa;
  }

  .wpb-intent-dot.is-green {
    background: #22c55e;
  }

  .wpb-steps {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .wpb-step {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .wpb-step.is-active {
    color: var(--accent-color);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }

  .wpb-step.is-done {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.12);
    border-color: rgba(34, 197, 94, 0.28);
  }

  .wpb-step.is-skipped {
    opacity: 0.45;
    text-decoration: line-through;
  }

  .wpb-arrow {
    font-size: 11px;
    color: var(--text-muted);
  }

  .wpb-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .wpb-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .wpb-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .wpb-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .wpb-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .wpb-btn.is-warn {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border-color: rgba(245, 158, 11, 0.34);
  }

  .wpb-btn.is-ok {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.36);
  }

  .wpb-auto-tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: #22c55e;
    background: rgba(34, 197, 94, 0.12);
    border: 1px solid rgba(34, 197, 94, 0.28);
  }

  .outcome-card {
    display: flex;
    flex-direction: column;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
  }

  .outcome-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .outcome-actor,
  .outcome-head-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .outcome-sender {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .outcome-status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .outcome-status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #22c55e;
    flex-shrink: 0;
  }

  .outcome-source-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    max-width: 240px;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .outcome-source-link span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .outcome-source-link:hover {
    color: var(--text-strong);
  }

  .outcome-copy-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .outcome-copy-btn:hover {
    color: var(--text-strong);
  }

  .outcome-source-link:focus-visible,
  .outcome-copy-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .outcome-time {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .outcome-body {
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.54;
    color: var(--text-primary);
    user-select: text;
  }

  .outcome-artifacts {
    padding: 0 14px 12px;
    margin-top: 0;
  }

  .summary-comment-target {
    width: 100%;
  }

  .blocker-callout {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .blocker-callout:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .blocker-callout:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .bc-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .bc-badge {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .bc-preview {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .bc-cta {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
    transition: color 0.14s ease;
  }

  .blocker-callout:hover .bc-cta {
    color: var(--text-strong);
  }

  .wpb-step-btn {
    padding: 0;
    background: transparent;
    border: none;
    cursor: pointer;
    transition: color 0.12s ease;
  }

  .wpb-step-btn:hover:not(:disabled) {
    color: var(--text-strong);
  }

  .wpb-step-btn:disabled {
    cursor: default;
  }

  .pr-ready-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-strong);
    flex-shrink: 0;
  }

  .tb-btn:focus-visible,
  .tfb-scope-btn:focus-visible,
  .tfb-input:focus-visible,
  .tfb-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .tb-btn.fb-active-pos {
    color: #34d399;
    background: rgba(52, 211, 153, 0.14);
  }

  .tb-btn.fb-active-neg {
    color: #f87171;
    background: rgba(248, 113, 113, 0.14);
  }

  .thread-feedback-bar {
    margin-top: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 560px;
  }

  .tfb-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .tfb-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tfb-scope {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .tfb-scope-btn {
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
  }

  .tfb-scope-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .tfb-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tfb-input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 12.5px;
  }

  .tfb-btn {
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    border: 1px solid transparent;
  }

  .tfb-btn.ghost {
    background: transparent;
    border-color: var(--border-medium);
    color: var(--text-secondary);
  }

  .tfb-btn.primary {
    background: var(--accent-color);
    color: #fff;
  }

  .tfb-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Quiet Isolated Worktree Header Chip & Drawer Card */
  .hdr-wt-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    max-width: 148px;
    padding: 0 9px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .hdr-wt-chip:hover,
  .hdr-wt-chip.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .hdr-wt-chip:focus-visible,
  .wt-refresh-btn:focus-visible,
  .wt-path-btn:focus-visible,
  .wt-merge-btn:focus-visible,
  .wt-remove-btn:focus-visible,
  .wt-force-cancel:focus-visible,
  .wt-force-confirm:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .hdr-wt-branch {
    font-family: var(--font-mono);
    font-size: 11px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hdr-wt-meta {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .wt-refresh-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .wt-refresh-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .wt-refresh-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .wt-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 11px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .wt-branch-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .wt-branch-ico {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .wt-branch-code {
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 500;
    color: var(--text-strong);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wt-path-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    width: 100%;
    padding: 4px 7px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-secondary);
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .wt-path-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .wt-path-code {
    font-family: var(--font-mono);
    font-size: 11px;
    color: inherit;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .wt-stats {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.35;
  }

  .wt-stat-muted {
    color: var(--text-muted);
  }

  .wt-stat-sep {
    color: var(--text-muted);
  }

  .wt-stat-item.is-dirty {
    color: var(--text-strong);
    font-weight: 500;
  }

  .wt-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 2px;
  }

  .wt-merge-btn {
    width: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 31px;
    padding: 0 11px;
    border-radius: 8px;
    border: 1px solid var(--text-strong);
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .wt-merge-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .wt-merge-btn:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }

  .wt-remove-btn {
    width: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .wt-remove-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .wt-remove-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .wt-force-bar {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 8px 9px;
    border-radius: 8px;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
  }

  .wt-force-text {
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .wt-force-btns {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }

  .wt-force-cancel,
  .wt-force-confirm {
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .wt-force-cancel {
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
  }

  .wt-force-cancel:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .wt-force-confirm {
    border: 1px solid var(--border-medium);
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-weight: 600;
  }

  .wt-force-confirm:hover:not(:disabled) {
    border-color: var(--text-strong);
  }

  .context-budget-group {
    display: inline-flex;
    align-items: center;
    height: 36px;
    padding: 0 4px 0 10px;
    gap: 6px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    flex-shrink: 0;
  }

  .context-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    white-space: nowrap;
    cursor: default;
  }

  .context-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .context-pill.health-ok .context-dot {
    background: #34d399;
    box-shadow: 0 0 0 2px rgba(52, 211, 153, 0.18);
  }

  .context-pill.health-warn {
    color: #fbbf24;
  }

  .context-pill.health-warn .context-dot {
    background: #f59e0b;
    box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.22);
  }

  .context-pill.health-high {
    color: #ff6b75;
  }

  .context-pill.health-high .context-dot {
    background: #f04d58;
    box-shadow: 0 0 0 2px rgba(240, 77, 88, 0.24);
  }

  .context-reset-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.07);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .context-reset-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.12);
    border-color: rgba(255, 255, 255, 0.16);
    color: var(--text-strong);
  }

  .context-reset-btn:focus-visible {
    outline: 2px solid var(--accent-color, #1884fc);
    outline-offset: 1px;
  }

  .context-reset-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .context-reset-btn.is-reset {
    background: rgba(52, 211, 153, 0.16);
    border-color: rgba(52, 211, 153, 0.35);
    color: #34d399;
  }

  :global(:root[data-theme='light']) .context-budget-group {
    background: rgba(255, 255, 255, 0.88);
    border-color: rgba(15, 23, 42, 0.1);
  }

  :global(:root[data-theme='light']) .context-reset-btn {
    background: rgba(15, 23, 42, 0.05);
    border-color: rgba(15, 23, 42, 0.09);
    color: var(--text-primary);
  }

  :global(:root[data-theme='light']) .context-reset-btn:hover:not(:disabled) {
    background: rgba(15, 23, 42, 0.1);
    border-color: rgba(15, 23, 42, 0.16);
    color: var(--text-strong);
  }

  :global(:root[data-theme='light']) .context-pill.health-warn {
    color: #b45309;
  }

  :global(:root[data-theme='light']) .context-pill.health-high {
    color: #dc2626;
  }

  :global(:root[data-theme='light']) .context-reset-btn.is-reset {
    background: rgba(16, 185, 129, 0.14);
    border-color: rgba(16, 185, 129, 0.35);
    color: #047857;
  }

  /* Headless Linear Strip inside Chat */
  .headless-linear-strip {
    min-height: 34px;
    padding: 4px 16px;
    background: rgba(94, 106, 210, 0.045);
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .hls-left,
  .hls-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .hls-ticket-group {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .hls-ticket-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid var(--accent-border, rgba(94, 106, 210, 0.35));
    background: var(--accent-soft, rgba(94, 106, 210, 0.14));
    color: #9ba5ff;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    font-weight: 550;
    cursor: pointer;
  }

  .hls-ticket-badge:hover {
    background: rgba(94, 106, 210, 0.24);
    color: #c2c8ff;
  }

  .hls-ext-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .hls-ext-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .hls-branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11px;
    max-width: 190px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hls-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .hls-btn:hover:not(:disabled),
  .hls-btn.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .hls-btn.primary {
    background: var(--accent-color, #5e6ad2);
    border-color: var(--accent-color, #5e6ad2);
    color: #ffffff;
  }

  .hls-btn.primary:hover:not(:disabled) {
    background: var(--accent-hover, #6c77e0);
  }

  .hls-btn.success {
    background: #16a34a;
    border-color: #16a34a;
    color: #ffffff;
  }

  .hls-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Message context_refs chips */
  .msg-ctx-refs {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 5px;
  }

  .msg-ctx-refs.is-user {
    justify-content: flex-end;
  }

  .msg-skill-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid rgba(16, 185, 129, 0.32);
    background: rgba(16, 185, 129, 0.12);
    color: #34d399;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    font-weight: 600;
  }

  :global(:root[data-theme='light']) .msg-skill-chip {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  .msg-ctx-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
  }

  .msg-ctx-chip:hover {
    filter: brightness(1.12);
  }

  .msg-ctx-chip :global(.ref-ico) {
    flex-shrink: 0;
  }

  .msg-ctx-chip .ref-id {
    flex-shrink: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    font-weight: 600;
  }

  .msg-ctx-chip .ref-sep {
    flex-shrink: 0;
    opacity: 0.48;
  }

  .msg-ctx-chip .ref-title {
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 450;
    opacity: 0.9;
  }

  .msg-ctx-chip .ref-name {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg-ctx-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.14);
    border-color: rgba(94, 106, 210, 0.34);
    color: #a5aeff;
  }

  .msg-ctx-chip.kind-project {
    background: rgba(16, 185, 129, 0.12);
    border-color: rgba(16, 185, 129, 0.3);
    color: #34d399;
  }

  .msg-ctx-chip.kind-chat {
    background: rgba(56, 189, 248, 0.12);
    border-color: rgba(56, 189, 248, 0.3);
    color: #7dd3fc;
  }

  .msg-ctx-chip.kind-person {
    background: rgba(148, 163, 184, 0.14);
    border-color: rgba(148, 163, 184, 0.3);
    color: #cbd5e1;
  }

  :global(:root[data-theme='light']) .msg-ctx-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.1);
    border-color: rgba(94, 106, 210, 0.3);
    color: #4650b5;
  }

  :global(:root[data-theme='light']) .msg-ctx-chip.kind-project {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  :global(:root[data-theme='light']) .msg-ctx-chip.kind-chat {
    background: rgba(14, 165, 233, 0.1);
    border-color: rgba(14, 165, 233, 0.3);
    color: #0369a1;
  }

  :global(:root[data-theme='light']) .msg-ctx-chip.kind-person {
    background: rgba(100, 116, 139, 0.1);
    border-color: rgba(100, 116, 139, 0.28);
    color: #334155;
  }

  /* Ask Team inline panel + Waiting on Linear reply bar + Inline Linear Q&A cards */
  .ask-team-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 11px 16px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
  }

  .ask-panel-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ask-panel-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .ask-close-btn {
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

  .ask-close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .ask-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .ask-lbl {
    font-size: 11px;
    font-weight: 550;
    color: var(--text-secondary);
  }

  .ask-textarea {
    width: 100%;
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.45;
    resize: vertical;
  }

  .ask-textarea:focus {
    outline: none;
    border-color: var(--accent-color, #5e6ad2);
  }

  .ask-mention-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .ask-user-chip {
    display: inline-flex;
    align-items: center;
    height: 22px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 110ms ease, border-color 110ms ease, color 110ms ease;
  }

  .ask-user-chip:hover {
    border-color: var(--border-medium);
    color: var(--text-primary);
  }

  .ask-user-chip.selected {
    background: rgba(94, 106, 210, 0.16);
    border-color: rgba(94, 106, 210, 0.42);
    color: #a5aeff;
  }

  :global(:root[data-theme='light']) .ask-user-chip.selected {
    background: rgba(94, 106, 210, 0.12);
    border-color: rgba(94, 106, 210, 0.36);
    color: #4650b5;
  }

  .ask-panel-ftr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .ask-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .ask-ftr-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .linear-awaiting-stack {
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--border-subtle);
    background: rgba(245, 158, 11, 0.06);
  }

  .linear-awaiting-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 7px 16px;
    flex-wrap: wrap;
  }

  .linear-awaiting-bar + .linear-awaiting-bar {
    border-top: 1px solid var(--border-subtle);
  }

  .law-left {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex: 1 1 240px;
  }

  .law-pulse {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #f59e0b;
    flex-shrink: 0;
    animation: pulse-dot 1.5s ease-in-out infinite;
  }

  .law-badge {
    font-size: 11.5px;
    font-weight: 600;
    color: #fbbf24;
    white-space: nowrap;
    flex-shrink: 0;
  }

  :global(:root[data-theme='light']) .law-badge {
    color: #b45309;
  }

  .law-ticket {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid rgba(94, 106, 210, 0.34);
    background: rgba(94, 106, 210, 0.14);
    color: #a5aeff;
    cursor: pointer;
    flex-shrink: 0;
  }

  :global(:root[data-theme='light']) .law-ticket {
    color: #4650b5;
  }

  .law-question {
    font-size: 12px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .law-mentions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .law-mention-pill,
  .lqa-mention-pill {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(94, 106, 210, 0.14);
    color: #a5aeff;
  }

  :global(:root[data-theme='light']) .law-mention-pill,
  :global(:root[data-theme='light']) .lqa-mention-pill {
    color: #4650b5;
  }

  .law-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .law-cancel-btn:hover:not(:disabled) {
    color: #f87171;
    border-color: rgba(248, 113, 113, 0.32);
  }

  .linear-qa-card {
    width: 100%;
    max-width: 680px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .linear-qa-card.is-question {
    border-color: rgba(245, 158, 11, 0.28);
    background: rgba(245, 158, 11, 0.05);
  }

  .linear-qa-card.is-reply {
    border-color: rgba(94, 106, 210, 0.34);
    background: rgba(94, 106, 210, 0.07);
  }

  .lqa-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .lqa-hdr-left {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .lqa-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .linear-qa-card.is-question .lqa-badge {
    color: #fbbf24;
  }

  .linear-qa-card.is-reply .lqa-badge {
    color: #a5aeff;
  }

  :global(:root[data-theme='light']) .linear-qa-card.is-question .lqa-badge {
    color: #b45309;
  }

  :global(:root[data-theme='light']) .linear-qa-card.is-reply .lqa-badge {
    color: #4650b5;
  }

  .lqa-ticket-btn {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid rgba(94, 106, 210, 0.3);
    background: rgba(94, 106, 210, 0.12);
    color: #a5aeff;
    cursor: pointer;
  }

  :global(:root[data-theme='light']) .lqa-ticket-btn {
    color: #4650b5;
  }

  .lqa-mentions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .lqa-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .lqa-body {
    font-size: 13px;
    color: var(--text-primary);
  }

  .assistant-spark-badge {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    background: rgba(94, 106, 210, 0.16);
    border: 1px solid rgba(94, 106, 210, 0.34);
    color: #a5aeff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .assistant-spark-badge.sm {
    width: 16px;
    height: 16px;
    border-radius: 4px;
  }

  :global(:root[data-theme='light']) .assistant-spark-badge {
    background: rgba(94, 106, 210, 0.12);
    border-color: rgba(94, 106, 210, 0.32);
    color: #4650b5;
  }

  .standalone-swarm-wrap {
    width: 100%;
    max-width: 680px;
  }
</style>
