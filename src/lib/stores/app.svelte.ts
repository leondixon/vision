import { api, initApiBase } from '../api';
import type {
  ActionCardItem,
  ActiveRunSummary,
  AgentTaskItem,
  AntigravityUsageResponse,
  AppSettings,
  Artifact,
  ArtifactKind,
  Attachment,
  Bot,
  BotLesson,
  BotMember,
  CloudComputerStatusResponse,
  CloudTestResponse,
  ComputerFileResponse,
  ComputerStateResponse,
  Connector,
  CreateLessonReq,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  LibraryResponse,
  MacAppStatus,
  Message,
  Project,
  Routine,
  Skill,
  TeachTaskReq,
  Team,
  Thread,
  ThreadDecision,
  ThreadMessage,
  UpdateLessonReq,
  VaultEntry,
  ViewerTab,
  WorkingBot
} from '../types';

export interface CreateBotExtras {
  description?: string;
  system_prompt?: string;
  role?: string;
  provider?: string | null;
  model?: string | null;
  working_dir?: string | null;
  antigravity_model?: string | null;
}

export interface ThreadThinkingBot {
  bot_id: string;
  bot_name: string;
  bot_shape: string;
  bot_color: string;
  bot_provider: string | null;
}

export type WorkspaceViewKind = 'bot' | 'thread' | 'action_cards' | 'all_agents';

interface PersistedUiState {
  activeView?: WorkspaceViewKind;
  activeBotId?: string | null;
  activeThreadId?: string | null;
  inspectorOpen?: boolean;
  inspectorTab?: 'activity' | 'library';
  threadInfoOpen?: boolean;
  viewerWidth?: number;
}

const UI_STATE_STORAGE_KEY = 'clankers:ui-state:v1';
const DRAFTS_STORAGE_KEY = 'clankers:drafts:v1';
const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

function arrayBufferToBase64(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf);
  const chunkSize = 0x8000;
  const chunks: string[] = [];
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, Math.min(i + chunkSize, bytes.length));
    chunks.push(String.fromCharCode(...slice));
  }
  return btoa(chunks.join(''));
}

function loadJsonStorage<T>(key: string, fallback: T): T {
  try {
    if (typeof localStorage === 'undefined') return fallback;
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function saveJsonStorage(key: string, value: unknown): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // ignore storage quota or privacy-mode errors
  }
}

export class AppStore {
  ready = $state(false);
  initError = $state<string | null>(null);

  // Persisted UI state backing fields
  private _activeView = $state<WorkspaceViewKind>('bot');
  private _activeBotId = $state<string | null>(null);
  private _activeThreadId = $state<string | null>(null);
  private _inspectorOpen = $state(false);
  private _inspectorTab = $state<'activity' | 'library'>('activity');
  private _threadInfoOpen = $state(false);
  private _viewerOpen = $state(false);
  private _viewerWidth = $state(560);

  // Full-width Thread Card Focus, Decisions, Agents Chat, Guide & Global Views
  threadSubView = $state<'chat' | 'card_focus' | 'agents_chat' | 'decisions' | 'pr_guide'>('chat');
  cardFocus = $state<{
    kind: 'decision' | 'message';
    id: string;
    threadId: string;
    scope: 'thread' | 'global';
    returnView: 'thread' | 'decisions' | 'action_cards' | 'all_agents';
    navMode: 'actions' | 'all';
  } | null>(null);
  agentsChatFilterBotId = $state<string>('all');
  allAgentsFilterBotId = $state<string | null>(null);
  allAgentsThreadFilter = $state<string>('all');
  prGuideRoot = $state<string | null>(null);
  botSettingsReturnView = $state<'bot' | 'all_agents' | 'thread'>('bot');
  globalActionCards = $state<ActionCardItem[]>([]);
  globalAgentTasks = $state<AgentTaskItem[]>([]);

  // Viewer & Artifacts state
  artifacts = $state<Artifact[]>([]);
  viewerTabs = $state<ViewerTab[]>([]);
  activeViewerTabId = $state<string | null>(null);
  viewerMaximized = $state(false);
  viewerLauncherOpen = $state(false);

  bots = $state<Bot[]>([]);
  messages = $state<Message[]>([]);
  routines = $state<Routine[]>([]);
  skills = $state<Skill[]>([]);
  botConnectors = $state<Connector[]>([]);
  globalConnectors = $state<Connector[]>([]);
  botVault = $state<VaultEntry[]>([]);
  allVault = $state<VaultEntry[]>([]);
  botLessons = $state<BotLesson[]>([]);
  lessonsLoading = $state(false);
  library = $state<LibraryResponse>({ private_files: [], bot_files: [] });

  // Threads, Teams & Integrations state
  threads = $state<Thread[]>([]);
  teams = $state<Team[]>([]);
  projects = $state<Project[]>([]);
  teamModalOpen = $state(false);
  editingTeam = $state<Team | null>(null);
  projectModalOpen = $state(false);
  editingProject = $state<Project | null>(null);
  createThreadPresetTeamId = $state<string | null>(null);
  createThreadPresetProjectId = $state<string | null>(null);
  threadMessages = $state<ThreadMessage[]>([]);
  sideThreads = $state<Thread[]>([]);
  activeSideThreadId = $state<string | null>(null);
  sideThreadMessages = $state<ThreadMessage[]>([]);
  sideThreadReplyTo = $state<ThreadMessage | null>(null);
  sideThreadPendingAttachments = $state<Attachment[]>([]);
  threadDecisions = $state<ThreadDecision[]>([]);
  activeDecisionId = $state<string | null>(null);
  activeDecisionThread = $state<Thread | null>(null);
  decisionMessages = $state<ThreadMessage[]>([]);
  decisionReplyTo = $state<ThreadMessage | null>(null);
  decisionPendingAttachments = $state<Attachment[]>([]);
  postingDecision = $state(false);
  createThreadOpen = $state(false);
  deleteThreadTarget = $state<Thread | null>(null);
  integrationStatus = $state<IntegrationsStatusResponse | null>(null);
  providerModels = $state<IntegrationsModelsResponse | null>(null);
  loadingProviderModels = $state(false);
  antigravityUsage = $state<AntigravityUsageResponse | null>(null);
  antigravityUsageLoading = $state(false);
  private lastAntigravityUsageFetchAt = 0;
  cloudComputerStatus = $state<CloudComputerStatusResponse | null>(null);
  cloudComputerLoading = $state(false);
  cloudComputerBusy = $state(false);
  threadReplyTo = $state<ThreadMessage | null>(null);
  threadPendingAttachments = $state<Attachment[]>([]);
  summarizingThread = $state(false);

  settings = $state<AppSettings>({
    user_name: 'Local User',
    user_email: 'user@clankers.local',
    user_initials: 'LU',
    theme: 'Follow system',
    accent: 'Bot color',
    language: 'Follow system',
    spellcheck: true,
    send_with_cmd_enter: false,
    microphone: 'System default',
    hardware_acceleration: true,
    execution_mode: 'Ask every time',
    route_traffic: true,
    read_texts: false,
    send_texts: false,
    antigravity_cli_path: 'agy',
    antigravity_model: 'flash',
    antigravity_working_dir: '',
    antigravity_permission_mode: 'default',
    cloud_computer_provider: 'none',
    cloud_computer_url: '',
    cloud_computer_token: '',
    cloud_gcp_project: '',
    cloud_gcp_zone: 'us-central1-a',
    cloud_gcp_instance: 'clankers-cloud-vm',
    cloud_gcp_machine_type: 'e2-standard-2',
    cloud_auto_sleep_mins: 30,
    cloud_monthly_budget_usd: 40,
    gemini_api_key: '',
    gemini_teach_model: 'gemini-2.5-pro',
    weekly_usage_pct: 0,
    messages_sent: 0
  });

  // Per-bot and per-thread streaming state (never blocks or gets stuck on chat switch)
  streamingBotIds = $state<Record<string, boolean>>({});
  onboardingBotIds = $state<Record<string, boolean>>({});
  botStreamingTexts = $state<Record<string, string>>({});
  streamingThreadIds = $state<Record<string, boolean>>({});
  threadThinkingBots = $state<Record<string, ThreadThinkingBot | null>>({});
  threadWorkingBots = $state<Record<string, WorkingBot[]>>({});
  threadStreamingTexts = $state<Record<string, string>>({});
  private abortControllers = new Map<string, AbortController>();
  private reconnectTimers = new Map<string, ReturnType<typeof setTimeout>>();

  happyBotId = $state<string | null>(null);
  private happyTimer: ReturnType<typeof setTimeout> | null = null;

  // Highlighted message for jump-to-message from search
  highlightMessageId = $state<string | null>(null);
  private highlightTimer: ReturnType<typeof setTimeout> | null = null;

  // Layout & Drawer / Modal state
  botSettingsOpen = $state(false);
  botSettingsTab = $state<'about' | 'general' | 'knowledge'>('general');

  createBotOpen = $state(false);
  createBotSubmitting = $state(false);
  createThreadSubmitting = $state(false);
  searchOpen = $state(false);
  connectAppsOpen = $state(false);
  settingsOpen = $state(false);
  settingsTab = $state<'general' | 'bots' | 'models' | 'computer' | 'permissions' | 'vault' | 'usage' | 'updates'>('general');
  shortcutsOpen = $state(false);
  voiceOverlayOpen = $state(false);
  deleteTarget = $state<Bot | null>(null);
  lightboxAttachment = $state<Attachment | null>(null);

  // Computer, Teach, Team Bots, Members, Hidden Bots, macOS, Dictation & Polling
  computerModalOpen = $state(false);
  teachTaskOpen = $state(false);
  teamBotsOpen = $state(false);
  botMembers = $state<BotMember[]>([]);
  computerState = $state<ComputerStateResponse | null>(null);
  hiddenBots = $state<Bot[]>([]);
  macAppStatus = $state<MacAppStatus[]>([]);
  dictationTriggerCount = $state(0);
  pendingApprovalsCount = $state(0);
  lastPollTime = $state<string>(new Date().toISOString());

  // Composer state
  replyTo = $state<Message | null>(null);
  pendingAttachments = $state<Attachment[]>([]);
  unreadBannerCount = $state(0);

  // Drafts map (persisted in localStorage)
  drafts = $state<Record<string, string>>({});

  // Toast
  toastText = $state<string | null>(null);
  private toastTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    this.drafts = loadJsonStorage<Record<string, string>>(DRAFTS_STORAGE_KEY, {});
    const savedUi = loadJsonStorage<PersistedUiState>(UI_STATE_STORAGE_KEY, {});
    if (savedUi.inspectorOpen !== undefined) this._inspectorOpen = !!savedUi.inspectorOpen;
    if (savedUi.inspectorTab === 'activity' || savedUi.inspectorTab === 'library') {
      this._inspectorTab = savedUi.inspectorTab;
    }
    if (savedUi.threadInfoOpen !== undefined) this._threadInfoOpen = !!savedUi.threadInfoOpen;
    if (
      typeof savedUi.viewerWidth === 'number' &&
      Number.isFinite(savedUi.viewerWidth) &&
      savedUi.viewerWidth >= 340
    ) {
      this._viewerWidth = Math.round(savedUi.viewerWidth);
    } else if (typeof window !== 'undefined') {
      this._viewerWidth = Math.round(Math.min(760, Math.max(420, window.innerWidth * 0.46)));
    }
  }

  private persistUiState() {
    saveJsonStorage(UI_STATE_STORAGE_KEY, {
      activeView: this._activeView,
      activeBotId: this._activeBotId,
      activeThreadId: this._activeThreadId,
      inspectorOpen: this._inspectorOpen,
      inspectorTab: this._inspectorTab,
      threadInfoOpen: this._threadInfoOpen,
      viewerWidth: this._viewerWidth
    } satisfies PersistedUiState);
  }

  // Persisted UI state getters/setters
  get activeView(): WorkspaceViewKind {
    return this._activeView;
  }
  set activeView(val: WorkspaceViewKind) {
    this._activeView = val;
    this.persistUiState();
  }

  openGlobalActionCards = $derived.by(() =>
    this.globalActionCards.filter((c) => c.kind === 'decision' && !c.resolved)
  );

  isAnyBotWorking = $derived.by(
    () =>
      Object.values(this.streamingBotIds).some(Boolean) ||
      Object.values(this.streamingThreadIds).some(Boolean) ||
      Object.values(this.threadWorkingBots).some((arr) => (arr?.length ?? 0) > 0) ||
      Object.values(this.threadThinkingBots).some(Boolean)
  );

  get activeBotId(): string | null {
    return this._activeBotId;
  }
  set activeBotId(val: string | null) {
    this._activeBotId = val;
    this.persistUiState();
  }

  get activeThreadId(): string | null {
    return this._activeThreadId;
  }
  set activeThreadId(val: string | null) {
    this._activeThreadId = val;
    this.persistUiState();
  }

  get inspectorOpen(): boolean {
    return this._inspectorOpen;
  }
  set inspectorOpen(val: boolean) {
    this._inspectorOpen = val;
    if (val) {
      this._viewerOpen = false;
      this.viewerMaximized = false;
    }
    this.persistUiState();
  }

  get inspectorTab(): 'activity' | 'library' {
    return this._inspectorTab;
  }
  set inspectorTab(val: 'activity' | 'library') {
    this._inspectorTab = val;
    this.persistUiState();
  }

  get threadInfoOpen(): boolean {
    return this._threadInfoOpen;
  }
  set threadInfoOpen(val: boolean) {
    this._threadInfoOpen = val;
    if (val) {
      this._viewerOpen = false;
      this.viewerMaximized = false;
      this.activeSideThreadId = null;
      this.sideThreadReplyTo = null;
      this.sideThreadPendingAttachments = [];
      this.activeDecisionId = null;
      this.activeDecisionThread = null;
      this.decisionMessages = [];
      this.decisionReplyTo = null;
      this.decisionPendingAttachments = [];
    }
    this.persistUiState();
  }

  get viewerOpen(): boolean {
    return this._viewerOpen;
  }
  set viewerOpen(val: boolean) {
    this._viewerOpen = val;
    if (val) {
      this._inspectorOpen = false;
      this._threadInfoOpen = false;
      this.activeSideThreadId = null;
      this.sideThreadReplyTo = null;
      this.sideThreadPendingAttachments = [];
      this.activeDecisionId = null;
      this.activeDecisionThread = null;
      this.decisionMessages = [];
      this.decisionReplyTo = null;
      this.decisionPendingAttachments = [];
      this.persistUiState();
    } else {
      this.viewerMaximized = false;
      this.viewerLauncherOpen = false;
    }
  }

  get viewerWidth(): number {
    return this._viewerWidth;
  }
  set viewerWidth(val: number) {
    const clamped = Math.round(Math.max(360, Math.min(1200, val)));
    this._viewerWidth = clamped;
    this.persistUiState();
  }

  activeViewerTab = $derived.by(() => {
    if (!this.activeViewerTabId) return null;
    return this.viewerTabs.find((t) => t.id === this.activeViewerTabId) ?? null;
  });

  // Backward-compatible computed streaming getters
  get thinkingBotId(): string | null {
    if (this._activeBotId && this.streamingBotIds[this._activeBotId]) {
      return this._activeBotId;
    }
    return null;
  }

  get onboardingBotId(): string | null {
    if (this._activeBotId && this.onboardingBotIds[this._activeBotId]) {
      return this._activeBotId;
    }
    return Object.keys(this.onboardingBotIds).find((id) => this.onboardingBotIds[id]) ?? null;
  }

  get streamingText(): string {
    if (!this._activeBotId) return '';
    return this.botStreamingTexts[this._activeBotId] ?? '';
  }

  get activeThreadThinkingBot(): ThreadThinkingBot | null {
    if (!this._activeThreadId) return null;
    return this.threadThinkingBots[this._activeThreadId] ?? null;
  }

  get activeThreadStreamingText(): string {
    if (!this._activeThreadId) return '';
    return this.threadStreamingTexts[this._activeThreadId] ?? '';
  }

  get activeSideThreadThinkingBot(): ThreadThinkingBot | null {
    if (!this.activeSideThreadId) return null;
    return this.threadThinkingBots[this.activeSideThreadId] ?? null;
  }

  get activeSideThreadStreamingText(): string {
    if (!this.activeSideThreadId) return '';
    return this.threadStreamingTexts[this.activeSideThreadId] ?? '';
  }

  get activeDecisionThinkingBot(): ThreadThinkingBot | null {
    if (!this.activeDecisionThread) return null;
    return this.threadThinkingBots[this.activeDecisionThread.id] ?? null;
  }

  get activeDecisionStreamingText(): string {
    if (!this.activeDecisionThread) return '';
    return this.threadStreamingTexts[this.activeDecisionThread.id] ?? '';
  }

  get activeThreadWorkingBots(): WorkingBot[] {
    if (!this._activeThreadId) return [];
    return this.getThreadWorkingBots(this._activeThreadId);
  }

  getThreadWorkingBots(threadId: string): WorkingBot[] {
    const list = this.threadWorkingBots[threadId];
    if (list && list.length > 0) return list;
    const tb = this.threadThinkingBots[threadId];
    if (tb) {
      return [
        {
          id: tb.bot_id,
          bot_id: tb.bot_id,
          name: tb.bot_name,
          shape: tb.bot_shape,
          color: tb.bot_color,
          provider: tb.bot_provider,
          status: 'working',
          activity: null
        }
      ];
    }
    return [];
  }

  isBotWorking(botId: string): boolean {
    if (this.streamingBotIds[botId]) return true;
    for (const bots of Object.values(this.threadWorkingBots)) {
      if (bots?.some((b) => b.bot_id === botId)) return true;
    }
    for (const tb of Object.values(this.threadThinkingBots)) {
      if (tb?.bot_id === botId) return true;
    }
    return false;
  }

  getBotWorkingContext(
    botId: string
  ): { label: string; threadId?: string; activity?: string | null } | null {
    if (this.streamingBotIds[botId]) {
      return { label: 'Working…', activity: null };
    }
    for (const [threadId, bots] of Object.entries(this.threadWorkingBots)) {
      const match = bots?.find((b) => b.bot_id === botId);
      if (match) {
        const t =
          this.threads.find((th) => th.id === threadId) ??
          this.sideThreads.find((th) => th.id === threadId);
        return {
          label: t ? `Working in #${t.slug}` : 'Working…',
          threadId,
          activity: match.activity ?? null
        };
      }
    }
    for (const [threadId, tb] of Object.entries(this.threadThinkingBots)) {
      if (tb?.bot_id === botId) {
        const t =
          this.threads.find((th) => th.id === threadId) ??
          this.sideThreads.find((th) => th.id === threadId);
        return {
          label: t ? `Working in #${t.slug}` : 'Working…',
          threadId,
          activity: null
        };
      }
    }
    return null;
  }

  isBotStreaming(botId: string): boolean {
    return !!this.streamingBotIds[botId];
  }

  isThreadStreaming(threadId: string): boolean {
    return !!this.streamingThreadIds[threadId];
  }

  getDraft(key: string): string {
    return this.drafts[key] ?? '';
  }

  setDraft(key: string, text: string) {
    if (!text) {
      if (key in this.drafts) {
        const next = { ...this.drafts };
        delete next[key];
        this.drafts = next;
        saveJsonStorage(DRAFTS_STORAGE_KEY, this.drafts);
      }
      return;
    }
    if (this.drafts[key] === text) return;
    this.drafts = { ...this.drafts, [key]: text };
    saveJsonStorage(DRAFTS_STORAGE_KEY, this.drafts);
  }

  private upsertById<T extends { id: string }>(list: T[], item: T): T[] {
    const idx = list.findIndex((x) => x.id === item.id);
    if (idx >= 0) {
      return list.map((x) => (x.id === item.id ? item : x));
    }
    return [...list, item];
  }

  private clearReconnectTimer(key: string) {
    const timer = this.reconnectTimers.get(key);
    if (timer) {
      clearTimeout(timer);
      this.reconnectTimers.delete(key);
    }
  }

  private async refreshViewedScopeMessages(scopeType: 'thread' | 'bot', scopeId: string) {
    try {
      if (scopeType === 'bot') {
        if (this._activeView === 'bot' && this._activeBotId === scopeId) {
          const msgs = await api.listMessages(scopeId);
          if (this._activeView === 'bot' && this._activeBotId === scopeId) {
            this.messages = msgs;
          }
        }
        return;
      }
      if (this._activeView !== 'thread') return;
      if (this._activeThreadId === scopeId) {
        const [msgs, decisions] = await Promise.all([
          api.listThreadMessages(scopeId),
          api.listThreadDecisions(scopeId).catch(() => null)
        ]);
        if (this._activeView === 'thread' && this._activeThreadId === scopeId) {
          this.threadMessages = msgs;
          if (decisions) {
            this.threadDecisions = this.sortDecisions(decisions);
            this.syncThreadDecisionCounts(scopeId, decisions);
          }
        }
      } else if (this.activeSideThreadId === scopeId) {
        const msgs = await api.listThreadMessages(scopeId);
        if (this._activeView === 'thread' && this.activeSideThreadId === scopeId) {
          this.sideThreadMessages = msgs;
        }
      } else if (this.activeDecisionThread?.id === scopeId) {
        const msgs = await api.listThreadMessages(scopeId);
        if (this._activeView === 'thread' && this.activeDecisionThread?.id === scopeId) {
          this.decisionMessages = msgs;
        }
      }
    } catch {
      // ignore background refresh failures
    }
  }

  private scheduleRunReconnect(scopeType: 'thread' | 'bot', scopeId: string, attempt = 0) {
    const key = `${scopeType}:${scopeId}`;
    this.clearReconnectTimer(key);
    const delays = [1000, 2000, 2000, 3000, 3000, 5000];
    if (attempt >= delays.length) {
      if (scopeType === 'thread') this.clearThreadStreamState(scopeId);
      else this.clearBotStreamState(scopeId);
      void this.refreshViewedScopeMessages(scopeType, scopeId);
      return;
    }
    const timer = setTimeout(async () => {
      this.reconnectTimers.delete(key);
      try {
        const runs = await api.listActiveRuns();
        await this.syncActiveRuns(runs);
        const stillRunning = runs.some(
          (r) => r.scope_type === scopeType && r.scope_id === scopeId
        );
        if (!stillRunning) {
          await this.refreshViewedScopeMessages(scopeType, scopeId);
        }
      } catch {
        this.scheduleRunReconnect(scopeType, scopeId, attempt + 1);
      }
    }, delays[attempt]);
    this.reconnectTimers.set(key, timer);
  }

  private applyBotStreamEvent(botId: string, ev: any) {
    const isViewing = this._activeBotId === botId;
    const isActivelyViewingBot =
      this._activeView === 'bot' && this._activeBotId === botId && !this.botSettingsOpen;
    if (ev.type === 'user_message' && ev.message) {
      if (isViewing) {
        this.messages = this.upsertById(this.messages, ev.message);
      }
    } else if (ev.type === 'delta') {
      this.botStreamingTexts = {
        ...this.botStreamingTexts,
        [botId]: (this.botStreamingTexts[botId] ?? '') + (ev.text || '')
      };
    } else if (ev.type === 'thread_created' && ev.thread) {
      this.patchThreadInList(ev.thread);
      this.showToast(`Created thread #${ev.thread.slug}`);
    } else if (ev.type === 'artifact_created' && ev.artifact) {
      this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
    } else if (ev.type === 'done') {
      this.clearBotStreamState(botId);
      if (isViewing && ev.message) {
        this.messages = this.upsertById(this.messages, ev.message);
      }
      if (ev.bot) {
        if (isActivelyViewingBot && !document.hidden && ev.bot.unread_count > 0) {
          this.patchBotInList({ ...ev.bot, unread_count: 0 });
          api.updateBot(botId, { unread_count: 0 }).catch(() => {});
        } else {
          this.patchBotInList(ev.bot);
        }
      }
      this.triggerHappyEyes(botId);
      api.getSettings().then((s) => (this.settings = { ...this.settings, ...s })).catch(() => {});
      void this.refreshAntigravityUsage(false);
    } else if (ev.type === 'error') {
      this.clearBotStreamState(botId);
      this.showToast(`Error: ${ev.error}`);
    }
  }

  private applyThreadStreamEvent(threadId: string, ev: any) {
    const isViewingMain = this._activeView === 'thread' && this._activeThreadId === threadId;
    const isViewingSide = this._activeView === 'thread' && this.activeSideThreadId === threadId;
    const isViewingDecision =
      this._activeView === 'thread' && this.activeDecisionThread?.id === threadId;
    const pushMessage = (msg: ThreadMessage) => {
      if (isViewingMain) {
        this.threadMessages = this.upsertById(this.threadMessages, msg);
      }
      if (isViewingSide) {
        this.sideThreadMessages = this.upsertById(this.sideThreadMessages, msg);
      }
      if (isViewingDecision) {
        this.decisionMessages = this.upsertById(this.decisionMessages, msg);
      }
    };

    if (ev.type === 'user_message' && ev.message) {
      pushMessage(ev.message);
      const side = this.sideThreads.find((t) => t.id === threadId);
      if (side) this.syncParentMessageReplyCount(side, 1);
      if (this.activeDecisionThread?.id === threadId && this.activeDecisionId) {
        this.threadDecisions = this.threadDecisions.map((d) =>
          d.id === this.activeDecisionId ? { ...d, message_count: (d.message_count ?? 0) + 1 } : d
        );
      }
    } else if (ev.type === 'system_message' && ev.message) {
      pushMessage(ev.message);
    } else if (ev.type === 'message_updated' && ev.message) {
      this.applyMessageUpdated(ev.message);
    } else if (ev.type === 'decisions_updated' && Array.isArray(ev.decisions)) {
      const targetId = ev.thread_id || this._activeThreadId;
      if (targetId) {
        this.syncThreadDecisionCounts(targetId, ev.decisions);
      }
      if (targetId === this._activeThreadId) {
        this.threadDecisions = this.sortDecisions(ev.decisions);
      }
      void this.refreshGlobalActivity();
    } else if (ev.type === 'participant_added' && ev.thread) {
      this.patchThreadInList(ev.thread);
    } else if (ev.type === 'workflow_updated' && ev.thread) {
      this.patchThreadInList(ev.thread);
    } else if (ev.type === 'artifact_created' && ev.artifact) {
      this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
    } else if (ev.type === 'working_bots_updated' && Array.isArray(ev.bots)) {
      const targetId = ev.thread_id || threadId;
      this.threadWorkingBots = { ...this.threadWorkingBots, [targetId]: ev.bots };
    } else if (ev.type === 'bot_thinking') {
      this.threadThinkingBots = {
        ...this.threadThinkingBots,
        [threadId]: {
          bot_id: ev.bot_id,
          bot_name: ev.bot_name,
          bot_shape: ev.bot_shape,
          bot_color: ev.bot_color,
          bot_provider: ev.bot_provider ?? null
        }
      };
      const existing = this.threadWorkingBots[threadId] ?? [];
      const existingMatch = existing.find((b) => b.bot_id === ev.bot_id || b.id === ev.bot_id);
      const nextBot: WorkingBot = {
        id: ev.bot_id,
        bot_id: ev.bot_id,
        name: ev.bot_name,
        shape: ev.bot_shape,
        color: ev.bot_color,
        provider: ev.bot_provider ?? null,
        status: 'working',
        activity: ev.activity ?? existingMatch?.activity ?? null
      };
      const nextWorking = existingMatch
        ? existing.map((b) => (b.bot_id === ev.bot_id || b.id === ev.bot_id ? nextBot : b))
        : [...existing, nextBot];
      this.threadWorkingBots = {
        ...this.threadWorkingBots,
        [threadId]: nextWorking
      };
      this.threadStreamingTexts = { ...this.threadStreamingTexts, [threadId]: '' };
    } else if (ev.type === 'bot_delta') {
      this.threadStreamingTexts = {
        ...this.threadStreamingTexts,
        [threadId]: (this.threadStreamingTexts[threadId] ?? '') + (ev.text || '')
      };
    } else if (ev.type === 'bot_done') {
      const doneBotId = ev.message?.sender_bot_id;
      const workingList = this.threadWorkingBots[threadId] ?? [];
      if (
        this.threadThinkingBots[threadId]?.bot_id === doneBotId ||
        workingList.length === 0
      ) {
        this.threadThinkingBots = { ...this.threadThinkingBots, [threadId]: null };
      }
      this.threadStreamingTexts = { ...this.threadStreamingTexts, [threadId]: '' };
      if (ev.message) {
        pushMessage(ev.message);
      }
      if (ev.thread) {
        this.patchThreadInList(ev.thread);
        if (this.sideThreads.some((t) => t.id === ev.thread.id)) {
          this.syncParentMessageReplyCount(ev.thread);
        }
      }
      if (this.activeDecisionThread?.id === threadId && this.activeDecisionId) {
        this.threadDecisions = this.threadDecisions.map((d) =>
          d.id === this.activeDecisionId ? { ...d, message_count: (d.message_count ?? 0) + 1 } : d
        );
      }
      if (ev.message?.sender_bot_id) {
        this.triggerHappyEyes(ev.message.sender_bot_id);
      }
    } else if (ev.type === 'parent_outcome_posted') {
      if (ev.thread) {
        this.patchThreadInList(ev.thread);
      }
      if (
        ev.message &&
        this._activeView === 'thread' &&
        this._activeThreadId === ev.message.thread_id
      ) {
        this.threadMessages = this.upsertById(this.threadMessages, ev.message);
      }
      this.showToast('Outcome posted to main thread');
      void this.refreshGlobalActivity();
    } else if (ev.type === 'stream_complete') {
      this.clearThreadStreamState(threadId);
      if (ev.thread) {
        this.patchThreadInList(ev.thread);
        if (this.sideThreads.some((t) => t.id === ev.thread.id)) {
          this.syncParentMessageReplyCount(ev.thread);
        }
      }
      api.getSettings().then((s) => (this.settings = { ...this.settings, ...s })).catch(() => {});
      void this.refreshGlobalActivity();
      void this.refreshAntigravityUsage(false);
    } else if (ev.type === 'error') {
      const errBotId = ev.bot_id as string | undefined;
      const remaining = errBotId
        ? (this.threadWorkingBots[threadId] ?? []).filter(
            (b) => b.bot_id !== errBotId && b.id !== errBotId
          )
        : [];
      if (errBotId && remaining.length > 0) {
        this.threadWorkingBots = { ...this.threadWorkingBots, [threadId]: remaining };
        if (this.threadThinkingBots[threadId]?.bot_id === errBotId) {
          const next = remaining[0];
          this.threadThinkingBots = {
            ...this.threadThinkingBots,
            [threadId]: {
              bot_id: next.bot_id || next.id,
              bot_name: next.name,
              bot_shape: next.shape,
              bot_color: next.color,
              bot_provider: next.provider
            }
          };
        }
      } else {
        this.clearThreadStreamState(threadId);
      }
      this.showToast(`Error: ${ev.error}`);
    }
  }

  async attachThreadRun(threadId: string) {
    const streamKey = `thread:${threadId}`;
    if (this.abortControllers.has(streamKey)) return;
    this.clearReconnectTimer(streamKey);

    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);
    this.streamingThreadIds = { ...this.streamingThreadIds, [threadId]: true };

    let keepForReconnect = false;
    try {
      await api.subscribeSse(
        `/api/threads/${threadId}/run/stream`,
        (ev) => {
          this.applyThreadStreamEvent(threadId, ev);
        },
        controller.signal
      );
      await this.refreshViewedScopeMessages('thread', threadId);
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        keepForReconnect = true;
        this.scheduleRunReconnect('thread', threadId);
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepForReconnect) {
        this.clearThreadStreamState(threadId);
      }
    }
  }

  async attachBotRun(botId: string) {
    const streamKey = `bot:${botId}`;
    if (this.abortControllers.has(streamKey)) return;
    this.clearReconnectTimer(streamKey);

    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);
    this.streamingBotIds = { ...this.streamingBotIds, [botId]: true };

    let keepForReconnect = false;
    try {
      await api.subscribeSse(
        `/api/bots/${botId}/run/stream`,
        (ev) => {
          this.applyBotStreamEvent(botId, ev);
        },
        controller.signal
      );
      await this.refreshViewedScopeMessages('bot', botId);
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        keepForReconnect = true;
        this.scheduleRunReconnect('bot', botId);
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepForReconnect) {
        this.clearBotStreamState(botId);
      }
    }
  }

  async syncActiveRuns(runs?: ActiveRunSummary[]) {
    let activeList = runs;
    if (activeList === undefined) {
      try {
        activeList = await api.listActiveRuns();
      } catch {
        return;
      }
    }

    const seenThreads = new Set<string>();
    const seenBots = new Set<string>();

    for (const run of activeList) {
      if (run.scope_type === 'thread') {
        seenThreads.add(run.scope_id);
        if (!this.streamingThreadIds[run.scope_id]) {
          this.streamingThreadIds = { ...this.streamingThreadIds, [run.scope_id]: true };
        }
        if (run.working_bots?.length && !this.threadWorkingBots[run.scope_id]?.length) {
          this.threadWorkingBots = { ...this.threadWorkingBots, [run.scope_id]: run.working_bots };
        }
        if (run.thinking_bot && !this.threadThinkingBots[run.scope_id]) {
          this.threadThinkingBots = {
            ...this.threadThinkingBots,
            [run.scope_id]: run.thinking_bot
          };
        }
        if (!this.abortControllers.has(`thread:${run.scope_id}`)) {
          void this.attachThreadRun(run.scope_id);
        }
      } else if (run.scope_type === 'bot') {
        seenBots.add(run.scope_id);
        if (!this.streamingBotIds[run.scope_id]) {
          this.streamingBotIds = { ...this.streamingBotIds, [run.scope_id]: true };
        }
        if (!this.abortControllers.has(`bot:${run.scope_id}`)) {
          void this.attachBotRun(run.scope_id);
        }
      }
    }

    for (const threadId of Object.keys(this.streamingThreadIds)) {
      if (
        !seenThreads.has(threadId) &&
        !this.abortControllers.has(`thread:${threadId}`) &&
        !this.reconnectTimers.has(`thread:${threadId}`)
      ) {
        this.clearThreadStreamState(threadId);
        void this.refreshViewedScopeMessages('thread', threadId);
      }
    }
    for (const botId of Object.keys(this.streamingBotIds)) {
      if (
        !seenBots.has(botId) &&
        !this.abortControllers.has(`bot:${botId}`) &&
        !this.reconnectTimers.has(`bot:${botId}`)
      ) {
        this.clearBotStreamState(botId);
        void this.refreshViewedScopeMessages('bot', botId);
      }
    }
  }

  stopStreaming(targetId?: string) {
    const scopeTargets: Array<{ scopeType: 'thread' | 'bot'; scopeId: string; key: string }> = [];
    const addScope = (scopeType: 'thread' | 'bot', scopeId: string) => {
      const key = `${scopeType}:${scopeId}`;
      if (!scopeTargets.some((t) => t.key === key)) {
        scopeTargets.push({ scopeType, scopeId, key });
      }
    };

    if (targetId) {
      if (this.abortControllers.has(`thread:${targetId}`) || this.streamingThreadIds[targetId] || this.reconnectTimers.has(`thread:${targetId}`)) {
        addScope('thread', targetId);
      }
      if (this.abortControllers.has(`bot:${targetId}`) || this.streamingBotIds[targetId] || this.reconnectTimers.has(`bot:${targetId}`)) {
        addScope('bot', targetId);
      }
      if (scopeTargets.length === 0) {
        if (this._activeView === 'thread') addScope('thread', targetId);
        else addScope('bot', targetId);
      }
    } else if (this._activeView === 'thread' && this._activeThreadId) {
      addScope('thread', this._activeThreadId);
    } else if (this._activeBotId) {
      addScope('bot', this._activeBotId);
    }

    let stopped = false;
    for (const { scopeType, scopeId, key } of scopeTargets) {
      this.clearReconnectTimer(key);
      const ctrl = this.abortControllers.get(key);
      if (ctrl) {
        ctrl.abort();
        this.abortControllers.delete(key);
        stopped = true;
      }
      if (scopeType === 'bot') {
        if (this.streamingBotIds[scopeId]) stopped = true;
        this.clearBotStreamState(scopeId);
        void api.stopBotRun(scopeId).catch(() => {});
      } else {
        if (this.streamingThreadIds[scopeId]) stopped = true;
        this.clearThreadStreamState(scopeId);
        void api.stopThreadRun(scopeId).catch(() => {});
      }
    }
    if (stopped) {
      this.showToast('Stopped generating');
    }
  }

  private setBotStreaming(botId: string, streaming: boolean, onboarding = false) {
    if (streaming) {
      this.streamingBotIds = { ...this.streamingBotIds, [botId]: true };
      if (onboarding) {
        this.onboardingBotIds = { ...this.onboardingBotIds, [botId]: true };
      }
      this.botStreamingTexts = { ...this.botStreamingTexts, [botId]: '' };
    } else {
      this.clearBotStreamState(botId);
    }
  }

  private clearBotStreamState(botId: string) {
    if (botId in this.streamingBotIds) {
      const next = { ...this.streamingBotIds };
      delete next[botId];
      this.streamingBotIds = next;
    }
    if (botId in this.onboardingBotIds) {
      const next = { ...this.onboardingBotIds };
      delete next[botId];
      this.onboardingBotIds = next;
    }
    if (botId in this.botStreamingTexts) {
      const next = { ...this.botStreamingTexts };
      delete next[botId];
      this.botStreamingTexts = next;
    }
  }

  private clearThreadStreamState(threadId: string) {
    if (threadId in this.streamingThreadIds) {
      const next = { ...this.streamingThreadIds };
      delete next[threadId];
      this.streamingThreadIds = next;
    }
    if (threadId in this.threadThinkingBots) {
      const next = { ...this.threadThinkingBots };
      delete next[threadId];
      this.threadThinkingBots = next;
    }
    if (threadId in this.threadWorkingBots) {
      const next = { ...this.threadWorkingBots };
      delete next[threadId];
      this.threadWorkingBots = next;
    }
    if (threadId in this.threadStreamingTexts) {
      const next = { ...this.threadStreamingTexts };
      delete next[threadId];
      this.threadStreamingTexts = next;
    }
  }

  activeBot = $derived.by(() => {
    if (!this._activeBotId) return this.bots[0] ?? null;
    return this.bots.find((b) => b.id === this._activeBotId) ?? this.bots[0] ?? null;
  });

  chiefOfStaffBot = $derived.by(
    () => this.bots.find((b) => b.role === 'chief_of_staff') ?? null
  );

  specialistBots = $derived.by(() =>
    this.bots.filter((b) => b.role !== 'chief_of_staff')
  );

  activeThread = $derived.by(() => {
    if (!this._activeThreadId) return null;
    return this.threads.find((t) => t.id === this._activeThreadId) ?? null;
  });

  activeSideThread = $derived.by(() => {
    if (!this.activeSideThreadId) return null;
    return this.sideThreads.find((t) => t.id === this.activeSideThreadId) ?? null;
  });

  activeDecision = $derived.by(() => {
    if (!this.activeDecisionId) return null;
    return this.threadDecisions.find((d) => d.id === this.activeDecisionId) ?? null;
  });

  hasOpenCard = $derived.by(() =>
    this.messages.some((m) => m.card && !m.card.dismissed && m.card.answered_index === null)
  );

  showToast(text: string) {
    this.toastText = text;
    if (this.toastTimer) clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => {
      this.toastText = null;
    }, 2400);
  }

  triggerHappyEyes(botId: string) {
    this.happyBotId = botId;
    if (this.happyTimer) clearTimeout(this.happyTimer);
    this.happyTimer = setTimeout(() => {
      if (this.happyBotId === botId) this.happyBotId = null;
    }, 3200);
  }

  async init() {
    this.initError = null;
    try {
      await initApiBase();
      const [bots, threads, teams, projects, settings, connectors, vault, integrationStatus] =
        await Promise.all([
          api.listBots(),
          api.listThreads().catch(() => [] as Thread[]),
          api.listTeams().catch(() => [] as Team[]),
          api.listProjects().catch(() => [] as Project[]),
          api.getSettings(),
          api.listConnectors(),
          api.listVault(),
          api.getIntegrationsStatus().catch(() => null)
        ]);
      this.bots = bots;
      this.threads = threads;
      this.teams = teams;
      this.projects = projects;
      this.settings = { ...this.settings, ...settings };
      this.globalConnectors = connectors;
      this.allVault = vault;
      this.integrationStatus = integrationStatus;

      this.loadHiddenBots().catch(() => {});
      this.loadMacStatus().catch(() => {});
      this.loadProviderModels().catch(() => {});
      this.refreshAntigravityUsage(false).catch(() => {});
      this.refreshCloudComputerStatus().catch(() => {});
      void this.refreshGlobalActivity();

      const savedUi = loadJsonStorage<PersistedUiState>(UI_STATE_STORAGE_KEY, {});
      const params = new URLSearchParams(window.location.search);
      const paramBot = params.get('botId');
      const paramThread = params.get('threadId');

      const topLevelThreads = threads.filter((t) => !t.parent_thread_id);
      const firstActiveThread =
        topLevelThreads.find((t) => t.status !== 'archived') ?? topLevelThreads[0] ?? null;

      if (paramThread && threads.some((t) => t.id === paramThread)) {
        await this.selectThread(paramThread);
      } else if (paramBot && bots.some((b) => b.id === paramBot)) {
        await this.selectBot(paramBot);
      } else if (savedUi.activeView === 'action_cards') {
        this.openActionCards();
      } else if (savedUi.activeView === 'all_agents') {
        this.openAllAgents(null);
      } else if (
        savedUi.activeView === 'thread' &&
        savedUi.activeThreadId &&
        threads.some((t) => t.id === savedUi.activeThreadId)
      ) {
        await this.selectThread(savedUi.activeThreadId);
        if (savedUi.threadInfoOpen) this.threadInfoOpen = true;
      } else if (savedUi.activeView === 'bot') {
        const savedBot =
          savedUi.activeBotId && bots.find((b) => b.id === savedUi.activeBotId)?.id;
        const initial = savedBot || this.chiefOfStaffBot?.id || bots[0]?.id || null;
        if (initial) {
          await this.selectBot(initial);
          if (savedUi.inspectorOpen) this.inspectorOpen = true;
          if (savedUi.inspectorTab === 'activity' || savedUi.inspectorTab === 'library') {
            this.inspectorTab = savedUi.inspectorTab;
          }
        }
      } else if (firstActiveThread) {
        await this.selectThread(firstActiveThread.id);
      } else {
        const initial = this.chiefOfStaffBot?.id || bots[0]?.id || null;
        if (initial) {
          await this.selectBot(initial);
        }
      }
      this.ready = true;
      void this.syncActiveRuns();
    } catch (e: any) {
      this.initError = e?.message || 'Unable to connect to Clankers backend';
      this.ready = false;
    }
  }

  async retryInit() {
    this.initError = null;
    this.ready = false;
    await this.init();
  }

  async refreshIntegrationStatus() {
    try {
      this.integrationStatus = await api.getIntegrationsStatus();
    } catch {
      // keep previous status if backend unreachable
    }
    this.loadProviderModels(true).catch(() => {});
  }

  async loadProviderModels(refresh = false) {
    this.loadingProviderModels = true;
    try {
      this.providerModels = await api.getIntegrationModels(refresh);
    } catch {
      // keep previous models if fetch fails
    } finally {
      this.loadingProviderModels = false;
    }
  }

  async refreshAntigravityUsage(force = false) {
    const now = Date.now();
    if (!force && this.antigravityUsage && now - this.lastAntigravityUsageFetchAt < 60_000) {
      return;
    }
    this.antigravityUsageLoading = true;
    try {
      this.antigravityUsage = await api.getAntigravityUsage(force);
      this.lastAntigravityUsageFetchAt = Date.now();
    } catch {
      // keep previous usage if fetch fails
    } finally {
      this.antigravityUsageLoading = false;
    }
  }

  async refreshBots() {
    this.bots = await api.listBots();
  }

  async selectBot(id: string) {
    this._activeView = 'bot';
    this._activeBotId = id;
    this.botSettingsOpen = false;
    this.botSettingsReturnView = 'bot';
    this.threadSubView = 'chat';
    this.cardFocus = null;
    this._threadInfoOpen = false;
    this.activeSideThreadId = null;
    this.sideThreadMessages = [];
    this.sideThreadReplyTo = null;
    this.sideThreadPendingAttachments = [];
    this.threadDecisions = [];
    this.activeDecisionId = null;
    this.activeDecisionThread = null;
    this.decisionMessages = [];
    this.decisionReplyTo = null;
    this.decisionPendingAttachments = [];
    this.replyTo = null;
    this.pendingAttachments = [];
    this.persistUiState();

    const bot = this.bots.find((b) => b.id === id);
    this.unreadBannerCount = bot?.unread_count ?? 0;

    const [messages, routines, skills, library, botConnectors, botVault, botMembers, computerState, artifacts] =
      await Promise.all([
        api.listMessages(id),
        api.listRoutines(id),
        api.listSkills(id),
        api.getLibrary(id),
        api.listBotConnectors(id),
        api.listVault(id),
        api.listBotMembers(id).catch(() => [] as BotMember[]),
        api.getComputerState(id).catch(() => null),
        api.listArtifacts('bot', id).catch(() => [] as Artifact[])
      ]);

    if (this._activeBotId !== id) return;
    this.messages = messages;
    this.routines = routines;
    this.skills = skills;
    this.library = library;
    this.botConnectors = botConnectors;
    this.botVault = botVault;
    this.botMembers = botMembers;
    this.computerState = computerState;
    this.artifacts = artifacts;
    if (computerState) {
      this.pendingApprovalsCount = computerState.pending_count;
    }

    if (bot && bot.unread_count > 0) {
      const updated = await api.updateBot(id, { unread_count: 0 });
      this.patchBotInList(updated);
    }
  }

  async jumpToMessage(type: 'bot' | 'thread', id: string, messageId: string) {
    if (type === 'bot') {
      await this.selectBot(id);
    } else {
      await this.selectThread(id);
    }
    this.highlightMessageId = messageId;
    if (this.highlightTimer) clearTimeout(this.highlightTimer);
    this.highlightTimer = setTimeout(() => {
      if (this.highlightMessageId === messageId) {
        this.highlightMessageId = null;
      }
    }, 2800);
  }

  patchBotInList(updated: Bot) {
    const idx = this.bots.findIndex((b) => b.id === updated.id);
    if (idx >= 0) {
      this.bots[idx] = updated;
    } else {
      this.bots = [updated, ...this.bots];
    }
    // Keep pinned first, then most recent last_message_at
    this.bots = [...this.bots].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      return b.last_message_at.localeCompare(a.last_message_at);
    });
  }

  async createBot(name: string, shape: string, color: string, extra?: CreateBotExtras) {
    const bot = await api.createBot({ name, shape, color, ...(extra || {}) });
    this.bots = [bot, ...this.bots];
    this.createBotOpen = false;
    this._activeView = 'bot';
    this._activeBotId = bot.id;
    this.botSettingsOpen = false;
    this._inspectorOpen = false;
    this._threadInfoOpen = false;
    this.persistUiState();
    this.messages = [];
    this.routines = [];
    this.skills = [];
    this.botConnectors = [];
    this.botVault = [];
    this.library = { private_files: [], bot_files: [] };
    this.artifacts = [];
    this.unreadBannerCount = 0;

    // Trigger authentic onboarding stream (pulsing dot -> greeting -> interactive card)
    const streamKey = `bot:${bot.id}`;
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);
    this.setBotStreaming(bot.id, true, true);

    try {
      await api.streamSse(
        `/api/bots/${bot.id}/onboarding/stream`,
        {},
        (ev) => {
          if (ev.type === 'delta') {
            this.botStreamingTexts = {
              ...this.botStreamingTexts,
              [bot.id]: (this.botStreamingTexts[bot.id] ?? '') + (ev.text || '')
            };
          } else if (ev.type === 'done') {
            this.botStreamingTexts = { ...this.botStreamingTexts, [bot.id]: '' };
            if (this._activeBotId === bot.id && ev.message) {
              this.messages = [...this.messages, ev.message];
            }
            if (ev.bot) this.patchBotInList(ev.bot);
          } else if (ev.type === 'card') {
            if (this._activeBotId === bot.id && ev.message) {
              this.messages = [...this.messages, ev.message];
            }
            if (ev.bot) this.patchBotInList(ev.bot);
            this.clearBotStreamState(bot.id);
          }
        },
        controller.signal
      );
    } catch {
      // ignore onboarding abort or network failure
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      this.clearBotStreamState(bot.id);
    }
  }

  async sendMessage(content: string) {
    const bot = this.activeBot;
    if (!bot) return;
    if (this.streamingBotIds[bot.id]) return;
    const trimmed = content.trim();
    if (!trimmed && this.pendingAttachments.length === 0) return;

    const prevReplyTo = this.replyTo;
    const replyId = prevReplyTo?.id ?? null;
    const attachments = [...this.pendingAttachments];
    const prevMessages = this.messages;

    this.replyTo = null;
    this.pendingAttachments = [];
    this.unreadBannerCount = 0;
    this.setDraft(`bot:${bot.id}`, '');

    // Optimistically dim any open interactive card
    this.messages = this.messages.map((m) =>
      m.card && !m.card.dismissed
        ? {
            ...m,
            card: {
              ...m.card,
              dismissed: true,
              options: m.card.options.filter((o) => !o.is_other)
            }
          }
        : m
    );

    const streamKey = `bot:${bot.id}`;
    this.clearReconnectTimer(streamKey);
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);
    this.setBotStreaming(bot.id, true);

    let userMessageSaved = false;
    let keepStreamingForReconnect = false;

    const restoreOptimistic = () => {
      if (userMessageSaved) return;
      if (this._activeBotId === bot.id) {
        this.messages = prevMessages;
        this.replyTo = prevReplyTo;
        this.pendingAttachments = attachments;
      }
      if (trimmed) {
        this.setDraft(`bot:${bot.id}`, trimmed);
      }
    };

    try {
      await api.streamSse(
        `/api/bots/${bot.id}/messages/stream`,
        { content: trimmed, reply_to_id: replyId, attachments },
        (ev) => {
          const isViewing = this._activeBotId === bot.id;
          if (ev.type === 'user_message' && ev.message) {
            userMessageSaved = true;
          }
          if (ev.type === 'done' && attachments.length > 0 && isViewing) {
            api.getLibrary(bot.id).then((lib) => {
              if (this._activeBotId === bot.id) this.library = lib;
            }).catch(() => {});
          }
          if (ev.type === 'error') {
            restoreOptimistic();
          }
          this.applyBotStreamEvent(bot.id, ev);
        },
        controller.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError' && userMessageSaved) {
        keepStreamingForReconnect = true;
        this.scheduleRunReconnect('bot', bot.id);
      } else {
        this.clearBotStreamState(bot.id);
        if (e?.name !== 'AbortError') {
          restoreOptimistic();
          this.showToast(e?.message || 'Failed to send message');
        }
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepStreamingForReconnect) {
        this.clearBotStreamState(bot.id);
      }
    }
  }

  async editMessage(msgId: string, content: string) {
    const trimmed = content.trim();
    if (!trimmed) return;
    const updated = await api.editMessage(msgId, trimmed);
    this.messages = this.messages.map((m) => (m.id === msgId ? updated : m));
    this.showToast('Message updated');
    return updated;
  }

  async deleteMessage(msgId: string) {
    await api.deleteMessage(msgId);
    this.messages = this.messages.filter((m) => m.id !== msgId);
    this.showToast('Message deleted');
  }

  async clearMessages(botId?: string) {
    const targetId = botId ?? this.activeBot?.id;
    if (!targetId) return;
    await api.clearMessages(targetId);
    if (this._activeBotId === targetId) {
      this.messages = [];
    }
    await this.refreshBots().catch(() => {});
    this.showToast('Conversation cleared');
  }

  async answerCard(msg: Message, optionIndex: number) {
    const opt = msg.card?.options[optionIndex];
    if (!opt) return;
    if (opt.is_other) {
      const el = document.querySelector<HTMLTextAreaElement>('.composer-input');
      el?.focus();
      return;
    }
    const res = await api.answerCard(msg.id, optionIndex);
    this.messages = this.messages.map((m) => (m.id === msg.id ? res.message : m));
    await this.sendMessage(res.label);
  }

  async toggleReaction(msgId: string, emoji: string) {
    const updated = await api.toggleReaction(msgId, emoji);
    this.messages = this.messages.map((m) => (m.id === msgId ? updated : m));
  }

  async updateBot(id: string, patch: Record<string, unknown>) {
    const updated = await api.updateBot(id, patch);
    if (updated.hidden) {
      this.bots = this.bots.filter((b) => b.id !== id);
      if (!this.hiddenBots.some((b) => b.id === updated.id)) {
        this.hiddenBots = [updated, ...this.hiddenBots];
      }
      if (this._activeBotId === id) {
        const next = this.bots[0];
        if (next) await this.selectBot(next.id);
        else this.activeBotId = null;
      }
      this.showToast(`Hidden "${updated.name}" from sidebar`);
      return;
    }
    this.patchBotInList(updated);
  }

  async deleteBot(id: string) {
    const target =
      this.bots.find((b) => b.id === id) ?? this.hiddenBots.find((b) => b.id === id);
    const botName = target?.name ?? 'bot';

    this.stopStreaming(id);

    try {
      await api.deleteBot(id);
    } catch (e: any) {
      this.showToast(e?.message || `Failed to delete "${botName}"`);
      throw e;
    }

    const wasActive = this._activeBotId === id;
    this.bots = this.bots.filter((b) => b.id !== id);
    this.hiddenBots = this.hiddenBots.filter((b) => b.id !== id);
    this.threads = this.threads.map((t) =>
      t.participants?.some((p) => p.bot_id === id)
        ? { ...t, participants: t.participants.filter((p) => p.bot_id !== id) }
        : t
    );
    this.teams = this.teams.map((team) =>
      team.members.some((m) => m.bot_id === id)
        ? { ...team, members: team.members.filter((m) => m.bot_id !== id) }
        : team
    );
    this.setDraft(`bot:${id}`, '');
    this.deleteTarget = null;

    if (wasActive) {
      this.botSettingsOpen = false;
      const next = this.bots[0];
      if (next) {
        await this.selectBot(next.id);
      } else {
        this.activeBotId = null;
        this.messages = [];
        this.routines = [];
        this.skills = [];
        this.botConnectors = [];
        this.botVault = [];
        this.botMembers = [];
        this.computerState = null;
        this.library = { private_files: [], bot_files: [] };
        this.inspectorOpen = false;
        this.botSettingsOpen = false;
      }
    }

    this.showToast(`Deleted "${botName}"`);
  }

  async duplicateBot(bot: Bot): Promise<Bot> {
    const created = await api.createBot({
      name: `${bot.name} Copy`,
      shape: bot.shape,
      color: bot.color,
      description: bot.description,
      system_prompt: bot.system_prompt,
      role: bot.role,
      provider: bot.provider,
      model: bot.model,
      working_dir: bot.working_dir,
      antigravity_model: bot.antigravity_model ?? null,
      is_private: bot.is_private,
      section: bot.section
    });

    let finalBot = created;
    if (
      created.is_private !== bot.is_private ||
      (created.section ?? null) !== (bot.section ?? null)
    ) {
      try {
        finalBot = await api.updateBot(created.id, {
          is_private: bot.is_private,
          section: bot.section
        });
      } catch {
        // keep created bot if optional patch fails
      }
    }

    try {
      const sourceSkills = await api.listSkills(bot.id);
      for (const s of sourceSkills) {
        try {
          await api.createSkill(finalBot.id, {
            name: s.name,
            description: s.description,
            instructions: s.instructions
          });
        } catch {
          // continue copying remaining skills
        }
      }
    } catch {
      // ignore if source skills cannot be listed
    }

    this.patchBotInList(finalBot);
    await this.selectBot(finalBot.id);
    this.showToast(`Duplicated "${bot.name}"`);
    return finalBot;
  }

  async removePendingAttachment(
    attachmentOrFilename: Attachment | string,
    target: 'bot' | 'thread' | 'side-thread' | 'decision' = 'bot'
  ) {
    const filename =
      typeof attachmentOrFilename === 'string'
        ? attachmentOrFilename
        : attachmentOrFilename.filename;
    const id =
      typeof attachmentOrFilename === 'string' ? null : attachmentOrFilename.id;

    if (target === 'bot') {
      this.pendingAttachments = this.pendingAttachments.filter(
        (a) => (id ? a.id !== id : a.filename !== filename)
      );
    } else if (target === 'side-thread') {
      this.sideThreadPendingAttachments = this.sideThreadPendingAttachments.filter(
        (a) => (id ? a.id !== id : a.filename !== filename)
      );
    } else if (target === 'decision') {
      this.decisionPendingAttachments = this.decisionPendingAttachments.filter(
        (a) => (id ? a.id !== id : a.filename !== filename)
      );
    } else {
      this.threadPendingAttachments = this.threadPendingAttachments.filter(
        (a) => (id ? a.id !== id : a.filename !== filename)
      );
    }

    if (filename) {
      try {
        await api.deleteAttachment(filename);
      } catch {
        // ignore if already removed or unavailable
      }
    }
  }

  async addFilesFromDialog() {
    const bot = this.activeBot;
    if (!bot) return;
    try {
      if (window.clankers?.pickFiles) {
        const picked = await window.clankers.pickFiles();
        for (const f of picked) {
          if (f.size > MAX_UPLOAD_BYTES) {
            this.showToast(`${f.name} exceeds 25 MB limit`);
            continue;
          }
          const att = await api.uploadAttachment(bot.id, {
            name: f.name,
            mime: f.mime,
            base64: f.base64
          });
          this.pendingAttachments = [...this.pendingAttachments, att];
        }
      } else {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        input.onchange = async () => {
          if (!input.files) return;
          for (const file of Array.from(input.files)) {
            if (file.size > MAX_UPLOAD_BYTES) {
              this.showToast(`${file.name} exceeds 25 MB limit`);
              continue;
            }
            try {
              const buf = await file.arrayBuffer();
              const att = await api.uploadAttachment(bot.id, {
                name: file.name,
                mime: file.type || 'application/octet-stream',
                base64: arrayBufferToBase64(buf)
              });
              this.pendingAttachments = [...this.pendingAttachments, att];
            } catch (e: any) {
              this.showToast(e?.message || `Failed to upload ${file.name}`);
            }
          }
        };
        input.click();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to attach files');
    }
  }

  async toggleRoutine(r: Routine) {
    const updated = await api.updateRoutine(r.id, { enabled: !r.enabled });
    this.routines = this.routines.map((x) => (x.id === r.id ? updated : x));
  }

  async createRoutine(
    title: string,
    schedule_label: string,
    prompt: string,
    botId?: string
  ) {
    const targetBotId = botId ?? this.activeBot?.id;
    if (!targetBotId) return;
    const r = await api.createRoutine(targetBotId, { title, schedule_label, prompt });
    if (this._activeBotId === targetBotId) {
      this.routines = [r, ...this.routines];
    }
    return r;
  }

  async runRoutineNow(r: Routine) {
    const res = await api.runRoutine(r.id);
    if (this._activeBotId === res.bot.id) {
      this.messages = [...this.messages, res.message];
      const cleared = await api.updateBot(res.bot.id, { unread_count: 0 });
      this.patchBotInList(cleared);
    } else {
      this.patchBotInList(res.bot);
    }
    this.showToast(`Ran "${r.title}"`);
  }

  async deleteRoutine(id: string) {
    await api.deleteRoutine(id);
    this.routines = this.routines.filter((r) => r.id !== id);
  }

  async createSkill(
    name: string,
    description: string,
    instructions: string,
    botId?: string
  ) {
    const targetBotId = botId ?? this.activeBot?.id;
    if (!targetBotId) return;
    const s = await api.createSkill(targetBotId, { name, description, instructions });
    if (this._activeBotId === targetBotId) {
      this.skills = [s, ...this.skills];
    }
    return s;
  }

  async toggleSkill(s: Skill) {
    const updated = await api.updateSkill(s.id, { enabled: !s.enabled });
    this.skills = this.skills.map((x) => (x.id === s.id ? updated : x));
  }

  async deleteSkill(id: string) {
    await api.deleteSkill(id);
    this.skills = this.skills.filter((s) => s.id !== id);
  }

  async loadBotLessons(botId?: string | null) {
    const targetBotId = botId === undefined ? this.activeBot?.id : botId;
    this.lessonsLoading = true;
    try {
      this.botLessons = await api.listLessons(targetBotId || undefined);
      return this.botLessons;
    } catch {
      return this.botLessons;
    } finally {
      this.lessonsLoading = false;
    }
  }

  async createLesson(req: CreateLessonReq): Promise<BotLesson> {
    const created = await api.createLesson(req);
    const activeId = this.activeBot?.id;
    if (!activeId || created.bot_id === null || created.bot_id === activeId) {
      this.botLessons = [created, ...this.botLessons.filter((l) => l.id !== created.id)];
    }
    this.showToast('Lesson saved — bot will apply it on the next turn');
    return created;
  }

  async toggleLesson(lesson: BotLesson): Promise<BotLesson> {
    const updated = await api.updateLesson(lesson.id, { enabled: !lesson.enabled });
    this.botLessons = this.botLessons.map((l) => (l.id === lesson.id ? updated : l));
    return updated;
  }

  async updateLesson(id: string, req: UpdateLessonReq): Promise<BotLesson> {
    const updated = await api.updateLesson(id, req);
    this.botLessons = this.botLessons.map((l) => (l.id === id ? updated : l));
    return updated;
  }

  async deleteLesson(id: string) {
    await api.deleteLesson(id);
    this.botLessons = this.botLessons.filter((l) => l.id !== id);
    this.showToast('Lesson deleted');
  }

  async toggleGlobalConnector(id: string) {
    const updated = await api.toggleConnector(id);
    this.globalConnectors = this.globalConnectors.map((c) => (c.id === id ? updated : c));
  }

  async saveConnectorCredentials(
    id: string,
    body: { token?: string; config_json?: string }
  ) {
    const updated = await api.saveConnectorCredentials(id, body);
    this.globalConnectors = this.globalConnectors.map((c) => (c.id === id ? updated : c));
    this.botConnectors = this.botConnectors.map((c) => (c.id === id ? updated : c));
    this.showToast(`Saved credentials for ${updated.name}`);
    return updated;
  }

  async addBotConnector(app: Connector) {
    if (!this.activeBot) return;
    const created = await api.addBotConnector(this.activeBot.id, {
      app_id: app.app_id,
      name: app.name,
      subtitle: app.subtitle,
      category: app.category,
      icon_key: app.icon_key
    });
    this.botConnectors = [...this.botConnectors, created];
  }

  async deleteBotConnector(id: string) {
    await api.deleteConnector(id);
    this.botConnectors = this.botConnectors.filter((c) => c.id !== id);
  }

  async addVaultEntry(entry: { bot_id?: string | null; label: string; url?: string; username: string; password: string }) {
    const created = await api.createVault(entry);
    this.allVault = [created, ...this.allVault];
    if (entry.bot_id && entry.bot_id === this._activeBotId) {
      this.botVault = [created, ...this.botVault];
    }
  }

  async updateVaultEntry(
    id: string,
    body: { label?: string; url?: string; username?: string; password?: string }
  ) {
    const updated = await api.updateVaultEntry(id, body);
    this.allVault = this.allVault.map((v) => (v.id === id ? updated : v));
    this.botVault = this.botVault.map((v) => (v.id === id ? updated : v));
    this.showToast('Vault entry updated');
    return updated;
  }

  async deleteVaultEntry(id: string) {
    await api.deleteVault(id);
    this.allVault = this.allVault.filter((v) => v.id !== id);
    this.botVault = this.botVault.filter((v) => v.id !== id);
  }

  // ---- Threads ----

  patchThreadInList(updated: Thread) {
    if (updated.parent_thread_id && updated.decision_id) {
      if (this.activeDecisionThread?.id === updated.id) {
        this.activeDecisionThread = updated;
      }
      return;
    }

    if (updated.parent_thread_id) {
      if (updated.parent_thread_id === this._activeThreadId) {
        const idx = this.sideThreads.findIndex((t) => t.id === updated.id);
        if (idx >= 0) {
          this.sideThreads[idx] = updated;
        } else {
          this.sideThreads = [updated, ...this.sideThreads];
        }
        this.sideThreads = [...this.sideThreads].sort((a, b) =>
          b.last_message_at.localeCompare(a.last_message_at)
        );
      }
      return;
    }

    const idx = this.threads.findIndex((t) => t.id === updated.id);
    if (idx >= 0) {
      this.threads[idx] = updated;
    } else {
      this.threads = [updated, ...this.threads];
    }
    this.threads = [...this.threads].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      return b.last_message_at.localeCompare(a.last_message_at);
    });
  }

  async refreshGlobalActivity() {
    try {
      const [cards, tasks] = await Promise.all([
        api.listActionCards().catch(() => null),
        api.listAgentTasks().catch(() => null)
      ]);
      if (cards) this.globalActionCards = cards;
      if (tasks) this.globalAgentTasks = tasks;
    } catch {
      // ignore background refresh error
    }
  }

  openActionCards() {
    this._activeView = 'action_cards';
    this.botSettingsOpen = false;
    this._inspectorOpen = false;
    this._threadInfoOpen = false;
    this.threadSubView = 'chat';
    this.cardFocus = null;
    this.persistUiState();
    void this.refreshGlobalActivity();
  }

  openAllAgents(filterBotId: string | null = null) {
    this._activeView = 'all_agents';
    this.allAgentsFilterBotId = filterBotId;
    this.botSettingsOpen = false;
    this._inspectorOpen = false;
    this._threadInfoOpen = false;
    this.threadSubView = 'chat';
    this.cardFocus = null;
    this.persistUiState();
    void this.refreshGlobalActivity();
  }

  async openBotSettingsFrom(
    botId: string,
    returnView: 'bot' | 'all_agents' | 'thread' = 'all_agents'
  ) {
    const prevView = this._activeView;
    const prevThreadId = this._activeThreadId;
    if (this._activeBotId !== botId || this._activeView !== 'bot') {
      await this.selectBot(botId);
    }
    if (returnView === 'all_agents') {
      this._activeView = 'all_agents';
    } else if (returnView === 'thread' && prevThreadId) {
      this._activeView = 'thread';
      this._activeThreadId = prevThreadId;
    } else {
      this._activeView = prevView === 'thread' ? 'thread' : 'bot';
    }
    this.botSettingsReturnView = returnView;
    this.botSettingsTab = 'general';
    this.botSettingsOpen = true;
    this.persistUiState();
  }

  closeBotSettings() {
    this.botSettingsOpen = false;
    if (this.botSettingsReturnView === 'all_agents') {
      this._activeView = 'all_agents';
    } else if (this.botSettingsReturnView === 'thread' && this._activeThreadId) {
      this._activeView = 'thread';
    }
    this.persistUiState();
  }

  async openCardFocus(opts: {
    kind: 'decision' | 'message';
    id: string;
    threadId: string;
    scope: 'thread' | 'global';
    returnView: 'thread' | 'decisions' | 'action_cards' | 'all_agents';
    navMode?: 'actions' | 'all';
    sideThreadId?: string | null;
  }) {
    const navMode =
      opts.navMode ?? (opts.kind === 'decision' ? 'actions' : 'all');
    if (this._activeThreadId !== opts.threadId || this._activeView !== 'thread') {
      await this.selectThread(opts.threadId, { preserveSubView: true });
    } else {
      this._activeView = 'thread';
      this.botSettingsOpen = false;
      this.persistUiState();
    }

    this.cardFocus = {
      kind: opts.kind,
      id: opts.id,
      threadId: opts.threadId,
      scope: opts.scope,
      returnView: opts.returnView,
      navMode
    };
    this.threadSubView = 'card_focus';

    if (opts.kind === 'decision') {
      await this.openDecisionSubChat(opts.id);
    } else {
      const msg = this.threadMessages.find((m) => m.id === opts.id);
      if (msg) {
        await this.openSideThreadForMessage(msg);
      } else if (opts.sideThreadId) {
        await this.openSideThread(opts.sideThreadId);
      }
    }
  }

  async openAgentsChat(threadId: string, filterBotId = 'all') {
    if (this._activeThreadId !== threadId || this._activeView !== 'thread') {
      await this.selectThread(threadId, { preserveSubView: true });
    } else {
      this._activeView = 'thread';
      this.botSettingsOpen = false;
      this.persistUiState();
    }
    this.agentsChatFilterBotId = filterBotId;
    this.cardFocus = null;
    this.threadSubView = 'agents_chat';
  }

  async openThreadDecisions(threadId: string) {
    if (this._activeThreadId !== threadId || this._activeView !== 'thread') {
      await this.selectThread(threadId, { preserveSubView: true });
    } else {
      this._activeView = 'thread';
      this.botSettingsOpen = false;
      this.persistUiState();
    }
    this._threadInfoOpen = false;
    this.closeDecisionSubChat();
    this.closeSideThread();
    this.cardFocus = null;
    this.threadSubView = 'decisions';
  }

  async openThreadPrGuide(threadId: string, root: string | null = null) {
    if (this._activeThreadId !== threadId || this._activeView !== 'thread') {
      await this.selectThread(threadId, { preserveSubView: true });
    } else {
      this._activeView = 'thread';
      this.botSettingsOpen = false;
      this.persistUiState();
    }
    this.prGuideRoot = root ?? null;
    this._threadInfoOpen = false;
    this.closeDecisionSubChat();
    this.closeSideThread();
    this.cardFocus = null;
    this.threadSubView = 'pr_guide';
  }

  resetThreadToChat() {
    this.cardFocus = null;
    this.closeDecisionSubChat();
    this.closeSideThread();
    this.threadSubView = 'chat';
    this._activeView = 'thread';
    this.persistUiState();
  }

  exitThreadSubView() {
    const returnView = this.cardFocus?.returnView ?? 'thread';
    this.cardFocus = null;
    this.closeDecisionSubChat();
    this.closeSideThread();
    if (returnView === 'decisions') {
      this._activeView = 'thread';
      this.threadSubView = 'decisions';
      this.persistUiState();
    } else if (returnView === 'action_cards') {
      this.threadSubView = 'chat';
      this.openActionCards();
    } else if (returnView === 'all_agents') {
      this.threadSubView = 'chat';
      this.openAllAgents(this.allAgentsFilterBotId);
    } else {
      this.threadSubView = 'chat';
      this._activeView = 'thread';
      this.persistUiState();
    }
  }

  async selectThread(id: string, opts?: { preserveSubView?: boolean }) {
    this._activeView = 'thread';
    this._activeThreadId = id;
    this.botSettingsOpen = false;
    this._inspectorOpen = false;
    if (!opts?.preserveSubView) {
      this.threadSubView = 'chat';
      this.cardFocus = null;
    }
    this.threadReplyTo = null;
    this.threadPendingAttachments = [];
    this.activeSideThreadId = null;
    this.sideThreads = [];
    this.sideThreadMessages = [];
    this.sideThreadReplyTo = null;
    this.sideThreadPendingAttachments = [];
    this.threadDecisions = [];
    this.activeDecisionId = null;
    this.activeDecisionThread = null;
    this.decisionMessages = [];
    this.decisionReplyTo = null;
    this.decisionPendingAttachments = [];
    this.persistUiState();

    const [thread, messages, sideThreads, decisions, artifacts] = await Promise.all([
      api.getThread(id).catch(() => this.threads.find((t) => t.id === id) ?? null),
      api.listThreadMessages(id),
      api.listSideThreads(id).catch(() => [] as Thread[]),
      api.listThreadDecisions(id).catch(() => [] as ThreadDecision[]),
      api.listArtifacts('thread', id).catch(() => [] as Artifact[])
    ]);

    if (this._activeThreadId !== id) return;
    if (thread) {
      this.patchThreadInList(thread);
    }
    this.threadMessages = messages;
    this.sideThreads = sideThreads;
    this.threadDecisions = this.sortDecisions(decisions);
    this.syncThreadDecisionCounts(id, decisions);
    this.artifacts = artifacts;

    const current = thread ?? this.threads.find((t) => t.id === id);
    if (current && current.unread_count > 0) {
      const cleared = await api.updateThread(id, { unread_count: 0 });
      this.patchThreadInList(cleared);
    }
  }

  openCreateThread(presetTeamId: string | null = null, presetProjectId: string | null = null) {
    this.createThreadPresetTeamId = presetTeamId;
    this.createThreadPresetProjectId = presetProjectId;
    this.createThreadOpen = true;
  }

  closeCreateThread() {
    this.createThreadOpen = false;
    this.createThreadPresetTeamId = null;
    this.createThreadPresetProjectId = null;
  }

  openCreateTeam() {
    this.editingTeam = null;
    this.teamModalOpen = true;
  }

  openEditTeam(team: Team) {
    this.editingTeam = team;
    this.teamModalOpen = true;
  }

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
    this.projects = [...this.projects, created];
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast(`Created project "${created.name}"`);
    return created;
  }

  async updateProject(
    id: string,
    body: {
      name?: string;
      description?: string;
      path?: string;
      color?: string;
    }
  ) {
    const updated = await api.updateProject(id, body);
    this.projects = this.projects.map((p) => (p.id === id ? updated : p));
    this.teams = this.teams.map((t) => ({
      ...t,
      projects: (t.projects ?? []).map((p) => (p.id === id ? updated : p))
    }));
    this.threads = this.threads.map((t) => ({
      ...t,
      projects: (t.projects ?? []).map((p) => (p.id === id ? updated : p))
    }));
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast(`Updated project "${updated.name}"`);
    return updated;
  }

  async deleteProject(id: string) {
    const target = this.projects.find((p) => p.id === id);
    await api.deleteProject(id);
    this.projects = this.projects.filter((p) => p.id !== id);
    this.teams = this.teams.map((t) => ({
      ...t,
      projects: (t.projects ?? []).filter((p) => p.id !== id)
    }));
    this.threads = this.threads.map((t) => ({
      ...t,
      projects: (t.projects ?? []).filter((p) => p.id !== id)
    }));
    if (this.editingProject?.id === id) {
      this.editingProject = null;
      this.projectModalOpen = false;
    }
    if (this.createThreadPresetProjectId === id) {
      this.createThreadPresetProjectId = null;
    }
    this.showToast(`Removed project "${target?.name ?? 'project'}"`);
  }

  async addThreadProject(threadId: string, projectId: string) {
    const res = await api.addThreadProject(threadId, projectId);
    this.patchThreadInList(res.thread);
    this.showToast(`Added project "${res.project.name}"`);
    return res;
  }

  async removeThreadProject(threadId: string, projectId: string) {
    const res = await api.removeThreadProject(threadId, projectId);
    this.patchThreadInList(res.thread);
    this.showToast('Removed project from thread');
    return res;
  }

  async createTeam(body: {
    name: string;
    description?: string;
    color?: string;
    bot_ids?: string[];
    project_ids?: string[];
    workspace_path?: string | null;
    auto_create_workspace?: boolean;
  }) {
    const created = await api.createTeam(body);
    this.teams = [...this.teams, created];
    if (created.projects && created.projects.length > 0) {
      const existingIds = new Set(this.projects.map((p) => p.id));
      const newOnes = created.projects.filter((p) => !existingIds.has(p.id));
      if (newOnes.length > 0) {
        this.projects = [...this.projects, ...newOnes];
      }
    }
    this.teamModalOpen = false;
    this.editingTeam = null;
    this.showToast(`Created team "${created.name}"`);
    return created;
  }

  async updateTeam(
    id: string,
    body: {
      name?: string;
      description?: string;
      color?: string;
      bot_ids?: string[];
      project_ids?: string[];
    }
  ) {
    const updated = await api.updateTeam(id, body);
    this.teams = this.teams.map((t) => (t.id === id ? updated : t));
    this.teamModalOpen = false;
    this.editingTeam = null;
    this.showToast(`Updated team "${updated.name}"`);
    return updated;
  }

  async deleteTeam(id: string) {
    const target = this.teams.find((t) => t.id === id);
    await api.deleteTeam(id);
    this.teams = this.teams.filter((t) => t.id !== id);
    if (this.editingTeam?.id === id) {
      this.editingTeam = null;
      this.teamModalOpen = false;
    }
    if (this.createThreadPresetTeamId === id) {
      this.createThreadPresetTeamId = null;
    }
    this.showToast(`Deleted team "${target?.name ?? 'team'}"`);
  }

  async addTeamToThread(threadId: string, team: Team) {
    const thread = this.threads.find((t) => t.id === threadId);
    const existingIds = new Set((thread?.participants ?? []).map((p) => p.bot_id));
    const toAdd = team.members.filter((m) => !existingIds.has(m.bot_id));
    if (toAdd.length === 0) {
      this.showToast(`All members of "${team.name}" are already in this thread`);
      return;
    }
    let added = 0;
    for (const m of toAdd) {
      try {
        await this.addThreadParticipant(threadId, m.bot_id, m.role === 'chief_of_staff');
        added += 1;
      } catch {
        // continue adding remaining members
      }
    }
    if (added > 0) {
      this.showToast(`Added ${team.name} (${added} ${added === 1 ? 'bot' : 'bots'})`);
    }
  }

  async createThread(body: {
    title: string;
    slug?: string;
    topic?: string;
    participant_ids: string[];
    team_ids?: string[];
    project_ids?: string[];
    created_by_bot_id?: string | null;
    origin_message_id?: string | null;
    initial_message?: string;
    acp_working_dir?: string | null;
  }) {
    const { initial_message, ...createPayload } = body;
    const kickoffPrompt =
      initial_message?.trim() || body.topic?.trim() || body.title.trim();
    const created = await api.createThread(createPayload);
    this.patchThreadInList(created);
    this.closeCreateThread();
    await this.selectThread(created.id);
    this.showToast(`Created #${created.slug}`);
    if (kickoffPrompt) {
      void this.sendThreadMessage(kickoffPrompt);
    }
    return created;
  }

  async startQuickTeamTask() {
    if (this.bots.length === 0) {
      this.showToast('Create at least one bot first');
      this.createBotOpen = true;
      return null;
    }

    const participant_ids = this.bots.map((b) => b.id);
    const hasTechLead = this.bots.some(
      (b) =>
        b.id === 'bot-tech-lead' ||
        b.id === 'bot-antigravity' ||
        b.name.trim().toLowerCase() === 'tech lead'
    );
    const hasBuilder = this.bots.some(
      (b) =>
        b.id === 'bot-builder' ||
        b.id === 'bot-claude-code' ||
        b.name.trim().toLowerCase() === 'builder'
    );

    const TEST_REPO_PATH = '/Users/leon/Documents/coding/clankers/test-repo';
    let testProject =
      this.projects.find(
        (p) =>
          p.path?.trim() === TEST_REPO_PATH ||
          p.name.trim().toLowerCase() === 'test repo'
      ) ?? null;

    if (!testProject) {
      try {
        testProject = await this.createProject({
          name: 'Test Repo',
          description: 'Tiny zero-dependency HTML/JS sandbox for testing Quick Tasks',
          path: TEST_REPO_PATH,
          color: '#13b8a3'
        });
      } catch {
        // Fallback to acp_working_dir if project creation fails
      }
    }

    const initial_message =
      hasTechLead && hasBuilder
        ? 'Quick team task (simple, low risk): in the attached Test Repo, build a simple interactive focus timer widget (25:00 countdown with Start, Pause, and Reset buttons) in index.html and app.js with zero dependencies. Have Tech Lead write a tiny 2-step plan and guide Builder to implement and verify it quickly, then summarize the outcome.'
        : 'Quick team task (simple, low risk): in the attached Test Repo, build a simple interactive focus timer widget (25:00 countdown with Start, Pause, and Reset buttons) in index.html and app.js with zero dependencies, verify it quickly, and summarize the outcome.';

    return this.createThread({
      title: 'Quick Team Task',
      topic: 'Build a simple focus timer widget in Test Repo',
      participant_ids,
      project_ids: testProject ? [testProject.id] : [],
      acp_working_dir: TEST_REPO_PATH,
      created_by_bot_id: this.chiefOfStaffBot?.id ?? this.bots[0]?.id ?? null,
      initial_message
    });
  }

  async updateThread(id: string, patch: Record<string, unknown>) {
    const updated = await api.updateThread(id, patch);
    this.patchThreadInList(updated);
    return updated;
  }

  async deleteThread(id: string) {
    const sideTarget = this.sideThreads.find((t) => t.id === id);
    await api.deleteThread(id);
    this.deleteThreadTarget = null;

    if (sideTarget) {
      this.sideThreads = this.sideThreads.filter((t) => t.id !== id);
      if (this.activeSideThreadId === id) {
        this.closeSideThread();
      }
      if (sideTarget.parent_message_id) {
        this.threadMessages = this.threadMessages.map((m) =>
          m.id === sideTarget.parent_message_id
            ? { ...m, side_thread_id: null, side_thread_reply_count: 0 }
            : m
        );
      }
      if (sideTarget.parent_thread_id) {
        this.threads = this.threads.map((t) =>
          t.id === sideTarget.parent_thread_id
            ? { ...t, side_thread_count: Math.max(0, (t.side_thread_count ?? 1) - 1) }
            : t
        );
      }
      this.showToast('Side thread deleted');
      return;
    }

    this.threads = this.threads.filter((t) => t.id !== id);
    if (this._activeThreadId === id) {
      this.activeThreadId = null;
      this.threadMessages = [];
      this.sideThreads = [];
      this.closeSideThread();
      this.threadInfoOpen = false;
      const nextThread = this.threads[0];
      if (nextThread) {
        await this.selectThread(nextThread.id);
      } else {
        const fallbackBot = this.chiefOfStaffBot ?? this.bots[0];
        if (fallbackBot) await this.selectBot(fallbackBot.id);
        else this.activeView = 'bot';
      }
    }
  }

  async addThreadParticipant(threadId: string, botId: string, isLead = false) {
    const res = await api.addThreadParticipant(threadId, botId, isLead);
    this.patchThreadInList(res.thread);
    if (this._activeThreadId === threadId && res.system_message) {
      this.threadMessages = [...this.threadMessages, res.system_message];
    }
  }

  async removeThreadParticipant(threadId: string, botId: string) {
    const res = await api.removeThreadParticipant(threadId, botId);
    this.patchThreadInList(res.thread);
    if (this._activeThreadId === threadId && res.system_message) {
      this.threadMessages = [...this.threadMessages, res.system_message];
    }
  }

  async sendThreadMessage(content: string, targetBotIds: string[] = []) {
    const thread = this.activeThread;
    if (!thread) return;
    if (this.streamingThreadIds[thread.id]) return;
    const trimmed = content.trim();
    if (!trimmed && this.threadPendingAttachments.length === 0) return;

    const prevReplyTo = this.threadReplyTo;
    const replyId = prevReplyTo?.id ?? null;
    const attachments = [...this.threadPendingAttachments];
    this.threadReplyTo = null;
    this.threadPendingAttachments = [];
    this.setDraft(`thread:${thread.id}`, '');

    const streamKey = `thread:${thread.id}`;
    this.clearReconnectTimer(streamKey);
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [thread.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [thread.id]: '' };

    let userMessageSaved = false;
    let keepStreamingForReconnect = false;

    const restoreOptimistic = () => {
      if (userMessageSaved) return;
      if (this._activeThreadId === thread.id) {
        this.threadReplyTo = prevReplyTo;
        this.threadPendingAttachments = attachments;
      }
      if (trimmed) {
        this.setDraft(`thread:${thread.id}`, trimmed);
      }
    };

    try {
      await api.streamSse(
        `/api/threads/${thread.id}/messages/stream`,
        {
          content: trimmed,
          reply_to_id: replyId,
          attachments,
          target_bot_ids: targetBotIds
        },
        (ev) => {
          if (ev.type === 'user_message' && ev.message) {
            userMessageSaved = true;
          } else if (ev.type === 'error') {
            restoreOptimistic();
          }
          this.applyThreadStreamEvent(thread.id, ev);
        },
        controller.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError' && userMessageSaved) {
        keepStreamingForReconnect = true;
        this.scheduleRunReconnect('thread', thread.id);
      } else {
        this.clearThreadStreamState(thread.id);
        if (e?.name !== 'AbortError') {
          restoreOptimistic();
          this.showToast(e?.message || 'Failed to send thread message');
        }
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepStreamingForReconnect) {
        this.clearThreadStreamState(thread.id);
      }
    }
  }

  async editThreadMessage(msgId: string, content: string) {
    const trimmed = content.trim();
    if (!trimmed) return;
    const updated = await api.editThreadMessage(msgId, trimmed);
    this.threadMessages = this.threadMessages.map((m) => (m.id === msgId ? updated : m));
    this.showToast('Message updated');
    return updated;
  }

  async deleteThreadMessage(msgId: string) {
    await api.deleteThreadMessage(msgId);
    this.threadMessages = this.threadMessages.filter((m) => m.id !== msgId);
    this.showToast('Message deleted');
  }

  async regenerateThreadMessage(messageId: string) {
    const thread = this.activeThread;
    if (!thread || this.streamingThreadIds[thread.id]) return;

    const origIdx = this.threadMessages.findIndex((m) => m.id === messageId);
    const origMsg = origIdx >= 0 ? this.threadMessages[origIdx] : null;
    if (origIdx >= 0) {
      this.threadMessages = this.threadMessages.filter((m) => m.id !== messageId);
    }

    const streamKey = `thread:${thread.id}`;
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [thread.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [thread.id]: '' };

    let replaced = false;

    const restoreOriginal = () => {
      if (replaced || !origMsg || this._activeThreadId !== thread.id) return;
      if (this.threadMessages.some((m) => m.id === origMsg.id)) return;
      const copy = [...this.threadMessages];
      copy.splice(Math.min(origIdx, copy.length), 0, origMsg);
      this.threadMessages = copy;
    };

    try {
      await api.regenerateThreadMessageStream(
        thread.id,
        messageId,
        (ev) => {
          const isViewing = this._activeThreadId === thread.id;
          if (ev.type === 'working_bots_updated' && Array.isArray(ev.bots)) {
            const targetId = ev.thread_id || thread.id;
            this.threadWorkingBots = { ...this.threadWorkingBots, [targetId]: ev.bots };
          } else if (ev.type === 'bot_thinking') {
            this.threadThinkingBots = {
              ...this.threadThinkingBots,
              [thread.id]: {
                bot_id: ev.bot_id,
                bot_name: ev.bot_name,
                bot_shape: ev.bot_shape,
                bot_color: ev.bot_color,
                bot_provider: ev.bot_provider ?? null
              }
            };
            this.threadWorkingBots = {
              ...this.threadWorkingBots,
              [thread.id]: [
                {
                  id: ev.bot_id,
                  bot_id: ev.bot_id,
                  name: ev.bot_name,
                  shape: ev.bot_shape,
                  color: ev.bot_color,
                  provider: ev.bot_provider ?? null,
                  status: 'working',
                  activity: null
                }
              ]
            };
            this.threadStreamingTexts = { ...this.threadStreamingTexts, [thread.id]: '' };
          } else if (ev.type === 'bot_delta' || ev.type === 'delta') {
            this.threadStreamingTexts = {
              ...this.threadStreamingTexts,
              [thread.id]: (this.threadStreamingTexts[thread.id] ?? '') + (ev.text || '')
            };
          } else if (ev.type === 'workflow_updated' && ev.thread) {
            this.patchThreadInList(ev.thread);
          } else if (ev.type === 'artifact_created' && ev.artifact) {
            this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
          } else if (ev.type === 'bot_done' || ev.type === 'done') {
            replaced = true;
            this.clearThreadStreamState(thread.id);
            if (isViewing && ev.message) {
              const copy = [...this.threadMessages];
              if (origIdx >= 0) {
                copy.splice(Math.min(origIdx, copy.length), 0, ev.message);
              } else {
                copy.push(ev.message);
              }
              this.threadMessages = copy;
            }
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
            if (ev.message?.sender_bot_id) {
              this.triggerHappyEyes(ev.message.sender_bot_id);
            }
          } else if (ev.type === 'stream_complete') {
            this.clearThreadStreamState(thread.id);
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
          } else if (ev.type === 'error') {
            this.clearThreadStreamState(thread.id);
            restoreOriginal();
            this.showToast(`Error: ${ev.error}`);
          }
        },
        controller.signal
      );
      if (!replaced) {
        restoreOriginal();
      }
    } catch (e: any) {
      this.clearThreadStreamState(thread.id);
      restoreOriginal();
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Failed to regenerate thread message');
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      this.clearThreadStreamState(thread.id);
    }
  }

  async toggleThreadReaction(msgId: string, emoji: string) {
    const updated = await api.toggleThreadReaction(msgId, emoji);
    this.threadMessages = this.threadMessages.map((m) => (m.id === msgId ? updated : m));
  }

  async addThreadFilesFromDialog() {
    const thread = this.activeThread;
    if (!thread) return;
    try {
      if (window.clankers?.pickFiles) {
        const picked = await window.clankers.pickFiles();
        for (const f of picked) {
          if (f.size > MAX_UPLOAD_BYTES) {
            this.showToast(`${f.name} exceeds 25 MB limit`);
            continue;
          }
          const att = await api.uploadThreadAttachment(thread.id, {
            name: f.name,
            mime: f.mime,
            base64: f.base64
          });
          this.threadPendingAttachments = [...this.threadPendingAttachments, att];
        }
      } else {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        input.onchange = async () => {
          if (!input.files) return;
          for (const file of Array.from(input.files)) {
            if (file.size > MAX_UPLOAD_BYTES) {
              this.showToast(`${file.name} exceeds 25 MB limit`);
              continue;
            }
            try {
              const buf = await file.arrayBuffer();
              const att = await api.uploadThreadAttachment(thread.id, {
                name: file.name,
                mime: file.type || 'application/octet-stream',
                base64: arrayBufferToBase64(buf)
              });
              this.threadPendingAttachments = [...this.threadPendingAttachments, att];
            } catch (e: any) {
              this.showToast(e?.message || `Failed to upload ${file.name}`);
            }
          }
        };
        input.click();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to attach files');
    }
  }

  async summarizeActiveThread() {
    const thread = this.activeThread;
    if (!thread || this.summarizingThread) return;
    this.summarizingThread = true;
    try {
      const res = await api.summarizeThread(thread.id);
      if (this._activeThreadId === thread.id && res.message) {
        this.threadMessages = [...this.threadMessages, res.message];
      }
      if (res.thread) {
        this.patchThreadInList(res.thread);
      }
      this.showToast('Summary posted');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to summarize thread');
    } finally {
      this.summarizingThread = false;
    }
  }

  // ---- Side Threads ----

  private syncParentMessageReplyCount(sideThread: Thread, delta?: number) {
    const parentMsgId = sideThread.parent_message_id;
    if (!parentMsgId) return;
    const explicitCount =
      typeof sideThread.message_count === 'number' ? sideThread.message_count : null;
    this.threadMessages = this.threadMessages.map((m) => {
      if (m.id !== parentMsgId) return m;
      const nextCount =
        explicitCount !== null
          ? explicitCount
          : Math.max(0, (m.side_thread_reply_count ?? 0) + (delta ?? 0));
      return {
        ...m,
        side_thread_id: sideThread.id,
        side_thread_reply_count: nextCount
      };
    });
  }

  async openSideThread(sideThreadId: string) {
    this._threadInfoOpen = false;
    this._viewerOpen = false;
    this.viewerMaximized = false;
    this.activeSideThreadId = sideThreadId;
    this.sideThreadReplyTo = null;
    this.sideThreadPendingAttachments = [];
    this.activeDecisionId = null;
    this.activeDecisionThread = null;
    this.decisionMessages = [];
    this.decisionReplyTo = null;
    this.decisionPendingAttachments = [];
    this.persistUiState();

    const [sideThread, messages] = await Promise.all([
      api.getThread(sideThreadId).catch(() => this.sideThreads.find((t) => t.id === sideThreadId) ?? null),
      api.listThreadMessages(sideThreadId).catch(() => [] as ThreadMessage[])
    ]);

    if (this.activeSideThreadId !== sideThreadId) return;
    if (sideThread) {
      this.patchThreadInList(sideThread);
    }
    this.sideThreadMessages = messages;
    this.refreshThreadDecisions().catch(() => {});
  }

  async openSideThreadForMessage(msg: ThreadMessage) {
    if (msg.side_thread_id) {
      await this.openSideThread(msg.side_thread_id);
      return;
    }
    try {
      const created = await api.createSideThread(msg.thread_id, {
        parent_message_id: msg.id
      });
      const alreadyExisted = this.sideThreads.some((t) => t.id === created.id);
      this.patchThreadInList(created);
      this.threadMessages = this.threadMessages.map((m) =>
        m.id === msg.id
          ? {
              ...m,
              side_thread_id: created.id,
              side_thread_reply_count:
                typeof created.message_count === 'number'
                  ? created.message_count
                  : (m.side_thread_reply_count ?? 0)
            }
          : m
      );
      if (!alreadyExisted) {
        const parentId = created.parent_thread_id ?? msg.thread_id;
        this.threads = this.threads.map((t) =>
          t.id === parentId
            ? { ...t, side_thread_count: (t.side_thread_count ?? 0) + 1 }
            : t
        );
      }
      await this.openSideThread(created.id);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to open side thread');
    }
  }

  async createSideThread(
    parentThreadId: string,
    body: {
      title: string;
      topic?: string;
      participant_ids?: string[];
      initial_message?: string;
    }
  ) {
    const created = await api.createSideThread(parentThreadId, body);
    const alreadyExisted = this.sideThreads.some((t) => t.id === created.id);
    this.patchThreadInList(created);
    if (!alreadyExisted) {
      const rootParentId = created.parent_thread_id ?? parentThreadId;
      this.threads = this.threads.map((t) =>
        t.id === rootParentId
          ? { ...t, side_thread_count: (t.side_thread_count ?? 0) + 1 }
          : t
      );
    }
    await this.openSideThread(created.id);
    this.showToast(`Created side thread "${created.title}"`);
    return created;
  }

  closeSideThread() {
    this.activeSideThreadId = null;
    this.sideThreadMessages = [];
    this.sideThreadReplyTo = null;
    this.sideThreadPendingAttachments = [];
  }

  async sendSideThreadMessage(content: string, targetBotIds: string[] = []) {
    const side = this.activeSideThread;
    if (!side) return;
    if (this.streamingThreadIds[side.id]) return;
    const trimmed = content.trim();
    if (!trimmed && this.sideThreadPendingAttachments.length === 0) return;

    const prevReplyTo = this.sideThreadReplyTo;
    const replyId = prevReplyTo?.id ?? null;
    const attachments = [...this.sideThreadPendingAttachments];
    this.sideThreadReplyTo = null;
    this.sideThreadPendingAttachments = [];
    this.setDraft(`side-thread:${side.id}`, '');

    const streamKey = `thread:${side.id}`;
    this.clearReconnectTimer(streamKey);
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [side.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [side.id]: '' };

    let userMessageSaved = false;
    let keepStreamingForReconnect = false;

    const restoreOptimistic = () => {
      if (userMessageSaved) return;
      if (this.activeSideThreadId === side.id) {
        this.sideThreadReplyTo = prevReplyTo;
        this.sideThreadPendingAttachments = attachments;
      }
      if (trimmed) {
        this.setDraft(`side-thread:${side.id}`, trimmed);
      }
    };

    try {
      await api.streamSse(
        `/api/threads/${side.id}/messages/stream`,
        {
          content: trimmed,
          reply_to_id: replyId,
          attachments,
          target_bot_ids: targetBotIds
        },
        (ev) => {
          if (ev.type === 'user_message' && ev.message) {
            userMessageSaved = true;
          } else if (ev.type === 'error') {
            restoreOptimistic();
          }
          this.applyThreadStreamEvent(side.id, ev);
        },
        controller.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError' && userMessageSaved) {
        keepStreamingForReconnect = true;
        this.scheduleRunReconnect('thread', side.id);
      } else {
        this.clearThreadStreamState(side.id);
        if (e?.name !== 'AbortError') {
          restoreOptimistic();
          this.showToast(e?.message || 'Failed to send side thread message');
        }
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepStreamingForReconnect) {
        this.clearThreadStreamState(side.id);
      }
    }
  }

  async editSideThreadMessage(msgId: string, content: string) {
    const trimmed = content.trim();
    if (!trimmed) return;
    const updated = await api.editThreadMessage(msgId, trimmed);
    this.sideThreadMessages = this.sideThreadMessages.map((m) => (m.id === msgId ? updated : m));
    this.showToast('Message updated');
    return updated;
  }

  async deleteSideThreadMessage(msgId: string) {
    const side = this.activeSideThread;
    const target = this.sideThreadMessages.find((m) => m.id === msgId);
    await api.deleteThreadMessage(msgId);
    this.sideThreadMessages = this.sideThreadMessages.filter((m) => m.id !== msgId);
    if (side && target && target.sender_type !== 'system') {
      const nextCount = Math.max(0, (side.message_count ?? this.sideThreadMessages.length + 1) - 1);
      const updatedSide = { ...side, message_count: nextCount };
      this.patchThreadInList(updatedSide);
      this.syncParentMessageReplyCount(updatedSide);
    }
    this.showToast('Message deleted');
  }

  async toggleSideThreadReaction(msgId: string, emoji: string) {
    const updated = await api.toggleThreadReaction(msgId, emoji);
    this.sideThreadMessages = this.sideThreadMessages.map((m) => (m.id === msgId ? updated : m));
  }

  async regenerateSideThreadMessage(messageId: string) {
    const side = this.activeSideThread;
    if (!side || this.streamingThreadIds[side.id]) return;

    const origIdx = this.sideThreadMessages.findIndex((m) => m.id === messageId);
    const origMsg = origIdx >= 0 ? this.sideThreadMessages[origIdx] : null;
    if (origIdx >= 0) {
      this.sideThreadMessages = this.sideThreadMessages.filter((m) => m.id !== messageId);
    }

    const streamKey = `thread:${side.id}`;
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [side.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [side.id]: '' };

    let replaced = false;

    const restoreOriginal = () => {
      if (replaced || !origMsg || this.activeSideThreadId !== side.id) return;
      if (this.sideThreadMessages.some((m) => m.id === origMsg.id)) return;
      const copy = [...this.sideThreadMessages];
      copy.splice(Math.min(origIdx, copy.length), 0, origMsg);
      this.sideThreadMessages = copy;
    };

    try {
      await api.regenerateThreadMessageStream(
        side.id,
        messageId,
        (ev) => {
          const isViewing = this.activeSideThreadId === side.id;
          if (ev.type === 'working_bots_updated' && Array.isArray(ev.bots)) {
            const targetId = ev.thread_id || side.id;
            this.threadWorkingBots = { ...this.threadWorkingBots, [targetId]: ev.bots };
          } else if (ev.type === 'bot_thinking') {
            this.threadThinkingBots = {
              ...this.threadThinkingBots,
              [side.id]: {
                bot_id: ev.bot_id,
                bot_name: ev.bot_name,
                bot_shape: ev.bot_shape,
                bot_color: ev.bot_color,
                bot_provider: ev.bot_provider ?? null
              }
            };
            this.threadWorkingBots = {
              ...this.threadWorkingBots,
              [side.id]: [
                {
                  id: ev.bot_id,
                  bot_id: ev.bot_id,
                  name: ev.bot_name,
                  shape: ev.bot_shape,
                  color: ev.bot_color,
                  provider: ev.bot_provider ?? null,
                  status: 'working',
                  activity: null
                }
              ]
            };
            this.threadStreamingTexts = { ...this.threadStreamingTexts, [side.id]: '' };
          } else if (ev.type === 'bot_delta' || ev.type === 'delta') {
            this.threadStreamingTexts = {
              ...this.threadStreamingTexts,
              [side.id]: (this.threadStreamingTexts[side.id] ?? '') + (ev.text || '')
            };
          } else if (ev.type === 'artifact_created' && ev.artifact) {
            this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
          } else if (ev.type === 'bot_done' || ev.type === 'done') {
            replaced = true;
            this.clearThreadStreamState(side.id);
            if (isViewing && ev.message) {
              const copy = [...this.sideThreadMessages];
              if (origIdx >= 0) {
                copy.splice(Math.min(origIdx, copy.length), 0, ev.message);
              } else {
                copy.push(ev.message);
              }
              this.sideThreadMessages = copy;
            }
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
              this.syncParentMessageReplyCount(ev.thread);
            }
            if (ev.message?.sender_bot_id) {
              this.triggerHappyEyes(ev.message.sender_bot_id);
            }
          } else if (ev.type === 'stream_complete') {
            this.clearThreadStreamState(side.id);
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
              this.syncParentMessageReplyCount(ev.thread);
            }
          } else if (ev.type === 'error') {
            this.clearThreadStreamState(side.id);
            restoreOriginal();
            this.showToast(`Error: ${ev.error}`);
          }
        },
        controller.signal
      );
      if (!replaced) {
        restoreOriginal();
      }
    } catch (e: any) {
      this.clearThreadStreamState(side.id);
      restoreOriginal();
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Failed to regenerate message');
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      this.clearThreadStreamState(side.id);
    }
  }

  async addSideThreadFilesFromDialog() {
    const side = this.activeSideThread;
    if (!side) return;
    try {
      if (window.clankers?.pickFiles) {
        const picked = await window.clankers.pickFiles();
        for (const f of picked) {
          if (f.size > MAX_UPLOAD_BYTES) {
            this.showToast(`${f.name} exceeds 25 MB limit`);
            continue;
          }
          const att = await api.uploadThreadAttachment(side.id, {
            name: f.name,
            mime: f.mime,
            base64: f.base64
          });
          this.sideThreadPendingAttachments = [...this.sideThreadPendingAttachments, att];
        }
      } else {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        input.onchange = async () => {
          if (!input.files) return;
          for (const file of Array.from(input.files)) {
            if (file.size > MAX_UPLOAD_BYTES) {
              this.showToast(`${file.name} exceeds 25 MB limit`);
              continue;
            }
            try {
              const buf = await file.arrayBuffer();
              const att = await api.uploadThreadAttachment(side.id, {
                name: file.name,
                mime: file.type || 'application/octet-stream',
                base64: arrayBufferToBase64(buf)
              });
              this.sideThreadPendingAttachments = [...this.sideThreadPendingAttachments, att];
            } catch (e: any) {
              this.showToast(e?.message || `Failed to upload ${file.name}`);
            }
          }
        };
        input.click();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to attach files');
    }
  }

  async removeSideThreadPendingAttachment(attachmentOrFilename: Attachment | string) {
    await this.removePendingAttachment(attachmentOrFilename, 'side-thread');
  }

  async postSideThreadDecision(content: string) {
    const side = this.activeSideThread;
    if (!side || this.postingDecision) return null;
    this.postingDecision = true;
    try {
      const res = await api.postSideThreadDecision(side.id, content);
      if (res.parent_thread) {
        this.patchThreadInList(res.parent_thread);
      }
      if (res.message && this._activeThreadId === (res.parent_thread?.id ?? side.parent_thread_id)) {
        if (!this.threadMessages.some((m) => m.id === res.message.id)) {
          this.threadMessages = [...this.threadMessages, res.message];
        }
      }
      this.showToast('Decision posted to main thread');
      return res;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to post decision');
      throw e;
    } finally {
      this.postingDecision = false;
    }
  }

  // ---- Decisions & Per-Decision Sub-Chats ----

  private syncThreadDecisionCounts(threadId: string, decisions: ThreadDecision[]) {
    const total = decisions.length;
    const open = decisions.filter((d) => d.status !== 'resolved').length;
    this.threads = this.threads.map((t) =>
      t.id === threadId ? { ...t, decision_count: total, open_decision_count: open } : t
    );
  }

  private sortDecisions(list: ThreadDecision[]): ThreadDecision[] {
    const open = list.filter((d) => d.status !== 'resolved');
    const resolved = list.filter((d) => d.status === 'resolved');
    return [...open, ...resolved];
  }

  private applyMessageUpdated(updatedMsg: ThreadMessage) {
    if (this.threadMessages.some((m) => m.id === updatedMsg.id)) {
      this.threadMessages = this.threadMessages.map((m) =>
        m.id === updatedMsg.id ? updatedMsg : m
      );
    }
    if (this.sideThreadMessages.some((m) => m.id === updatedMsg.id)) {
      this.sideThreadMessages = this.sideThreadMessages.map((m) =>
        m.id === updatedMsg.id ? updatedMsg : m
      );
    }
    if (this.decisionMessages.some((m) => m.id === updatedMsg.id)) {
      this.decisionMessages = this.decisionMessages.map((m) =>
        m.id === updatedMsg.id ? updatedMsg : m
      );
    }
  }

  private upsertDecision(decision: ThreadDecision) {
    const exists = this.threadDecisions.some((d) => d.id === decision.id);
    const next = exists
      ? this.threadDecisions.map((d) => (d.id === decision.id ? decision : d))
      : [decision, ...this.threadDecisions];
    this.threadDecisions = this.sortDecisions(next);
  }

  async refreshThreadDecisions(threadId?: string) {
    const targetId = threadId ?? this._activeThreadId;
    if (!targetId) return [];
    const decisions = await api.listThreadDecisions(targetId).catch(() => [] as ThreadDecision[]);
    if (targetId === this._activeThreadId) {
      this.threadDecisions = this.sortDecisions(decisions);
    }
    return decisions;
  }

  async createDecision(
    title: string,
    summary = '',
    sideThreadId?: string | null,
    sourceMessageId?: string | null,
    options?: {
      category?: 'product' | 'technical';
      refines_layer?: 'goal' | 'product' | 'technical' | null;
      refines_section?: string | null;
      proposed_change?: string | null;
    }
  ) {
    const targetId = this._activeThreadId;
    if (!targetId) return null;
    const cleanTitle = title.trim();
    if (!cleanTitle) return null;
    try {
      const created = await api.createThreadDecision(targetId, {
        title: cleanTitle,
        summary: summary.trim() || undefined,
        side_thread_id: sideThreadId ?? null,
        source_message_id: sourceMessageId ?? null,
        category: options?.category,
        refines_layer: options?.refines_layer ?? null,
        refines_section: options?.refines_section ?? null,
        proposed_change: options?.proposed_change ?? null
      });
      this.upsertDecision(created);
      this.syncThreadDecisionCounts(targetId, this.threadDecisions);
      this.showToast(`Added decision "${created.title}"`);
      void this.refreshGlobalActivity();
      return created;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to create decision');
      throw e;
    }
  }

  async openDecisionSubChat(decisionId: string) {
    try {
      const res = await api.openDecisionSubChat(decisionId);
      this._threadInfoOpen = false;
      this._viewerOpen = false;
      this.viewerMaximized = false;
      this.persistUiState();
      this.activeDecisionId = res.decision.id;
      this.activeDecisionThread = res.thread;
      this.decisionMessages = res.messages;
      this.decisionReplyTo = null;
      this.decisionPendingAttachments = [];
      this.upsertDecision(res.decision);
      return res;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to open decision sub-chat');
      throw e;
    }
  }

  closeDecisionSubChat() {
    this.activeDecisionId = null;
    this.activeDecisionThread = null;
    this.decisionMessages = [];
    this.decisionReplyTo = null;
    this.decisionPendingAttachments = [];
  }

  async resolveDecision(decisionId: string, resolution: string) {
    try {
      const res = await api.updateDecision(decisionId, {
        status: 'resolved',
        resolution: resolution.trim(),
        post_to_main: true
      });
      this.upsertDecision(res.decision);
      if (res.parent_thread) {
        this.patchThreadInList(res.parent_thread);
      }
      if (
        res.main_message &&
        this._activeThreadId === (res.parent_thread?.id ?? res.decision.thread_id)
      ) {
        if (!this.threadMessages.some((m) => m.id === res.main_message!.id)) {
          this.threadMessages = [...this.threadMessages, res.main_message];
        }
      }
      this.showToast(`Resolved "${res.decision.title}"`);
      void this.refreshGlobalActivity();
      if (res.ready_for_spec && !this.isThreadStreaming(res.decision.thread_id)) {
        if (this._activeThreadId === res.decision.thread_id) {
          this.cardFocus = null;
          this.threadSubView = 'chat';
          this.persistUiState();
        }
        this.showToast('All grill decisions settled — drafting spec…');
        void this.draftThreadSpec(res.decision.thread_id);
      } else if (res.ready_to_resume && !this.isThreadStreaming(res.decision.thread_id)) {
        if (this._activeThreadId === res.decision.thread_id) {
          this.cardFocus = null;
          this.threadSubView = 'chat';
          this.persistUiState();
        }
        this.showToast('Decisions resolved — resuming execution…');
        void this.resumeThreadWorkflow(res.decision.thread_id);
      }
      return res;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to resolve decision');
      throw e;
    }
  }

  private async runWorkflowActionStream(
    threadId: string,
    label: string,
    runner: (onEvent: (ev: any) => void, signal: AbortSignal) => Promise<void>
  ) {
    if (this.streamingThreadIds[threadId]) return;
    const streamKey = `thread:${threadId}`;
    this.clearReconnectTimer(streamKey);
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [threadId]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [threadId]: '' };
    let keepStreamingForReconnect = false;

    try {
      await runner((ev) => this.applyThreadStreamEvent(threadId, ev), controller.signal);
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        keepStreamingForReconnect = true;
        this.scheduleRunReconnect('thread', threadId);
        this.showToast(e?.message || `Failed to ${label}`);
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepStreamingForReconnect) {
        this.clearThreadStreamState(threadId);
      }
    }
  }

  async applyWorkflowTeam(threadId: string) {
    try {
      const res = await api.applyWorkflowTeam(threadId);
      this.patchThreadInList(res.thread);
      const count = res.added_participants.length;
      this.showToast(
        count > 0
          ? `Assigned ${res.added_participants.map((p) => p.name).join(', ')}`
          : 'Recommended team already assigned'
      );
      if (this._activeThreadId === threadId) {
        const msgs = await api.listThreadMessages(threadId);
        if (this._activeThreadId === threadId) {
          this.threadMessages = msgs;
        }
      }
      return res.thread;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to assign team');
      throw e;
    }
  }

  async updateThreadSpecDraft(threadId: string, specMarkdown: string) {
    try {
      const res = await api.updateThreadWorkflow(threadId, { spec_markdown: specMarkdown });
      this.patchThreadInList(res.thread);
      this.showToast('Spec draft saved');
      return res.thread;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to save spec draft');
      throw e;
    }
  }

  async draftThreadSpec(threadId: string) {
    await this.runWorkflowActionStream(threadId, 'draft spec', (onEvent, signal) =>
      api.draftThreadSpecStream(threadId, onEvent, signal)
    );
  }

  async approveThreadSpec(threadId: string, specMarkdown?: string) {
    await this.runWorkflowActionStream(threadId, 'approve spec', (onEvent, signal) =>
      api.approveThreadSpecStream(
        threadId,
        {
          spec_markdown: specMarkdown,
          apply_recommended_team: true
        },
        onEvent,
        signal
      )
    );
  }

  async requestSpecChanges(threadId: string, feedback: string) {
    const trimmed = feedback.trim();
    if (!trimmed) return;
    await this.runWorkflowActionStream(threadId, 'request spec changes', (onEvent, signal) =>
      api.requestSpecChangesStream(threadId, trimmed, onEvent, signal)
    );
  }

  async resumeThreadWorkflow(threadId: string) {
    await this.runWorkflowActionStream(threadId, 'resume workflow', (onEvent, signal) =>
      api.resumeThreadWorkflowStream(threadId, onEvent, signal)
    );
  }

  async reopenDecision(decisionId: string) {
    try {
      const res = await api.updateDecision(decisionId, { status: 'open' });
      this.upsertDecision(res.decision);
      if (res.parent_thread) {
        this.patchThreadInList(res.parent_thread);
      }
      this.showToast(`Reopened "${res.decision.title}"`);
      void this.refreshGlobalActivity();
      return res;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to reopen decision');
      throw e;
    }
  }

  async dismissDecision(decisionId: string) {
    const target = this.threadDecisions.find((d) => d.id === decisionId);
    try {
      await api.deleteDecision(decisionId);
      const next = this.threadDecisions.filter((d) => d.id !== decisionId);
      this.threadDecisions = next;
      if (target?.thread_id) {
        this.syncThreadDecisionCounts(target.thread_id, next);
      }
      void this.refreshGlobalActivity();
      return true;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to dismiss decision');
      throw e;
    }
  }

  async sendDecisionMessage(content: string, targetBotIds: string[] = []) {
    const decisionThread = this.activeDecisionThread;
    const decisionId = this.activeDecisionId;
    if (!decisionThread || !decisionId) return;
    if (this.streamingThreadIds[decisionThread.id]) return;
    const trimmed = content.trim();
    if (!trimmed && this.decisionPendingAttachments.length === 0) return;

    const prevReplyTo = this.decisionReplyTo;
    const replyId = prevReplyTo?.id ?? null;
    const attachments = [...this.decisionPendingAttachments];
    this.decisionReplyTo = null;
    this.decisionPendingAttachments = [];
    this.setDraft(`decision:${decisionThread.id}`, '');

    const streamKey = `thread:${decisionThread.id}`;
    this.clearReconnectTimer(streamKey);
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [decisionThread.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [decisionThread.id]: '' };

    let userMessageSaved = false;
    let keepStreamingForReconnect = false;

    const restoreOptimistic = () => {
      if (userMessageSaved) return;
      if (this.activeDecisionThread?.id === decisionThread.id) {
        this.decisionReplyTo = prevReplyTo;
        this.decisionPendingAttachments = attachments;
      }
      if (trimmed) {
        this.setDraft(`decision:${decisionThread.id}`, trimmed);
      }
    };

    try {
      await api.streamSse(
        `/api/threads/${decisionThread.id}/messages/stream`,
        {
          content: trimmed,
          reply_to_id: replyId,
          attachments,
          target_bot_ids: targetBotIds
        },
        (ev) => {
          if (ev.type === 'user_message' && ev.message) {
            userMessageSaved = true;
          } else if (ev.type === 'error') {
            restoreOptimistic();
          }
          this.applyThreadStreamEvent(decisionThread.id, ev);
        },
        controller.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError' && userMessageSaved) {
        keepStreamingForReconnect = true;
        this.scheduleRunReconnect('thread', decisionThread.id);
      } else {
        this.clearThreadStreamState(decisionThread.id);
        if (e?.name !== 'AbortError') {
          restoreOptimistic();
          this.showToast(e?.message || 'Failed to send decision message');
        }
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      if (!keepStreamingForReconnect) {
        this.clearThreadStreamState(decisionThread.id);
      }
    }
  }

  async editDecisionMessage(msgId: string, content: string) {
    const trimmed = content.trim();
    if (!trimmed) return;
    const updated = await api.editThreadMessage(msgId, trimmed);
    this.decisionMessages = this.decisionMessages.map((m) => (m.id === msgId ? updated : m));
    this.showToast('Message updated');
    return updated;
  }

  async deleteDecisionMessage(msgId: string) {
    const decisionId = this.activeDecisionId;
    const target = this.decisionMessages.find((m) => m.id === msgId);
    await api.deleteThreadMessage(msgId);
    this.decisionMessages = this.decisionMessages.filter((m) => m.id !== msgId);
    if (decisionId && target && target.sender_type !== 'system') {
      this.threadDecisions = this.threadDecisions.map((d) =>
        d.id === decisionId
          ? { ...d, message_count: Math.max(0, (d.message_count ?? 1) - 1) }
          : d
      );
    }
    this.showToast('Message deleted');
  }

  async toggleDecisionReaction(msgId: string, emoji: string) {
    const updated = await api.toggleThreadReaction(msgId, emoji);
    this.decisionMessages = this.decisionMessages.map((m) => (m.id === msgId ? updated : m));
  }

  async regenerateDecisionMessage(messageId: string) {
    const decisionThread = this.activeDecisionThread;
    if (!decisionThread || this.streamingThreadIds[decisionThread.id]) return;

    const origIdx = this.decisionMessages.findIndex((m) => m.id === messageId);
    const origMsg = origIdx >= 0 ? this.decisionMessages[origIdx] : null;
    if (origIdx >= 0) {
      this.decisionMessages = this.decisionMessages.filter((m) => m.id !== messageId);
    }

    const streamKey = `thread:${decisionThread.id}`;
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);

    this.streamingThreadIds = { ...this.streamingThreadIds, [decisionThread.id]: true };
    this.threadStreamingTexts = { ...this.threadStreamingTexts, [decisionThread.id]: '' };

    let replaced = false;

    const restoreOriginal = () => {
      if (replaced || !origMsg || this.activeDecisionThread?.id !== decisionThread.id) return;
      if (this.decisionMessages.some((m) => m.id === origMsg.id)) return;
      const copy = [...this.decisionMessages];
      copy.splice(Math.min(origIdx, copy.length), 0, origMsg);
      this.decisionMessages = copy;
    };

    try {
      await api.regenerateThreadMessageStream(
        decisionThread.id,
        messageId,
        (ev) => {
          const isViewing = this.activeDecisionThread?.id === decisionThread.id;
          if (ev.type === 'working_bots_updated' && Array.isArray(ev.bots)) {
            const targetId = ev.thread_id || decisionThread.id;
            this.threadWorkingBots = { ...this.threadWorkingBots, [targetId]: ev.bots };
          } else if (ev.type === 'bot_thinking') {
            this.threadThinkingBots = {
              ...this.threadThinkingBots,
              [decisionThread.id]: {
                bot_id: ev.bot_id,
                bot_name: ev.bot_name,
                bot_shape: ev.bot_shape,
                bot_color: ev.bot_color,
                bot_provider: ev.bot_provider ?? null
              }
            };
            this.threadWorkingBots = {
              ...this.threadWorkingBots,
              [decisionThread.id]: [
                {
                  id: ev.bot_id,
                  bot_id: ev.bot_id,
                  name: ev.bot_name,
                  shape: ev.bot_shape,
                  color: ev.bot_color,
                  provider: ev.bot_provider ?? null,
                  status: 'working',
                  activity: null
                }
              ]
            };
            this.threadStreamingTexts = { ...this.threadStreamingTexts, [decisionThread.id]: '' };
          } else if (ev.type === 'bot_delta' || ev.type === 'delta') {
            this.threadStreamingTexts = {
              ...this.threadStreamingTexts,
              [decisionThread.id]:
                (this.threadStreamingTexts[decisionThread.id] ?? '') + (ev.text || '')
            };
          } else if (ev.type === 'artifact_created' && ev.artifact) {
            this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
          } else if (ev.type === 'bot_done' || ev.type === 'done') {
            replaced = true;
            this.clearThreadStreamState(decisionThread.id);
            if (isViewing && ev.message) {
              const copy = [...this.decisionMessages];
              if (origIdx >= 0) {
                copy.splice(Math.min(origIdx, copy.length), 0, ev.message);
              } else {
                copy.push(ev.message);
              }
              this.decisionMessages = copy;
            }
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
            if (ev.message?.sender_bot_id) {
              this.triggerHappyEyes(ev.message.sender_bot_id);
            }
          } else if (ev.type === 'stream_complete') {
            this.clearThreadStreamState(decisionThread.id);
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
          } else if (ev.type === 'error') {
            this.clearThreadStreamState(decisionThread.id);
            restoreOriginal();
            this.showToast(`Error: ${ev.error}`);
          }
        },
        controller.signal
      );
      if (!replaced) {
        restoreOriginal();
      }
    } catch (e: any) {
      this.clearThreadStreamState(decisionThread.id);
      restoreOriginal();
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Failed to regenerate message');
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      this.clearThreadStreamState(decisionThread.id);
    }
  }

  async addDecisionFilesFromDialog() {
    const decisionThread = this.activeDecisionThread;
    if (!decisionThread) return;
    try {
      if (window.clankers?.pickFiles) {
        const picked = await window.clankers.pickFiles();
        for (const f of picked) {
          if (f.size > MAX_UPLOAD_BYTES) {
            this.showToast(`${f.name} exceeds 25 MB limit`);
            continue;
          }
          const att = await api.uploadThreadAttachment(decisionThread.id, {
            name: f.name,
            mime: f.mime,
            base64: f.base64
          });
          this.decisionPendingAttachments = [...this.decisionPendingAttachments, att];
        }
      } else {
        const input = document.createElement('input');
        input.type = 'file';
        input.multiple = true;
        input.onchange = async () => {
          if (!input.files) return;
          for (const file of Array.from(input.files)) {
            if (file.size > MAX_UPLOAD_BYTES) {
              this.showToast(`${file.name} exceeds 25 MB limit`);
              continue;
            }
            try {
              const buf = await file.arrayBuffer();
              const att = await api.uploadThreadAttachment(decisionThread.id, {
                name: file.name,
                mime: file.type || 'application/octet-stream',
                base64: arrayBufferToBase64(buf)
              });
              this.decisionPendingAttachments = [...this.decisionPendingAttachments, att];
            } catch (e: any) {
              this.showToast(e?.message || `Failed to upload ${file.name}`);
            }
          }
        };
        input.click();
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to attach files');
    }
  }

  async removeDecisionPendingAttachment(attachmentOrFilename: Attachment | string) {
    await this.removePendingAttachment(attachmentOrFilename, 'decision');
  }

  async spinUpThreadFromMessage(msg: Message) {
    const firstLine = (msg.content || '').split('\n')[0].replace(/[#*`]/g, '').trim();
    const title = firstLine ? firstLine.slice(0, 52) : 'New Initiative';
    const participantIds: string[] = [];
    if (this.chiefOfStaffBot) participantIds.push(this.chiefOfStaffBot.id);
    for (const b of this.bots) {
      if (!participantIds.includes(b.id) && participantIds.length < 4) {
        participantIds.push(b.id);
      }
    }
    if (participantIds.length === 0 && this.activeBot) {
      participantIds.push(this.activeBot.id);
    }

    await this.createThread({
      title,
      topic: msg.content.slice(0, 240),
      participant_ids: participantIds,
      created_by_bot_id: this.chiefOfStaffBot?.id ?? this.activeBot?.id ?? null,
      origin_message_id: msg.id,
      initial_message: msg.content
    });
  }

  async updateSettings(patch: Partial<AppSettings>) {
    this.settings = await api.patchSettings(patch);
    const touchesCloud = Object.keys(patch).some((k) => k.startsWith('cloud_'));
    if (touchesCloud) {
      void this.refreshCloudComputerStatus();
    }
  }

  async refreshCloudComputerStatus() {
    this.cloudComputerLoading = true;
    try {
      this.cloudComputerStatus = await api.getCloudComputerStatus();
      return this.cloudComputerStatus;
    } catch {
      return this.cloudComputerStatus;
    } finally {
      this.cloudComputerLoading = false;
    }
  }

  async startCloudComputer() {
    if (this.cloudComputerBusy) return this.cloudComputerStatus;
    this.cloudComputerBusy = true;
    try {
      const status = await api.startCloudComputer();
      this.cloudComputerStatus = status;
      this.settings = await api.getSettings().catch(() => this.settings);
      this.showToast(
        status.state === 'awake'
          ? 'Cloud computer awake'
          : status.detail || 'Wake request sent'
      );
      return status;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to wake cloud computer');
      throw e;
    } finally {
      this.cloudComputerBusy = false;
    }
  }

  async stopCloudComputer() {
    if (this.cloudComputerBusy) return this.cloudComputerStatus;
    this.cloudComputerBusy = true;
    try {
      const status = await api.stopCloudComputer();
      this.cloudComputerStatus = status;
      this.showToast('Cloud computer stopped');
      return status;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to stop cloud computer');
      throw e;
    } finally {
      this.cloudComputerBusy = false;
    }
  }

  async testCloudComputer(): Promise<CloudTestResponse> {
    const res = await api.testCloudComputer();
    void this.refreshCloudComputerStatus();
    return res;
  }

  // ---- Bot Computer Sandbox ----

  async loadComputerState(botId: string) {
    try {
      const state = await api.getComputerState(botId);
      if (this._activeBotId === botId) {
        this.computerState = state;
      }
      this.pendingApprovalsCount = state.pending_count;
      return state;
    } catch {
      return null;
    }
  }

  async setComputerStatus(botId: string, status: 'awake' | 'sleeping' | string) {
    const state = await api.setComputerStatus(botId, status);
    if (this._activeBotId === botId) {
      this.computerState = state;
    }
    const existing = this.bots.find((b) => b.id === botId);
    if (existing) {
      this.patchBotInList({ ...existing, computer_status: state.status });
    }
    this.showToast(state.status === 'awake' ? 'Computer awake' : 'Computer asleep');
    return state;
  }

  async readComputerFile(botId: string, path: string): Promise<ComputerFileResponse> {
    return api.readComputerFile(botId, path);
  }

  async execComputerCommand(botId: string, command: string, workingDir?: string) {
    const res = await api.execComputer(botId, {
      command,
      working_dir: workingDir || undefined
    });
    if (res.bot) {
      this.patchBotInList(res.bot);
    }
    await this.loadComputerState(botId);
    if (res.requires_approval) {
      this.showToast('Command queued for approval');
    } else if (res.log.status === 'completed') {
      this.showToast('Command completed');
    } else if (res.log.status === 'failed') {
      this.showToast('Command failed');
    }
    return res;
  }

  async approveComputerLog(botId: string, logId: string) {
    const res = await api.approveComputerLog(botId, logId);
    if (res.bot) {
      this.patchBotInList(res.bot);
    }
    await this.loadComputerState(botId);
    this.showToast(res.log.status === 'completed' ? 'Command approved & executed' : 'Command executed with errors');
    return res;
  }

  async rejectComputerLog(botId: string, logId: string) {
    const res = await api.rejectComputerLog(botId, logId);
    await this.loadComputerState(botId);
    this.showToast('Command rejected');
    return res;
  }

  // ---- Bot Members ----

  async loadBotMembers(botId: string) {
    try {
      const members = await api.listBotMembers(botId);
      if (this._activeBotId === botId) {
        this.botMembers = members;
      }
      return members;
    } catch {
      return [];
    }
  }

  async addBotMember(botId: string, name: string, email = '', role = 'member') {
    const created = await api.addBotMember(botId, { name, email, role });
    if (this._activeBotId === botId) {
      this.botMembers = [created, ...this.botMembers];
    }
    this.showToast(`Added ${created.name} as ${created.role}`);
    return created;
  }

  async updateBotMemberRole(botId: string, memberId: string, role: string) {
    const updated = await api.updateBotMemberRole(botId, memberId, role);
    if (this._activeBotId === botId) {
      this.botMembers = this.botMembers.map((m) => (m.id === memberId ? updated : m));
    }
    this.showToast(`Updated ${updated.name} to ${updated.role}`);
    return updated;
  }

  async removeBotMember(botId: string, memberId: string) {
    await api.deleteBotMember(botId, memberId);
    if (this._activeBotId === botId) {
      this.botMembers = this.botMembers.filter((m) => m.id !== memberId);
    }
    this.showToast('Member removed');
  }

  // ---- Hidden Bots ----

  async loadHiddenBots() {
    try {
      const all = await api.listBots(true);
      this.hiddenBots = all.filter((b) => b.hidden);
    } catch {
      // ignore if backend doesn't support yet
    }
  }

  async unhideBot(botId: string) {
    const updated = await api.updateBot(botId, { hidden: false });
    this.hiddenBots = this.hiddenBots.filter((b) => b.id !== botId);
    this.patchBotInList(updated);
    this.showToast(`Restored "${updated.name}" to sidebar`);
    return updated;
  }

  // ---- Teach Task ----

  async teachTask(botId: string, req: TeachTaskReq) {
    const res = await api.teachTask(botId, req);
    if (this._activeBotId === botId) {
      if (res.skill) {
        this.skills = [res.skill, ...this.skills];
      }
      if (res.routine) {
        this.routines = [res.routine, ...this.routines];
      }
    }
    this.showToast(
      res.routine
        ? `Taught "${res.skill.name}" + scheduled routine`
        : `Taught "${res.skill.name}"`
    );
    return res;
  }

  // ---- Regenerate Assistant Message ----

  async regenerateMessage(messageId: string) {
    const bot = this.activeBot;
    if (!bot || this.streamingBotIds[bot.id]) return;

    const origIdx = this.messages.findIndex((m) => m.id === messageId);
    const origMsg = origIdx >= 0 ? this.messages[origIdx] : null;
    if (origIdx >= 0) {
      this.messages = this.messages.filter((m) => m.id !== messageId);
    }

    const streamKey = `bot:${bot.id}`;
    this.abortControllers.get(streamKey)?.abort();
    const controller = new AbortController();
    this.abortControllers.set(streamKey, controller);
    this.setBotStreaming(bot.id, true);

    let replaced = false;

    const restoreOriginal = () => {
      if (replaced || !origMsg || this._activeBotId !== bot.id) return;
      if (this.messages.some((m) => m.id === origMsg.id)) return;
      const copy = [...this.messages];
      copy.splice(Math.min(origIdx, copy.length), 0, origMsg);
      this.messages = copy;
    };

    try {
      await api.streamSse(
        `/api/bots/${bot.id}/messages/regenerate/stream`,
        { message_id: messageId },
        (ev) => {
          const isViewing = this._activeBotId === bot.id;
          if (ev.type === 'delta') {
            this.botStreamingTexts = {
              ...this.botStreamingTexts,
              [bot.id]: (this.botStreamingTexts[bot.id] ?? '') + (ev.text || '')
            };
          } else if (ev.type === 'thread_created' && ev.thread) {
            this.patchThreadInList(ev.thread);
            this.showToast(`Created thread #${ev.thread.slug}`);
          } else if (ev.type === 'artifact_created' && ev.artifact) {
            this.handleArtifactCreated(ev.artifact, ev.auto_open !== false);
          } else if (ev.type === 'done') {
            replaced = true;
            this.clearBotStreamState(bot.id);
            if (isViewing && ev.message) {
              const copy = [...this.messages];
              if (origIdx >= 0) {
                copy.splice(Math.min(origIdx, copy.length), 0, ev.message);
              } else {
                copy.push(ev.message);
              }
              this.messages = copy;
            }
            if (ev.bot) {
              this.patchBotInList(ev.bot);
            }
            this.triggerHappyEyes(bot.id);
          } else if (ev.type === 'error') {
            this.clearBotStreamState(bot.id);
            restoreOriginal();
            this.showToast(`Error: ${ev.error}`);
          }
        },
        controller.signal
      );
      if (!replaced) {
        restoreOriginal();
      }
    } catch (e: any) {
      this.clearBotStreamState(bot.id);
      restoreOriginal();
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Failed to regenerate message');
      }
    } finally {
      if (this.abortControllers.get(streamKey) === controller) {
        this.abortControllers.delete(streamKey);
      }
      this.clearBotStreamState(bot.id);
    }
  }

  // ---- macOS Apps Status ----

  async loadMacStatus() {
    try {
      this.macAppStatus = await api.getMacStatus();
    } catch {
      // ignore on non-macos or older backend
    }
  }

  // ---- Drag & Drop Attachments ----

  async uploadDroppedFiles(
    files: FileList | File[],
    target: 'bot' | 'thread' | 'side-thread' | 'decision'
  ) {
    const list = Array.from(files);
    if (list.length === 0) return;

    let succeeded = 0;

    if (target === 'bot') {
      const bot = this.activeBot;
      if (!bot) return;
      for (const file of list) {
        if (file.size > MAX_UPLOAD_BYTES) {
          this.showToast(`${file.name} exceeds 25 MB limit`);
          continue;
        }
        try {
          const buf = await file.arrayBuffer();
          const att = await api.uploadAttachment(bot.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: arrayBufferToBase64(buf)
          });
          this.pendingAttachments = [...this.pendingAttachments, att];
          succeeded += 1;
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
    } else if (target === 'side-thread') {
      const side = this.activeSideThread;
      if (!side) return;
      for (const file of list) {
        if (file.size > MAX_UPLOAD_BYTES) {
          this.showToast(`${file.name} exceeds 25 MB limit`);
          continue;
        }
        try {
          const buf = await file.arrayBuffer();
          const att = await api.uploadThreadAttachment(side.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: arrayBufferToBase64(buf)
          });
          this.sideThreadPendingAttachments = [...this.sideThreadPendingAttachments, att];
          succeeded += 1;
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
    } else if (target === 'decision') {
      const decisionThread = this.activeDecisionThread;
      if (!decisionThread) return;
      for (const file of list) {
        if (file.size > MAX_UPLOAD_BYTES) {
          this.showToast(`${file.name} exceeds 25 MB limit`);
          continue;
        }
        try {
          const buf = await file.arrayBuffer();
          const att = await api.uploadThreadAttachment(decisionThread.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: arrayBufferToBase64(buf)
          });
          this.decisionPendingAttachments = [...this.decisionPendingAttachments, att];
          succeeded += 1;
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
    } else {
      const thread = this.activeThread;
      if (!thread) return;
      for (const file of list) {
        if (file.size > MAX_UPLOAD_BYTES) {
          this.showToast(`${file.name} exceeds 25 MB limit`);
          continue;
        }
        try {
          const buf = await file.arrayBuffer();
          const att = await api.uploadThreadAttachment(thread.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: arrayBufferToBase64(buf)
          });
          this.threadPendingAttachments = [...this.threadPendingAttachments, att];
          succeeded += 1;
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
    }

    if (succeeded > 0) {
      this.showToast(`Attached ${succeeded} ${succeeded === 1 ? 'file' : 'files'}`);
    }
  }

  // ---- Notifications, Polling & Dictation ----

  async sendDesktopNotification(title: string, body: string, force = false) {
    if (!force && !document.hidden) return;
    if (window.clankers?.notify) {
      await window.clankers.notify(title, body);
      return;
    }
    if (typeof Notification !== 'undefined') {
      if (Notification.permission === 'granted') {
        new Notification(title, { body });
      } else if (Notification.permission === 'default') {
        const perm = await Notification.requestPermission();
        if (perm === 'granted') {
          new Notification(title, { body });
        }
      }
    }
  }

  async pollUpdates() {
    if (!this.ready) return;
    try {
      const res = await api.getUpdates(this.lastPollTime);
      this.lastPollTime = res.server_time || new Date().toISOString();
      this.pendingApprovalsCount = res.pending_approvals ?? 0;
      void this.syncActiveRuns(res.active_runs ?? []);
      if ((res.updated_threads?.length ?? 0) > 0) {
        void this.refreshGlobalActivity();
      }

      for (const updatedBot of res.updated_bots ?? []) {
        if (updatedBot.hidden) continue;
        const prev = this.bots.find((b) => b.id === updatedBot.id);
        const isViewing =
          this._activeView === 'bot' &&
          this._activeBotId === updatedBot.id &&
          !this.botSettingsOpen;
        const messageAdvanced =
          prev !== undefined &&
          updatedBot.last_message_at !== prev.last_message_at &&
          updatedBot.last_message_at > prev.last_message_at;

        if (isViewing && !document.hidden && updatedBot.unread_count > 0) {
          this.patchBotInList({ ...updatedBot, unread_count: 0 });
          api.updateBot(updatedBot.id, { unread_count: 0 }).catch(() => {});
        } else {
          this.patchBotInList(updatedBot);
        }

        if (isViewing && messageAdvanced && !this.streamingBotIds[updatedBot.id]) {
          api.listMessages(updatedBot.id).then((msgs) => {
            if (this._activeView === 'bot' && this._activeBotId === updatedBot.id) {
              this.messages = msgs;
            }
          }).catch(() => {});
        }

        if (
          updatedBot.unread_count > (prev?.unread_count ?? 0) &&
          (document.hidden || !isViewing)
        ) {
          this.sendDesktopNotification(
            updatedBot.name,
            updatedBot.last_message_preview || 'New message',
            !isViewing
          );
        }
      }

      for (const updatedThread of res.updated_threads ?? []) {
        if (updatedThread.parent_thread_id && updatedThread.decision_id) {
          const isViewingDecision =
            this._activeView === 'thread' && this.activeDecisionThread?.id === updatedThread.id;
          const prevDecision = this.activeDecisionThread;
          const decisionAdvanced =
            prevDecision !== null &&
            updatedThread.last_message_at !== prevDecision.last_message_at &&
            updatedThread.last_message_at > prevDecision.last_message_at;

          this.patchThreadInList(updatedThread);

          if (isViewingDecision && decisionAdvanced && !this.streamingThreadIds[updatedThread.id]) {
            api.listThreadMessages(updatedThread.id).then((msgs) => {
              if (
                this._activeView === 'thread' &&
                this.activeDecisionThread?.id === updatedThread.id
              ) {
                this.decisionMessages = msgs;
              }
            }).catch(() => {});
          }
          continue;
        }

        if (updatedThread.parent_thread_id) {
          const prevSide = this.sideThreads.find((t) => t.id === updatedThread.id);
          const isViewingSide =
            this._activeView === 'thread' && this.activeSideThreadId === updatedThread.id;
          const sideAdvanced =
            prevSide !== undefined &&
            updatedThread.last_message_at !== prevSide.last_message_at &&
            updatedThread.last_message_at > prevSide.last_message_at;

          this.patchThreadInList(updatedThread);

          if (isViewingSide && sideAdvanced && !this.streamingThreadIds[updatedThread.id]) {
            api.listThreadMessages(updatedThread.id).then((msgs) => {
              if (this._activeView === 'thread' && this.activeSideThreadId === updatedThread.id) {
                this.sideThreadMessages = msgs;
              }
            }).catch(() => {});
          }
          continue;
        }

        const prev = this.threads.find((t) => t.id === updatedThread.id);
        const isViewing = this._activeView === 'thread' && this._activeThreadId === updatedThread.id;
        const messageAdvanced =
          prev !== undefined &&
          updatedThread.last_message_at !== prev.last_message_at &&
          updatedThread.last_message_at > prev.last_message_at;

        this.patchThreadInList(updatedThread);

        if (isViewing && messageAdvanced && !this.streamingThreadIds[updatedThread.id]) {
          api.listThreadMessages(updatedThread.id).then((msgs) => {
            if (this._activeView === 'thread' && this._activeThreadId === updatedThread.id) {
              this.threadMessages = msgs;
            }
          }).catch(() => {});
        }

        if (
          updatedThread.unread_count > (prev?.unread_count ?? 0) &&
          (document.hidden || !isViewing)
        ) {
          this.sendDesktopNotification(
            `#${updatedThread.slug}`,
            updatedThread.last_message_preview || 'New thread activity',
            !isViewing
          );
        }
      }
    } catch {
      // silent background polling failure
    }
  }

  triggerDictation() {
    this.dictationTriggerCount += 1;
  }

  async copyText(text: string, label = 'Copied') {
    if (window.clankers?.copyText) {
      await window.clankers.copyText(text);
    } else if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
    }
    this.showToast(label);
  }

  // ---- In-App Website & Artifact Viewer ----

  async openExternalUrl(url: string) {
    const trimmed = url.trim();
    if (!/^https?:\/\//i.test(trimmed)) {
      this.showToast('Only http(s) URLs can be opened externally');
      return;
    }
    if (window.clankers?.openExternal) {
      try {
        await window.clankers.openExternal(trimmed);
        return;
      } catch {
        // fall through to window.open
      }
    }
    window.open(trimmed, '_blank', 'noopener,noreferrer');
  }

  private inferKindFromPath(filePath: string, isDir = false): { kind: ArtifactKind; language: string | null } {
    if (isDir) return { kind: 'website', language: null };
    const lower = filePath.toLowerCase();
    const dot = lower.lastIndexOf('.');
    const ext = dot >= 0 ? lower.slice(dot + 1) : '';
    if (ext === 'md' || ext === 'markdown' || ext === 'mdx') {
      return { kind: 'markdown', language: 'markdown' };
    }
    if (ext === 'html' || ext === 'htm') {
      return { kind: 'html', language: 'html' };
    }
    if (ext === 'svg') {
      return { kind: 'svg', language: 'svg' };
    }
    if (ext === 'json' || ext === 'jsonl') {
      return { kind: 'json', language: 'json' };
    }
    if (ext === 'txt' || ext === 'log' || ext === 'csv' || ext === 'env') {
      return { kind: 'text', language: ext };
    }
    const codeExts = new Set([
      'ts', 'tsx', 'js', 'jsx', 'mjs', 'cjs', 'svelte', 'vue',
      'rs', 'py', 'go', 'java', 'kt', 'swift', 'c', 'h', 'cpp', 'hpp', 'cs',
      'rb', 'php', 'sh', 'bash', 'zsh', 'sql', 'css', 'scss', 'less',
      'yaml', 'yml', 'toml', 'xml', 'ini', 'dockerfile', 'makefile'
    ]);
    if (codeExts.has(ext)) {
      return { kind: 'code', language: ext };
    }
    return { kind: 'text', language: ext || null };
  }

  private upsertScopedArtifact(artifact: Artifact) {
    const matchesScope =
      (this._activeView === 'thread' &&
        artifact.scope_type === 'thread' &&
        artifact.scope_id === this._activeThreadId) ||
      (this._activeView === 'bot' &&
        artifact.scope_type === 'bot' &&
        artifact.scope_id === this._activeBotId) ||
      artifact.scope_type === 'global';

    if (matchesScope) {
      const idx = this.artifacts.findIndex((a) => a.id === artifact.id);
      if (idx >= 0) {
        this.artifacts = this.artifacts.map((a) => (a.id === artifact.id ? artifact : a));
      } else {
        this.artifacts = [artifact, ...this.artifacts];
      }
    }

    // Keep open viewer tabs synced if this artifact is already open
    if (this.viewerTabs.some((t) => t.type === 'artifact' && t.artifact?.id === artifact.id)) {
      this.viewerTabs = this.viewerTabs.map((t) =>
        t.type === 'artifact' && t.artifact?.id === artifact.id
          ? { ...t, title: artifact.title || t.title, artifact }
          : t
      );
    }

    // Attach to matching message if already rendered
    if (artifact.message_id) {
      const attachToList = <T extends { id: string; artifacts?: Artifact[] }>(list: T[]): T[] => {
        if (!list.some((m) => m.id === artifact.message_id)) return list;
        return list.map((m) => {
          if (m.id !== artifact.message_id) return m;
          const existing = m.artifacts ?? [];
          if (existing.some((a) => a.id === artifact.id)) {
            return { ...m, artifacts: existing.map((a) => (a.id === artifact.id ? artifact : a)) };
          }
          return { ...m, artifacts: [...existing, artifact] };
        });
      };
      this.messages = attachToList(this.messages);
      this.threadMessages = attachToList(this.threadMessages);
      this.sideThreadMessages = attachToList(this.sideThreadMessages);
      this.decisionMessages = attachToList(this.decisionMessages);
    }
  }

  handleArtifactCreated(artifact: Artifact, autoOpen = true) {
    this.upsertScopedArtifact(artifact);
    if (autoOpen) {
      this.openArtifactInViewer(artifact);
    }
  }

  async loadScopedArtifacts() {
    try {
      if (this._activeView === 'thread' && this._activeThreadId) {
        const id = this._activeThreadId;
        const list = await api.listArtifacts('thread', id);
        if (this._activeView === 'thread' && this._activeThreadId === id) {
          this.artifacts = list;
        }
      } else if (this._activeView === 'bot' && this._activeBotId) {
        const id = this._activeBotId;
        const list = await api.listArtifacts('bot', id);
        if (this._activeView === 'bot' && this._activeBotId === id) {
          this.artifacts = list;
        }
      }
    } catch {
      // ignore background refresh error
    }
  }

  openUrlInViewer(url: string, title?: string) {
    let normalized = url.trim();
    if (!normalized) return;
    if (!/^https?:\/\//i.test(normalized)) {
      if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/|$)/i.test(normalized)) {
        normalized = `http://${normalized}`;
      } else {
        normalized = `https://${normalized}`;
      }
    }
    try {
      const parsed = new URL(normalized);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        this.showToast('Only http:// and https:// URLs are supported');
        return;
      }
    } catch {
      this.showToast('Invalid URL');
      return;
    }

    const existing = this.viewerTabs.find((t) => t.type === 'url' && t.url === normalized);
    if (existing) {
      this.activeViewerTabId = existing.id;
      this.viewerLauncherOpen = false;
      this.viewerOpen = true;
      return;
    }

    let derivedTitle = title?.trim();
    if (!derivedTitle) {
      try {
        const u = new URL(normalized);
        derivedTitle = u.host + (u.pathname && u.pathname !== '/' ? u.pathname : '');
      } catch {
        derivedTitle = normalized;
      }
    }

    const tab: ViewerTab = {
      id: `url:${Date.now()}:${Math.random().toString(36).slice(2, 7)}`,
      type: 'url',
      title: derivedTitle,
      url: normalized
    };
    this.viewerTabs = [...this.viewerTabs, tab];
    this.activeViewerTabId = tab.id;
    this.viewerLauncherOpen = false;
    this.viewerOpen = true;
  }

  openArtifactInViewer(artifact: Artifact) {
    this.upsertScopedArtifact(artifact);
    if (
      (artifact.source_type === 'file' || artifact.source_type === 'directory') &&
      artifact.content == null &&
      artifact.kind !== 'website'
    ) {
      void this.refreshArtifactInViewer(artifact.id);
    }
    const existing = this.viewerTabs.find(
      (t) => t.type === 'artifact' && t.artifact?.id === artifact.id
    );
    if (existing) {
      this.activeViewerTabId = existing.id;
      this.viewerLauncherOpen = false;
      this.viewerOpen = true;
      return;
    }
    const tab: ViewerTab = {
      id: `art:${artifact.id}`,
      type: 'artifact',
      title: artifact.title || 'Artifact',
      artifact
    };
    this.viewerTabs = [...this.viewerTabs, tab];
    this.activeViewerTabId = tab.id;
    this.viewerLauncherOpen = false;
    this.viewerOpen = true;
  }

  openAttachmentInViewer(att: Attachment) {
    if (att.is_image) {
      this.lightboxAttachment = att;
      return;
    }
    const existing = this.viewerTabs.find(
      (t) => t.type === 'attachment' && t.attachment?.id === att.id
    );
    if (existing) {
      this.activeViewerTabId = existing.id;
      this.viewerLauncherOpen = false;
      this.viewerOpen = true;
      return;
    }
    const tab: ViewerTab = {
      id: `att:${att.id}`,
      type: 'attachment',
      title: att.original_name || att.filename,
      attachment: att
    };
    this.viewerTabs = [...this.viewerTabs, tab];
    this.activeViewerTabId = tab.id;
    this.viewerLauncherOpen = false;
    this.viewerOpen = true;
  }

  async openWorkspaceFileInViewer(filePath: string, title?: string, isDir = false) {
    const scope_type: 'thread' | 'bot' =
      this._activeView === 'thread' && this._activeThreadId ? 'thread' : 'bot';
    const scope_id = scope_type === 'thread' ? this._activeThreadId : this._activeBotId;

    // Reuse an existing scoped artifact pointing at the exact same file_path
    const existing = this.artifacts.find(
      (a) =>
        a.file_path === filePath &&
        ((isDir && a.source_type === 'directory') || (!isDir && a.source_type === 'file'))
    );
    if (existing) {
      this.openArtifactInViewer(existing);
      return existing;
    }

    const baseName = filePath.split(/[\\/]/).filter(Boolean).pop() || filePath;
    const inferred = this.inferKindFromPath(filePath, isDir);
    try {
      const created = await api.createArtifact({
        scope_type,
        scope_id,
        title: title?.trim() || baseName,
        kind: inferred.kind,
        source_type: isDir ? 'directory' : 'file',
        file_path: filePath,
        language: inferred.language
      });
      this.openArtifactInViewer(created);
      return created;
    } catch (e: any) {
      this.showToast(e?.message || 'Unable to open file in viewer');
      return null;
    }
  }

  async refreshArtifactInViewer(artifactId: string): Promise<Artifact | null> {
    try {
      const fresh = await api.getArtifact(artifactId);
      this.upsertScopedArtifact(fresh);
      return fresh;
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to reload artifact');
      return null;
    }
  }

  async deleteArtifact(id: string) {
    try {
      await api.deleteArtifact(id);
      this.artifacts = this.artifacts.filter((a) => a.id !== id);
      const strip = <T extends { artifacts?: Artifact[] }>(list: T[]): T[] =>
        list.map((m) =>
          m.artifacts?.some((a) => a.id === id)
            ? { ...m, artifacts: m.artifacts.filter((a) => a.id !== id) }
            : m
        );
      this.messages = strip(this.messages);
      this.threadMessages = strip(this.threadMessages);
      this.sideThreadMessages = strip(this.sideThreadMessages);
      this.decisionMessages = strip(this.decisionMessages);

      const tab = this.viewerTabs.find((t) => t.type === 'artifact' && t.artifact?.id === id);
      if (tab) {
        this.closeViewerTab(tab.id);
      }
      this.showToast('Artifact removed');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete artifact');
    }
  }

  selectViewerTab(tabId: string) {
    if (this.viewerTabs.some((t) => t.id === tabId)) {
      this.activeViewerTabId = tabId;
      this.viewerLauncherOpen = false;
      this.viewerOpen = true;
    }
  }

  closeViewerTab(tabId: string) {
    const idx = this.viewerTabs.findIndex((t) => t.id === tabId);
    if (idx < 0) return;
    const nextTabs = this.viewerTabs.filter((t) => t.id !== tabId);
    this.viewerTabs = nextTabs;
    if (this.activeViewerTabId === tabId) {
      if (nextTabs.length === 0) {
        this.activeViewerTabId = null;
        this.viewerLauncherOpen = true;
      } else {
        const nextIdx = Math.min(idx, nextTabs.length - 1);
        this.activeViewerTabId = nextTabs[nextIdx].id;
      }
    }
  }

  updateViewerTab(tabId: string, patch: Partial<ViewerTab>) {
    this.viewerTabs = this.viewerTabs.map((t) => (t.id === tabId ? { ...t, ...patch } : t));
  }

  toggleViewer() {
    if (this.viewerOpen) {
      this.viewerOpen = false;
    } else {
      if (this.viewerTabs.length === 0) {
        this.viewerLauncherOpen = true;
      } else if (!this.activeViewerTabId) {
        this.activeViewerTabId = this.viewerTabs[0].id;
      }
      this.viewerOpen = true;
    }
  }

  closeViewer() {
    this.viewerOpen = false;
  }
}

export const store = new AppStore();
