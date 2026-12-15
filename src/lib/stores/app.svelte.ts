import { api, initApiBase } from '../api';
import {
  extractChatDefaults,
  loadLastChatDefaults,
  resolveInitialChatDefaults,
  resolveNewChatDefaults,
  saveLastChatDefaults,
  type ChatDefaults
} from '../chatDefaults';
import {
  appendChatStreamDelta,
  appendChatStreamThought,
  clearStreamsBySource,
  deriveLiveStatusLabel,
  endChatStream,
  getLatestToolCall,
  hydrateChatStreamSnapshot,
  loadActiveChatId,
  mergeLoadedMessages,
  resolveRestoredActiveChatId,
  setChatStreamPlan,
  setChatStreamUsage,
  startChatStream,
  upsertChatStreamToolCall,
  type ChatStreamMap,
  type ChatStreamState
} from '../chatStreams';
import { buildWorktreeHint, resolveInitialBranch } from '../gitBranches';
import {
  clearChatQueue,
  dequeueChatMessage,
  enqueueChatMessage,
  getChatQueue,
  removeQueuedMessage,
  type MessageQueueMap,
  type QueuedMessage
} from '../messageQueue';
import {
  buildModelFamiliesForAgent,
  findFamilyForModel,
  isAntigravityProviderDetected,
  isClaudeProviderDetected,
  parseModelEffort,
  resolveClaudeAgentId,
  resolveModelForEffort,
  type EffortLevel
} from '../models';
import { getPermissionSettingKeyForAgent } from '../permissions';
import {
  clampPanelWidth,
  DRAWER_DEFAULT_WIDTH,
  DRAWER_MAX_WIDTH,
  DRAWER_MIN_WIDTH,
  DRAWER_STORAGE_KEY,
  loadPanelWidth,
  savePanelWidth,
  SIDEBAR_DEFAULT_WIDTH,
  SIDEBAR_MAX_WIDTH,
  SIDEBAR_MIN_WIDTH,
  SIDEBAR_STORAGE_KEY
} from '../panelResize';
import {
  clearChatDrawerState,
  clearComposerDraft,
  DEFAULT_CHAT_DRAWER_STATE,
  getInitialThreadIdFromLocation,
  loadChatDrawerState,
  loadUiState,
  moveChatDrawerState,
  saveChatDrawerState,
  saveComposerDraft,
  saveUiState,
  type ChatDrawerState,
  type ContextDrawerTab,
  type SettingsTab,
  type SidebarTab,
  type WorkspaceView
} from '../uiState';
import {
  buildQuestionSideChatQuote,
  buildQuoteContextItem,
  buildSideChatOutcomeContextItem,
  buildSideChatSeedContextItem,
  buildSideChatTitle,
  type QuestionSideChatTarget,
  type SideChatDraft
} from '../sideChat';
import { wsClient } from '../ws';
import {
  loadDisplayOptions,
  saveDisplayOptions,
  toggleReviewedPath,
  type ChangesView,
  type GuideDisplayOptions
} from '../changeGuide';
import { swarmStore } from './swarm.svelte';
import { teamStore } from './team.svelte';
import type { TeamActionCard } from '../teamTypes';
import type {
  AgentStatusView,
  AntigravityUsageResponse,
  AppSettings,
  ApprovalRequestRecord,
  AttachedContextItem,
  Attachment,
  BrowserScreenshot,
  Chat,
  ChatMessage,
  ContextWindowUsage,
  ExternalIntegrationsStatus,
  ChangeGuideResponse,
  ChangeGuideScope,
  GitDiffResponse,
  HandoffRequest,
  HandoffResponse,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  PermissionRequestEvent,
  PlanEntry,
  Project,
  ProjectGitBranchesResponse,
  ServerWsEvent,
  SkillInfo,
  ToolCallRecord,
  UpsertAgentRequest
} from '../types';

export type ToastVariant = 'info' | 'success' | 'error';

export interface ChatPreset {
  projectId?: string | null;
  branch?: string | null;
  useWorktree?: boolean | null;
  agentId?: string | null;
  model?: string | null;
}

export interface TeamCardLink {
  cardId: string;
  title: string;
}

export interface ComposerPrefill {
  text: string;
  version: number;
}

export interface Toast {
  id: string;
  message: string;
  variant: ToastVariant;
  actionLabel?: string;
  onAction?: () => void;
  durationMs: number;
}

export interface ToastOptions {
  variant?: ToastVariant;
  actionLabel?: string;
  onAction?: () => void;
  durationMs?: number;
}

const TOAST_DEFAULT_MS = 4000;
// Undo/Retry toasts stay longer so there is time to reach the action.
const TOAST_ACTION_MS = 6000;
const TOAST_MAX_QUEUE = 3;

interface ToastTimer {
  handle: ReturnType<typeof setTimeout> | null;
  remainingMs: number;
  startedAt: number;
}

const DEFAULT_SETTINGS: AppSettings = {
  user_name: 'Local User',
  theme: 'Follow system',
  accent: 'Indigo',
  send_with_cmd_enter: false,
  execution_mode: 'Ask every time',
  antigravity_cli_path: '',
  antigravity_model: 'neon',
  antigravity_agent: '',
  antigravity_minimal_customizations: false,
  antigravity_working_dir: '',
  antigravity_permission_mode: 'default',
  claude_cli_path: '',
  claude_model: '',
  claude_permission_mode: 'default',
  acp_permission_mode: 'default',
  claude_minimal_mode: false,
  linear_api_key: '',
  slack_bot_token: ''
};

class AppStore {
  private static initialUiState = loadUiState();

  ready = $state(false);
  initError = $state<string | null>(null);
  wsConnected = $state(false);

  chats = $state<Chat[]>([]);
  activeChatId = $state<string | null>(
    getInitialThreadIdFromLocation() ?? AppStore.initialUiState.activeChatId
  );
  messages = $state<ChatMessage[]>([]);
  projects = $state<Project[]>([]);
  settings = $state<AppSettings>({ ...DEFAULT_SETTINGS });

  integrations = $state<IntegrationsStatusResponse | null>(null);
  providerModels = $state<IntegrationsModelsResponse | null>(null);
  antigravityUsage = $state<AntigravityUsageResponse | null>(null);
  antigravityUsageLoading = $state(false);
  externalStatus = $state<ExternalIntegrationsStatus | null>(null);

  // ACP Agents, streaming artifacts, permissions, approvals, context & diffs
  agents = $state<AgentStatusView[]>([]);
  activeStreams = $state<ChatStreamMap>({});
  queuedMessagesByChat = $state<MessageQueueMap>({});
  creatingChat = $state(false);

  pendingPermissions = $state<PermissionRequestEvent[]>([]);
  pendingApprovals = $state<ApprovalRequestRecord[]>([]);
  pendingContextItems = $state<AttachedContextItem[]>([]);
  activeGitDiff = $state<GitDiffResponse | null>(null);
  loadingGitDiff = $state(false);

  // Change Guide (Guide | Diff sub-views of the drawer's diff tab)
  activeChangeGuide = $state<ChangeGuideResponse | null>(null);
  loadingChangeGuide = $state(false);
  generatingChangeGuide = $state(false);
  changeGuideScope = $state<ChangeGuideScope>('auto');
  changesView = $state<ChangesView>('guide');
  guideDisplayOptions = $state<GuideDisplayOptions>(
    loadDisplayOptions(typeof localStorage !== 'undefined' ? localStorage : null)
  );
  diffFocusPath = $state<string | null>(null);
  guideReviewedSet = $derived(new Set(this.activeChangeGuide?.reviewed_files ?? []));
  // Separate sequences: a background refresh must never cancel (or be cancelled by) an AI generation.
  private guideLoadSeq = 0;
  private guideGenerateSeq = 0;
  private guideRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  screenshots = $state<BrowserScreenshot[]>([]);

  // Side chats (branched from highlighted text or question options in a main chat)
  activeSideChatId = $state<string | null>(null);
  sideChatMessages = $state<ChatMessage[]>([]);
  sideChatLoading = $state(false);
  pendingSideChat = $state<SideChatDraft | null>(null);
  creatingSideChat = $state(false);
  sideChatQuestionTargets = $state<Record<string, QuestionSideChatTarget>>({});
  questionSideChatOutcome = $state<{
    seq: number;
    messageId: string;
    questionId: string;
    outcomeText: string;
    sideChatId: string | null;
  } | null>(null);
  private questionOutcomeSeq = 0;

  /** Agent selected for the next turn / new chat */
  pendingAgentId = $state<string>('agy');
  /** Model selected for the next turn / new chat */
  pendingModel = $state<string>('neon');
  /** Reasoning effort selected in the unified model picker */
  effort = $state<EffortLevel>(AppStore.loadInitialEffort());
  /** Project selected when starting a new chat */
  pendingProjectId = $state<string | null>(null);
  /** Git branch selected when starting a new chat */
  pendingBranch = $state<string | null>(null);
  /** Whether to create a new git worktree when starting a new chat */
  pendingUseWorktree = $state<boolean>(false);
  /** Cached git branch lists keyed by project ID */
  projectBranches = $state<Record<string, ProjectGitBranchesResponse>>({});
  /** In-flight branch fetch flags keyed by project ID */
  projectBranchesLoading = $state<Record<string, boolean>>({});
  /** Skills discovered for the active workspace and agent */
  skills = $state<SkillInfo[]>([]);
  skillsLoading = $state(false);
  private skillsFetchSeq = 0;

  private static loadInitialEffort(): EffortLevel {
    try {
      const saved =
        typeof localStorage !== 'undefined' ? localStorage.getItem('clankers.effort') : null;
      if (
        saved === 'minimal' ||
        saved === 'low' ||
        saved === 'medium' ||
        saved === 'high' ||
        saved === 'xhigh' ||
        saved === 'max'
      ) {
        return saved;
      }
    } catch {
      // ignore storage errors
    }
    return 'medium';
  }

  // Modals & UI state
  searchOpen = $state(false);
  settingsOpen = $state(AppStore.initialUiState.settingsOpen);
  settingsTab = $state<SettingsTab>(AppStore.initialUiState.settingsTab);
  externalConfigVersion = $state(0);
  projectModalOpen = $state(false);
  editingProject = $state<Project | null>(null);
  lightboxAttachment = $state<Attachment | null>(null);
  toasts = $state<Toast[]>([]);
  /** Center workspace: the chat transcript or the full-width Team feed. */
  workspaceView = $state<WorkspaceView>(AppStore.initialUiState.workspaceView);
  sidebarTab = $state<SidebarTab>(AppStore.initialUiState.sidebarTab);
  /** Draft chat opened via a Team card's "Edit prompt"; the first send marks the card started. */
  pendingTeamCardLink = $state<TeamCardLink | null>(null);
  /** One-shot text for ChatComposer to load (consumed by the composer). */
  composerPrefill = $state<ComposerPrefill | null>(null);
  private composerPrefillSeq = 0;
  private static initialActiveChatId =
    getInitialThreadIdFromLocation() ?? AppStore.initialUiState.activeChatId;
  private static initialDrawerState = loadChatDrawerState(
    AppStore.initialActiveChatId,
    {
      open: AppStore.initialUiState.contextDrawerOpen,
      tab: AppStore.initialUiState.contextDrawerTab
    }
  );
  contextDrawerOpen = $state(AppStore.initialDrawerState.open);
  contextDrawerTab = $state<ContextDrawerTab>(AppStore.initialDrawerState.tab);
  newChatSessionVersion = $state(0);
  handoffModalOpen = $state(false);
  sidebarWidth = $state<number>(
    loadPanelWidth(SIDEBAR_STORAGE_KEY, SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
  );
  contextDrawerWidth = $state<number>(
    loadPanelWidth(DRAWER_STORAGE_KEY, DRAWER_DEFAULT_WIDTH, DRAWER_MIN_WIDTH, DRAWER_MAX_WIDTH)
  );

  private toastTimers = new Map<string, ToastTimer>();
  private toastSeq = 0;
  private streamAborts = new Map<string, AbortController>();
  private sseStreamingChatIds = new Set<string>();
  private initPromise: Promise<void> | null = null;
  private wsListenersBound = false;
  private hasConnectedWsOnce = false;
  private nextQueueSeq = 0;

  get activeChat(): Chat | null {
    if (!this.activeChatId) return null;
    return this.chats.find((c) => c.id === this.activeChatId) ?? null;
  }

  get activeSideChat(): Chat | null {
    if (!this.activeSideChatId) return null;
    return this.chats.find((c) => c.id === this.activeSideChatId) ?? null;
  }

  get activeChatSideChats(): Chat[] {
    if (!this.activeChatId) return [];
    return this.chats.filter((c) => c.parent_chat_id === this.activeChatId && !c.archived);
  }

  get activeSideChatStream(): ChatStreamState | null {
    return this.activeSideChatId ? (this.activeStreams[this.activeSideChatId] ?? null) : null;
  }

  get isActiveSideChatStreaming(): boolean {
    return this.activeSideChatStream !== null;
  }

  get activeSideChatQuotedText(): string {
    return this.activeSideChat?.quoted_text || this.pendingSideChat?.quotedText || '';
  }

  get activeSideChatQuestionTarget(): QuestionSideChatTarget | null {
    const target =
      this.pendingSideChat?.questionTarget ??
      (this.activeSideChatId ? (this.sideChatQuestionTargets[this.activeSideChatId] ?? null) : null);
    if (!target || target.parentChatId !== this.activeChatId) return null;
    return target;
  }

  get restoringChat(): boolean {
    return !this.ready && this.activeChatId !== null;
  }

  persistUiState() {
    saveUiState({
      activeChatId: this.activeChatId,
      contextDrawerOpen: this.contextDrawerOpen,
      contextDrawerTab: this.contextDrawerTab,
      settingsOpen: this.settingsOpen,
      settingsTab: this.settingsTab,
      workspaceView: this.workspaceView,
      sidebarTab: this.sidebarTab
    });
    saveChatDrawerState(this.activeChatId, {
      open: this.contextDrawerOpen,
      tab: this.contextDrawerTab
    });
  }

  private saveCurrentDrawerState() {
    saveChatDrawerState(this.activeChatId, {
      open: this.contextDrawerOpen,
      tab: this.contextDrawerTab
    });
  }

  private applyDrawerState(state: ChatDrawerState) {
    this.contextDrawerOpen = state.open;
    this.contextDrawerTab = state.tab;
  }

  private resetNewChatDrawerState() {
    clearChatDrawerState(null);
    this.applyDrawerState(DEFAULT_CHAT_DRAWER_STATE);
    this.newChatSessionVersion += 1;
  }

  get activeAgentId(): string {
    return this.activeChat?.agent_id || this.pendingAgentId || 'agy';
  }

  get activeAgent(): AgentStatusView | null {
    const id = this.activeAgentId;
    return this.agents.find((a) => a.id === id) ?? null;
  }

  get activeModel(): string {
    return this.activeChat?.model || this.pendingModel || this.settings.antigravity_model || 'neon';
  }

  get activeProjectId(): string | null {
    return this.activeChat ? this.activeChat.project_id : this.pendingProjectId;
  }

  get activeProject(): Project | null {
    const pid = this.activeProjectId;
    if (!pid) return null;
    return this.projects.find((p) => p.id === pid) ?? null;
  }

  get activeProjectBranches(): ProjectGitBranchesResponse | null {
    const pid = this.activeProjectId;
    if (!pid) return null;
    return this.projectBranches[pid] ?? null;
  }

  get activeProjectBranchesLoading(): boolean {
    const pid = this.activeProjectId;
    if (!pid) return false;
    return Boolean(this.projectBranchesLoading[pid]);
  }

  isChatStreaming(chatId: string | null | undefined): boolean {
    return Boolean(chatId && this.activeStreams[chatId]);
  }

  get isStreaming(): boolean {
    return Object.keys(this.activeStreams).length > 0;
  }

  get isActiveChatStreaming(): boolean {
    return this.isChatStreaming(this.activeChatId);
  }

  getQueuedMessages(chatId: string | null | undefined): QueuedMessage[] {
    return getChatQueue(this.queuedMessagesByChat, chatId);
  }

  get activeChatQueuedMessages(): QueuedMessage[] {
    return this.getQueuedMessages(this.activeChatId);
  }

  get activeStream(): ChatStreamState | null {
    return this.activeChatId ? (this.activeStreams[this.activeChatId] ?? null) : null;
  }

  get streamingContent(): string {
    return this.activeStream?.content ?? '';
  }

  get streamingThoughts(): string[] {
    return this.activeStream?.thoughts ?? [];
  }

  get streamingToolCalls(): ToolCallRecord[] {
    return this.activeStream?.toolCalls ?? [];
  }

  get latestStreamingToolCall(): ToolCallRecord | null {
    return getLatestToolCall(this.streamingToolCalls);
  }

  get streamingPlan(): PlanEntry[] {
    return this.activeStream?.plan ?? [];
  }

  get activeChatContextUsage(): ContextWindowUsage | null {
    return this.activeStream?.contextUsage ?? this.activeChat?.context_usage ?? null;
  }

  get streamingStartedAt(): number | null {
    return this.activeStream?.startedAt ?? null;
  }

  get streamingStatusLabel(): string {
    return this.activeStream ? deriveLiveStatusLabel(this.activeStream) : 'Thinking';
  }

  get activeChatPermissions(): PermissionRequestEvent[] {
    if (!this.activeChatId) return [];
    return this.pendingPermissions.filter((p) => p.chat_id === this.activeChatId);
  }

  get activeChatApprovals(): ApprovalRequestRecord[] {
    if (!this.activeChatId) return [];
    return this.pendingApprovals.filter(
      (a) => a.status === 'pending' && a.chat_id === this.activeChatId
    );
  }

  get otherPendingApprovals(): ApprovalRequestRecord[] {
    return this.pendingApprovals.filter(
      (a) => a.status === 'pending' && (!this.activeChatId || a.chat_id !== this.activeChatId)
    );
  }

  get activeChatScreenshots(): BrowserScreenshot[] {
    if (!this.activeChatId) return [];
    return this.screenshots.filter(
      (s) => s.chat_id === this.activeChatId || s.chat_id === null
    );
  }

  get anyProviderAvailable(): boolean {
    return Boolean(
      this.integrations?.antigravity?.available ||
        this.integrations?.claude_code?.available ||
        this.agents.some((a) => a.available)
    );
  }

  /** Most recent toast; the one a single-slot renderer should show. */
  get toast(): Toast | null {
    return this.toasts.at(-1) ?? null;
  }

  /** Legacy single-string accessor kept for App.svelte until it renders `toasts`. */
  get toastText(): string | null {
    return this.toast?.message ?? null;
  }

  /**
   * `options` may be a number for the legacy `showToast(text, durationMs)` signature.
   * Returns the toast id so callers can dismiss it early.
   */
  showToast(message: string, options: ToastOptions | number = {}): string {
    const opts: ToastOptions = typeof options === 'number' ? { durationMs: options } : options;
    const toast: Toast = {
      id: `toast-${++this.toastSeq}`,
      message,
      variant: opts.variant ?? 'info',
      actionLabel: opts.onAction ? opts.actionLabel : undefined,
      onAction: opts.onAction,
      durationMs: opts.durationMs ?? (opts.onAction ? TOAST_ACTION_MS : TOAST_DEFAULT_MS)
    };

    const overflow = this.toasts.length + 1 - TOAST_MAX_QUEUE;
    if (overflow > 0) {
      for (const old of this.toasts.slice(0, overflow)) this.clearToastTimer(old.id);
    }
    this.toasts = [...this.toasts.slice(Math.max(0, overflow)), toast];
    this.toastTimers.set(toast.id, { handle: null, remainingMs: toast.durationMs, startedAt: 0 });
    this.resumeToast(toast.id);
    return toast.id;
  }

  dismissToast(id: string) {
    this.clearToastTimer(id);
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  /** Runs the toast's action (e.g. Undo) and dismisses it. */
  runToastAction(id: string) {
    const toast = this.toasts.find((t) => t.id === id);
    if (!toast) return;
    this.dismissToast(id);
    toast.onAction?.();
  }

  /** Call on hover/focus so the user has time to read or act. */
  pauseToast(id: string) {
    const timer = this.toastTimers.get(id);
    if (!timer?.handle) return;
    clearTimeout(timer.handle);
    timer.handle = null;
    timer.remainingMs = Math.max(0, timer.remainingMs - (Date.now() - timer.startedAt));
  }

  resumeToast(id: string) {
    const timer = this.toastTimers.get(id);
    if (!timer || timer.handle) return;
    timer.startedAt = Date.now();
    timer.handle = setTimeout(() => this.dismissToast(id), timer.remainingMs);
  }

  private clearToastTimer(id: string) {
    const timer = this.toastTimers.get(id);
    if (timer?.handle) clearTimeout(timer.handle);
    this.toastTimers.delete(id);
  }

  setSidebarWidth(width: number, persist = false) {
    this.sidebarWidth = clampPanelWidth(width, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
    if (persist) {
      savePanelWidth(SIDEBAR_STORAGE_KEY, this.sidebarWidth);
    }
  }

  setContextDrawerWidth(width: number, persist = false) {
    this.contextDrawerWidth = clampPanelWidth(width, DRAWER_MIN_WIDTH, DRAWER_MAX_WIDTH);
    if (persist) {
      savePanelWidth(DRAWER_STORAGE_KEY, this.contextDrawerWidth);
    }
  }

  private bindWsListeners() {
    if (this.wsListenersBound) return;
    this.wsListenersBound = true;
    wsClient.onStatus((connected) => {
      this.wsConnected = connected;
      if (!connected) {
        this.activeStreams = clearStreamsBySource(this.activeStreams, 'ws');
      } else {
        if (this.hasConnectedWsOnce) {
          void this.refreshPermissions();
          void this.refreshApprovals();
          swarmStore.resyncAfterReconnect();
          if (teamStore.brainConfig.mode === 'local') void teamStore.refresh();
          const chatId = this.activeChatId;
          if (chatId && !this.sseStreamingChatIds.has(chatId)) {
            void this.refreshActiveChatMessages(chatId);
          }
        }
        this.hasConnectedWsOnce = true;
      }
    });
    wsClient.onEvent((event) => {
      this.handleWsEvent(event);
    });
    wsClient.onSwarmEvent((payload) => {
      swarmStore.handleWsEvent(payload);
    });
  }

  private async refreshActiveChatMessages(chatId: string) {
    try {
      const msgs = await api.listMessages(chatId);
      if (this.activeChatId === chatId) {
        this.messages = mergeLoadedMessages(msgs, this.messages, chatId);
        void this.refreshActiveDiff();
      }
    } catch {
      // ignore reconnect refresh error
    }
  }

  private handleWsEvent(event: ServerWsEvent) {
    if (typeof event.type === 'string' && (event.type as string).startsWith('team_')) {
      if (teamStore.brainConfig.mode === 'local') teamStore.handleWsEvent(event);
      return;
    }
    switch (event.type) {
      case 'chat:user_message': {
        const msg = event.payload;
        if (this.sseStreamingChatIds.has(msg.chat_id)) return;
        if (this.activeChatId === msg.chat_id && !this.messages.some((m) => m.id === msg.id)) {
          this.messages = [...this.messages, msg];
        }
        if (
          this.activeSideChatId === msg.chat_id &&
          !this.sideChatMessages.some((m) => m.id === msg.id)
        ) {
          this.sideChatMessages = [...this.sideChatMessages, msg];
        }
        break;
      }
      case 'chat:updated': {
        this.upsertChat(event.payload);
        break;
      }
      case 'chat:stream_snapshot': {
        const snapshot = event.payload;
        if (this.sseStreamingChatIds.has(snapshot.chat_id)) return;
        this.activeStreams = hydrateChatStreamSnapshot(this.activeStreams, snapshot);
        break;
      }
      case 'chat:delta': {
        const { chat_id, text } = event.payload;
        // Dedupe with active SSE stream for this chat
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = appendChatStreamDelta(this.activeStreams, chat_id, text, 'ws');
        break;
      }
      case 'chat:thought': {
        const { chat_id, text } = event.payload;
        if (!text || this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = appendChatStreamThought(this.activeStreams, chat_id, text, 'ws');
        break;
      }
      case 'chat:tool_call': {
        const { chat_id, tool_call } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = upsertChatStreamToolCall(
          this.activeStreams,
          chat_id,
          tool_call,
          'ws'
        );
        break;
      }
      case 'chat:plan': {
        const { chat_id, entries } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = setChatStreamPlan(this.activeStreams, chat_id, entries, 'ws');
        break;
      }
      case 'chat:usage': {
        const { chat_id, usage } = event.payload;
        this.updateChatContextUsage(chat_id, usage);
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = setChatStreamUsage(this.activeStreams, chat_id, usage, 'ws');
        break;
      }
      case 'chat:diff': {
        const { chat_id, diff } = event.payload;
        if (this.activeChatId === chat_id) {
          this.activeGitDiff = diff;
          this.scheduleGuideRefresh();
        }
        break;
      }
      case 'chat:done': {
        const { chat_id, message } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        if (message && this.activeChatId === chat_id) {
          if (!this.messages.some((m) => m.id === message.id)) {
            this.messages = [...this.messages, message];
          }
        }
        if (message && this.activeSideChatId === chat_id) {
          if (!this.sideChatMessages.some((m) => m.id === message.id)) {
            this.sideChatMessages = [...this.sideChatMessages, message];
          }
        }
        this.activeStreams = endChatStream(this.activeStreams, chat_id);
        if (this.activeChatId === chat_id) {
          void this.refreshActiveDiff();
        }
        if (message) {
          const existing = this.chats.find((c) => c.id === chat_id);
          if (existing) {
            this.upsertChat({
              ...existing,
              last_message_preview: message.content.slice(0, 120),
              last_message_at: message.created_at,
              updated_at: message.created_at
            });
          }
        }
        if (this.activeAgentId === 'agy') {
          void this.refreshAntigravityUsage(true);
        }
        this.reportTeamChatOutcome(chat_id, 'completed');
        this.drainNextQueuedMessage(chat_id);
        break;
      }
      case 'chat:error': {
        const { chat_id, error } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.activeStreams = endChatStream(this.activeStreams, chat_id);
        this.reportTeamChatOutcome(chat_id, 'blocked', error);
        if (this.activeChatId === chat_id) {
          void this.refreshActiveDiff();
        }
        if (error) {
          this.showToast(error, 5000);
        }
        break;
      }
      case 'permission:requested': {
        const req = event.payload;
        if (!this.pendingPermissions.some((p) => p.id === req.id)) {
          this.pendingPermissions = [...this.pendingPermissions, req];
        }
        break;
      }
      case 'permission:resolved': {
        const { id } = event.payload;
        this.pendingPermissions = this.pendingPermissions.filter((p) => p.id !== id);
        break;
      }
      case 'approval:requested': {
        const req = event.payload;
        if (req.status === 'pending') {
          const idx = this.pendingApprovals.findIndex((a) => a.id === req.id);
          if (idx >= 0) {
            this.pendingApprovals = [
              ...this.pendingApprovals.slice(0, idx),
              req,
              ...this.pendingApprovals.slice(idx + 1)
            ];
          } else {
            this.pendingApprovals = [...this.pendingApprovals, req];
          }
        }
        break;
      }
      case 'approval:resolved': {
        const resolved = event.payload;
        this.pendingApprovals = this.pendingApprovals.filter((a) => a.id !== resolved.id);
        break;
      }
      case 'browser:screenshot': {
        const shot = event.payload;
        if (!this.screenshots.some((s) => s.id === shot.id)) {
          this.screenshots = [shot, ...this.screenshots];
        }
        break;
      }
      case 'skills:updated': {
        const { agent_id, skills } = event.payload;
        if (agent_id === this.activeAgentId) {
          this.skills = skills;
        }
        break;
      }
    }
  }

  async init() {
    this.initError = null;
    const run = (async () => {
      try {
        await initApiBase();
        this.bindWsListeners();
        wsClient.connect();

        const targetChatId = this.activeChatId ?? loadActiveChatId();
        const [chats, projects, settings, activeSnapshots, restoredMessages, restoredScreenshots] =
          await Promise.all([
            api.listChats(),
            api.listProjects(),
            api.getSettings(),
            api.listActiveStreams().catch(() => []),
            targetChatId ? api.listMessages(targetChatId).catch(() => null) : Promise.resolve(null),
            targetChatId
              ? api.listBrowserScreenshots(targetChatId).catch(() => [] as BrowserScreenshot[])
              : Promise.resolve([] as BrowserScreenshot[])
          ]);
        this.chats = chats;
        this.projects = projects;
        this.settings = { ...DEFAULT_SETTINGS, ...settings };
        if (!this.wsConnected && activeSnapshots.length > 0) {
          let nextStreams = this.activeStreams;
          for (const snapshot of activeSnapshots) {
            if (!this.sseStreamingChatIds.has(snapshot.chat_id) && !nextStreams[snapshot.chat_id]) {
              nextStreams = hydrateChatStreamSnapshot(nextStreams, snapshot);
            }
          }
          this.activeStreams = nextStreams;
        }
        const initialDefaults = resolveInitialChatDefaults({
          savedDefaults: loadLastChatDefaults(),
          chats,
          projects,
          fallbackAgentId: 'agy',
          fallbackModel: settings.antigravity_model || 'neon'
        });
        this.applyPendingDefaults(initialDefaults);
        if (initialDefaults.projectId) {
          void this.refreshProjectBranches(initialDefaults.projectId);
        }
        if (this.activeChatId === targetChatId) {
          const mainChats = chats.filter((c) => !c.parent_chat_id);
          const restoredChatId = resolveRestoredActiveChatId(targetChatId, mainChats);
          if (restoredChatId) {
            this.activeChatId = restoredChatId;
            this.applyDrawerState(
              loadChatDrawerState(restoredChatId, {
                open: this.contextDrawerOpen,
                tab: this.contextDrawerTab
              })
            );
            void swarmStore.syncForChat(this.activeChatId);
            if (restoredMessages !== null) {
              this.messages = mergeLoadedMessages(restoredMessages, this.messages, restoredChatId);
              this.screenshots = restoredScreenshots;
              void this.refreshActiveDiff();
            } else {
              void this.selectChat(restoredChatId);
            }
            this.persistUiState();
          } else if (targetChatId) {
            this.activeChatId = null;
            this.resetNewChatDrawerState();
            void swarmStore.syncForChat(this.activeChatId);
            this.messages = [];
            this.screenshots = [];
            this.persistUiState();
          }
        }
        this.ready = true;

        // Load agents, pending permissions/approvals, integrations & models in background
        void this.refreshAgents();
        void this.refreshPermissions();
        void this.refreshApprovals();
        void this.refreshExternalStatus();
        void this.refreshIntegrations();
        void this.refreshProviderModels(false);
        void this.refreshAntigravityUsage(false);
        void this.refreshSkills();
        // Swarm API is optional: never block or fail init if it's unavailable.
        void swarmStore.refreshSwarms().catch(() => {});
        // Team Brain is optional: never block or fail init if it's unreachable.
        void teamStore.init().catch(() => {});
      } catch (e: any) {
        this.initError = e?.message || 'Failed to connect to Clankers backend';
        this.ready = true;
      }
    })();
    this.initPromise = run;
    try {
      await run;
    } finally {
      if (this.initPromise === run) {
        this.initPromise = null;
      }
    }
  }

  async retryInit() {
    await this.init();
  }

  private applyPendingDefaults(defaults: ChatDefaults) {
    this.pendingAgentId = defaults.agentId;
    this.pendingModel = defaults.model;
    this.pendingProjectId = defaults.projectId;
    this.pendingBranch = defaults.branch;
    this.pendingUseWorktree = defaults.useWorktree;
    const parsedEffort = parseModelEffort(defaults.model).effort;
    if (parsedEffort) {
      this.setEffort(parsedEffort);
    }
  }

  private persistLastChatDefaults() {
    const defaults: ChatDefaults = this.activeChat
      ? extractChatDefaults(
          this.activeChat,
          this.projects,
          this.projectBranches,
          this.activeGitDiff?.branch ?? null,
          'agy',
          this.settings.antigravity_model || 'neon'
        )
      : {
          agentId: this.pendingAgentId || 'agy',
          model: this.pendingModel || this.settings.antigravity_model || 'neon',
          projectId: this.pendingProjectId,
          branch: this.pendingBranch,
          useWorktree: this.pendingUseWorktree
        };
    saveLastChatDefaults(defaults);
  }

  newChat(presetProjectId?: string | null) {
    this.workspaceView = 'chat';
    this.sidebarTab = 'chats';
    this.pendingTeamCardLink = null;
    this.composerPrefill = null;
    const next = resolveNewChatDefaults({
      presetProjectId,
      activeChat: this.activeChat,
      activeGitDiffBranch: this.activeGitDiff?.branch ?? null,
      currentPending: {
        agentId: this.pendingAgentId,
        model: this.pendingModel,
        projectId: this.pendingProjectId,
        branch: this.pendingBranch,
        useWorktree: this.pendingUseWorktree
      },
      projects: this.projects,
      projectBranches: this.projectBranches,
      fallbackAgentId: 'agy',
      fallbackModel: this.settings.antigravity_model || 'neon'
    });
    if (this.activeChatId !== null) {
      this.saveCurrentDrawerState();
    }
    this.activeChatId = null;
    this.resetNewChatDrawerState();
    this.syncSideChatForActiveChat();
    void swarmStore.syncForChat(this.activeChatId);
    this.persistUiState();
    this.messages = [];
    this.activeGitDiff = null;
    this.resetChangeGuideState();
    this.applyPendingDefaults(next);
    this.persistLastChatDefaults();
    if (next.projectId) {
      void this.refreshProjectBranches(next.projectId);
    }
    void this.refreshSkills();
  }

  syncPendingGitStateForProject(projectId: string | null) {
    if (!projectId) {
      this.pendingBranch = null;
      this.pendingUseWorktree = false;
      return;
    }
    const proj = this.projects.find((p) => p.id === projectId) ?? null;
    this.pendingUseWorktree = Boolean(proj?.default_use_worktree);
    this.pendingBranch = resolveInitialBranch(
      this.projectBranches[projectId],
      proj?.default_branch
    );
    void this.refreshProjectBranches(projectId);
  }

  async refreshProjectBranches(projectId: string): Promise<ProjectGitBranchesResponse | null> {
    if (!projectId) return null;
    this.projectBranchesLoading = { ...this.projectBranchesLoading, [projectId]: true };
    try {
      const res = await api.getProjectBranches(projectId);
      this.projectBranches = { ...this.projectBranches, [projectId]: res };
      if (!this.activeChatId && this.pendingProjectId === projectId) {
        const prevBranch = this.pendingBranch;
        if (!res.is_git_repo) {
          this.pendingBranch = null;
        } else {
          const currentPending = this.pendingBranch;
          const pendingStillValid =
            currentPending && res.branches.some((b) => b.name === currentPending);
          if (!pendingStillValid) {
            const proj = this.projects.find((p) => p.id === projectId) ?? null;
            this.pendingBranch = resolveInitialBranch(res, proj?.default_branch);
          }
        }
        if (this.pendingBranch !== prevBranch) {
          this.persistLastChatDefaults();
        }
      }
      return res;
    } catch {
      return null;
    } finally {
      this.projectBranchesLoading = { ...this.projectBranchesLoading, [projectId]: false };
    }
  }

  private async saveProjectGitDefaults(
    projectId: string,
    patch: { default_branch?: string; default_use_worktree?: boolean }
  ) {
    // Optimistically update local project record so switching/creating chats immediately uses it.
    this.projects = this.projects.map((p) => {
      if (p.id !== projectId) return p;
      return {
        ...p,
        default_branch:
          patch.default_branch !== undefined
            ? patch.default_branch.trim() || null
            : p.default_branch,
        default_use_worktree:
          patch.default_use_worktree !== undefined
            ? patch.default_use_worktree
            : p.default_use_worktree
      };
    });
    try {
      const updated = await api.updateProject(projectId, patch);
      this.projects = this.projects.map((p) => (p.id === projectId ? updated : p));
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to save repo default');
    }
  }

  async setPendingBranch(branch: string) {
    const trimmed = branch.trim();
    if (!trimmed) return;
    this.pendingBranch = trimmed;
    this.persistLastChatDefaults();
    if (!this.activeChatId && this.pendingProjectId) {
      await this.saveProjectGitDefaults(this.pendingProjectId, { default_branch: trimmed });
    }
  }

  async setPendingUseWorktree(useWorktree: boolean) {
    this.pendingUseWorktree = useWorktree;
    this.persistLastChatDefaults();
    if (!this.activeChatId && this.pendingProjectId) {
      await this.saveProjectGitDefaults(this.pendingProjectId, {
        default_use_worktree: useWorktree
      });
    }
  }

  async switchActiveChatBranch(branch: string): Promise<boolean> {
    const chat = this.activeChat;
    const trimmed = branch.trim();
    if (!chat || !trimmed) return false;
    if (!chat.worktree_path && (chat.branch || this.activeGitDiff?.branch) === trimmed) {
      return true;
    }
    try {
      const updated = await api.updateChat(chat.id, { branch: trimmed });
      this.upsertChat(updated);
      if (updated.project_id) {
        void this.refreshProjectBranches(updated.project_id);
      }
      void this.refreshActiveDiff();
      this.showToast(`Switched to ${updated.branch || trimmed}`);
      return true;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to switch branch');
      return false;
    }
  }

  async moveActiveChatToNewWorktree(baseBranch?: string | null): Promise<boolean> {
    const chat = this.activeChat;
    if (!chat) return false;
    try {
      const updated = await api.updateChat(chat.id, {
        use_worktree: true,
        branch: baseBranch?.trim() || chat.branch || this.activeGitDiff?.branch || undefined
      });
      this.upsertChat(updated);
      if (updated.project_id) {
        void this.refreshProjectBranches(updated.project_id);
      }
      void this.refreshActiveDiff();
      this.showToast(
        updated.branch
          ? `Switched to new worktree (${updated.branch})`
          : 'Switched to new worktree'
      );
      return true;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to create worktree');
      return false;
    }
  }

  async selectChat(chatId: string) {
    this.workspaceView = 'chat';
    this.sidebarTab = 'chats';
    this.pendingTeamCardLink = null;
    this.composerPrefill = null;
    if (this.activeChatId === chatId && this.messages.length > 0) return;
    const switchingChat = this.activeChatId !== chatId;
    if (switchingChat) {
      this.saveCurrentDrawerState();
    }
    this.activeChatId = chatId;
    if (switchingChat) {
      this.applyDrawerState(loadChatDrawerState(chatId));
      this.syncSideChatForActiveChat();
    }
    void swarmStore.syncForChat(this.activeChatId);
    this.persistUiState();
    if (switchingChat) {
      this.messages = [];
    }
    this.activeGitDiff = null;
    this.resetChangeGuideState();
    void this.refreshSkills();
    try {
      const [msgs, shots] = await Promise.all([
        api.listMessages(chatId),
        api.listBrowserScreenshots(chatId).catch(() => [] as BrowserScreenshot[])
      ]);
      if (this.activeChatId === chatId) {
        this.messages = mergeLoadedMessages(msgs, this.messages, chatId);
        this.screenshots = shots;
        void this.refreshActiveDiff();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to load messages');
    }
  }

  private upsertChat(chat: Chat) {
    const idx = this.chats.findIndex((c) => c.id === chat.id);
    if (idx >= 0) {
      this.chats = [...this.chats.slice(0, idx), chat, ...this.chats.slice(idx + 1)];
    } else {
      this.chats = [chat, ...this.chats];
    }
    this.sortChats();
  }

  private updateChatContextUsage(chatId: string, usage: ContextWindowUsage | null) {
    const idx = this.chats.findIndex((c) => c.id === chatId);
    if (idx < 0) return;
    const updated: Chat = { ...this.chats[idx], context_usage: usage };
    this.chats = [...this.chats.slice(0, idx), updated, ...this.chats.slice(idx + 1)];
  }

  private sortChats() {
    this.chats = [...this.chats].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      const ta = a.last_message_at || a.updated_at || '';
      const tb = b.last_message_at || b.updated_at || '';
      return tb.localeCompare(ta);
    });
  }

  setEffort(level: EffortLevel) {
    this.effort = level;
    try {
      if (typeof localStorage !== 'undefined') {
        localStorage.setItem('clankers.effort', level);
      }
    } catch {
      // ignore storage errors
    }
  }

  async setAgent(agentId: string) {
    const trimmed = agentId.trim() || 'agy';
    this.pendingAgentId = trimmed;
    const found = this.agents.find((a) => a.id === trimmed);

    // Intelligently preserve matching model family across subscriptions (e.g. Claude Opus/Sonnet),
    // or pick the target subscription's default model.
    const targetFamilies = buildModelFamiliesForAgent(trimmed, this.providerModels, this.agents);
    const currentBase = parseModelEffort(this.activeModel).baseName.toLowerCase();
    const matchedFamily =
      targetFamilies.find((f) => f.label.toLowerCase() === currentBase) ??
      targetFamilies.find((f) => {
        if (currentBase.includes('opus')) return f.label.toLowerCase().includes('opus');
        if (currentBase.includes('sonnet')) return f.label.toLowerCase().includes('sonnet');
        if (currentBase.includes('haiku')) return f.label.toLowerCase().includes('haiku');
        return false;
      }) ??
      findFamilyForModel(found?.default_model || '', targetFamilies);

    const nextModel = matchedFamily
      ? resolveModelForEffort(matchedFamily, this.effort)
      : found?.default_model || this.pendingModel;

    if (nextModel) {
      this.pendingModel = nextModel;
    }

    if (this.activeChatId) {
      try {
        const body: { agent_id: string; model?: string } = { agent_id: trimmed };
        if (nextModel) {
          body.model = nextModel;
        }
        const updated = await api.updateChat(this.activeChatId, body);
        this.upsertChat(updated);
        this.persistLastChatDefaults();
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to update subscription');
      }
    } else {
      this.persistLastChatDefaults();
    }
    void this.refreshSkills();
  }

  async setModel(modelId: string, agentId?: string) {
    const trimmed = modelId.trim() || 'neon';
    const nextAgentId = agentId?.trim();
    const agentChanged = Boolean(nextAgentId && nextAgentId !== this.activeAgentId);

    this.pendingModel = trimmed;
    if (nextAgentId) {
      this.pendingAgentId = nextAgentId;
    }
    const parsedEffort = parseModelEffort(trimmed).effort;
    if (parsedEffort) {
      this.setEffort(parsedEffort);
    }
    if (this.activeChatId) {
      try {
        const body: { model: string; agent_id?: string } = { model: trimmed };
        if (agentChanged && nextAgentId) {
          body.agent_id = nextAgentId;
        }
        const updated = await api.updateChat(this.activeChatId, body);
        this.upsertChat(updated);
        this.persistLastChatDefaults();
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to update model');
      }
    } else {
      this.persistLastChatDefaults();
    }
    if (agentChanged) {
      void this.refreshSkills();
    }
  }

  async setPermissionMode(modeId: string, agentId: string = this.activeAgentId) {
    const trimmed = modeId.trim() || 'default';
    const key = getPermissionSettingKeyForAgent(agentId, this.agents);
    this.settings = { ...this.settings, [key]: trimmed };
    await this.patchSettings({ [key]: trimmed });
  }

  async setProject(projectId: string | null) {
    if (!this.activeChatId) {
      this.pendingProjectId = projectId;
      this.syncPendingGitStateForProject(projectId);
      this.persistLastChatDefaults();
      void this.refreshSkills();
      return;
    }
    try {
      const updated = await api.updateChat(this.activeChatId, {
        project_id: projectId ?? ''
      });
      this.upsertChat(updated);
      this.pendingProjectId = updated.project_id;
      this.persistLastChatDefaults();
      void this.refreshActiveDiff();
      void this.refreshSkills();
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update repo');
    }
  }

  async refreshSkills() {
    const seq = ++this.skillsFetchSeq;
    this.skillsLoading = true;
    try {
      const res = await api.listSkills({
        chatId: this.activeChatId,
        projectId: this.activeProjectId,
        agentId: this.activeAgentId
      });
      if (seq === this.skillsFetchSeq) {
        this.skills = res.skills;
      }
    } catch {
      // ignore transient skill fetch errors
    } finally {
      if (seq === this.skillsFetchSeq) {
        this.skillsLoading = false;
      }
    }
  }

  async renameChat(chatId: string, title: string) {
    const trimmed = title.trim();
    if (!trimmed) return;
    try {
      const updated = await api.updateChat(chatId, { title: trimmed });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to rename chat');
    }
  }

  async togglePinChat(chatId: string) {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    try {
      const updated = await api.updateChat(chatId, { pinned: !chat.pinned });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update chat');
    }
  }

  async archiveChat(chatId: string) {
    try {
      if (this.isChatStreaming(chatId)) {
        await this.stopGeneration(chatId);
      }
      this.clearQueuedMessages(chatId);
      const targetChat = this.chats.find((c) => c.id === chatId) ?? null;
      const targetGitDiffBranch =
        this.activeChatId === chatId ? (this.activeGitDiff?.branch ?? null) : null;
      const updated = await api.updateChat(chatId, { archived: true });
      this.upsertChat(updated);
      if (this.activeChatId === chatId) {
        if (targetChat) {
          const inherited = extractChatDefaults(
            targetChat,
            this.projects,
            this.projectBranches,
            targetGitDiffBranch,
            'agy',
            this.settings.antigravity_model || 'neon'
          );
          this.applyPendingDefaults(inherited);
        }
        this.saveCurrentDrawerState();
        this.activeChatId = null;
        this.resetNewChatDrawerState();
        void swarmStore.syncForChat(this.activeChatId);
        this.persistUiState();
        this.messages = [];
        this.activeGitDiff = null;
        this.resetChangeGuideState();
        this.persistLastChatDefaults();
        if (this.pendingProjectId) {
          void this.refreshProjectBranches(this.pendingProjectId);
        }
      }
      this.showToast('Chat archived');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to archive chat');
    }
  }

  async unarchiveChat(chatId: string) {
    try {
      const updated = await api.updateChat(chatId, { archived: false });
      this.upsertChat(updated);
      this.showToast('Chat restored');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to restore chat');
    }
  }

  async deleteChat(chatId: string) {
    try {
      if (this.isChatStreaming(chatId)) {
        await this.stopGeneration(chatId);
      }
      this.clearQueuedMessages(chatId);
      const deletedChat = this.chats.find((c) => c.id === chatId) ?? null;
      const deletedGitDiffBranch =
        this.activeChatId === chatId ? (this.activeGitDiff?.branch ?? null) : null;
      await api.deleteChat(chatId);
      clearComposerDraft(chatId);
      clearChatDrawerState(chatId);
      swarmStore.clearChatViewState(chatId);
      this.chats = this.chats.filter((c) => c.id !== chatId);
      if (this.activeSideChatId === chatId) {
        this.activeSideChatId = null;
        this.sideChatMessages = [];
      }
      if (this.activeChatId === chatId) {
        if (deletedChat) {
          const inherited = extractChatDefaults(
            deletedChat,
            this.projects,
            this.projectBranches,
            deletedGitDiffBranch,
            'agy',
            this.settings.antigravity_model || 'neon'
          );
          this.applyPendingDefaults(inherited);
        }
        this.activeChatId = null;
        this.resetNewChatDrawerState();
        void swarmStore.syncForChat(this.activeChatId);
        this.persistUiState();
        this.messages = [];
        this.activeGitDiff = null;
        this.resetChangeGuideState();
        this.persistLastChatDefaults();
        if (this.pendingProjectId) {
          void this.refreshProjectBranches(this.pendingProjectId);
        }
      }
      this.showToast('Chat deleted');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete chat');
    }
  }

  async clearChat(chatId: string) {
    try {
      if (this.isChatStreaming(chatId)) {
        await this.stopGeneration(chatId);
      }
      this.clearQueuedMessages(chatId);
      await api.clearMessages(chatId);
      if (this.activeChatId === chatId) {
        this.messages = [];
      }
      const chat = this.chats.find((c) => c.id === chatId);
      if (chat) {
        this.upsertChat({
          ...chat,
          context_usage: null,
          last_message_preview: '',
          last_message_at: ''
        });
      }
      this.showToast('Messages cleared');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to clear messages');
    }
  }

  async resetChatContext(chatId: string) {
    try {
      await api.resetChatContext(chatId);
      this.updateChatContextUsage(chatId, null);
      this.showToast('Session context reset');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to reset context');
    }
  }

  // Context items attached to the next prompt
  attachContextItem(item: AttachedContextItem) {
    const exists = this.pendingContextItems.some(
      (c) => c.id === item.id || (c.kind === item.kind && c.ref_id === item.ref_id)
    );
    if (exists) {
      this.showToast(`"${item.title}" is already attached`);
      return;
    }
    this.pendingContextItems = [...this.pendingContextItems, item];
    this.showToast(`Attached ${item.title}`);
  }

  removeContextItem(id: string) {
    this.pendingContextItems = this.pendingContextItems.filter((c) => c.id !== id);
  }

  clearContextItems() {
    this.pendingContextItems = [];
  }

  restoreContextItems(items: AttachedContextItem[]) {
    if (items.length === 0) return;
    const merged = [...this.pendingContextItems];
    for (const item of items) {
      const exists = merged.some(
        (c) => c.id === item.id || (c.kind === item.kind && c.ref_id === item.ref_id)
      );
      if (!exists) {
        merged.push(item);
      }
    }
    this.pendingContextItems = merged;
  }

  private focusMainComposer() {
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('clankers:focus-composer'));
    }
  }

  private syncSideChatForActiveChat() {
    if (this.activeSideChat && this.activeSideChat.parent_chat_id !== this.activeChatId) {
      this.activeSideChatId = null;
      this.sideChatMessages = [];
    }
    if (this.pendingSideChat && this.pendingSideChat.parentChatId !== this.activeChatId) {
      this.pendingSideChat = null;
    }
  }

  quoteSelectionToComposer(quotedText: string, sourceMessageId?: string | null) {
    const trimmed = quotedText.trim();
    if (!trimmed) return;
    const item = buildQuoteContextItem(trimmed, { sourceMessageId });
    this.pendingContextItems = [...this.pendingContextItems, item];
    this.showToast('Quoted in reply');
    this.focusMainComposer();
  }

  startSideChat(quotedText: string, sourceMessageId?: string | null) {
    const trimmed = quotedText.trim();
    if (!trimmed || !this.activeChatId) return;
    this.activeSideChatId = null;
    this.sideChatMessages = [];
    this.pendingSideChat = {
      parentChatId: this.activeChatId,
      quotedText: trimmed,
      sourceMessageId: sourceMessageId ?? null,
      questionTarget: null
    };
    this.contextDrawerTab = 'sidechat';
    this.contextDrawerOpen = true;
  }

  startQuestionSideChat(params: {
    messageId: string;
    questionId: string;
    question: string;
    options: string[];
    selectedOption?: string | null;
  }) {
    if (!this.activeChatId) return;
    const quotedText = buildQuestionSideChatQuote({
      question: params.question,
      options: params.options,
      selectedOption: params.selectedOption
    });
    this.activeSideChatId = null;
    this.sideChatMessages = [];
    this.pendingSideChat = {
      parentChatId: this.activeChatId,
      quotedText,
      sourceMessageId: params.messageId,
      questionTarget: {
        parentChatId: this.activeChatId,
        messageId: params.messageId,
        questionId: params.questionId,
        questionText: params.question
      }
    };
    this.contextDrawerTab = 'sidechat';
    this.contextDrawerOpen = true;
  }

  async openSideChat(sideChatId: string) {
    const target = this.chats.find((c) => c.id === sideChatId);
    if (!target) return;
    if (target.parent_chat_id && target.parent_chat_id !== this.activeChatId) {
      await this.selectChat(target.parent_chat_id);
    }
    this.pendingSideChat = null;
    this.activeSideChatId = sideChatId;
    this.contextDrawerTab = 'sidechat';
    this.contextDrawerOpen = true;
    this.sideChatLoading = true;
    try {
      const msgs = await api.listMessages(sideChatId);
      if (this.activeSideChatId === sideChatId) {
        this.sideChatMessages = mergeLoadedMessages(msgs, this.sideChatMessages, sideChatId);
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to load side chat');
    } finally {
      if (this.activeSideChatId === sideChatId) {
        this.sideChatLoading = false;
      }
    }
  }

  closeSideChat() {
    this.activeSideChatId = null;
    this.sideChatMessages = [];
    this.pendingSideChat = null;
  }

  async sendSideChatMessage(content: string): Promise<boolean> {
    if (!this.ready && this.initPromise) {
      await this.initPromise;
    }
    const trimmed = content.trim();
    if (!trimmed) return false;

    const parentChat = this.activeChat;
    if (!parentChat) return false;

    let sideChatId = this.activeSideChatId;
    let seedContextItems: AttachedContextItem[] = [];

    if (!sideChatId) {
      if (this.creatingSideChat) return false;
      const draft = this.pendingSideChat;
      const quotedText = draft?.quotedText?.trim() ?? '';
      this.creatingSideChat = true;
      try {
        const created = await api.createChat({
          title: buildSideChatTitle(quotedText || trimmed),
          model: parentChat.model,
          agent_id: parentChat.agent_id,
          project_id: parentChat.project_id,
          branch: parentChat.branch,
          worktree_path: parentChat.worktree_path,
          use_worktree: false,
          parent_chat_id: parentChat.id,
          quoted_text: quotedText || null
        });
        this.upsertChat(created);
        if (draft?.questionTarget) {
          this.sideChatQuestionTargets = {
            ...this.sideChatQuestionTargets,
            [created.id]: draft.questionTarget
          };
        }
        this.activeSideChatId = created.id;
        this.sideChatMessages = [];
        this.pendingSideChat = null;
        sideChatId = created.id;
        seedContextItems = [
          buildSideChatSeedContextItem(quotedText, parentChat.title, this.messages, {
            isQuestionRefinement: Boolean(draft?.questionTarget)
          })
        ];
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to start side chat', 5000);
        return false;
      } finally {
        this.creatingSideChat = false;
      }
    }

    if (this.isChatStreaming(sideChatId)) return false;

    const sideChat = this.chats.find((c) => c.id === sideChatId);
    this.startMessageStream(sideChatId, {
      content: trimmed,
      model: sideChat?.model || parentChat.model,
      agentId: sideChat?.agent_id || parentChat.agent_id,
      attachments: [],
      contextItems: seedContextItems
    });
    return true;
  }

  async stopSideChatGeneration() {
    if (!this.activeSideChatId) return;
    await this.stopGeneration(this.activeSideChatId);
  }

  addSideChatOutcomeToMainChat(
    outcomeText: string,
    quotedText?: string,
    sideChatId?: string | null,
    opts?: { focusComposer?: boolean; toastMessage?: string }
  ) {
    const trimmedOutcome = outcomeText.trim();
    if (!trimmedOutcome) return;
    const effectiveQuote = (quotedText ?? this.activeSideChatQuotedText).trim();
    const effectiveSideChatId = sideChatId ?? this.activeSideChatId;
    const item = buildSideChatOutcomeContextItem(effectiveQuote, trimmedOutcome, {
      sideChatId: effectiveSideChatId
    });
    // Replace any existing outcome from the same side chat so re-inserting updates it cleanly
    this.pendingContextItems = [
      ...this.pendingContextItems.filter((c) => c.id !== item.id),
      item
    ];
    this.showToast(opts?.toastMessage ?? 'Added side chat outcome to chat');
    if (opts?.focusComposer !== false) {
      this.focusMainComposer();
    }
  }

  applySideChatOutcomeToQuestion(
    outcomeText: string,
    quotedText?: string,
    sideChatId?: string | null
  ) {
    const trimmedOutcome = outcomeText.trim();
    if (!trimmedOutcome) return;
    const target = this.activeSideChatQuestionTarget;
    if (!target) {
      this.addSideChatOutcomeToMainChat(trimmedOutcome, quotedText, sideChatId);
      return;
    }
    const effectiveSideChatId = sideChatId ?? this.activeSideChatId;
    this.addSideChatOutcomeToMainChat(trimmedOutcome, quotedText, effectiveSideChatId, {
      focusComposer: false,
      toastMessage: 'Sent refined answer to options card'
    });
    this.questionOutcomeSeq += 1;
    this.questionSideChatOutcome = {
      seq: this.questionOutcomeSeq,
      messageId: target.messageId,
      questionId: target.questionId,
      outcomeText: trimmedOutcome,
      sideChatId: effectiveSideChatId
    };
  }

  clearQuestionSideChatOutcome(seq: number) {
    if (this.questionSideChatOutcome?.seq === seq) {
      this.questionSideChatOutcome = null;
    }
  }

  async deleteSideChat(sideChatId: string) {
    const target = this.chats.find((c) => c.id === sideChatId);
    if (!target) return;
    try {
      if (this.isChatStreaming(sideChatId)) {
        await this.stopGeneration(sideChatId);
      }
      await api.deleteChat(sideChatId);
      this.chats = this.chats.filter((c) => c.id !== sideChatId);
      if (this.sideChatQuestionTargets[sideChatId]) {
        const nextTargets = { ...this.sideChatQuestionTargets };
        delete nextTargets[sideChatId];
        this.sideChatQuestionTargets = nextTargets;
      }
      if (this.activeSideChatId === sideChatId) {
        this.activeSideChatId = null;
        this.sideChatMessages = [];
      }
      this.showToast('Side chat deleted');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete side chat');
    }
  }

  removeQueuedMessage(chatId: string, messageId: string): QueuedMessage | null {
    const res = removeQueuedMessage(this.queuedMessagesByChat, chatId, messageId);
    this.queuedMessagesByChat = res.queues;
    return res.removed;
  }

  clearQueuedMessages(chatId: string) {
    this.queuedMessagesByChat = clearChatQueue(this.queuedMessagesByChat, chatId);
  }

  sendQueuedMessageNow(chatId: string, messageId?: string): boolean {
    if (!chatId || this.isChatStreaming(chatId)) return false;
    let target: QueuedMessage | null = null;
    if (messageId) {
      const res = removeQueuedMessage(this.queuedMessagesByChat, chatId, messageId);
      this.queuedMessagesByChat = res.queues;
      target = res.removed;
    } else {
      const res = dequeueChatMessage(this.queuedMessagesByChat, chatId);
      this.queuedMessagesByChat = res.queues;
      target = res.next;
    }
    if (!target) return false;
    const chat = this.chats.find((c) => c.id === chatId);
    this.startMessageStream(chatId, {
      content: target.content,
      model: chat?.model || target.model,
      agentId: chat?.agent_id || target.agentId,
      attachments: target.attachments,
      contextItems: target.contextItems
    });
    return true;
  }

  /** Only chats launched from Team cards are synced back to the Team Brain. */
  private reportTeamChatOutcome(chatId: string, status: 'completed' | 'blocked', detail?: string) {
    if (!teamStore.isTrackedChat(chatId)) return;
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const projectName = this.projects.find((p) => p.id === chat.project_id)?.name ?? null;
    void teamStore.reportChatOutcome({
      chatId,
      title: chat.title,
      projectName,
      status,
      summary: detail || chat.last_message_preview || null,
      cardId: teamStore.cardIdForChat(chatId)
    });
  }

  private drainNextQueuedMessage(chatId: string) {
    if (!chatId || this.isChatStreaming(chatId)) return;
    if (!this.chats.some((c) => c.id === chatId)) {
      this.clearQueuedMessages(chatId);
      return;
    }
    const { next, queues } = dequeueChatMessage(this.queuedMessagesByChat, chatId);
    if (!next) return;
    this.queuedMessagesByChat = queues;
    const chat = this.chats.find((c) => c.id === chatId);
    this.startMessageStream(chatId, {
      content: next.content,
      model: chat?.model || next.model,
      agentId: chat?.agent_id || next.agentId,
      attachments: next.attachments,
      contextItems: next.contextItems
    });
  }

  private startMessageStream(
    chatId: string,
    payload: {
      content: string;
      model: string;
      agentId: string;
      attachments: Attachment[];
      contextItems: AttachedContextItem[];
    }
  ) {
    const abort = new AbortController();
    this.streamAborts.set(chatId, abort);
    this.sseStreamingChatIds.add(chatId);
    this.activeStreams = startChatStream(this.activeStreams, chatId, 'sse');

    void this.runMessageStream(chatId, payload, abort);
  }

  // --- Team workspace ---------------------------------------------------------

  openTeam(personaId: string | 'all') {
    teamStore.setFilter(personaId);
    this.workspaceView = 'team';
    this.sidebarTab = 'team';
    this.persistUiState();
  }

  showChatWorkspace() {
    this.workspaceView = 'chat';
    this.sidebarTab = 'chats';
    this.persistUiState();
  }

  /**
   * Applies a Team card's chat setup to the pending new chat. Cards may come from a remote
   * brain whose project/agent ids don't exist here; those fall back to the current defaults.
   */
  applyChatPreset(preset: ChatPreset) {
    if (this.activeChatId) return;
    const warnings: string[] = [];

    let gitTargetKnown = Boolean(this.pendingProjectId);
    if (preset.projectId) {
      const project = this.projects.find((p) => p.id === preset.projectId);
      if (project) {
        this.pendingProjectId = project.id;
        this.syncPendingGitStateForProject(project.id);
      } else {
        gitTargetKnown = false;
        warnings.push(`repo "${preset.projectId}"`);
      }
    }
    // A branch named for an unknown remote repo is meaningless against the local default repo.
    if (gitTargetKnown) {
      if (preset.branch) this.pendingBranch = preset.branch;
      if (typeof preset.useWorktree === 'boolean') this.pendingUseWorktree = preset.useWorktree;
    }

    if (preset.agentId) {
      const agent = this.agents.find((a) => a.id === preset.agentId && a.enabled);
      if (agent) {
        this.pendingAgentId = agent.id;
        this.pendingModel = preset.model || agent.default_model || this.pendingModel;
      } else {
        warnings.push(`agent "${preset.agentId}"`);
      }
    } else if (preset.model) {
      this.pendingModel = preset.model;
    }

    const parsedEffort = parseModelEffort(this.pendingModel).effort;
    if (parsedEffort) this.setEffort(parsedEffort);

    if (warnings.length > 0) {
      this.showToast(`Unknown ${warnings.join(' and ')} on this machine — using your defaults`, {
        variant: 'info',
        durationMs: 6000
      });
    }
    void this.refreshSkills();
  }

  /** Opens http(s) URLs externally; anything else is refused. */
  openExternalUrl(raw: string): boolean {
    let url: URL;
    try {
      url = new URL(raw.trim());
    } catch {
      this.showToast(`Invalid link: ${raw}`, { variant: 'error' });
      return false;
    }
    if (url.protocol !== 'http:' && url.protocol !== 'https:') {
      this.showToast('Only http:// and https:// links can be opened', { variant: 'error' });
      return false;
    }
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(url.href);
    } else {
      window.open(url.href, '_blank', 'noopener,noreferrer');
    }
    return true;
  }

  /** Runs a Team card's primary action. `mode: 'edit'` drafts a start_chat card without sending. */
  async startChatFromCard(card: TeamActionCard, mode: 'send' | 'edit' = 'send'): Promise<boolean> {
    switch (card.actionType) {
      case 'open_chat': {
        const chatId = card.chatId ?? card.startedChatId;
        const chat = chatId ? this.chats.find((c) => c.id === chatId) : undefined;
        if (!chatId || !chat) {
          this.showToast(`The chat for ${card.refCode} isn't on this machine`, { variant: 'error' });
          return false;
        }
        await this.selectChat(chatId);
        if (card.status === 'pending') {
          const projectName = this.projects.find((p) => p.id === chat.project_id)?.name ?? null;
          await teamStore.markCardStarted(card.id, chatId, chat.title, projectName);
        }
        return true;
      }
      case 'open_url': {
        if (!card.url) {
          this.showToast(`${card.refCode} has no link to open`, { variant: 'error' });
          return false;
        }
        if (!this.openExternalUrl(card.url)) return false;
        // Acting on a link card resolves it so it stops counting as pending.
        if (card.status === 'pending') await teamStore.markCardStarted(card.id, null);
        return true;
      }
      case 'confirm': {
        await teamStore.approveCard(card.id);
        return true;
      }
      case 'start_chat':
        return mode === 'edit' ? this.draftChatFromCard(card) : this.sendChatFromCard(card);
    }
  }

  private async sendChatFromCard(card: TeamActionCard): Promise<boolean> {
    const contextItems = card.contextItem ? [card.contextItem] : [];
    if (!card.suggestedPrompt.trim() && contextItems.length === 0) {
      return this.draftChatFromCard(card);
    }
    this.newChat();
    this.applyChatPreset(card);
    const started = await this.sendMessage(card.suggestedPrompt, [], contextItems);
    const chatId = this.activeChatId;
    if (!started || !chatId) {
      throw new Error(`Could not start a chat for ${card.refCode}`);
    }
    const chat = this.activeChat;
    await teamStore.markCardStarted(
      card.id,
      chatId,
      chat?.title && chat.title !== 'New Chat' ? chat.title : card.title,
      this.activeProject?.name ?? null
    );
    this.showToast(`Started chat for ${card.refCode}`, { variant: 'success' });
    return true;
  }

  private draftChatFromCard(card: TeamActionCard): boolean {
    this.newChat();
    this.applyChatPreset(card);
    this.pendingContextItems = card.contextItem ? [card.contextItem] : [];
    saveComposerDraft(null, card.suggestedPrompt);
    this.composerPrefill = { text: card.suggestedPrompt, version: ++this.composerPrefillSeq };
    this.pendingTeamCardLink = { cardId: card.id, title: card.title };
    return true;
  }

  dismissTeamCardLink() {
    this.pendingTeamCardLink = null;
  }

  consumeComposerPrefill(version: number): string | null {
    const prefill = this.composerPrefill;
    if (!prefill || prefill.version !== version) return null;
    this.composerPrefill = null;
    return prefill.text;
  }

  async sendMessage(
    content: string,
    attachments: Attachment[] = [],
    contextItems?: AttachedContextItem[]
  ): Promise<boolean> {
    if (!this.ready && this.initPromise) {
      await this.initPromise;
    }

    const trimmed = content.trim();
    const itemsToSend = contextItems ?? [...this.pendingContextItems];
    if (!trimmed && attachments.length === 0 && itemsToSend.length === 0) return false;

    let chatId = this.activeChatId;
    if (!chatId && this.creatingChat) return false;

    const model = this.activeModel;
    const agentId = this.activeAgentId;

    if (chatId && this.isChatStreaming(chatId)) {
      this.nextQueueSeq += 1;
      const queued: QueuedMessage = {
        id: `q-${Date.now()}-${this.nextQueueSeq}`,
        chatId,
        content,
        attachments: [...attachments],
        contextItems: [...itemsToSend],
        model,
        agentId,
        createdAt: Date.now()
      };
      this.queuedMessagesByChat = enqueueChatMessage(this.queuedMessagesByChat, queued);
      if (!contextItems) {
        this.pendingContextItems = [];
      }
      return true;
    }

    if (!chatId) {
      const pendingProjectId = this.pendingProjectId;
      const pendingBranch = this.pendingBranch;
      const pendingUseWorktree = this.pendingUseWorktree;
      const hasGitProject = Boolean(
        pendingProjectId &&
          (this.projectBranches[pendingProjectId]?.is_git_repo ?? true)
      );
      this.creatingChat = true;
      try {
        const created = await api.createChat({
          title: 'New Chat',
          model,
          agent_id: agentId,
          project_id: pendingProjectId,
          branch: hasGitProject ? pendingBranch : null,
          use_worktree: hasGitProject ? pendingUseWorktree : false,
          worktree_hint: hasGitProject ? buildWorktreeHint(trimmed) : null
        });
        this.upsertChat(created);
        if (this.activeChatId === null) {
          this.saveCurrentDrawerState();
          moveChatDrawerState(null, created.id);
          this.activeChatId = created.id;
          void swarmStore.syncForChat(this.activeChatId);
          this.persistUiState();
          this.messages = [];
        }
        chatId = created.id;
        const link = this.pendingTeamCardLink;
        if (link) {
          this.pendingTeamCardLink = null;
          const projectName =
            this.projects.find((p) => p.id === created.project_id)?.name ?? null;
          void teamStore.markCardStarted(link.cardId, created.id, link.title, projectName);
        }
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to create chat', 5000);
        return false;
      } finally {
        this.creatingChat = false;
      }
    }

    this.persistLastChatDefaults();

    if (!contextItems) {
      this.pendingContextItems = [];
    }

    this.startMessageStream(chatId, {
      content,
      model,
      agentId,
      attachments,
      contextItems: itemsToSend
    });

    return true;
  }

  private async runMessageStream(
    chatId: string,
    payload: {
      content: string;
      model: string;
      agentId: string;
      attachments: Attachment[];
      contextItems: AttachedContextItem[];
    },
    abort: AbortController
  ) {
    let streamErrored = false;
    try {
      await api.streamMessage(
        chatId,
        {
          content: payload.content,
          model: payload.model,
          agent_id: payload.agentId,
          attachments: payload.attachments,
          context_items: payload.contextItems
        },
        {
          onUserMessage: (msg) => {
            if (this.activeChatId === chatId && !this.messages.some((m) => m.id === msg.id)) {
              this.messages = [...this.messages, msg];
            }
            if (
              this.activeSideChatId === chatId &&
              !this.sideChatMessages.some((m) => m.id === msg.id)
            ) {
              this.sideChatMessages = [...this.sideChatMessages, msg];
            }
          },
          onChatUpdated: (updated) => {
            this.upsertChat(updated);
          },
          onDelta: (text) => {
            this.activeStreams = appendChatStreamDelta(this.activeStreams, chatId, text);
          },
          onThought: (text) => {
            this.activeStreams = appendChatStreamThought(this.activeStreams, chatId, text);
          },
          onToolCall: (toolCall) => {
            this.activeStreams = upsertChatStreamToolCall(this.activeStreams, chatId, toolCall);
          },
          onPlan: (entries) => {
            this.activeStreams = setChatStreamPlan(this.activeStreams, chatId, entries);
          },
          onUsage: (usage) => {
            this.updateChatContextUsage(chatId, usage);
            this.activeStreams = setChatStreamUsage(this.activeStreams, chatId, usage);
          },
          onDone: (assistantMsg) => {
            if (assistantMsg && this.activeChatId === chatId) {
              if (!this.messages.some((m) => m.id === assistantMsg.id)) {
                this.messages = [...this.messages, assistantMsg];
              }
            }
            if (assistantMsg && this.activeSideChatId === chatId) {
              if (!this.sideChatMessages.some((m) => m.id === assistantMsg.id)) {
                this.sideChatMessages = [...this.sideChatMessages, assistantMsg];
              }
            }
            const existing = this.chats.find((c) => c.id === chatId);
            if (existing && assistantMsg) {
              this.upsertChat({
                ...existing,
                last_message_preview: assistantMsg.content.slice(0, 120),
                last_message_at: assistantMsg.created_at,
                updated_at: assistantMsg.created_at
              });
            }
          },
          onError: (err) => {
            streamErrored = true;
            this.showToast(err, 5000);
          }
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        streamErrored = true;
        this.showToast(e?.message || 'Streaming failed', 5000);
      }
    } finally {
      const isCurrentStream = this.streamAborts.get(chatId) === abort;
      if (isCurrentStream) {
        this.streamAborts.delete(chatId);
        this.sseStreamingChatIds.delete(chatId);
        this.activeStreams = endChatStream(this.activeStreams, chatId);
      }
      if (this.activeChatId === chatId) {
        void this.refreshActiveDiff();
      }
      if (payload.agentId === 'agy') {
        void this.refreshAntigravityUsage(true);
      }
      // Refresh messages from DB if aborted mid-stream so partial saved message appears
      if (abort.signal.aborted && this.activeChatId === chatId) {
        try {
          this.messages = await api.listMessages(chatId);
        } catch {
          // ignore
        }
      }
      if (abort.signal.aborted && this.activeSideChatId === chatId) {
        try {
          this.sideChatMessages = await api.listMessages(chatId);
        } catch {
          // ignore
        }
      }
      if (isCurrentStream && !abort.signal.aborted) {
        this.reportTeamChatOutcome(chatId, streamErrored ? 'blocked' : 'completed');
      }
      if (isCurrentStream && !abort.signal.aborted && !streamErrored) {
        this.drainNextQueuedMessage(chatId);
      }
    }
  }

  async regenerateLastMessage() {
    const chatId = this.activeChatId;
    if (!chatId || this.isChatStreaming(chatId)) return;

    // Optimistically drop last assistant message
    if (this.messages.length > 0 && this.messages[this.messages.length - 1].role === 'assistant') {
      this.messages = this.messages.slice(0, -1);
    }

    const abort = new AbortController();
    this.streamAborts.set(chatId, abort);
    this.sseStreamingChatIds.add(chatId);
    this.activeStreams = startChatStream(this.activeStreams, chatId, 'sse');

    let streamErrored = false;
    try {
      await api.regenerateMessage(
        chatId,
        { model: this.activeModel },
        {
          onChatUpdated: (updated) => this.upsertChat(updated),
          onDelta: (text) => {
            this.activeStreams = appendChatStreamDelta(this.activeStreams, chatId, text);
          },
          onThought: (text) => {
            this.activeStreams = appendChatStreamThought(this.activeStreams, chatId, text);
          },
          onToolCall: (toolCall) => {
            this.activeStreams = upsertChatStreamToolCall(this.activeStreams, chatId, toolCall);
          },
          onPlan: (entries) => {
            this.activeStreams = setChatStreamPlan(this.activeStreams, chatId, entries);
          },
          onUsage: (usage) => {
            this.updateChatContextUsage(chatId, usage);
            this.activeStreams = setChatStreamUsage(this.activeStreams, chatId, usage);
          },
          onDone: (assistantMsg) => {
            if (assistantMsg && this.activeChatId === chatId) {
              if (!this.messages.some((m) => m.id === assistantMsg.id)) {
                this.messages = [...this.messages, assistantMsg];
              }
            }
          },
          onError: (err) => {
            streamErrored = true;
            this.showToast(err, 5000);
          }
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        streamErrored = true;
        this.showToast(e?.message || 'Regeneration failed', 5000);
      }
    } finally {
      const isCurrentStream = this.streamAborts.get(chatId) === abort;
      if (isCurrentStream) {
        this.streamAborts.delete(chatId);
        this.sseStreamingChatIds.delete(chatId);
        this.activeStreams = endChatStream(this.activeStreams, chatId);
      }
      if (this.activeChatId === chatId) {
        void this.refreshActiveDiff();
      }
      if (this.activeAgentId === 'agy') {
        void this.refreshAntigravityUsage(true);
      }
      if (isCurrentStream && !abort.signal.aborted && !streamErrored) {
        this.drainNextQueuedMessage(chatId);
      }
    }
  }

  async stopGeneration(targetChatId?: string) {
    const chatId = targetChatId ?? this.activeChatId;
    if (!chatId || !this.isChatStreaming(chatId)) return;
    try {
      await api.stopChat(chatId);
    } catch {
      // ignore
    }
    this.streamAborts.get(chatId)?.abort();
    if (!this.sseStreamingChatIds.has(chatId)) {
      this.activeStreams = endChatStream(this.activeStreams, chatId);
    }
  }

  async editMessage(messageId: string, content: string) {
    try {
      const updated = await api.updateMessage(messageId, content);
      this.messages = this.messages.map((m) => (m.id === messageId ? updated : m));
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update message');
    }
  }

  async deleteMessage(messageId: string) {
    try {
      await api.deleteMessage(messageId);
      this.messages = this.messages.filter((m) => m.id !== messageId);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete message');
    }
  }

  async uploadAttachment(file: { name: string; mime: string; base64: string }): Promise<Attachment> {
    return api.uploadAttachment(file);
  }

  async uploadAttachmentRaw(file: File): Promise<Attachment> {
    return api.uploadAttachmentRaw(file);
  }

  // Agents Registry
  async refreshAgents() {
    try {
      const list = await api.listAgents();
      this.agents = list;
      if (!list.some((a) => a.id === this.pendingAgentId) && list.length > 0) {
        this.pendingAgentId = list[0].id;
      }
    } catch {
      // ignore background error
    }
  }

  async upsertAgent(req: UpsertAgentRequest): Promise<AgentStatusView> {
    const exists = this.agents.some((a) => a.id === req.id);
    const saved = exists
      ? await api.updateAgent(req.id, req)
      : await api.createAgent(req);
    await this.refreshAgents();
    this.showToast(`Saved agent "${saved.name}"`);
    return saved;
  }

  async deleteAgent(id: string) {
    await api.deleteAgent(id);
    this.agents = this.agents.filter((a) => a.id !== id);
    if (this.pendingAgentId === id) {
      this.pendingAgentId = this.agents[0]?.id || 'agy';
    }
    this.showToast('Agent deleted');
  }

  // Permissions (ACP request_permission)
  async refreshPermissions() {
    try {
      this.pendingPermissions = await api.listPermissions();
    } catch {
      // ignore background error
    }
  }

  async respondPermission(
    id: string,
    outcome: 'selected' | 'cancelled',
    optionId?: string
  ) {
    try {
      await api.respondPermission(id, { outcome, option_id: optionId });
      this.pendingPermissions = this.pendingPermissions.filter((p) => p.id !== id);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to send permission response');
    }
  }

  // Approvals (Linear / Slack mutation gate)
  async refreshApprovals() {
    try {
      const list = await api.listApprovals();
      this.pendingApprovals = list.filter((a) => a.status === 'pending');
    } catch {
      // ignore background error
    }
  }

  async respondApproval(
    id: string,
    decision: 'approve' | 'reject',
    editedPayload?: any,
    reason?: string
  ) {
    try {
      await api.respondApproval(id, {
        decision,
        edited_payload: editedPayload,
        reason
      });
      this.pendingApprovals = this.pendingApprovals.filter((a) => a.id !== id);
      this.showToast(decision === 'approve' ? 'Action approved' : 'Action rejected');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to respond to approval');
    }
  }

  // Git diff & Handoff
  async refreshActiveDiff() {
    const chatId = this.activeChatId;
    if (!chatId) {
      this.activeGitDiff = null;
      this.activeChangeGuide = null;
      return;
    }
    this.loadingGitDiff = true;
    try {
      const diff = await api.getChatDiff(chatId);
      if (this.activeChatId === chatId) {
        this.activeGitDiff = diff;
      }
    } catch (e: any) {
      if (this.activeChatId === chatId) {
        this.activeGitDiff = {
          available: false,
          repo_root: null,
          branch: null,
          files: [],
          raw_diff: '',
          truncated: false,
          summary: 'Failed to load git diff',
          error: e?.message || 'Failed to load git diff'
        };
      }
    } finally {
      this.loadingGitDiff = false;
      if (this.activeChatId === chatId && this.isChangesTabOpen()) void this.refreshActiveGuide();
    }
  }

  private isChangesTabOpen(): boolean {
    return this.contextDrawerOpen && this.contextDrawerTab === 'diff';
  }

  /** Live `chat:diff` events arrive in bursts during agent edits; coalesce them. */
  private scheduleGuideRefresh() {
    if (!this.isChangesTabOpen()) return;
    if (this.guideRefreshTimer) clearTimeout(this.guideRefreshTimer);
    this.guideRefreshTimer = setTimeout(() => {
      this.guideRefreshTimer = null;
      void this.refreshActiveGuide();
    }, 700);
  }

  /** Drop all guide state for the previous chat so in-flight work can't leak into the next one. */
  private resetChangeGuideState() {
    this.guideLoadSeq++;
    this.guideGenerateSeq++;
    if (this.guideRefreshTimer) clearTimeout(this.guideRefreshTimer);
    this.guideRefreshTimer = null;
    this.activeChangeGuide = null;
    this.loadingChangeGuide = false;
    this.generatingChangeGuide = false;
    this.diffFocusPath = null;
  }

  async refreshActiveGuide(scope?: ChangeGuideScope) {
    if (scope) this.changeGuideScope = scope;
    const chatId = this.activeChatId;
    if (!chatId) {
      this.activeChangeGuide = null;
      return;
    }
    const seq = ++this.guideLoadSeq;
    const requestedScope = this.changeGuideScope;
    this.loadingChangeGuide = true;
    try {
      const guide = await api.getChatGuide(chatId, requestedScope);
      if (seq !== this.guideLoadSeq || this.activeChatId !== chatId) return;
      const current = this.activeChangeGuide;
      // A refresh issued before an AI generation finished can return the stale instant guide for the same diff.
      const wouldDowngradeAi =
        current?.source === 'ai' &&
        guide.source !== 'ai' &&
        current.diff_fingerprint === guide.diff_fingerprint &&
        current.requested_scope === guide.requested_scope;
      this.activeChangeGuide = wouldDowngradeAi
        ? { ...current, reviewed_files: guide.reviewed_files }
        : guide;
    } catch (e: any) {
      if (seq === this.guideLoadSeq && this.activeChatId === chatId) {
        this.activeChangeGuide = this.failedGuide(requestedScope, e?.message || 'Failed to load change guide');
      }
    } finally {
      if (seq === this.guideLoadSeq) this.loadingChangeGuide = false;
    }
  }

  async generateActiveGuide() {
    const chatId = this.activeChatId;
    if (!chatId || this.generatingChangeGuide) return;
    const seq = ++this.guideGenerateSeq;
    this.generatingChangeGuide = true;
    try {
      const guide = await api.generateChatGuide(chatId, this.changeGuideScope);
      if (seq !== this.guideGenerateSeq || this.activeChatId !== chatId) return;
      this.activeChangeGuide = guide;
      if (guide.source !== 'ai') {
        this.showToast(guide.error || 'AI guide unavailable — showing instant guide', 4000);
      }
    } catch (e: any) {
      if (seq === this.guideGenerateSeq && this.activeChatId === chatId) {
        this.showToast(e?.message || 'Failed to generate AI guide', 5000);
      }
    } finally {
      if (seq === this.guideGenerateSeq) this.generatingChangeGuide = false;
    }
  }

  async toggleGuideFileReviewed(path: string) {
    const chatId = this.activeChatId;
    const guide = this.activeChangeGuide;
    if (!chatId || !guide?.available) return;
    const previous = guide.reviewed_files;
    const next = toggleReviewedPath(previous, path);
    this.activeChangeGuide = { ...guide, reviewed_files: next };
    try {
      await api.updateChatGuideReviewed(chatId, guide.diff_fingerprint, next);
    } catch (e: any) {
      const current = this.activeChangeGuide;
      if (current && current.diff_fingerprint === guide.diff_fingerprint) {
        this.activeChangeGuide = { ...current, reviewed_files: previous };
      }
      this.showToast(e?.message || 'Failed to save reviewed state', 4000);
    }
  }

  setGuideDisplayOption<K extends keyof GuideDisplayOptions>(key: K, value: GuideDisplayOptions[K]) {
    this.guideDisplayOptions = { ...this.guideDisplayOptions, [key]: value };
    saveDisplayOptions(
      typeof localStorage !== 'undefined' ? localStorage : null,
      this.guideDisplayOptions
    );
  }

  openFileInDiff(path: string) {
    this.changesView = 'diff';
    this.diffFocusPath = path;
  }

  private failedGuide(scope: ChangeGuideScope, error: string): ChangeGuideResponse {
    return {
      available: false,
      error,
      source: 'deterministic',
      scope: scope === 'branch' ? 'branch' : 'uncommitted',
      requested_scope: scope,
      branch: null,
      base_ref: null,
      diff_fingerprint: '',
      generated_at: '',
      title: '',
      summary: '',
      overall_risk: 'low',
      overall_reversibility: 'two_way',
      stats: {
        reviewable_additions: 0,
        reviewable_deletions: 0,
        total_additions: 0,
        total_deletions: 0,
        must_review_files: 0,
        skim_files: 0,
        low_priority_files: 0
      },
      chapters: [],
      low_priority: { summary: '', files: [] },
      reviewed_files: [],
      raw_diff: '',
      truncated: false
    };
  }

  async handoffChat(req: HandoffRequest, autoSend = true): Promise<HandoffResponse | null> {
    const sourceId = this.activeChatId;
    if (!sourceId) return null;
    try {
      const res = await api.createHandoff(sourceId, req);
      this.upsertChat(res.chat);
      this.handoffModalOpen = false;
      await this.selectChat(res.chat.id);
      this.showToast(`Handed off to ${res.chat.agent_id}`);
      if (autoSend && res.initial_prompt.trim()) {
        void this.sendMessage(res.initial_prompt);
      }
      return res;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to create handoff thread');
      return null;
    }
  }

  openContextDrawer(tab?: ContextDrawerTab) {
    if (tab) this.contextDrawerTab = tab;
    this.contextDrawerOpen = true;
    this.persistUiState();
    if (this.contextDrawerTab === 'diff') {
      void this.refreshActiveDiff();
    }
  }

  toggleContextDrawer(tab?: ContextDrawerTab) {
    // The drawer only renders inside the chat workspace, so from Team it always opens.
    if (this.workspaceView === 'team') {
      this.showChatWorkspace();
      this.contextDrawerOpen = true;
      if (tab) this.contextDrawerTab = tab;
      this.persistUiState();
      if (this.contextDrawerTab === 'diff') void this.refreshActiveDiff();
      return;
    }
    if (tab && this.contextDrawerOpen && this.contextDrawerTab !== tab) {
      this.contextDrawerTab = tab;
      this.persistUiState();
      if (tab === 'diff') void this.refreshActiveDiff();
      return;
    }
    this.contextDrawerOpen = !this.contextDrawerOpen;
    if (this.contextDrawerOpen) {
      this.contextDrawerTab = tab ?? 'home';
      if (this.contextDrawerTab === 'diff') void this.refreshActiveDiff();
    }
    this.persistUiState();
  }

  // Projects
  openCreateProject() {
    this.editingProject = null;
    this.projectModalOpen = true;
  }

  openEditProject(project: Project) {
    this.editingProject = project;
    this.projectModalOpen = true;
  }

  async createProject(body: {
    name: string;
    description?: string;
    path?: string | null;
    color?: string;
  }) {
    const created = await api.createProject(body);
    this.projects = [...this.projects, created].sort((a, b) => a.name.localeCompare(b.name));
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast(`Added repo "${created.name}"`);
    return created;
  }

  async updateProject(
    id: string,
    body: { name?: string; description?: string; path?: string; color?: string }
  ) {
    const updated = await api.updateProject(id, body);
    this.projects = this.projects
      .map((p) => (p.id === id ? updated : p))
      .sort((a, b) => a.name.localeCompare(b.name));
    this.projectModalOpen = false;
    this.editingProject = null;
    if (body.path !== undefined) {
      void this.refreshProjectBranches(id);
    }
    this.showToast(`Updated repo "${updated.name}"`);
    return updated;
  }

  async deleteProject(id: string) {
    await api.deleteProject(id);
    this.projects = this.projects.filter((p) => p.id !== id);
    this.chats = this.chats.map((c) => (c.project_id === id ? { ...c, project_id: null } : c));
    if (this.pendingProjectId === id) {
      this.pendingProjectId = null;
      this.pendingBranch = null;
      this.pendingUseWorktree = false;
      this.persistLastChatDefaults();
    }
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast('Repo removed');
  }

  openSettings(tab?: SettingsTab) {
    if (tab) {
      this.settingsTab = tab;
    }
    this.settingsOpen = true;
    this.persistUiState();
  }

  // Settings & Integrations
  async patchSettings(patch: Partial<AppSettings>) {
    try {
      this.settings = { ...DEFAULT_SETTINGS, ...(await api.patchSettings(patch)) };
      if (
        patch.linear_api_key !== undefined ||
        patch.slack_bot_token !== undefined
      ) {
        this.externalConfigVersion += 1;
        await this.refreshExternalStatus();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to save settings');
    }
  }

  async refreshIntegrations() {
    try {
      this.integrations = await api.getIntegrationsStatus();
    } catch {
      // ignore background error
    }
  }

  async refreshExternalStatus() {
    try {
      this.externalStatus = await api.getExternalStatus();
    } catch {
      // ignore background error
    }
  }

  async refreshProviderModels(refresh = false) {
    try {
      this.providerModels = await api.getIntegrationsModels(refresh);
      if (
        !this.activeChatId &&
        this.pendingAgentId === 'agy' &&
        !isAntigravityProviderDetected(this.providerModels, this.agents, this.integrations) &&
        isClaudeProviderDetected(this.providerModels, this.agents, this.integrations)
      ) {
        const claudeId = resolveClaudeAgentId(this.agents);
        const claudeFamilies = buildModelFamiliesForAgent(claudeId, this.providerModels, this.agents);
        const defaultFamily = claudeFamilies.find((f) => f.isDefault) ?? claudeFamilies[0];
        this.pendingAgentId = claudeId;
        if (defaultFamily) {
          this.pendingModel = resolveModelForEffort(defaultFamily, this.effort);
        }
      }
    } catch {
      // ignore background error
    }
  }

  async testIntegration(id: 'antigravity' | 'claude_code'): Promise<IntegrationCheck> {
    const check = await api.testIntegration(id);
    if (this.integrations) {
      this.integrations = {
        ...this.integrations,
        [id]: check
      };
    } else {
      await this.refreshIntegrations();
    }
    return check;
  }

  async refreshAntigravityUsage(refresh = false) {
    if (this.antigravityUsageLoading && !refresh) return;
    this.antigravityUsageLoading = true;
    try {
      this.antigravityUsage = await api.getAntigravityUsage(refresh);
    } catch {
      // ignore
    } finally {
      this.antigravityUsageLoading = false;
    }
  }
}

export const store = new AppStore();
