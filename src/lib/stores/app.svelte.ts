import { api, initApiBase } from '../api';
import { summarizeUpdateOutcomes } from '../agentUpdates';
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
  reconcileOptimisticUserMessage,
  resolveRestoredActiveChatId,
  setChatStreamPlan,
  setChatStreamUsage,
  startChatStream,
  upsertChatStreamToolCall,
  type ChatStreamMap,
  type ChatStreamState,
  type StreamSource
} from '../chatStreams';
import {
  buildDocCommentsContextItem,
  buildDocRefinementPrompt,
  extractDocCommentIds,
  upsertDocRefinementPrompt
} from '../docComments';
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
import {
  buildApprovalToolKey,
  createApprovalRule,
  findMatchingApprovalRule,
  getPermissionSettingKeyForAgent,
  loadSavedApprovals,
  pickRuleApprovalOption,
  saveSavedApprovals,
  upsertApprovalRule
} from '../permissions';
import {
  clampPanelWidth,
  DRAWER_DEFAULT_WIDTH,
  DRAWER_MIN_WIDTH,
  DRAWER_STORAGE_KEY,
  loadPanelWidth,
  savePanelWidth,
  SIDEBAR_DEFAULT_WIDTH,
  SIDEBAR_MIN_WIDTH,
  SIDEBAR_STORAGE_KEY
} from '../panelResize';
import {
  clearChatDrawerState,
  clearComposerDraft,
  DEFAULT_CHAT_DRAWER_STATE,
  deriveRunningChats,
  getComposerDraftKey,
  getInitialThreadIdFromLocation,
  loadTranscriptDetailMode,
  NEW_CHAT_DRAFT_KEY,
  nextTranscriptDetailMode,
  saveTranscriptDetailMode,
  loadChatDrawerState,
  loadComposerDraft,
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
  addChatAttachments,
  attachChatContextItem,
  clearChatContextItems,
  getChatAttachments,
  getChatContextItems,
  removeChatAttachments,
  removeChatContextItem,
  removeChatContextItemsByIds,
  restoreChatContextItems,
  updateChatAttachment,
  upsertChatContextItem,
  type ComposerAttachment
} from '../composerAttachments';
import {
  buildQuestionSideChatQuote,
  buildSideChatOutcomeContextItem,
  buildSideChatSeedContextItem,
  buildSideChatTitle,
  getSideChatDraftKey,
  type QuestionSideChatTarget,
  type SideChatDraft
} from '../sideChat';
import { wsClient } from '../ws';
import {
  extractUiCommand,
  parseDrawerRequest,
  toastVariantForTone,
  uiSnapshotKey
} from '../botInbox';
import {
  loadDisplayOptions,
  saveDisplayOptions,
  toggleReviewedPath,
  type ChangesView,
  type GuideDisplayOptions
} from '../changeGuide';
import { swarmStore } from './swarm.svelte';
import { grokBotStore } from './grokBot.svelte';
import { workStore } from './work.svelte';
import { teamStore } from './team.svelte';
import type { TeamActionCard } from '../teamTypes';
import type {
  AgentStatusView,
  AgentUpdatesStatusResponse,
  AntigravityUsageResponse,
  AppSettings,
  ApprovalRequestRecord,
  AttachedContextItem,
  Attachment,
  ApprovalScope,
  BrowserScreenshot,
  Chat,
  ChatGitStatus,
  ChatMarkdownFile,
  ChatMessage,
  ClaudeDesktopHandoff,
  ContextWindowUsage,
  CreateClaudeDesktopHandoffInput,
  CreateDocCommentInput,
  DiffTurnFilter,
  DiscoveredMcpServer,
  DocComment,
  ExternalIntegrationsStatus,
  FileViewerContent,
  FileViewerKind,
  ChangeGuideResponse,
  ChangeGuideScope,
  GitDiffResponse,
  GrokBotRequest,
  HandoffRequest,
  HandoffResponse,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  LinearIssue,
  MarkdownFileContent,
  McpServerConfig,
  RoutingSuggestion,
  UpsertMcpServerRequest,
  PermissionOption,
  PermissionOptionTier,
  PermissionRequestEvent,
  PlanEntry,
  Project,
  ProjectArtifactHintResponse,
  ProjectGitBranchesResponse,
  RunningChatEntry,
  SavedApprovalRule,
  SendFailure,
  ServerWsEvent,
  SkillInfo,
  ToolCallRecord,
  TranscriptDetailMode,
  DevBackendStatus,
  AppUpdateStatus,
  SetupStatus,
  UpdateDocCommentInput,
  UpsertAgentRequest,
  UiCommand,
  UiStateSnapshot,
  UpdateChatInput,
  UpdateClaudeDesktopHandoffInput
} from '../types';
import { resolveClaudeDesktopHandoffUrl } from '../claudeDesktop';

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

function docFileKeys(file: { path: string; resolved_path: string; display_path: string }): string[] {
  return [file.path, file.resolved_path, file.display_path];
}

function docCommentBelongsTo(
  comment: DocComment,
  file: { path: string; resolved_path: string; display_path: string } | null,
  fallbackPath: string | null
): boolean {
  if (file) return docFileKeys(file).includes(comment.file_path);
  return fallbackPath !== null && comment.file_path === fallbackPath;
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
const TOAST_ERROR_MS = 8000;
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
  slack_bot_token: '',
  orchestration_main_agent: 'agy',
  orchestration_main_model: 'gemini-4-neon-high',
  orchestration_sub_agent: 'agy',
  orchestration_sub_model: 'gemini-4-helium-xhigh'
};

function appendMessageOnce(list: ChatMessage[], msg: ChatMessage): ChatMessage[] {
  return list.some((m) => m.id === msg.id) ? list : [...list, msg];
}

class AppStore {
  private static initialUiState = loadUiState();

  ready = $state(false);
  initError = $state<string | null>(null);
  wsConnected = $state(false);
  wsReconnecting = $state(false);
  wsDisconnectedChatIds = $state<Set<string>>(new Set());
  unreadChatIds = $state<Set<string>>(new Set());
  highlightedMessageId = $state<string | null>(null);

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
  usageError = $state<string | null>(null);
  claudeUsage = $state<AntigravityUsageResponse | null>(null);
  claudeUsageLoading = $state(false);
  claudeUsageError = $state<string | null>(null);
  externalStatus = $state<ExternalIntegrationsStatus | null>(null);

  // ACP Agents, MCP servers, streaming artifacts, permissions, approvals, context & diffs
  agents = $state<AgentStatusView[]>([]);
  mcpServers = $state<McpServerConfig[]>([]);
  discoveredMcpServers = $state<DiscoveredMcpServer[]>([]);
  mcpDiscoverLoading = $state(false);
  agentUpdates = $state<AgentUpdatesStatusResponse | null>(null);
  updatingAgents = $state(false);
  devBackendStatus = $state<DevBackendStatus | null>(null);
  private devBackendUnsub: (() => void) | null = null;
  appUpdate = $state<AppUpdateStatus | null>(null);
  private appUpdateUnsub: (() => void) | null = null;
  setupOpen = $state(false);
  setupStatus = $state<SetupStatus | null>(null);
  private setupPollTimer: ReturnType<typeof setTimeout> | null = null;
  private agentUpdatesPollTimer: ReturnType<typeof setInterval> | null = null;
  activeStreams = $state<ChatStreamMap>({});
  queuedMessagesByChat = $state<MessageQueueMap>({});
  creatingChat = $state(false);

  pendingPermissions = $state<PermissionRequestEvent[]>([]);
  pendingApprovals = $state<ApprovalRequestRecord[]>([]);
  /** Pending context items and file attachments are scoped per chat key (`chatId ?? NEW_CHAT_DRAFT_KEY`). */
  pendingContextItemsByChat = $state<Record<string, AttachedContextItem[]>>({});
  pendingAttachmentsByChat = $state<Record<string, ComposerAttachment[]>>({});
  activeGitDiff = $state<GitDiffResponse | null>(null);
  loadingGitDiff = $state(false);
  chatGitStatus = $state<Record<string, ChatGitStatus>>({});
  private chatGitStatusPollTimer: ReturnType<typeof setInterval> | null = null;
  private chatGitStatusLoading = false;
  private chatGitStatusLastFetchedAt = 0;

  // Change Guide (Guide | Diff sub-views of the drawer's diff tab)
  activeChangeGuide = $state<ChangeGuideResponse | null>(null);
  changeGuideRefreshError = $state<string | null>(null);
  loadingChangeGuide = $state(false);
  generatingChangeGuide = $state(false);
  changeGuideScope = $state<ChangeGuideScope>('auto');
  changesView = $state<ChangesView>('guide');
  changesViewRequestedChatId = $state<string | null>(null);
  guideDisplayOptions = $state<GuideDisplayOptions>(
    loadDisplayOptions(typeof localStorage !== 'undefined' ? localStorage : null)
  );
  diffFocusPath = $state<string | null>(null);
  guideReviewedSet = $derived(new Set(this.activeChangeGuide?.reviewed_files ?? []));
  // Separate sequences: a background refresh must never cancel (or be cancelled by) an AI generation.
  private guideLoadSeq = 0;
  private guideGenerateSeq = 0;
  private guideRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  private diffLoadSeq = 0;
  private selectChatSeq = 0;
  private openSideChatSeq = 0;
  private pendingMsgSeq = 0;
  private highlightMessageTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingDeltas = new Map<string, { text: string; createSource?: StreamSource }>();
  private deltaRafId: number | ReturnType<typeof setTimeout> | null = null;
  private deltaRafUsesTimeout = false;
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
  /** Per-project branch fetch errors keyed by project ID */
  projectBranchesError = $state<Record<string, string | null>>({});
  /** Skills discovered for the active workspace and agent */
  skills = $state<SkillInfo[]>([]);
  skillsLoading = $state(false);
  private skillsFetchSeq = 0;

  /** Cached Linear issues for `@` composer mentions */
  linearIssues = $state<LinearIssue[]>([]);
  linearIssuesLoading = $state(false);
  linearIssuesError = $state<string | null>(null);
  linearIssuesLoadedAt = $state(0);
  private linearIssuesFetchSeq = 0;
  private linearSearchCache = new Map<string, { issues: LinearIssue[]; loadedAt: number }>();

  /** Tracked Claude Desktop handoffs shown in the sidebar */
  claudeDesktopHandoffs = $state<ClaudeDesktopHandoff[]>([]);
  /** Cached per-project detection of whether repo docs say designs use Claude Artifacts */
  projectArtifactHints = $state<Record<string, ProjectArtifactHintResponse>>({});
  private projectArtifactHintInFlight = new Set<string>();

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
  lightboxGallery = $state<Attachment[] | null>(null);

  openLightbox(attachment: Attachment, gallery?: Attachment[]) {
    this.lightboxGallery = gallery && gallery.length > 0 ? gallery : null;
    this.lightboxAttachment = attachment;
  }

  closeLightbox() {
    this.lightboxAttachment = null;
    this.lightboxGallery = null;
  }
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

  // Markdown docs, universal file viewer & inline comments
  chatMarkdownFiles = $state<ChatMarkdownFile[]>([]);
  chatMarkdownFilesLoading = $state(false);
  recentViewerFiles = $state<
    Array<{ path: string; display_path: string; name: string; viewer_kind: FileViewerKind }>
  >([]);
  activeDocPath = $state<string | null>(AppStore.initialDrawerState.activeDocPath ?? null);
  activeDocFile = $state<FileViewerContent | null>(null);
  activeDocLoading = $state(false);
  activeDocError = $state<string | null>(null);
  activeDocHighlightRange = $state<{ start: number; end?: number } | null>(null);
  /** Incremented whenever a file link is explicitly opened so full-screen views can reveal the drawer. */
  docOpenSeq = $state(0);
  /** Set when an open file was silently reloaded after its content changed (agent edit). */
  activeDocUpdatedAt = $state<number | null>(null);
  /** Every doc comment for the active chat, across files. */
  docComments = $state<DocComment[]>([]);
  docCommentsLoading = $state(false);
  private docListSeq = 0;
  private docLoadSeq = 0;
  activeDocComments = $derived(
    this.docComments.filter((c) => docCommentBelongsTo(c, this.activeDocFile, this.activeDocPath))
  );
  activeDocOpenCommentCount = $derived(
    this.activeDocComments.filter((c) => c.status === 'open').length
  );
  totalOpenDocCommentCount = $derived(this.docComments.filter((c) => c.status === 'open').length);
  contextDrawerOpen = $state(AppStore.initialDrawerState.open);
  contextDrawerTab = $state<ContextDrawerTab>(AppStore.initialDrawerState.tab);
  browserUrl = $state('');
  browserLabel = $state('');
  browserNavSeq = $state(0);
  newChatSessionVersion = $state(0);
  handoffModalOpen = $state(false);
  handoffError = $state<string | null>(null);
  sidebarWidth = $state<number>(
    loadPanelWidth(SIDEBAR_STORAGE_KEY, SIDEBAR_DEFAULT_WIDTH, SIDEBAR_MIN_WIDTH)
  );
  contextDrawerWidth = $state<number>(
    loadPanelWidth(DRAWER_STORAGE_KEY, DRAWER_DEFAULT_WIDTH, DRAWER_MIN_WIDTH)
  );

  /** #1 Inline send/agent failures keyed by chat id (or NEW_CHAT_DRAFT_KEY when chat creation failed). */
  sendFailures = $state<Record<string, SendFailure>>({});
  private sendFailureSeq = 0;

  /** #13 Stream start (epoch ms) for every chat with a live stream. */
  chatRunStartedAt = $derived.by(() => {
    const out: Record<string, number> = {};
    for (const [chatId, stream] of Object.entries(this.activeStreams)) {
      out[chatId] = stream.startedAt;
    }
    return out;
  });
  runningChats = $derived.by(
    (): RunningChatEntry[] =>
      deriveRunningChats({
        chats: this.chats,
        projects: this.projects,
        runStartedAt: this.chatRunStartedAt,
        pendingPermissions: this.pendingPermissions,
        pendingApprovals: this.pendingApprovals
      })
  );
  private electronListenersBound = false;
  /** Guards against a refreshPermissions() racing a ws-triggered auto-approval into a duplicate POST. */
  private autoApprovingPermissionIds = new Set<string>();

  /** #14 */
  transcriptDetailMode = $state<TranscriptDetailMode>(loadTranscriptDetailMode());

  /** #16 'always' rules persist per project; 'session' rules live until reload. */
  savedApprovals = $state<SavedApprovalRule[]>(loadSavedApprovals());
  sessionApprovals = $state<SavedApprovalRule[]>([]);

  /** #17 */
  diffTurnFilter = $state<DiffTurnFilter | null>(null);

  /** #18 Session-only: the chat shown beside the active chat, with its own message cache. */
  splitChatId = $state<string | null>(null);
  splitMessagesLoading = $state(false);
  private splitMessages = $state<Record<string, ChatMessage[]>>({});
  private splitLoadSeq = 0;

  private toastTimers = new Map<string, ToastTimer>();
  private toastSeq = 0;
  private streamAborts = new Map<string, AbortController>();
  private sseStreamingChatIds = new Set<string>();
  private initPromise: Promise<void> | null = null;
  private wsListenersBound = false;
  private uiStateReportTimer: ReturnType<typeof setTimeout> | null = null;
  private lastReportedUiStateKey: string | null = null;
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

  get activeSideChatContextUsage(): ContextWindowUsage | null {
    return this.activeSideChatStream?.contextUsage ?? this.activeSideChat?.context_usage ?? null;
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
    this.saveCurrentDrawerState();
  }

  private saveCurrentDrawerState() {
    saveChatDrawerState(this.activeChatId, {
      open: this.contextDrawerOpen,
      tab: this.contextDrawerTab,
      activeDocPath: this.activeDocPath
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

  get branchError(): string | null {
    const pid = this.activeProjectId;
    if (!pid) return null;
    return this.projectBranchesError[pid] ?? this.projectBranches[pid]?.error ?? null;
  }

  isChatStreaming(chatId: string | null | undefined): boolean {
    return Boolean(chatId && this.activeStreams[chatId]);
  }

  isChatWsDisconnected(chatId: string | null | undefined): boolean {
    return Boolean(chatId && this.wsDisconnectedChatIds.has(chatId));
  }

  isChatUnread(chatId: string | null | undefined): boolean {
    return Boolean(chatId && this.unreadChatIds.has(chatId));
  }

  get unreadChatCount(): number {
    return this.unreadChatIds.size;
  }

  private markChatUnread(chatId: string) {
    if (!chatId) return;
    const chat = this.chats.find((c) => c.id === chatId);
    if (chat?.parent_chat_id) return;
    if (this.activeChatId === chatId && this.workspaceView === 'chat') return;
    if (this.splitChatId === chatId && this.workspaceView === 'chat') return;
    if (this.activeSideChatId === chatId) return;
    if (this.unreadChatIds.has(chatId)) return;
    const next = new Set(this.unreadChatIds);
    next.add(chatId);
    this.unreadChatIds = next;
  }

  markChatRead(chatId: string | null | undefined) {
    if (!chatId || !this.unreadChatIds.has(chatId)) return;
    const next = new Set(this.unreadChatIds);
    next.delete(chatId);
    this.unreadChatIds = next;
  }

  async jumpToMessage(chatId: string, messageId: string) {
    if (!chatId || !messageId) return;
    if (this.highlightMessageTimer) {
      clearTimeout(this.highlightMessageTimer);
      this.highlightMessageTimer = null;
    }
    await this.selectChat(chatId);
    if (this.activeChatId !== chatId) return;
    this.highlightedMessageId = messageId;
    this.highlightMessageTimer = setTimeout(() => {
      if (this.highlightedMessageId === messageId) {
        this.highlightedMessageId = null;
      }
      this.highlightMessageTimer = null;
    }, 3500);
  }

  clearHighlightedMessage() {
    if (this.highlightMessageTimer) {
      clearTimeout(this.highlightMessageTimer);
      this.highlightMessageTimer = null;
    }
    this.highlightedMessageId = null;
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
    const variant: ToastVariant = opts.variant ?? 'info';
    const defaultDuration =
      variant === 'error'
        ? TOAST_ERROR_MS
        : opts.onAction
          ? TOAST_ACTION_MS
          : TOAST_DEFAULT_MS;
    const toast: Toast = {
      id: `toast-${++this.toastSeq}`,
      message,
      variant,
      actionLabel: opts.onAction ? opts.actionLabel : undefined,
      onAction: opts.onAction,
      durationMs: opts.durationMs ?? defaultDuration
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

  showErrorToast(message: string, options: Omit<ToastOptions, 'variant'> = {}): string {
    return this.showToast(message, {
      ...options,
      variant: 'error',
      durationMs: options.durationMs ?? TOAST_ERROR_MS
    });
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
    this.sidebarWidth = clampPanelWidth(width, SIDEBAR_MIN_WIDTH);
    if (persist) {
      savePanelWidth(SIDEBAR_STORAGE_KEY, this.sidebarWidth);
    }
  }

  setContextDrawerWidth(width: number, persist = false) {
    this.contextDrawerWidth = clampPanelWidth(width, DRAWER_MIN_WIDTH);
    if (persist) {
      savePanelWidth(DRAWER_STORAGE_KEY, this.contextDrawerWidth);
    }
  }

  private queueStreamDelta(chatId: string, text: string, createSource?: StreamSource) {
    if (!text) return;
    const existing = this.pendingDeltas.get(chatId);
    if (existing) {
      existing.text += text;
      if (!existing.createSource && createSource) {
        existing.createSource = createSource;
      }
    } else {
      this.pendingDeltas.set(chatId, { text, createSource });
    }
    if (this.deltaRafId === null) {
      if (typeof requestAnimationFrame === 'function') {
        this.deltaRafUsesTimeout = false;
        this.deltaRafId = requestAnimationFrame(() => {
          this.deltaRafId = null;
          this.flushPendingDeltas();
        });
      } else {
        this.deltaRafUsesTimeout = true;
        this.deltaRafId = setTimeout(() => {
          this.deltaRafId = null;
          this.flushPendingDeltas();
        }, 16);
      }
    }
  }

  private flushPendingDeltas(onlyChatId?: string) {
    if (onlyChatId !== undefined) {
      const entry = this.pendingDeltas.get(onlyChatId);
      if (!entry) return;
      this.pendingDeltas.delete(onlyChatId);
      this.activeStreams = appendChatStreamDelta(
        this.activeStreams,
        onlyChatId,
        entry.text,
        entry.createSource
      );
      return;
    }
    if (this.deltaRafId !== null) {
      if (this.deltaRafUsesTimeout) {
        clearTimeout(this.deltaRafId as ReturnType<typeof setTimeout>);
      } else if (typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.deltaRafId as number);
      }
      this.deltaRafId = null;
    }
    if (this.pendingDeltas.size === 0) return;
    let next = this.activeStreams;
    for (const [chatId, entry] of this.pendingDeltas) {
      next = appendChatStreamDelta(next, chatId, entry.text, entry.createSource);
    }
    this.pendingDeltas.clear();
    this.activeStreams = next;
  }

  reconnectWs() {
    this.wsReconnecting = true;
    wsClient.connect();
  }

  private bindWsListeners() {
    if (this.wsListenersBound) return;
    this.wsListenersBound = true;
    wsClient.onStatus((connected) => {
      this.wsConnected = connected;
      if (!connected) {
        this.flushPendingDeltas();
        if (this.hasConnectedWsOnce) {
          this.wsReconnecting = true;
        }
        const disconnected = new Set(this.wsDisconnectedChatIds);
        for (const [chatId, stream] of Object.entries(this.activeStreams)) {
          if (stream.source === 'ws') {
            disconnected.add(chatId);
          }
        }
        this.wsDisconnectedChatIds = disconnected;
        this.activeStreams = clearStreamsBySource(this.activeStreams, 'ws');
      } else {
        this.wsReconnecting = false;
        if (this.wsDisconnectedChatIds.size > 0) {
          this.wsDisconnectedChatIds = new Set();
        }
        if (this.hasConnectedWsOnce) {
          void this.resyncAfterWsReconnect();
        }
        this.hasConnectedWsOnce = true;
        this.lastReportedUiStateKey = null;
        this.scheduleUiStateReport();
      }
    });
    wsClient.onEvent((event) => {
      this.handleWsEvent(event);
    });
    $effect.root(() => {
      $effect(() => {
        void uiSnapshotKey(this.uiStateSnapshot);
        this.scheduleUiStateReport();
      });
    });
    wsClient.onSwarmEvent((payload) => {
      swarmStore.handleWsEvent(payload);
    });
  }

  private async resyncAfterWsReconnect() {
    void this.refreshPermissions();
    void this.refreshApprovals();
    swarmStore.resyncAfterReconnect();
    if (teamStore.brainConfig.mode === 'local') void teamStore.refresh();

    const errors: string[] = [];

    try {
      this.chats = await api.listChats();
      void this.refreshChatGitStatuses();
    } catch (e: any) {
      errors.push(e?.message || 'Failed to refresh chats');
    }

    try {
      const snapshots = await api.listActiveStreams();
      if (snapshots.length > 0) {
        let nextStreams = this.activeStreams;
        for (const snapshot of snapshots) {
          if (!this.sseStreamingChatIds.has(snapshot.chat_id) && !nextStreams[snapshot.chat_id]) {
            nextStreams = hydrateChatStreamSnapshot(nextStreams, snapshot);
          }
        }
        this.activeStreams = nextStreams;
      }
    } catch {
      // active streams snapshot is best-effort
    }

    const chatId = this.activeChatId;
    if (chatId && !this.sseStreamingChatIds.has(chatId)) {
      const ok = await this.refreshActiveChatMessages(chatId);
      if (!ok) errors.push('Failed to refresh active chat messages');
    }

    const sideChatId = this.activeSideChatId;
    if (sideChatId && !this.sseStreamingChatIds.has(sideChatId)) {
      const ok = await this.refreshActiveSideChatMessages(sideChatId);
      if (!ok) errors.push('Failed to refresh side chat messages');
    }

    if (errors.length > 0) {
      this.showErrorToast('Reconnected, but failed to sync latest updates', {
        actionLabel: 'Retry',
        onAction: () => {
          void this.resyncAfterWsReconnect();
        }
      });
    }
  }

  private async refreshActiveChatMessages(chatId: string): Promise<boolean> {
    try {
      const msgs = await api.listMessages(chatId);
      if (this.activeChatId === chatId) {
        this.messages = mergeLoadedMessages(msgs, this.messages, chatId);
        void this.refreshActiveDiff();
      }
      return true;
    } catch {
      return false;
    }
  }

  private async refreshActiveSideChatMessages(sideChatId: string): Promise<boolean> {
    try {
      const msgs = await api.listMessages(sideChatId);
      if (this.activeSideChatId === sideChatId) {
        this.sideChatMessages = mergeLoadedMessages(msgs, this.sideChatMessages, sideChatId);
      }
      return true;
    } catch {
      return false;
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
        this.patchSplitMessages(msg.chat_id, (list) => appendMessageOnce(list, msg));
        break;
      }
      case 'chat:updated': {
        this.upsertChat(event.payload);
        break;
      }
      case 'chat_updated': {
        const chat = event.chat ?? event.payload;
        if (chat?.id) this.upsertChat(chat);
        break;
      }
      case 'ui_command': {
        const command = extractUiCommand(event);
        if (!command) break;
        this.runUiCommand(command).catch((e: any) => {
          this.showErrorToast(e?.message || 'Failed to run UI command');
        });
        break;
      }
      case 'chat:stream_snapshot': {
        const snapshot = event.payload;
        if (this.sseStreamingChatIds.has(snapshot.chat_id)) return;
        this.pendingDeltas.delete(snapshot.chat_id);
        if (this.wsDisconnectedChatIds.has(snapshot.chat_id)) {
          const next = new Set(this.wsDisconnectedChatIds);
          next.delete(snapshot.chat_id);
          this.wsDisconnectedChatIds = next;
        }
        this.activeStreams = hydrateChatStreamSnapshot(this.activeStreams, snapshot);
        break;
      }
      case 'chat:delta': {
        const { chat_id, text } = event.payload;
        // Dedupe with active SSE stream for this chat
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.queueStreamDelta(chat_id, text, 'ws');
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
          void this.refreshChatMarkdownFiles(chat_id);
        }
        break;
      }
      case 'chat:done': {
        const { chat_id, message } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.flushPendingDeltas(chat_id);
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
        if (message) {
          this.patchSplitMessages(chat_id, (list) => appendMessageOnce(list, message));
        }
        this.activeStreams = endChatStream(this.activeStreams, chat_id);
        this.markChatUnread(chat_id);
        this.notifyChatFinished(chat_id, message?.content);
        if (this.activeChatId === chat_id) {
          void this.refreshActiveDiff();
          void this.refreshChatMarkdownFiles(chat_id);
        }
        void this.refreshChatGitStatuses();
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
        } else if (this.activeAgentId === 'claude' || this.activeAgentId === 'claude-cli') {
          void this.refreshClaudeUsage(true);
        }
        this.reportTeamChatOutcome(chat_id, 'completed');
        this.drainNextQueuedMessage(chat_id);
        break;
      }
      case 'chat:error': {
        const { chat_id, error } = event.payload;
        if (this.sseStreamingChatIds.has(chat_id)) return;
        this.flushPendingDeltas(chat_id);
        this.activeStreams = endChatStream(this.activeStreams, chat_id);
        this.reportTeamChatOutcome(chat_id, 'blocked', error);
        if (this.activeChatId === chat_id) {
          void this.refreshActiveDiff();
        }
        if (error) {
          const lastUser = [...this.getChatMessages(chat_id)].reverse().find((m) => m.role === 'user');
          this.recordSendFailure({
            chatId: chat_id,
            messageId: lastUser?.id,
            prompt: lastUser?.content ?? '',
            kind: 'agent',
            reason: error
          });
        }
        break;
      }
      case 'permission:requested': {
        const req = event.payload;
        if (this.pendingPermissions.some((p) => p.id === req.id)) break;
        if (this.autoApproveFromRule(req)) break;
        this.pendingPermissions = [...this.pendingPermissions, req];
        this.notifyChatNeedsInput(req.chat_id, req.title);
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
            if (req.chat_id) this.notifyChatNeedsInput(req.chat_id, req.summary);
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
      case 'usage:claude_updated': {
        this.claudeUsage = event.payload;
        this.claudeUsageError = event.payload.error ?? null;
        break;
      }
      case 'grok_bot:request': {
        this.handleGrokBotRequest(event.payload);
        break;
      }
      case 'work:updated': {
        void workStore.refresh();
        break;
      }
    }
  }

  private handleGrokBotRequest(request: GrokBotRequest) {
    const previous = grokBotStore.upsertRequest(request);
    // The backend can re-broadcast a finished request; only toast the transition.
    if (previous === request.status) return;
    if (request.status === 'completed') {
      const persona = request.triggered_id ? teamStore.getPersona(request.target_persona_id) : undefined;
      const triggered = request.triggered_id ? ` · triggered ${persona?.name ?? 'bot'}` : '';
      this.showToast(`${request.bot_name} replied${triggered}`, { variant: 'success' });
    } else if (request.status === 'failed') {
      this.showToast(`${request.bot_name} request failed${request.error ? `: ${request.error}` : ''}`, {
        variant: 'error'
      });
    }
  }

  async init() {
    this.initError = null;
    // Synchronous on mount: a cold-created window gets notification:open-chat / quick-entry:submit
    // right after did-finish-load, and Electron does not queue them for late listeners.
    this.bindElectronListeners();
    const run = (async () => {
      try {
        await initApiBase();
        this.bindWsListeners();
        wsClient.connect();

        const targetChatId = this.activeChatId ?? loadActiveChatId();
        const [
          chats,
          projects,
          settings,
          activeSnapshots,
          restoredMessages,
          restoredScreenshots,
          claudeHandoffsRes
        ] = await Promise.all([
          api.listChats(),
          api.listProjects(),
          api.getSettings(),
          api.listActiveStreams().catch(() => []),
          targetChatId ? api.listMessages(targetChatId).catch(() => null) : Promise.resolve(null),
          targetChatId
            ? api.listBrowserScreenshots(targetChatId).catch(() => [] as BrowserScreenshot[])
            : Promise.resolve([] as BrowserScreenshot[]),
          api.listClaudeDesktopHandoffs({ includeArchived: true }).catch(() => ({ handoffs: [] }))
        ]);
        this.chats = chats;
        this.projects = projects;
        this.claudeDesktopHandoffs = claudeHandoffsRes.handoffs ?? [];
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
            const restoredDrawerState = loadChatDrawerState(restoredChatId, {
              open: this.contextDrawerOpen,
              tab: this.contextDrawerTab
            });
            this.applyDrawerState(restoredDrawerState);
            void swarmStore.syncForChat(this.activeChatId);
            if (restoredMessages !== null) {
              this.messages = mergeLoadedMessages(restoredMessages, this.messages, restoredChatId);
              this.screenshots = restoredScreenshots;
              if (restoredDrawerState.activeDocPath) {
                this.activeDocPath = restoredDrawerState.activeDocPath;
                void this.loadActiveDoc(restoredChatId, restoredDrawerState.activeDocPath, false);
              } else {
                this.activeDocPath = null;
              }
              void this.refreshActiveDiff();
              void this.refreshChatMarkdownFiles(restoredChatId);
            } else {
              void this.selectChat(restoredChatId);
            }
            this.persistUiState();
          } else if (targetChatId) {
            this.activeChatId = null;
            this.resetDocState();
            this.resetNewChatDrawerState();
            void swarmStore.syncForChat(this.activeChatId);
            this.messages = [];
            this.screenshots = [];
            this.persistUiState();
          }
        }
        this.ready = true;

        // Load agents, MCP servers, pending permissions/approvals, integrations & models in background
        void this.refreshAgents();
        void this.refreshMcpServers();
        void this.refreshAgentUpdates(false);
        this.startAgentUpdatesPolling();
        this.bindDevBackendStatus();
        this.bindAppUpdateStatus();
        void this.openSetupIfFirstRun();
        void this.refreshChatGitStatuses();
        this.startChatGitStatusPolling();
        void this.refreshPermissions();
        void this.refreshApprovals();
        void this.refreshExternalStatus();
        void this.refreshIntegrations();
        void this.refreshProviderModels(false);
        void this.refreshAllUsage(false);
        void this.refreshSkills();
        // Swarm API is optional: never block or fail init if it's unavailable.
        void swarmStore.refreshSwarms().catch(() => {});
        // Team Brain is optional: never block or fail init if it's unreachable.
        void teamStore.init().catch(() => {});
      } catch (e: any) {
        this.initError = e?.message || 'Failed to connect to Roger backend';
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
    this.selectChatSeq += 1;
    this.diffLoadSeq += 1;
    this.loadingGitDiff = false;
    this.clearHighlightedMessage();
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
    this.diffTurnFilter = null;
    this.resetNewChatComposerState();
    this.resetNewChatDrawerState();
    this.syncSideChatForActiveChat();
    void swarmStore.syncForChat(this.activeChatId);
    this.messages = [];
    this.activeGitDiff = null;
    this.resetChangeGuideState();
    this.resetDocState();
    this.persistUiState();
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
    this.projectBranchesError = { ...this.projectBranchesError, [projectId]: null };
    try {
      const res = await api.getProjectBranches(projectId);
      this.projectBranches = { ...this.projectBranches, [projectId]: res };
      this.projectBranchesError = {
        ...this.projectBranchesError,
        [projectId]: res.error ?? null
      };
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
    } catch (e: any) {
      const msg = e?.message || 'Failed to load git branches';
      this.projectBranchesError = { ...this.projectBranchesError, [projectId]: msg };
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
      this.showErrorToast(e?.message || 'Failed to save repo default');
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
      this.showErrorToast(e?.message || 'Failed to switch branch');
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
      this.showErrorToast(e?.message || 'Failed to create worktree');
      return false;
    }
  }

  async selectChat(chatId: string, opts?: { keepSidebarTab?: boolean }) {
    this.workspaceView = 'chat';
    if (!opts?.keepSidebarTab) {
      this.sidebarTab = 'chats';
    }
    this.pendingTeamCardLink = null;
    this.composerPrefill = null;
    this.markChatRead(chatId);
    const targetChat = this.chats.find((c) => c.id === chatId);
    if (this.activeChatId === chatId && this.messages.length > 0) {
      if (targetChat?.inbox_state === 'pending') {
        this.hydrateInboxDraftForChat(targetChat);
      }
      return;
    }
    const seq = ++this.selectChatSeq;
    const switchingChat = this.activeChatId !== chatId;
    if (switchingChat) {
      this.saveCurrentDrawerState();
      this.clearHighlightedMessage();
      this.diffLoadSeq += 1;
      this.loadingGitDiff = false;
      this.diffTurnFilter = null;
    }
    const swappedFromSplit =
      switchingChat && this.splitChatId === chatId ? this.swapActiveIntoSplit(chatId) : null;
    this.activeChatId = chatId;
    if (targetChat?.inbox_state === 'pending') {
      this.hydrateInboxDraftForChat(targetChat);
    }
    const drawerState = loadChatDrawerState(chatId);
    const restoredDocPath = drawerState.activeDocPath ?? null;
    if (switchingChat) {
      this.applyDrawerState(drawerState);
      this.syncSideChatForActiveChat();
    }
    void swarmStore.syncForChat(this.activeChatId);
    if (switchingChat) {
      this.messages = swappedFromSplit ?? [];
    }
    this.activeGitDiff = null;
    this.resetChangeGuideState();
    this.resetDocState();
    if (restoredDocPath) {
      this.activeDocPath = restoredDocPath;
      void this.loadActiveDoc(chatId, restoredDocPath, false);
    }
    this.persistUiState();
    void this.refreshSkills();
    try {
      const [msgs, shots] = await Promise.all([
        api.listMessages(chatId),
        api.listBrowserScreenshots(chatId).catch(() => [] as BrowserScreenshot[])
      ]);
      if (seq === this.selectChatSeq && this.activeChatId === chatId) {
        this.messages = mergeLoadedMessages(msgs, this.messages, chatId);
        this.screenshots = shots;
        void this.refreshActiveDiff();
        void this.refreshChatMarkdownFiles(chatId);
      }
    } catch (e: any) {
      if (seq === this.selectChatSeq && this.activeChatId === chatId) {
        this.showErrorToast(e?.message || 'Failed to load messages');
      }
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
        if (currentBase.includes('fable')) return f.label.toLowerCase().includes('fable');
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
        this.showErrorToast(e?.message || 'Failed to update subscription');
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
        this.showErrorToast(e?.message || 'Failed to update model');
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
      this.showErrorToast(e?.message || 'Failed to update repo');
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
      this.showErrorToast(e?.message || 'Failed to rename chat');
    }
  }

  async dismissTopicDivergence(chatId: string) {
    const existing = this.chats.find((c) => c.id === chatId);
    if (existing?.topic_divergence) {
      this.upsertChat({ ...existing, topic_divergence: null });
    }
    try {
      const updated = await api.updateChat(chatId, { dismiss_topic_divergence: true });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to dismiss suggestion');
    }
  }

  async dismissWorkOverlap(chatId: string) {
    const existing = this.chats.find((c) => c.id === chatId);
    if (existing?.work_overlap) {
      this.upsertChat({ ...existing, work_overlap: null });
    }
    try {
      const updated = await api.updateChat(chatId, { dismiss_work_overlap: true });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to dismiss overlap warning');
    }
  }

  async dismissRoutingSuggestion(chatId: string) {
    const existing = this.chats.find((c) => c.id === chatId);
    if (existing?.routing_suggestion) {
      this.upsertChat({ ...existing, routing_suggestion: null });
    }
    try {
      const updated = await api.updateChat(chatId, { dismiss_routing_suggestion: true });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to dismiss suggestion');
    }
  }

  async applyRoutingSuggestion(chatId: string, suggestion: RoutingSuggestion) {
    if (suggestion.kind === 'orchestration') {
      const nextModel = this.settings.orchestration_main_model || 'gemini-4-neon-high';
      const existing = this.chats.find((c) => c.id === chatId);
      if (existing) {
        this.upsertChat({
          ...existing,
          agent_id: 'orchestration',
          model: nextModel,
          routing_suggestion: null
        });
      }
      if (this.activeChatId === chatId) {
        this.pendingAgentId = 'orchestration';
        this.pendingModel = nextModel;
      }
      try {
        const updated = await api.updateChat(chatId, {
          agent_id: 'orchestration',
          model: nextModel,
          dismiss_routing_suggestion: true
        });
        this.upsertChat(updated);
        this.persistLastChatDefaults();
        void this.refreshSkills();
      } catch (e: any) {
        this.showErrorToast(e?.message || 'Failed to switch to Orchestration');
      }
      return;
    }

    if (suggestion.kind === 'model' && suggestion.target_model) {
      const nextAgent = suggestion.target_agent_id?.trim() || 'agy';
      const nextModel = suggestion.target_model.trim();
      const existing = this.chats.find((c) => c.id === chatId);
      if (existing) {
        this.upsertChat({
          ...existing,
          agent_id: nextAgent,
          model: nextModel,
          routing_suggestion: null
        });
      }
      if (this.activeChatId === chatId) {
        this.pendingAgentId = nextAgent;
        this.pendingModel = nextModel;
      }
      try {
        const updated = await api.updateChat(chatId, {
          agent_id: nextAgent,
          model: nextModel,
          dismiss_routing_suggestion: true
        });
        this.upsertChat(updated);
        this.persistLastChatDefaults();
        void this.refreshSkills();
      } catch (e: any) {
        this.showErrorToast(e?.message || 'Failed to switch model');
      }
    }
  }

  async startNewChatFromDivergence(chatId: string) {
    const chat = this.chats.find((c) => c.id === chatId);
    const projectId = chat?.project_id ?? null;
    void this.dismissTopicDivergence(chatId);
    this.newChat(projectId);
  }

  async togglePinChat(chatId: string) {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    try {
      const updated = await api.updateChat(chatId, { pinned: !chat.pinned });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to update chat');
    }
  }

  async archiveChat(
    chatId: string,
    opts: { patch?: UpdateChatInput; toast?: string; undoPatch?: UpdateChatInput } = {}
  ) {
    try {
      if (this.isChatStreaming(chatId)) {
        await this.stopGeneration(chatId);
      }
      this.clearQueuedMessages(chatId);
      this.markChatRead(chatId);
      const targetChat = this.chats.find((c) => c.id === chatId) ?? null;
      const targetGitDiffBranch =
        this.activeChatId === chatId ? (this.activeGitDiff?.branch ?? null) : null;
      const updated = await api.updateChat(chatId, { ...opts.patch, archived: true });
      this.upsertChat(updated);
      this.clearSendFailure(chatId);
      if (this.splitChatId === chatId) this.closeSplitView();
      if (this.activeChatId === chatId) {
        this.selectChatSeq += 1;
        this.diffLoadSeq += 1;
        this.loadingGitDiff = false;
        this.clearHighlightedMessage();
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
        this.resetNewChatComposerState();
        this.resetNewChatDrawerState();
        void swarmStore.syncForChat(this.activeChatId);
        this.messages = [];
        this.activeGitDiff = null;
        this.resetChangeGuideState();
        this.resetDocState();
        this.persistUiState();
        this.persistLastChatDefaults();
        if (this.pendingProjectId) {
          void this.refreshProjectBranches(this.pendingProjectId);
        }
      }
      this.showToast(opts.toast ?? 'Chat archived', {
        variant: 'info',
        actionLabel: 'Undo',
        onAction: () => {
          void this.unarchiveChat(chatId, opts.undoPatch);
        }
      });
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to archive chat');
    }
  }

  async unarchiveChat(chatId: string, extra: UpdateChatInput = {}) {
    try {
      const updated = await api.updateChat(chatId, { ...extra, archived: false });
      this.upsertChat(updated);
      this.showToast('Chat restored', { variant: 'success' });
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to restore chat');
    }
  }

  get inboxChats(): Chat[] {
    return this.chats.filter(
      (c) => c.inbox_state === 'pending' && !c.archived && !c.parent_chat_id
    );
  }

  private hydrateInboxDraftForChat(chat: Chat) {
    const draftPrompt = chat.inbox_draft_prompt?.trim();
    if (draftPrompt && !loadComposerDraft(chat.id).trim()) {
      saveComposerDraft(chat.id, draftPrompt);
      this.composerPrefill = { text: draftPrompt, version: ++this.composerPrefillSeq };
    }
    for (const item of chat.inbox_context_items ?? []) {
      this.attachContextItem(item, { silent: true, chatId: chat.id });
    }
  }

  /** Moves a bot-prepared chat out of Bot Inbox into the regular chat list. */
  async acceptInboxChat(chatId: string, opts: { quiet?: boolean } = {}) {
    const existing = this.chats.find((c) => c.id === chatId);
    if (!existing || existing.inbox_state !== 'pending') return;
    this.upsertChat({ ...existing, inbox_state: 'accepted', inbox_draft_prompt: null });
    try {
      const updated = await api.updateChat(chatId, {
        inbox_state: 'accepted',
        inbox_draft_prompt: null
      });
      this.upsertChat(updated);
      if (!opts.quiet) this.showToast('Picked up from Inbox', { variant: 'success' });
    } catch (e: any) {
      const current = this.chats.find((c) => c.id === chatId);
      if (current) {
        this.upsertChat({
          ...current,
          inbox_state: existing.inbox_state,
          inbox_draft_prompt: existing.inbox_draft_prompt
        });
      }
      this.showErrorToast(e?.message || 'Failed to pick up chat');
    }
  }

  /** Accepts an Inbox draft, opens it in Chats, and kicks off the draft prompt if present. */
  async startInboxChat(chatId: string) {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    const editedDraft = loadComposerDraft(chatId).trim();
    const promptToSend = editedDraft || chat.inbox_draft_prompt?.trim() || '';
    const stagedContext = [...(chat.inbox_context_items ?? [])];
    const pendingContext = [...this.getPendingContextItems(chatId)];
    const mergedContext = [...pendingContext];
    for (const item of stagedContext) {
      if (!mergedContext.some((existing) => existing.id === item.id)) {
        mergedContext.push(item);
      }
    }

    await this.selectChat(chatId);
    await this.acceptInboxChat(chatId, { quiet: Boolean(promptToSend) });

    if (promptToSend) {
      saveComposerDraft(chatId, '');
      this.composerPrefill = { text: '', version: ++this.composerPrefillSeq };
      await this.sendMessage(promptToSend, [], mergedContext);
    }
  }

  async dismissInboxChat(chatId: string) {
    await this.archiveChat(chatId, {
      patch: { inbox_state: 'dismissed' },
      toast: 'Dismissed from Bot Inbox',
      undoPatch: { inbox_state: 'pending' }
    });
  }

  /** Replying to a Bot Inbox chat is an implicit pick-up. */
  private promoteInboxChatOnReply(chatId: string | null) {
    if (!chatId) return;
    const chat = this.chats.find((c) => c.id === chatId);
    if (chat?.inbox_state === 'pending') void this.acceptInboxChat(chatId, { quiet: true });
  }

  private get uiStateSnapshot(): UiStateSnapshot {
    return {
      workspace_view: this.workspaceView,
      sidebar_tab: this.sidebarTab,
      active_chat_id: this.activeChatId,
      split_chat_id: this.splitChatId,
      active_drawer: this.contextDrawerOpen ? this.contextDrawerTab : null,
      active_clank_id: swarmStore.selectedSwarmId
    };
  }

  private scheduleUiStateReport() {
    if (this.uiStateReportTimer) clearTimeout(this.uiStateReportTimer);
    this.uiStateReportTimer = setTimeout(() => {
      this.uiStateReportTimer = null;
      const snapshot = this.uiStateSnapshot;
      const key = uiSnapshotKey(snapshot);
      if (key === this.lastReportedUiStateKey) return;
      this.lastReportedUiStateKey = key;
      // Best-effort telemetry for `clankers ui`; an older backend without /api/ui/state must not
      // surface errors to the user, and the next change or reconnect retries.
      api.reportUiState(snapshot).catch(() => {
        if (this.lastReportedUiStateKey === key) this.lastReportedUiStateKey = null;
      });
    }, 250);
  }

  /** Executes a `clankers ui ...` command broadcast by the backend. */
  private async runUiCommand(command: UiCommand) {
    const action = command.action.trim().toLowerCase();
    if (action === 'toast') {
      const message = command.message?.trim();
      if (message) this.showToast(message, { variant: toastVariantForTone(command.tone) });
      return;
    }
    if (action === 'focus_sidebar') {
      if (command.target === 'team') this.showTeamWorkspace();
      else this.showChatWorkspace();
      return;
    }
    if (action !== 'open') return;
    const target = command.target?.trim().toLowerCase() || 'chat';
    if (target === 'team') {
      this.showTeamWorkspace();
      return;
    }
    if (target === 'clank') {
      if (command.id) await swarmStore.selectAnySwarm(command.id);
      this.openContextDrawerTab('swarm');
      return;
    }
    if (target !== 'chat') {
      this.showErrorToast(`Unknown UI target "${command.target}"`);
      return;
    }
    if (command.id) {
      if (!(await this.ensureChatKnown(command.id))) {
        this.showErrorToast(`Chat ${command.id} not found`);
        return;
      }
      await this.selectChat(command.id);
    } else {
      this.showChatWorkspace();
    }
    if (command.split_chat_id && (await this.ensureChatKnown(command.split_chat_id))) {
      await this.openChatBeside(command.split_chat_id);
    }
    const drawer = parseDrawerRequest(command.drawer);
    if (drawer?.kind === 'close') {
      this.contextDrawerOpen = false;
      this.persistUiState();
    } else if (drawer?.kind === 'open') {
      this.openContextDrawerTab(drawer.tab);
    }
  }

  /** A CLI-created chat can arrive before its chat:updated event; refetch once if unknown. */
  private async ensureChatKnown(chatId: string): Promise<boolean> {
    if (this.chats.some((c) => c.id === chatId)) return true;
    this.chats = await api.listChats();
    return this.chats.some((c) => c.id === chatId);
  }

  private openContextDrawerTab(tab: ContextDrawerTab) {
    if (this.workspaceView === 'chat' && this.contextDrawerOpen && this.contextDrawerTab === tab) {
      return;
    }
    this.toggleContextDrawer(tab);
  }

  async deleteChat(chatId: string) {
    try {
      if (this.isChatStreaming(chatId)) {
        await this.stopGeneration(chatId);
      }
      this.clearQueuedMessages(chatId);
      this.markChatRead(chatId);
      const deletedChat = this.chats.find((c) => c.id === chatId) ?? null;
      const deletedGitDiffBranch =
        this.activeChatId === chatId ? (this.activeGitDiff?.branch ?? null) : null;
      await api.deleteChat(chatId);
      clearComposerDraft(chatId);
      clearChatDrawerState(chatId);
      this.clearContextItems(chatId);
      this.clearPendingAttachments(chatId);
      this.clearSendFailure(chatId);
      if (this.splitChatId === chatId) this.closeSplitView();
      swarmStore.clearChatViewState(chatId);
      this.chats = this.chats.filter((c) => c.id !== chatId);
      if (this.activeSideChatId === chatId) {
        this.activeSideChatId = null;
        this.sideChatMessages = [];
      }
      if (this.activeChatId === chatId) {
        this.selectChatSeq += 1;
        this.diffLoadSeq += 1;
        this.loadingGitDiff = false;
        this.clearHighlightedMessage();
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
        this.resetNewChatComposerState();
        this.resetNewChatDrawerState();
        void swarmStore.syncForChat(this.activeChatId);
        this.messages = [];
        this.activeGitDiff = null;
        this.resetChangeGuideState();
        this.resetDocState();
        this.persistUiState();
        this.persistLastChatDefaults();
        if (this.pendingProjectId) {
          void this.refreshProjectBranches(this.pendingProjectId);
        }
      }
      this.showToast('Chat deleted');
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to delete chat');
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
        void this.refreshChatMarkdownFiles(chatId);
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
      this.showErrorToast(e?.message || 'Failed to clear messages');
    }
  }

  async resetChatContext(chatId: string) {
    try {
      await api.resetChatContext(chatId);
      this.updateChatContextUsage(chatId, null);
      this.showToast('Session context reset');
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to reset context');
    }
  }

  private resetNewChatComposerState() {
    clearComposerDraft(null);
    this.clearContextItems(null);
    this.clearPendingAttachments(null);
  }

  private revokeAttachmentPreviews(items: ComposerAttachment[]) {
    if (typeof URL === 'undefined' || typeof URL.revokeObjectURL !== 'function') return;
    for (const item of items) {
      if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
    }
  }

  get pendingContextItems(): AttachedContextItem[] {
    return getChatContextItems(this.pendingContextItemsByChat, this.activeChatId);
  }

  getPendingContextItems(chatId?: string | null): AttachedContextItem[] {
    const target = chatId === undefined ? this.activeChatId : chatId;
    return getChatContextItems(this.pendingContextItemsByChat, target);
  }

  // Context items attached to the next prompt for a specific chat (defaults to activeChatId)
  attachContextItem(
    item: AttachedContextItem,
    opts?: { silent?: boolean; chatId?: string | null }
  ) {
    const target = opts && 'chatId' in opts ? opts.chatId : this.activeChatId;
    const res = attachChatContextItem(this.pendingContextItemsByChat, target, item);
    if (res.status === 'duplicate') {
      if (!opts?.silent) this.showToast(`"${item.title}" is already attached`);
      return;
    }
    this.pendingContextItemsByChat = res.byChat;
    if (!opts?.silent) {
      this.showToast(res.status === 'updated' ? `Updated ${item.title}` : `Attached ${item.title}`);
    }
  }

  removeContextItem(id: string, chatId?: string | null) {
    const target = chatId === undefined ? this.activeChatId : chatId;
    this.pendingContextItemsByChat = removeChatContextItem(
      this.pendingContextItemsByChat,
      target,
      id
    );
  }

  /** Replace an existing pending context item in place (no-op if the user already removed it). */
  replaceContextItem(item: AttachedContextItem, chatId?: string | null) {
    const target = chatId === undefined ? this.activeChatId : chatId;
    const current = this.getPendingContextItems(target);
    if (!current.some((c) => c.id === item.id)) return;
    this.pendingContextItemsByChat = upsertChatContextItem(
      this.pendingContextItemsByChat,
      target,
      item
    );
  }

  clearContextItems(chatId?: string | null) {
    const target = chatId === undefined ? this.activeChatId : chatId;
    this.pendingContextItemsByChat = clearChatContextItems(this.pendingContextItemsByChat, target);
  }

  restoreContextItems(items: AttachedContextItem[], chatId?: string | null) {
    if (items.length === 0) return;
    const target = chatId === undefined ? this.activeChatId : chatId;
    this.pendingContextItemsByChat = restoreChatContextItems(
      this.pendingContextItemsByChat,
      target,
      items
    );
  }

  getPendingAttachments(chatId?: string | null): ComposerAttachment[] {
    const target = chatId === undefined ? this.activeChatId : chatId;
    return getChatAttachments(this.pendingAttachmentsByChat, target);
  }

  hasPendingAttachment(chatId: string | null | undefined, key: string): boolean {
    return getChatAttachments(this.pendingAttachmentsByChat, chatId).some(
      (item) => item.key === key
    );
  }

  addPendingAttachments(chatId: string | null | undefined, items: ComposerAttachment[]) {
    this.pendingAttachmentsByChat = addChatAttachments(
      this.pendingAttachmentsByChat,
      chatId,
      items
    );
  }

  updatePendingAttachment(
    chatId: string | null | undefined,
    key: string,
    updater: (item: ComposerAttachment) => ComposerAttachment
  ) {
    this.pendingAttachmentsByChat = updateChatAttachment(
      this.pendingAttachmentsByChat,
      chatId,
      key,
      updater
    );
  }

  removePendingAttachment(chatId: string | null | undefined, key: string) {
    const res = removeChatAttachments(this.pendingAttachmentsByChat, chatId, new Set([key]));
    this.pendingAttachmentsByChat = res.byChat;
    this.revokeAttachmentPreviews(res.removed);
  }

  clearPendingAttachments(chatId?: string | null, keys?: Set<string>) {
    const target = chatId === undefined ? this.activeChatId : chatId;
    const res = removeChatAttachments(this.pendingAttachmentsByChat, target, keys);
    this.pendingAttachmentsByChat = res.byChat;
    this.revokeAttachmentPreviews(res.removed);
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

  quoteSelectionToComposer(quotedText: string, chatId?: string | null) {
    const trimmed = quotedText.trim();
    if (!trimmed) return;
    if (typeof window !== 'undefined') {
      window.dispatchEvent(
        new CustomEvent('clankers:insert-quote', {
          detail: { text: trimmed, chatId: chatId ?? this.activeChatId }
        })
      );
    }
  }

  private resetPendingSideChatComposerState(parentChatId: string | null | undefined) {
    if (!parentChatId) return;
    const key = getSideChatDraftKey(parentChatId);
    clearComposerDraft(key);
    this.clearPendingAttachments(key);
  }

  startSideChat(quotedText: string, sourceMessageId?: string | null) {
    const trimmed = quotedText.trim();
    if (!trimmed || !this.activeChatId) return;
    this.resetPendingSideChatComposerState(this.activeChatId);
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
    quotedText?: string | null;
  }) {
    if (!this.activeChatId) return;
    this.resetPendingSideChatComposerState(this.activeChatId);
    const customQuote = params.quotedText?.trim();
    const quotedText =
      customQuote ||
      buildQuestionSideChatQuote({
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
    const seq = ++this.openSideChatSeq;
    const switchingSideChat = this.activeSideChatId !== sideChatId;
    if (target.parent_chat_id && target.parent_chat_id !== this.activeChatId) {
      await this.selectChat(target.parent_chat_id);
      if (seq !== this.openSideChatSeq) return;
    }
    this.pendingSideChat = null;
    if (switchingSideChat) {
      this.sideChatMessages = [];
    }
    this.activeSideChatId = sideChatId;
    this.contextDrawerTab = 'sidechat';
    this.contextDrawerOpen = true;
    this.sideChatLoading = true;
    try {
      const msgs = await api.listMessages(sideChatId);
      if (seq === this.openSideChatSeq && this.activeSideChatId === sideChatId) {
        this.sideChatMessages = mergeLoadedMessages(msgs, this.sideChatMessages, sideChatId);
      }
    } catch (e: any) {
      if (seq === this.openSideChatSeq && this.activeSideChatId === sideChatId) {
        this.showErrorToast(e?.message || 'Failed to load side chat');
      }
    } finally {
      if (seq === this.openSideChatSeq && this.activeSideChatId === sideChatId) {
        this.sideChatLoading = false;
      }
    }
  }

  closeSideChat() {
    if (this.pendingSideChat) {
      this.resetPendingSideChatComposerState(this.pendingSideChat.parentChatId);
    }
    this.activeSideChatId = null;
    this.sideChatMessages = [];
    this.pendingSideChat = null;
  }

  async sendSideChatMessage(
    content: string,
    attachments: Attachment[] = [],
    contextItems: AttachedContextItem[] = []
  ): Promise<boolean> {
    if (!this.ready && this.initPromise) {
      await this.initPromise;
    }
    const trimmed = content.trim();
    if (!trimmed && attachments.length === 0 && contextItems.length === 0) return false;

    const parentChat = this.activeChat;
    if (!parentChat) return false;

    let sideChatId = this.activeSideChatId;
    let seedContextItems: AttachedContextItem[] = [];

    if (!sideChatId) {
      if (this.creatingSideChat) return false;
      const draft = this.pendingSideChat;
      const quotedText = draft?.quotedText?.trim() ?? '';
      const fallbackTitle =
        quotedText || trimmed || attachments[0]?.original_name || 'Side chat';
      this.creatingSideChat = true;
      try {
        const created = await api.createChat({
          title: buildSideChatTitle(fallbackTitle),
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
        this.showErrorToast(e?.message || 'Failed to start side chat');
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
      attachments: [...attachments],
      contextItems: [...seedContextItems, ...contextItems]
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
    const targetChatId =
      (effectiveSideChatId
        ? this.chats.find((c) => c.id === effectiveSideChatId)?.parent_chat_id
        : null) ?? this.activeChatId;
    const item = buildSideChatOutcomeContextItem(effectiveQuote, trimmedOutcome, {
      sideChatId: effectiveSideChatId
    });
    // Replace any existing outcome from the same side chat so re-inserting updates it cleanly
    this.pendingContextItemsByChat = upsertChatContextItem(
      this.pendingContextItemsByChat,
      targetChatId,
      item
    );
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
      clearComposerDraft(sideChatId);
      this.clearPendingAttachments(sideChatId);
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
      this.showErrorToast(e?.message || 'Failed to delete side chat');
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

  clearQueueWithUndo(chatId: string) {
    const snapshot = this.getQueuedMessages(chatId);
    if (snapshot.length === 0) return;
    this.clearQueuedMessages(chatId);
    const label =
      snapshot.length === 1
        ? 'Cleared 1 queued message'
        : `Cleared ${snapshot.length} queued messages`;
    this.showToast(label, {
      variant: 'info',
      actionLabel: 'Undo',
      onAction: () => {
        let next = this.queuedMessagesByChat;
        for (const item of snapshot) {
          next = enqueueChatMessage(next, item);
        }
        this.queuedMessagesByChat = next;
      }
    });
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
    const pendingId = `pending-${Date.now()}-${++this.pendingMsgSeq}`;
    const optimisticMsg: ChatMessage = {
      id: pendingId,
      chat_id: chatId,
      role: 'user',
      content: payload.content,
      model: payload.model,
      attachments: [...payload.attachments],
      thoughts: [],
      tool_calls: [],
      plan: [],
      context_items: [...payload.contextItems],
      created_at: new Date().toISOString(),
      pending: true
    };
    if (this.activeChatId === chatId) {
      this.messages = [...this.messages, optimisticMsg];
    }
    if (this.activeSideChatId === chatId) {
      this.sideChatMessages = [...this.sideChatMessages, optimisticMsg];
    }
    this.patchSplitMessages(chatId, (list) => [...list, optimisticMsg]);
    this.clearSendFailure(chatId);

    const abort = new AbortController();
    this.streamAborts.set(chatId, abort);
    this.sseStreamingChatIds.add(chatId);
    this.activeStreams = startChatStream(this.activeStreams, chatId, 'sse');

    void this.runMessageStream(chatId, payload, abort, pendingId);
  }

  // --- Team workspace ---------------------------------------------------------

  openTeam(personaId: string | 'all') {
    teamStore.setFilter(personaId);
    this.workspaceView = 'team';
    this.sidebarTab = 'team';
    this.persistUiState();
  }

  openTeamBuilder() {
    teamStore.openPersonaBuilder();
    this.workspaceView = 'team';
    this.sidebarTab = 'team';
    this.persistUiState();
  }

  openTeamDraft(draftId: string) {
    teamStore.openDraft(draftId);
    this.workspaceView = 'team';
    this.sidebarTab = 'team';
    this.persistUiState();
  }

  /** Return to the Bots workspace without clobbering an open draft or builder view. */
  showTeamWorkspace() {
    this.workspaceView = 'team';
    this.sidebarTab = 'team';
    this.persistUiState();
  }

  showChatWorkspace() {
    this.workspaceView = 'chat';
    this.sidebarTab = 'chats';
    this.markChatRead(this.activeChatId);
    this.persistUiState();
  }

  showInboxTab() {
    this.workspaceView = 'chat';
    this.sidebarTab = 'inbox';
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

  /** Opens http(s) and claude:// URLs externally; anything else is refused. */
  openExternalUrl(raw: string): boolean {
    let url: URL;
    try {
      url = new URL(raw.trim());
    } catch {
      this.showErrorToast(`Invalid link: ${raw}`);
      return false;
    }
    if (url.protocol !== 'http:' && url.protocol !== 'https:' && url.protocol !== 'claude:') {
      this.showErrorToast('Only http://, https://, and claude:// links can be opened');
      return false;
    }
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(url.href);
    } else {
      window.open(url.href, '_blank', 'noopener,noreferrer');
    }
    return true;
  }

  projectUsesClaudeArtifacts(projectId: string | null | undefined): boolean {
    if (!projectId) return false;
    return Boolean(this.projectArtifactHints[projectId]?.uses_claude_artifacts);
  }

  async refreshProjectArtifactHint(projectId: string | null | undefined): Promise<void> {
    if (!projectId) return;
    if (this.projectArtifactHints[projectId] || this.projectArtifactHintInFlight.has(projectId)) {
      return;
    }
    this.projectArtifactHintInFlight.add(projectId);
    try {
      const hint = await api.getProjectArtifactHint(projectId);
      this.projectArtifactHints = { ...this.projectArtifactHints, [projectId]: hint };
    } catch {
      // Non-fatal: leave unset
    } finally {
      this.projectArtifactHintInFlight.delete(projectId);
    }
  }

  async refreshClaudeDesktopHandoffs(): Promise<void> {
    try {
      const res = await api.listClaudeDesktopHandoffs({ includeArchived: true });
      this.claudeDesktopHandoffs = res.handoffs ?? [];
    } catch {
      // ignore transient error
    }
  }

  async sendToClaudeDesktop(
    input: CreateClaudeDesktopHandoffInput
  ): Promise<ClaudeDesktopHandoff | null> {
    try {
      const created = await api.createClaudeDesktopHandoff(input);
      this.claudeDesktopHandoffs = [
        created,
        ...this.claudeDesktopHandoffs.filter((h) => h.id !== created.id)
      ];
      const deepLink = resolveClaudeDesktopHandoffUrl(created);
      this.openExternalUrl(deepLink);
      this.showToast(`Opened in Claude Desktop: ${created.title}`, { variant: 'success' });
      return created;
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to create Claude Desktop handoff');
      return null;
    }
  }

  openClaudeDesktopHandoff(handoff: ClaudeDesktopHandoff): boolean {
    const deepLink = resolveClaudeDesktopHandoffUrl(handoff);
    return this.openExternalUrl(deepLink);
  }

  async updateClaudeDesktopHandoff(
    id: string,
    patch: UpdateClaudeDesktopHandoffInput
  ): Promise<ClaudeDesktopHandoff | null> {
    try {
      const updated = await api.updateClaudeDesktopHandoff(id, patch);
      this.claudeDesktopHandoffs = this.claudeDesktopHandoffs.map((h) =>
        h.id === id ? updated : h
      );
      return updated;
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to update Claude Desktop handoff');
      return null;
    }
  }

  async deleteClaudeDesktopHandoff(id: string): Promise<boolean> {
    try {
      await api.deleteClaudeDesktopHandoff(id);
      this.claudeDesktopHandoffs = this.claudeDesktopHandoffs.filter((h) => h.id !== id);
      return true;
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to delete Claude Desktop handoff');
      return false;
    }
  }

  /** Runs a Team card's primary action. `mode: 'edit'` drafts a start_chat card without sending. */
  async startChatFromCard(card: TeamActionCard, mode: 'send' | 'edit' = 'send'): Promise<boolean> {
    switch (card.actionType) {
      case 'open_chat': {
        const chatId = card.chatId ?? card.startedChatId;
        const chat = chatId ? this.chats.find((c) => c.id === chatId) : undefined;
        if (!chatId || !chat) {
          this.showErrorToast(`The chat for ${card.refCode} isn't on this machine`);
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
          this.showErrorToast(`${card.refCode} has no link to open`);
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
    const chatId = await this.sendMessage(card.suggestedPrompt, [], contextItems);
    if (!chatId) {
      throw new Error(`Could not start a chat for ${card.refCode}`);
    }
    const chat = this.chats.find((c) => c.id === chatId) ?? null;
    const projectName = chat?.project_id
      ? (this.projects.find((p) => p.id === chat.project_id)?.name ?? null)
      : null;
    await teamStore.markCardStarted(
      card.id,
      chatId,
      chat?.title && chat.title !== 'New Chat' ? chat.title : card.title,
      projectName
    );
    this.showToast(`Started chat for ${card.refCode}`, { variant: 'success' });
    return true;
  }

  private draftChatFromCard(card: TeamActionCard): boolean {
    this.newChat();
    this.applyChatPreset(card);
    if (card.contextItem) {
      this.pendingContextItemsByChat = upsertChatContextItem(
        this.pendingContextItemsByChat,
        null,
        card.contextItem
      );
    }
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
  ): Promise<string | null> {
    if (!this.ready && this.initPromise) {
      await this.initPromise;
    }

    const trimmed = content.trim();
    const submitChatId = this.activeChatId;
    const itemsToSend = contextItems ?? [...this.getPendingContextItems(submitChatId)];
    if (!trimmed && attachments.length === 0 && itemsToSend.length === 0) return null;

    let chatId = submitChatId;
    if (!chatId && this.creatingChat) return null;
    this.promoteInboxChatOnReply(chatId);

    const model = this.activeModel;
    const agentId = this.activeAgentId;
    const sentContextIds = !contextItems ? new Set(itemsToSend.map((c) => c.id)) : null;

    if (chatId && this.isChatStreaming(chatId)) {
      this.enqueueMessage(chatId, { content, attachments, contextItems: itemsToSend, model, agentId });
      if (sentContextIds) {
        this.pendingContextItemsByChat = removeChatContextItemsByIds(
          this.pendingContextItemsByChat,
          submitChatId,
          sentContextIds
        );
      }
      return chatId;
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
        this.recordSendFailure({
          chatId: NEW_CHAT_DRAFT_KEY,
          prompt: content,
          attachments: [...attachments],
          contextItems: [...itemsToSend],
          model,
          agentId,
          kind: 'send',
          reason: e?.message || 'Failed to create chat'
        });
        return null;
      } finally {
        this.creatingChat = false;
      }
      this.clearSendFailure(NEW_CHAT_DRAFT_KEY);
    }

    this.persistLastChatDefaults();

    if (sentContextIds) {
      this.pendingContextItemsByChat = removeChatContextItemsByIds(
        this.pendingContextItemsByChat,
        submitChatId,
        sentContextIds
      );
    }

    this.startMessageStream(chatId, {
      content,
      model,
      agentId,
      attachments,
      contextItems: itemsToSend
    });

    return chatId;
  }

  private rollbackOptimisticMessage(chatId: string, pendingId: string | null) {
    if (!pendingId) return;
    if (this.activeChatId === chatId) {
      this.messages = this.messages.filter((m) => m.id !== pendingId);
    }
    if (this.activeSideChatId === chatId) {
      this.sideChatMessages = this.sideChatMessages.filter((m) => m.id !== pendingId);
    }
    this.patchSplitMessages(chatId, (list) => list.filter((m) => m.id !== pendingId));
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
    abort: AbortController,
    pendingId: string | null = null
  ) {
    let streamErrored = false;
    let userMessageConfirmed = false;
    let confirmedMessageId: string | undefined;
    const recordFailure = (reason: string) =>
      this.recordSendFailure({
        chatId,
        messageId: confirmedMessageId,
        prompt: payload.content,
        attachments: [...payload.attachments],
        contextItems: [...payload.contextItems],
        model: payload.model,
        agentId: payload.agentId,
        kind: userMessageConfirmed ? 'agent' : 'send',
        reason
      });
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
            userMessageConfirmed = true;
            confirmedMessageId = msg.id;
            this.patchSplitMessages(chatId, (list) =>
              reconcileOptimisticUserMessage(list, pendingId, msg)
            );
            void this.markDocCommentsSentFor(chatId, payload.contextItems, msg.id);
            if (this.activeChatId === chatId) {
              this.messages = reconcileOptimisticUserMessage(this.messages, pendingId, msg);
            }
            if (this.activeSideChatId === chatId) {
              this.sideChatMessages = reconcileOptimisticUserMessage(
                this.sideChatMessages,
                pendingId,
                msg
              );
            }
          },
          onChatUpdated: (updated) => {
            this.upsertChat(updated);
          },
          onDelta: (text) => {
            this.queueStreamDelta(chatId, text);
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
            this.flushPendingDeltas(chatId);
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
            if (assistantMsg) {
              this.patchSplitMessages(chatId, (list) => appendMessageOnce(list, assistantMsg));
            }
            this.markChatUnread(chatId);
            this.notifyChatFinished(chatId, assistantMsg?.content);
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
            this.flushPendingDeltas(chatId);
            streamErrored = true;
            if (!userMessageConfirmed) {
              this.rollbackOptimisticMessage(chatId, pendingId);
            }
            recordFailure(err);
          }
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        streamErrored = true;
        if (!userMessageConfirmed) {
          this.rollbackOptimisticMessage(chatId, pendingId);
        }
        recordFailure(e?.message || 'Streaming failed');
      }
    } finally {
      this.flushPendingDeltas(chatId);
      if (streamErrored && !userMessageConfirmed) {
        this.rollbackOptimisticMessage(chatId, pendingId);
      }
      const isCurrentStream = this.streamAborts.get(chatId) === abort;
      if (isCurrentStream) {
        this.streamAborts.delete(chatId);
        this.sseStreamingChatIds.delete(chatId);
        this.activeStreams = endChatStream(this.activeStreams, chatId);
      }
      if (this.activeChatId === chatId) {
        void this.refreshActiveDiff();
        void this.refreshChatMarkdownFiles(chatId);
      }
      void this.refreshChatGitStatuses();
      if (payload.agentId === 'agy') {
        void this.refreshAntigravityUsage(true);
      } else if (payload.agentId === 'claude' || payload.agentId === 'claude-cli') {
        void this.refreshClaudeUsage(true);
      }
      // Refresh messages from DB if aborted mid-stream so partial saved message appears;
      // re-check active ids AFTER await so switching chats mid-abort cannot overwrite another chat.
      if (abort.signal.aborted && this.activeChatId === chatId) {
        try {
          const msgs = await api.listMessages(chatId);
          if (this.activeChatId === chatId) {
            this.messages = msgs;
          }
        } catch {
          // ignore
        }
      }
      if (abort.signal.aborted && this.activeSideChatId === chatId) {
        try {
          const msgs = await api.listMessages(chatId);
          if (this.activeSideChatId === chatId) {
            this.sideChatMessages = msgs;
          }
        } catch {
          // ignore
        }
      }
      if (abort.signal.aborted && this.splitChatId === chatId && this.activeChatId !== chatId) {
        try {
          const msgs = await api.listMessages(chatId);
          this.patchSplitMessages(chatId, () => msgs);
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
    if (!chatId) return;
    await this.regenerateChat(chatId);
  }

  /** Regenerates the reply to `chatId`'s last user message; works for split/background chats too. */
  async regenerateChat(chatId: string): Promise<boolean> {
    if (this.isChatStreaming(chatId)) return false;
    const chat = this.chats.find((c) => c.id === chatId) ?? null;
    const model = chatId === this.activeChatId ? this.activeModel : chat?.model || this.activeModel;
    const agentId = chat?.agent_id || this.activeAgentId;

    const dropTrailingAssistant = (list: ChatMessage[]) =>
      list.length > 0 && list[list.length - 1].role === 'assistant' ? list.slice(0, -1) : list;
    if (this.activeChatId === chatId) {
      this.messages = dropTrailingAssistant(this.messages);
    }
    this.patchSplitMessages(chatId, dropTrailingAssistant);
    this.clearSendFailure(chatId);

    const abort = new AbortController();
    this.streamAborts.set(chatId, abort);
    this.sseStreamingChatIds.add(chatId);
    this.activeStreams = startChatStream(this.activeStreams, chatId, 'sse');

    let streamErrored = false;
    const recordFailure = (reason: string) => {
      const lastUser = [...this.getChatMessages(chatId)].reverse().find((m) => m.role === 'user');
      this.recordSendFailure({
        chatId,
        messageId: lastUser?.id,
        prompt: lastUser?.content ?? '',
        model,
        agentId,
        kind: 'agent',
        reason
      });
    };
    try {
      await api.regenerateMessage(
        chatId,
        { model },
        {
          onChatUpdated: (updated) => this.upsertChat(updated),
          onDelta: (text) => {
            this.queueStreamDelta(chatId, text);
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
            this.flushPendingDeltas(chatId);
            if (assistantMsg && this.activeChatId === chatId) {
              if (!this.messages.some((m) => m.id === assistantMsg.id)) {
                this.messages = [...this.messages, assistantMsg];
              }
            }
            if (assistantMsg) {
              this.patchSplitMessages(chatId, (list) => appendMessageOnce(list, assistantMsg));
            }
            this.markChatUnread(chatId);
            this.notifyChatFinished(chatId, assistantMsg?.content);
          },
          onError: (err) => {
            this.flushPendingDeltas(chatId);
            streamErrored = true;
            recordFailure(err);
          }
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        streamErrored = true;
        recordFailure(e?.message || 'Regeneration failed');
      }
    } finally {
      this.flushPendingDeltas(chatId);
      const isCurrentStream = this.streamAborts.get(chatId) === abort;
      if (isCurrentStream) {
        this.streamAborts.delete(chatId);
        this.sseStreamingChatIds.delete(chatId);
        this.activeStreams = endChatStream(this.activeStreams, chatId);
      }
      if (this.activeChatId === chatId) {
        void this.refreshActiveDiff();
        void this.refreshChatMarkdownFiles(chatId);
      }
      void this.refreshChatGitStatuses();
      if (agentId === 'agy') {
        void this.refreshAntigravityUsage(true);
      } else if (agentId === 'claude' || agentId === 'claude-cli') {
        void this.refreshClaudeUsage(true);
      }
      if (isCurrentStream && !abort.signal.aborted && !streamErrored) {
        this.drainNextQueuedMessage(chatId);
      }
    }
    return !streamErrored;
  }

  async stopGeneration(targetChatId?: string) {
    const chatId = targetChatId ?? this.activeChatId;
    if (!chatId || !this.isChatStreaming(chatId)) return;
    this.flushPendingDeltas(chatId);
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
      this.showErrorToast(e?.message || 'Failed to update message');
    }
  }

  async deleteMessage(messageId: string) {
    try {
      await api.deleteMessage(messageId);
      this.messages = this.messages.filter((m) => m.id !== messageId);
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to delete message');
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

  private startAgentUpdatesPolling() {
    if (typeof window === 'undefined' || this.agentUpdatesPollTimer !== null) return;
    this.agentUpdatesPollTimer = setInterval(() => {
      if (!this.updatingAgents) {
        void this.refreshAgentUpdates(false);
      }
    }, 30 * 60 * 1000);
  }

  private startChatGitStatusPolling() {
    if (typeof window === 'undefined' || this.chatGitStatusPollTimer !== null) return;
    this.chatGitStatusPollTimer = setInterval(() => {
      if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return;
      void this.refreshChatGitStatuses();
    }, 60_000);
    window.addEventListener('focus', () => {
      if (Date.now() - this.chatGitStatusLastFetchedAt > 15_000) {
        void this.refreshChatGitStatuses();
      }
    });
  }

  async refreshChatGitStatuses() {
    if (this.chatGitStatusLoading) return;
    this.chatGitStatusLoading = true;
    try {
      this.chatGitStatus = await api.listChatsGitStatus();
      this.chatGitStatusLastFetchedAt = Date.now();
    } catch {
      // ignore background error
    } finally {
      this.chatGitStatusLoading = false;
    }
  }

  async refreshAgentUpdates(refresh = false) {
    try {
      this.agentUpdates = await api.getAgentUpdates(refresh);
    } catch {
      // ignore background error (e.g. offline)
    }
  }

  async updateOutdatedAgents(agentIds?: string[]) {
    if (this.updatingAgents) return;
    this.updatingAgents = true;
    try {
      const res = await api.updateAgents(agentIds);
      this.agentUpdates = res.status;
      const summary = summarizeUpdateOutcomes(res.outcomes);
      this.showToast(summary.message, { variant: summary.variant });
      if (res.outcomes.some((o) => o.success)) {
        void this.refreshIntegrations();
        void this.refreshProviderModels(true);
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update ACP agents', { variant: 'error' });
    } finally {
      this.updatingAgents = false;
    }
  }

  private bindDevBackendStatus() {
    if (typeof window === 'undefined') return;
    const bridge = window.clankers;
    if (!bridge?.getDevBackendStatus) return;
    void bridge
      .getDevBackendStatus()
      .then((status) => {
        this.devBackendStatus = status;
      })
      .catch(() => {});
    if (bridge.onDevBackendStatus && !this.devBackendUnsub) {
      this.devBackendUnsub = bridge.onDevBackendStatus((status) => {
        this.devBackendStatus = status;
      });
    }
  }

  async reloadDevBackend() {
    const bridge = typeof window !== 'undefined' ? window.clankers : undefined;
    if (!bridge?.reloadDevBackend) return;
    const state = this.devBackendStatus?.state;
    if (state === 'building' || state === 'reloading') return;
    try {
      const res = await bridge.reloadDevBackend();
      if (res.status) {
        this.devBackendStatus = res.status;
      }
      if (res.ok) {
        const chats = res.resumedChats ?? 0;
        const workers = res.resumedWorkers ?? 0;
        const parts: string[] = [];
        if (chats > 0) parts.push(`${chats} ${chats === 1 ? 'chat' : 'chats'}`);
        if (workers > 0) parts.push(`${workers} ${workers === 1 ? 'worker' : 'workers'}`);
        const detail = parts.length > 0 ? ` — continuing ${parts.join(' and ')}` : '';
        this.showToast(`Backend reloaded${detail}`, { variant: 'success' });
      } else {
        this.showToast(res.error || 'Backend build failed', { variant: 'error' });
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to reload backend', { variant: 'error' });
    }
  }

  private bindAppUpdateStatus() {
    const bridge = typeof window !== 'undefined' ? window.clankers : undefined;
    if (!bridge?.getAppUpdateStatus) return;
    void bridge.getAppUpdateStatus().then((status) => {
      this.appUpdate = status;
    });
    if (bridge.onAppUpdateStatus && !this.appUpdateUnsub) {
      this.appUpdateUnsub = bridge.onAppUpdateStatus((status) => {
        this.appUpdate = status;
      });
    }
  }

  async checkForAppUpdate() {
    const bridge = typeof window !== 'undefined' ? window.clankers : undefined;
    if (!bridge?.checkForAppUpdate) return;
    this.appUpdate = await bridge.checkForAppUpdate();
    if (this.appUpdate.state === 'up-to-date') {
      this.showToast(`Roger ${this.appUpdate.currentVersion} is up to date`, { variant: 'success' });
    } else if (this.appUpdate.state === 'error') {
      this.showToast(this.appUpdate.error || 'Update check failed', { variant: 'error' });
    }
  }

  async runAppUpdateAction() {
    const bridge = typeof window !== 'undefined' ? window.clankers : undefined;
    const state = this.appUpdate?.state;
    if (!bridge) return;
    try {
      if (state === 'available' && bridge.downloadAppUpdate) {
        this.appUpdate = await bridge.downloadAppUpdate();
        if (this.appUpdate.error) this.showToast(this.appUpdate.error, { variant: 'error' });
      } else if (state === 'ready' && bridge.installAppUpdate) {
        await bridge.installAppUpdate();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Update failed', { variant: 'error' });
    }
  }

  private static readonly SETUP_SEEN_KEY = 'roger.setup.seen';

  private async openSetupIfFirstRun() {
    if (typeof localStorage === 'undefined' || localStorage.getItem(AppStore.SETUP_SEEN_KEY)) return;
    await this.refreshSetupStatus();
    if (this.setupStatus && !this.setupStatus.ready) {
      this.setupOpen = true;
    } else {
      localStorage.setItem(AppStore.SETUP_SEEN_KEY, '1');
    }
  }

  openSetup() {
    this.setupOpen = true;
    void this.refreshSetupStatus();
  }

  closeSetup() {
    this.setupOpen = false;
    if (typeof localStorage !== 'undefined') localStorage.setItem(AppStore.SETUP_SEEN_KEY, '1');
  }

  async refreshSetupStatus() {
    this.setupStatus = await api.getSetupStatus();
    this.scheduleSetupPoll();
  }

  private scheduleSetupPoll() {
    if (this.setupPollTimer) clearTimeout(this.setupPollTimer);
    this.setupPollTimer = null;
    const installing = this.setupStatus?.tools.some((t) => t.installing);
    // Keep polling while the panel is open so sign-ins done in Terminal show up without a manual re-check.
    if (!installing && !this.setupOpen) return;
    this.setupPollTimer = setTimeout(() => void this.refreshSetupStatus(), installing ? 2000 : 5000);
  }

  async installSetupTool(id: string) {
    try {
      this.setupStatus = await api.installSetupTool(id);
      if (id === 'git') {
        this.showToast('Follow the macOS installer window, then come back here.', { variant: 'info' });
      }
      this.scheduleSetupPoll();
    } catch (e: any) {
      this.showToast(e?.message || `Failed to install ${id}`, { variant: 'error' });
    }
  }

  async signInSetupTool(id: string) {
    try {
      await api.signInSetupTool(id);
      this.showToast('Finish signing in in the Terminal window that opened.', { variant: 'info' });
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to start sign-in', { variant: 'error' });
    }
  }

  async upsertAgent(req: UpsertAgentRequest): Promise<AgentStatusView> {
    const exists = this.agents.some((a) => a.id === req.id);
    const saved = exists
      ? await api.updateAgent(req.id, req)
      : await api.createAgent(req);
    await this.refreshAgents();
    void this.refreshAgentUpdates(true);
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

  // MCP Servers Registry
  async refreshMcpServers() {
    try {
      this.mcpServers = await api.listMcpServers();
    } catch {
      // ignore background error
    }
  }

  async discoverMcpServers() {
    this.mcpDiscoverLoading = true;
    try {
      this.discoveredMcpServers = await api.discoverMcpServers();
    } catch {
      this.discoveredMcpServers = [];
    } finally {
      this.mcpDiscoverLoading = false;
    }
  }

  async upsertMcpServer(req: UpsertMcpServerRequest): Promise<McpServerConfig> {
    const exists = this.mcpServers.some((s) => s.id === req.id);
    const saved = exists
      ? await api.updateMcpServer(req.id, req)
      : await api.createMcpServer(req);
    await this.refreshMcpServers();
    if (this.discoveredMcpServers.length > 0) {
      void this.discoverMcpServers();
    }
    return saved;
  }

  async deleteMcpServer(id: string) {
    await api.deleteMcpServer(id);
    this.mcpServers = this.mcpServers.filter((s) => s.id !== id);
    if (this.discoveredMcpServers.length > 0) {
      void this.discoverMcpServers();
    }
  }

  async importMcpServers(payload: unknown) {
    const res = await api.importMcpServers(payload);
    this.mcpServers = res.servers;
    if (this.discoveredMcpServers.length > 0) {
      void this.discoverMcpServers();
    }
    return res;
  }

  // Permissions (ACP request_permission)
  async refreshPermissions() {
    try {
      const list = await api.listPermissions();
      this.pendingPermissions = list.filter((req) => !this.autoApproveFromRule(req));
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
      this.showErrorToast(e?.message || 'Failed to send permission response');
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
      this.showErrorToast(e?.message || 'Failed to respond to approval');
    }
  }

  // Git diff & Handoff
  async refreshActiveDiff() {
    const chatId = this.activeChatId;
    const seq = ++this.diffLoadSeq;
    if (!chatId) {
      this.activeGitDiff = null;
      this.activeChangeGuide = null;
      this.changeGuideRefreshError = null;
      this.loadingGitDiff = false;
      return;
    }
    this.loadingGitDiff = true;
    try {
      const diff = await api.getChatDiff(chatId);
      if (seq === this.diffLoadSeq && this.activeChatId === chatId) {
        this.activeGitDiff = diff;
      }
    } catch (e: any) {
      if (seq === this.diffLoadSeq && this.activeChatId === chatId) {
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
      if (seq === this.diffLoadSeq) {
        this.loadingGitDiff = false;
        if (this.activeChatId === chatId && this.isChangesTabOpen()) {
          void this.refreshActiveGuide();
        }
      }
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

  // Markdown docs & inline comments
  private resetDocState() {
    this.docListSeq++;
    this.docLoadSeq++;
    this.chatMarkdownFiles = [];
    this.chatMarkdownFilesLoading = false;
    this.recentViewerFiles = [];
    this.activeDocPath = null;
    this.activeDocFile = null;
    this.activeDocLoading = false;
    this.activeDocError = null;
    this.activeDocHighlightRange = null;
    this.activeDocUpdatedAt = null;
    this.docComments = [];
    this.docCommentsLoading = false;
  }

  private async fetchDocLists(chatId: string): Promise<boolean> {
    const seq = ++this.docListSeq;
    if (this.chatMarkdownFiles.length === 0) this.chatMarkdownFilesLoading = true;
    if (this.docComments.length === 0) this.docCommentsLoading = true;
    try {
      const [response, comments] = await Promise.all([
        api.listChatMarkdownFiles(chatId),
        api.listDocComments(chatId)
      ]);
      if (this.activeChatId !== chatId || seq !== this.docListSeq) return false;
      this.chatMarkdownFiles = response.files;
      this.docComments = comments;
      return true;
    } catch {
      // background refresh; the list keeps its previous contents
      return false;
    } finally {
      if (seq === this.docListSeq) {
        this.chatMarkdownFilesLoading = false;
        this.docCommentsLoading = false;
      }
    }
  }

  private rememberRecentViewerFile(file: FileViewerContent) {
    const entry = {
      path: file.path,
      display_path: file.display_path,
      name: file.name,
      viewer_kind: file.viewer_kind
    };
    this.recentViewerFiles = [
      entry,
      ...this.recentViewerFiles.filter((f) => f.path !== file.path)
    ].slice(0, 20);
  }

  private async loadActiveDoc(chatId: string, path: string, silent: boolean) {
    const seq = ++this.docLoadSeq;
    if (!silent) {
      this.activeDocLoading = true;
      this.activeDocError = null;
    }
    const isStale = () => this.activeChatId !== chatId || seq !== this.docLoadSeq;
    try {
      const file = await api.readChatFile(chatId, path);
      if (isStale()) return;
      const previous = this.activeDocFile;
      this.activeDocFile = file;
      // Link aliases (./a.md, absolute paths) collapse to the canonical path the backend reports.
      const canonicalChanged = this.activeDocPath !== file.path;
      this.activeDocPath = file.path;
      if (canonicalChanged) {
        this.saveCurrentDrawerState();
      }
      this.activeDocError = null;
      this.rememberRecentViewerFile(file);
      const changed =
        previous &&
        ((previous.content_hash && file.content_hash && previous.content_hash !== file.content_hash) ||
          (previous.modified_at && file.modified_at && previous.modified_at !== file.modified_at) ||
          previous.byte_size !== file.byte_size);
      if (silent && changed) {
        this.activeDocUpdatedAt = Date.now();
      }
    } catch (e: any) {
      // A failed background refresh keeps whatever is on screen, unless nothing is.
      if (isStale() || (silent && this.activeDocFile)) return;
      this.activeDocFile = null;
      this.activeDocError = e?.message || 'Failed to load file';
    } finally {
      if (seq === this.docLoadSeq) this.activeDocLoading = false;
    }
  }

  /** Reloads the markdown file list and comments; silently refreshes the open doc if there is one. */
  async refreshChatMarkdownFiles(chatId?: string) {
    const id = chatId ?? this.activeChatId;
    if (!id || this.activeChatId !== id) return;
    const loaded = await this.fetchDocLists(id);
    if (!loaded || this.activeChatId !== id) return;
    if (this.activeDocPath) {
      await this.loadActiveDoc(id, this.activeDocPath, true);
    }
  }

  async openDocFile(filePath: string, lineStart?: number, lineEnd?: number) {
    const chatId = this.activeChatId;
    if (!chatId) {
      this.showToast('Open a chat to view files');
      return;
    }
    if (this.workspaceView !== 'chat') {
      this.showChatWorkspace();
    }
    this.docOpenSeq++;
    const alreadyOpen =
      this.activeDocFile !== null && docFileKeys(this.activeDocFile).includes(filePath);
    if (!alreadyOpen) {
      this.activeDocFile = null;
    }
    this.activeDocPath = alreadyOpen ? this.activeDocFile!.path : filePath;
    this.activeDocUpdatedAt = null;
    this.activeDocHighlightRange =
      lineStart !== undefined ? { start: lineStart, end: lineEnd } : null;
    this.openContextDrawer('docs');
    await this.loadActiveDoc(chatId, filePath, false);
  }

  closeActiveDoc() {
    this.docLoadSeq++;
    this.activeDocPath = null;
    this.activeDocFile = null;
    this.activeDocLoading = false;
    this.activeDocError = null;
    this.activeDocHighlightRange = null;
    this.activeDocUpdatedAt = null;
    this.saveCurrentDrawerState();
  }

  async reloadActiveDoc() {
    const chatId = this.activeChatId;
    if (!chatId || !this.activeDocPath) return;
    await this.loadActiveDoc(chatId, this.activeDocPath, false);
  }

  private syncMarkdownFileCommentCounts() {
    this.chatMarkdownFiles = this.chatMarkdownFiles.map((file) => {
      const keys = docFileKeys(file);
      const own = this.docComments.filter((c) => keys.includes(c.file_path));
      return {
        ...file,
        total_comment_count: own.length,
        open_comment_count: own.filter((c) => c.status === 'open').length
      };
    });
  }

  private mergeDocComments(updated: DocComment[]) {
    const byId = new Map(updated.map((c) => [c.id, c]));
    this.docComments = this.docComments.map((c) => byId.get(c.id) ?? c);
    this.syncMarkdownFileCommentCounts();
  }

  async addDocComment(input: CreateDocCommentInput): Promise<DocComment | null> {
    const chatId = this.activeChatId;
    if (!chatId) return null;
    try {
      const created = await api.createDocComment(chatId, input);
      if (this.activeChatId === chatId) {
        this.docComments = [...this.docComments, created];
        this.syncMarkdownFileCommentCounts();
      }
      return created;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to add comment');
      return null;
    }
  }

  async updateDocComment(
    commentId: string,
    input: UpdateDocCommentInput
  ): Promise<DocComment | null> {
    try {
      const updated = await api.updateDocComment(commentId, input);
      this.mergeDocComments([updated]);
      return updated;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update comment');
      return null;
    }
  }

  async deleteDocComment(commentId: string): Promise<boolean> {
    try {
      await api.deleteDocComment(commentId);
      this.docComments = this.docComments.filter((c) => c.id !== commentId);
      this.syncMarkdownFileCommentCounts();
      return true;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete comment');
      return false;
    }
  }

  private openCommentsForActiveDoc(comments?: DocComment[]): DocComment[] {
    return comments ?? this.activeDocComments.filter((c) => c.status === 'open');
  }

  /** Comments only become `sent` once the backend has accepted the user message carrying them. */
  private async markDocCommentsSentFor(
    chatId: string,
    items: AttachedContextItem[],
    messageId: string
  ) {
    const commentIds = extractDocCommentIds(items);
    if (commentIds.length === 0) return;
    try {
      const marked = await api.markDocCommentsSent(chatId, commentIds, messageId);
      if (this.activeChatId === chatId) this.mergeDocComments(marked);
    } catch (e: any) {
      this.showToast(e?.message || 'Sent, but failed to mark comments as sent');
    }
  }

  async sendDocCommentsToChat(comments?: DocComment[], customPrompt?: string): Promise<boolean> {
    const chatId = this.activeChatId;
    const file = this.activeDocFile;
    if (!chatId || !file) return false;
    const targets = this.openCommentsForActiveDoc(comments);
    if (targets.length === 0) return false;

    const contextItem = buildDocCommentsContextItem(file.path, file.display_path, targets);
    const prompt = customPrompt?.trim() || buildDocRefinementPrompt(file.display_path, targets);
    const sent = await this.sendMessage(prompt, [], [contextItem]);
    if (!sent) return false;
    // This send supersedes any chip previously staged for the file in this chat.
    const existing = this.getPendingContextItems(chatId).filter(
      (c) => c.kind === 'doc_comments' && c.ref_id === file.path
    );
    if (existing.length > 0) {
      this.pendingContextItemsByChat = removeChatContextItemsByIds(
        this.pendingContextItemsByChat,
        chatId,
        new Set(existing.map((c) => c.id))
      );
    }
    return true;
  }

  stageDocCommentsInComposer(comments?: DocComment[]): boolean {
    const chatId = this.activeChatId;
    const file = this.activeDocFile;
    if (!chatId || !file) return false;
    const targets = this.openCommentsForActiveDoc(comments);
    if (targets.length === 0) return false;

    const contextItem = buildDocCommentsContextItem(file.path, file.display_path, targets);
    // Re-staging replaces the earlier chip so newly added comments are included.
    this.pendingContextItemsByChat = upsertChatContextItem(
      this.pendingContextItemsByChat,
      chatId,
      contextItem,
      (c) => c.id === contextItem.id || (c.kind === contextItem.kind && c.ref_id === contextItem.ref_id)
    );

    const prompt = buildDocRefinementPrompt(file.display_path, targets);
    const text = upsertDocRefinementPrompt(loadComposerDraft(chatId), file.display_path, prompt);
    saveComposerDraft(chatId, text);
    this.composerPrefill = { text, version: ++this.composerPrefillSeq };
    this.showToast(`Attached ${contextItem.title}`);
    this.focusMainComposer();
    return true;
  }

  /** Drop all guide state for the previous chat so in-flight work can't leak into the next one. */
  private resetChangeGuideState() {
    this.guideLoadSeq++;
    this.guideGenerateSeq++;
    if (this.guideRefreshTimer) clearTimeout(this.guideRefreshTimer);
    this.guideRefreshTimer = null;
    this.activeChangeGuide = null;
    this.changeGuideRefreshError = null;
    this.loadingChangeGuide = false;
    this.generatingChangeGuide = false;
    this.diffFocusPath = null;
  }

  async refreshActiveGuide(scope?: ChangeGuideScope) {
    if (scope) this.changeGuideScope = scope;
    const chatId = this.activeChatId;
    if (!chatId) {
      this.activeChangeGuide = null;
      this.changeGuideRefreshError = null;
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
      this.changeGuideRefreshError = null;
    } catch (e: any) {
      if (seq === this.guideLoadSeq && this.activeChatId === chatId) {
        const msg = e?.message || 'Failed to load change guide';
        if (this.activeChangeGuide?.available) {
          this.changeGuideRefreshError = msg;
        } else {
          this.changeGuideRefreshError = null;
          this.activeChangeGuide = this.failedGuide(requestedScope, msg);
        }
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
      this.changeGuideRefreshError = null;
      if (guide.source !== 'ai') {
        this.showErrorToast(guide.error || 'AI guide unavailable — showing instant guide');
      }
    } catch (e: any) {
      if (seq === this.guideGenerateSeq && this.activeChatId === chatId) {
        this.showErrorToast(e?.message || 'Failed to generate AI guide');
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
      this.showErrorToast(e?.message || 'Failed to save reviewed state');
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
    this.handoffError = null;
    try {
      const res = await api.createHandoff(sourceId, req);
      this.upsertChat(res.chat);
      this.handoffModalOpen = false;
      this.handoffError = null;
      await this.selectChat(res.chat.id);
      this.showToast(`Handed off to ${res.chat.agent_id}`, { variant: 'success' });
      if (autoSend && res.initial_prompt.trim()) {
        void this.sendMessage(res.initial_prompt);
      }
      return res;
    } catch (e: any) {
      const msg = e?.message || 'Failed to create handoff thread';
      this.handoffError = msg;
      throw e;
    }
  }

  openInBrowser(url: string, label?: string) {
    this.browserUrl = url;
    this.browserLabel = label ?? '';
    this.browserNavSeq += 1;
    this.openContextDrawer('browser');
  }

  openContextDrawer(tab?: ContextDrawerTab) {
    if (tab) this.contextDrawerTab = tab;
    this.contextDrawerOpen = true;
    this.persistUiState();
    if (this.contextDrawerTab === 'diff') {
      void this.refreshActiveDiff();
    }
    if (this.contextDrawerTab === 'docs' || this.contextDrawerTab === 'browser') {
      void this.refreshChatMarkdownFiles();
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
      if (this.contextDrawerTab === 'docs' || this.contextDrawerTab === 'browser') {
        void this.refreshChatMarkdownFiles();
      }
      return;
    }
    if (tab && this.contextDrawerOpen && this.contextDrawerTab !== tab) {
      this.contextDrawerTab = tab;
      this.persistUiState();
      if (tab === 'diff') void this.refreshActiveDiff();
      if (tab === 'docs' || tab === 'browser') void this.refreshChatMarkdownFiles();
      return;
    }
    this.contextDrawerOpen = !this.contextDrawerOpen;
    if (this.contextDrawerOpen) {
      this.contextDrawerTab = tab ?? 'home';
      if (this.contextDrawerTab === 'diff') void this.refreshActiveDiff();
      if (this.contextDrawerTab === 'docs' || this.contextDrawerTab === 'browser') {
        void this.refreshChatMarkdownFiles();
      }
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
        if (patch.linear_api_key !== undefined) {
          this.linearIssuesLoadedAt = 0;
          this.linearIssuesError = null;
          this.linearSearchCache.clear();
          if (!patch.linear_api_key.trim()) {
            this.linearIssues = [];
          }
        }
        await this.refreshExternalStatus();
      }
    } catch (e: any) {
      this.showErrorToast(e?.message || 'Failed to save settings');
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

  async refreshLinearIssues(opts?: { force?: boolean }) {
    const force = Boolean(opts?.force);
    const STALE_MS = 60_000;
    if (force) {
      this.linearSearchCache.clear();
    }
    if (
      !force &&
      this.linearIssuesLoadedAt > 0 &&
      !this.linearIssuesError &&
      Date.now() - this.linearIssuesLoadedAt < STALE_MS
    ) {
      return;
    }
    if (this.externalStatus && !this.externalStatus.linear.configured) {
      this.linearIssues = [];
      this.linearIssuesError = null;
      this.linearIssuesLoading = false;
      return;
    }
    const seq = ++this.linearIssuesFetchSeq;
    this.linearIssuesLoading = true;
    this.linearIssuesError = null;
    try {
      const res = await api.listLinearIssues();
      if (seq !== this.linearIssuesFetchSeq) return;
      this.linearIssues = res.issues ?? [];
      this.linearIssuesLoadedAt = Date.now();
    } catch (e: any) {
      if (seq !== this.linearIssuesFetchSeq) return;
      this.linearIssuesError = e?.message || 'Failed to load Linear issues';
    } finally {
      if (seq === this.linearIssuesFetchSeq) {
        this.linearIssuesLoading = false;
      }
    }
  }

  getCachedLinearSearch(query: string): LinearIssue[] | null {
    const key = query.trim().toLowerCase();
    if (!key) return null;
    const entry = this.linearSearchCache.get(key);
    if (!entry) return null;
    if (Date.now() - entry.loadedAt >= 60_000) {
      this.linearSearchCache.delete(key);
      return null;
    }
    return entry.issues;
  }

  async searchLinearIssues(
    query: string,
    opts?: { force?: boolean }
  ): Promise<{ issues: LinearIssue[]; error: string | null }> {
    const trimmed = query.trim();
    const key = trimmed.toLowerCase();
    if (!key) {
      return { issues: this.linearIssues, error: this.linearIssuesError };
    }
    if (this.externalStatus && !this.externalStatus.linear.configured) {
      return { issues: [], error: null };
    }
    if (!opts?.force) {
      const cached = this.getCachedLinearSearch(key);
      if (cached) return { issues: cached, error: null };
    }
    try {
      const res = await api.listLinearIssues({ q: trimmed });
      const issues = res.issues ?? [];
      this.linearSearchCache.set(key, { issues, loadedAt: Date.now() });
      if (this.linearSearchCache.size > 40) {
        const oldestKey = this.linearSearchCache.keys().next().value;
        if (oldestKey !== undefined) this.linearSearchCache.delete(oldestKey);
      }
      return { issues, error: null };
    } catch (e: any) {
      return { issues: [], error: e?.message || 'Failed to search Linear issues' };
    }
  }

  cacheLinearIssue(issue: LinearIssue) {
    const code = (issue.identifier || issue.id || '').toLowerCase();
    if (!code) return;
    const idx = this.linearIssues.findIndex(
      (existing) => (existing.identifier || existing.id || '').toLowerCase() === code
    );
    if (idx >= 0) {
      this.linearIssues = [
        ...this.linearIssues.slice(0, idx),
        issue,
        ...this.linearIssues.slice(idx + 1)
      ];
    } else {
      this.linearIssues = [issue, ...this.linearIssues];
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
    this.usageError = null;
    try {
      const res = await api.getAntigravityUsage(refresh);
      this.antigravityUsage = res;
      this.usageError = res.error ?? null;
    } catch (e: any) {
      this.usageError = e?.message || 'Failed to load usage';
    } finally {
      this.antigravityUsageLoading = false;
    }
  }

  async refreshClaudeUsage(refresh = false) {
    if (this.claudeUsageLoading && !refresh) return;
    this.claudeUsageLoading = true;
    this.claudeUsageError = null;
    try {
      const res = await api.getClaudeUsage(refresh);
      this.claudeUsage = res;
      this.claudeUsageError = res.error ?? null;
    } catch (e: any) {
      this.claudeUsageError = e?.message || 'Failed to load Claude usage';
    } finally {
      this.claudeUsageLoading = false;
    }
  }

  async refreshAllUsage(refresh = false) {
    await Promise.all([
      this.refreshAntigravityUsage(refresh),
      this.refreshClaudeUsage(refresh)
    ]);
  }

  private enqueueMessage(
    chatId: string,
    payload: {
      content: string;
      attachments: Attachment[];
      contextItems: AttachedContextItem[];
      model: string;
      agentId: string;
    }
  ) {
    this.nextQueueSeq += 1;
    const queued: QueuedMessage = {
      id: `q-${Date.now()}-${this.nextQueueSeq}`,
      chatId,
      content: payload.content,
      attachments: [...payload.attachments],
      contextItems: [...payload.contextItems],
      model: payload.model,
      agentId: payload.agentId,
      createdAt: Date.now()
    };
    this.queuedMessagesByChat = enqueueChatMessage(this.queuedMessagesByChat, queued);
  }

  // --- #1 Inline send & agent failures ---------------------------------------

  private sendFailureKey(chatId: string | null | undefined): string {
    return getComposerDraftKey(chatId === undefined ? this.activeChatId : chatId);
  }

  /** Defaults to the active chat (or the new-chat draft when no chat is active). */
  getSendFailure(chatId?: string | null): SendFailure | null {
    return this.sendFailures[this.sendFailureKey(chatId)] ?? null;
  }

  clearSendFailure(chatId?: string | null) {
    const key = this.sendFailureKey(chatId);
    if (!(key in this.sendFailures)) return;
    const next = { ...this.sendFailures };
    delete next[key];
    this.sendFailures = next;
  }

  /** Main-chat panes render failures inline; anything else (side chats, background chats, Team view) still gets a toast. */
  private isChatPaneVisible(chatKey: string): boolean {
    if (this.workspaceView !== 'chat') return false;
    return chatKey === getComposerDraftKey(this.activeChatId) || chatKey === this.splitChatId;
  }

  private recordSendFailure(failure: Omit<SendFailure, 'id' | 'timestamp'>) {
    const entry: SendFailure = {
      ...failure,
      id: `sf-${Date.now()}-${++this.sendFailureSeq}`,
      timestamp: new Date().toISOString()
    };
    this.sendFailures = { ...this.sendFailures, [failure.chatId]: entry };
    if (!this.isChatPaneVisible(failure.chatId)) {
      const title = this.chats.find((c) => c.id === failure.chatId)?.title;
      this.showErrorToast(title ? `${title}: ${failure.reason}` : failure.reason);
    }
  }

  /** Clears the failure and retries: regenerates when the prompt was persisted, otherwise resends it. */
  async retrySendFailure(chatId?: string | null): Promise<string | null> {
    const failure = this.getSendFailure(chatId);
    if (!failure) return null;
    if (failure.chatId === NEW_CHAT_DRAFT_KEY) {
      this.clearSendFailure(NEW_CHAT_DRAFT_KEY);
      if (this.activeChatId !== null) this.newChat();
      return this.sendMessage(failure.prompt, failure.attachments ?? [], failure.contextItems);
    }
    if (this.isChatStreaming(failure.chatId)) return null;
    this.clearSendFailure(failure.chatId);
    // Agent failures always have a persisted prompt server-side, even when this client never loaded it
    // (background chat:error), so regenerate rather than resend.
    if (failure.kind === 'agent') {
      return (await this.regenerateChat(failure.chatId)) ? failure.chatId : null;
    }
    return this.sendMessageToChat(
      failure.chatId,
      failure.prompt,
      failure.attachments ?? [],
      failure.contextItems ?? []
    );
  }

  // --- #13 Background tasks & OS notifications -------------------------------

  private bindElectronListeners() {
    if (this.electronListenersBound || typeof window === 'undefined') return;
    const bridge = window.clankers;
    if (!bridge) return;
    this.electronListenersBound = true;
    bridge.onNotificationOpenChat?.((payload) => {
      if (payload?.chatId) void this.openChatFromNotification(payload.chatId);
    });
    bridge.onQuickEntrySubmit?.((payload) => {
      void this.submitQuickEntry(payload);
    });
  }

  private notifyOs(chatId: string, body: string) {
    if (typeof window === 'undefined') return;
    if (!window.clankers?.notify) return;
    const chat = this.chats.find((c) => c.id === chatId);
    const title = chat?.title && chat.title !== 'New Chat' ? chat.title : 'Roger';
    // Best-effort: the main process decides whether to show it (skips when Roger is focused).
    void window.clankers.notify({ title, body, chatId }).catch(() => {});
  }

  private notifyChatFinished(chatId: string, reply?: string | null) {
    const chat = this.chats.find((c) => c.id === chatId);
    if (chat?.parent_chat_id) return;
    const preview = (reply ?? '').replace(/\s+/g, ' ').trim();
    this.notifyOs(chatId, preview ? preview.slice(0, 140) : 'Finished');
  }

  private notifyChatNeedsInput(chatId: string, detail?: string | null) {
    const text = (detail ?? '').trim();
    this.notifyOs(chatId, text ? `Needs your input: ${text.slice(0, 120)}` : 'Needs your input');
  }

  async openChatFromNotification(chatId: string) {
    if (!this.ready && this.initPromise) await this.initPromise;
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) {
      this.showErrorToast('That chat is no longer available');
      return;
    }
    this.settingsOpen = false;
    if (chat.parent_chat_id) {
      await this.openSideChat(chatId);
      return;
    }
    await this.selectChat(chatId);
  }

  /** Quick-entry window submit (forwarded by the Electron main process). */
  async submitQuickEntry(payload: { text: string; target: 'current' | 'new' }): Promise<string | null> {
    const text = (payload?.text ?? '').trim();
    if (!text) return null;
    if (!this.ready && this.initPromise) await this.initPromise;
    if (payload.target === 'new' || !this.activeChatId) {
      this.newChat();
    }
    this.workspaceView = 'chat';
    return this.sendMessage(text, [], []);
  }

  // --- #14 Transcript detail modes -------------------------------------------

  setTranscriptDetailMode(mode: TranscriptDetailMode) {
    this.transcriptDetailMode = mode;
    saveTranscriptDetailMode(mode);
  }

  cycleTranscriptDetailMode(): TranscriptDetailMode {
    const next = nextTranscriptDetailMode(this.transcriptDetailMode);
    this.setTranscriptDetailMode(next);
    return next;
  }

  // --- #15 Discoverable side chats -------------------------------------------

  /** Opens the side-chat drawer for the active (or given) chat with no quoted passage. */
  async startEmptySideChat(chatId?: string): Promise<boolean> {
    const targetId = chatId ?? this.activeChatId;
    if (!targetId) return false;
    const target = this.chats.find((c) => c.id === targetId);
    // Side chats don't nest: starting one from a side chat branches its parent.
    const parentId = target?.parent_chat_id ?? targetId;
    if (parentId !== this.activeChatId) {
      await this.selectChat(parentId);
      if (this.activeChatId !== parentId) return false;
    }
    this.resetPendingSideChatComposerState(parentId);
    this.activeSideChatId = null;
    this.sideChatMessages = [];
    this.pendingSideChat = {
      parentChatId: parentId,
      quotedText: '',
      sourceMessageId: null,
      questionTarget: null
    };
    this.contextDrawerTab = 'sidechat';
    this.contextDrawerOpen = true;
    this.persistUiState();
    return true;
  }

  // --- #16 Tiered approvals --------------------------------------------------

  private projectForChat(chatId: string | null | undefined): { projectId: string; projectName: string } {
    const chat = chatId ? this.chats.find((c) => c.id === chatId) : undefined;
    const projectId = chat?.project_id ?? '';
    const projectName = projectId ? (this.projects.find((p) => p.id === projectId)?.name ?? '') : '';
    return { projectId, projectName };
  }

  /** Session rules win over persisted ones so a revoke of the 'always' rule is immediately honest. */
  findApprovalRuleFor(request: PermissionRequestEvent): SavedApprovalRule | null {
    const { projectId } = this.projectForChat(request.chat_id);
    return (
      findMatchingApprovalRule(request, projectId, this.sessionApprovals) ??
      findMatchingApprovalRule(request, projectId, this.savedApprovals)
    );
  }

  recordApprovalRule(
    request: PermissionRequestEvent,
    scope: ApprovalScope,
    overrides: { toolKey?: string; label?: string } = {}
  ): SavedApprovalRule {
    const { projectId, projectName } = this.projectForChat(request.chat_id);
    // 'always' rules are keyed by project; project-less chats fall back to the session tier.
    const effectiveScope: ApprovalScope = scope === 'always' && !projectId ? 'session' : scope;
    const rule = createApprovalRule({
      projectId,
      projectName,
      toolKey: overrides.toolKey ?? buildApprovalToolKey(request),
      label: overrides.label ?? (request.title.trim() || request.kind),
      scope: effectiveScope
    });
    if (effectiveScope === 'always') {
      this.savedApprovals = upsertApprovalRule(this.savedApprovals, rule);
      saveSavedApprovals(this.savedApprovals);
    } else {
      this.sessionApprovals = upsertApprovalRule(this.sessionApprovals, rule);
    }
    return rule;
  }

  revokeSavedApproval(ruleId: string) {
    if (this.savedApprovals.some((r) => r.id === ruleId)) {
      this.savedApprovals = this.savedApprovals.filter((r) => r.id !== ruleId);
      saveSavedApprovals(this.savedApprovals);
    }
    this.sessionApprovals = this.sessionApprovals.filter((r) => r.id !== ruleId);
  }

  clearSavedApprovalsForProject(projectId: string) {
    this.savedApprovals = this.savedApprovals.filter((r) => r.projectId !== projectId);
    saveSavedApprovals(this.savedApprovals);
    this.sessionApprovals = this.sessionApprovals.filter((r) => r.projectId !== projectId);
  }

  /**
   * Answers a permission request by tier. 'session'/'always' record a rule and answer with an
   * allow-once option (see pickRuleApprovalOption for why).
   */
  async respondPermissionWithTier(
    request: PermissionRequestEvent,
    tier: PermissionOptionTier,
    option?: PermissionOption
  ) {
    if (tier === 'deny') {
      if (option) {
        await this.respondPermission(request.id, 'selected', option.option_id);
      } else {
        await this.respondPermission(request.id, 'cancelled');
      }
      return;
    }
    const chosen = tier === 'once' && option ? option : pickRuleApprovalOption(request.options);
    if (!chosen) {
      this.showErrorToast('This request has no allow option');
      return;
    }
    if (tier === 'session' || tier === 'always') {
      this.recordApprovalRule(request, tier);
    }
    await this.respondPermission(request.id, 'selected', chosen.option_id);
  }

  /** Returns true when a session/always rule answered the request, so it never reaches the UI. */
  private autoApproveFromRule(request: PermissionRequestEvent): boolean {
    if (this.autoApprovingPermissionIds.has(request.id)) return true;
    if (!this.findApprovalRuleFor(request)) return false;
    const option = pickRuleApprovalOption(request.options);
    if (!option) return false;
    this.autoApprovingPermissionIds.add(request.id);
    void api
      .respondPermission(request.id, { outcome: 'selected', option_id: option.option_id })
      .finally(() => this.autoApprovingPermissionIds.delete(request.id))
      .catch(() => {
        // Surface the request for a manual answer rather than leaving the agent hanging.
        if (!this.pendingPermissions.some((p) => p.id === request.id)) {
          this.pendingPermissions = [...this.pendingPermissions, request];
        }
      });
    return true;
  }

  // --- #17 Per-turn diff filter ----------------------------------------------

  async openDiffForTurn(chatId: string, messageId: string, files: string[], label?: string) {
    if (chatId !== this.activeChatId) {
      await this.selectChat(chatId);
      if (this.activeChatId !== chatId) return;
    }
    this.diffTurnFilter = {
      chatId,
      messageId,
      files: [...new Set(files.filter(Boolean))],
      label
    };
    this.changesView = 'diff';
    this.contextDrawerTab = 'diff';
    this.contextDrawerOpen = true;
    this.persistUiState();
  }

  async openChangeGuide(chatId: string) {
    if (chatId !== this.activeChatId) {
      await this.selectChat(chatId);
      if (this.activeChatId !== chatId) return;
    }
    this.diffTurnFilter = null;
    this.diffFocusPath = null;
    this.changesView = 'guide';
    this.changesViewRequestedChatId = chatId;
    this.contextDrawerTab = 'diff';
    this.contextDrawerOpen = true;
    this.persistUiState();
    void this.refreshActiveGuide();
  }

  clearDiffTurnFilter() {
    this.diffTurnFilter = null;
  }

  // --- #18 Split view --------------------------------------------------------

  getChat(chatId: string | null | undefined): Chat | null {
    if (!chatId) return null;
    return this.chats.find((c) => c.id === chatId) ?? null;
  }

  getChatMessages(chatId: string | null | undefined): ChatMessage[] {
    if (!chatId) return [];
    if (chatId === this.activeChatId) return this.messages;
    if (chatId === this.activeSideChatId) return this.sideChatMessages;
    return this.splitMessages[chatId] ?? [];
  }

  getChatStream(chatId: string | null | undefined): ChatStreamState | null {
    return chatId ? (this.activeStreams[chatId] ?? null) : null;
  }

  getChatPermissions(chatId: string | null | undefined): PermissionRequestEvent[] {
    return chatId ? this.pendingPermissions.filter((p) => p.chat_id === chatId) : [];
  }

  getChatApprovals(chatId: string | null | undefined): ApprovalRequestRecord[] {
    return chatId ? this.pendingApprovals.filter((a) => a.chat_id === chatId) : [];
  }

  private patchSplitMessages(chatId: string, update: (list: ChatMessage[]) => ChatMessage[]) {
    if (chatId !== this.splitChatId || chatId === this.activeChatId) return;
    const current = this.splitMessages[chatId];
    if (!current) return;
    this.splitMessages = { ...this.splitMessages, [chatId]: update(current) };
  }

  /** Called by selectChat when the split chat becomes active: the old active chat moves beside it. */
  private swapActiveIntoSplit(chatId: string): ChatMessage[] {
    const cached = this.splitMessages[chatId] ?? [];
    const previousId = this.activeChatId;
    this.splitLoadSeq += 1;
    this.splitMessagesLoading = false;
    if (previousId) {
      this.splitChatId = previousId;
      this.splitMessages = { [previousId]: this.messages };
    } else {
      this.splitChatId = null;
      this.splitMessages = {};
    }
    return cached;
  }

  /** Loads messages for any chat without changing activeChatId. */
  async loadChatMessages(chatId: string): Promise<ChatMessage[]> {
    const loaded = await api.listMessages(chatId);
    if (chatId === this.activeChatId) {
      this.messages = mergeLoadedMessages(loaded, this.messages, chatId);
      return this.messages;
    }
    if (chatId === this.splitChatId) {
      const merged = mergeLoadedMessages(loaded, this.splitMessages[chatId] ?? [], chatId);
      this.splitMessages = { ...this.splitMessages, [chatId]: merged };
      return merged;
    }
    return loaded;
  }

  /** Sends to any chat without changing activeChatId; queues while that chat is streaming. */
  async sendMessageToChat(
    chatId: string,
    content: string,
    attachments: Attachment[] = [],
    contextItems?: AttachedContextItem[]
  ): Promise<string | null> {
    if (chatId === this.activeChatId) {
      return this.sendMessage(content, attachments, contextItems);
    }
    if (!this.ready && this.initPromise) {
      await this.initPromise;
    }
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return null;
    const items = contextItems ?? [...this.getPendingContextItems(chatId)];
    if (!content.trim() && attachments.length === 0 && items.length === 0) return null;
    this.promoteInboxChatOnReply(chatId);
    const sentContextIds = !contextItems ? new Set(items.map((c) => c.id)) : null;
    const model = chat.model || this.activeModel;
    const agentId = chat.agent_id || this.activeAgentId;
    if (this.isChatStreaming(chatId)) {
      this.enqueueMessage(chatId, { content, attachments, contextItems: items, model, agentId });
      if (sentContextIds) {
        this.pendingContextItemsByChat = removeChatContextItemsByIds(
          this.pendingContextItemsByChat,
          chatId,
          sentContextIds
        );
      }
      return chatId;
    }
    if (sentContextIds) {
      this.pendingContextItemsByChat = removeChatContextItemsByIds(
        this.pendingContextItemsByChat,
        chatId,
        sentContextIds
      );
    }
    this.startMessageStream(chatId, { content, model, agentId, attachments, contextItems: items });
    return chatId;
  }

  async openChatBeside(chatId: string): Promise<boolean> {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat || chat.parent_chat_id || chatId === this.activeChatId) return false;
    this.workspaceView = 'chat';
    this.markChatRead(chatId);
    const seq = ++this.splitLoadSeq;
    this.splitChatId = chatId;
    this.splitMessages = { [chatId]: this.splitMessages[chatId] ?? [] };
    this.splitMessagesLoading = true;
    try {
      const loaded = await api.listMessages(chatId);
      if (seq === this.splitLoadSeq && this.splitChatId === chatId) {
        this.splitMessages = {
          [chatId]: mergeLoadedMessages(loaded, this.splitMessages[chatId] ?? [], chatId)
        };
      }
    } catch (e: any) {
      if (seq === this.splitLoadSeq && this.splitChatId === chatId) {
        this.showErrorToast(e?.message || 'Failed to load messages');
      }
    } finally {
      if (seq === this.splitLoadSeq) this.splitMessagesLoading = false;
    }
    return true;
  }

  closeSplitView() {
    this.splitLoadSeq += 1;
    this.splitChatId = null;
    this.splitMessages = {};
    this.splitMessagesLoading = false;
  }

  /** Makes the split chat active and moves the active chat beside it (see swapActiveIntoSplit). */
  async swapSplitChats() {
    const splitId = this.splitChatId;
    if (!splitId) return;
    await this.selectChat(splitId);
  }
}

export const store = new AppStore();
