import {
  createBotDraftSession,
  draftDisplayName,
  draftToPersonaInput,
  loadBotDraftSessions,
  newBuilderId,
  saveBotDraftSessions,
  type BotDraftEntry,
  type BotDraftSession
} from '../botDrafts';
import {
  DEFAULT_TEAM_BRAIN_CONFIG,
  apiCreatePersona,
  apiDeletePersona,
  apiPersonaBuilderChat,
  apiPostChatOutcome,
  apiPostTeamMessage,
  apiResetTeam,
  apiRunAll,
  apiRunPersona,
  apiSetCardStatus,
  apiTestConnection,
  apiUpdatePersona,
  fetchTeamState,
  getTeamWsUrl,
  listTriggers,
  mapCard,
  mapMessage,
  mapPersona,
  mapToolCall,
  mapTrigger,
  mapTurnRoute,
  normalizeRemoteUrl,
  postAsPersona,
  resolveTeamTarget,
  stopPersona,
  triggerPersona
} from '../teamApi';
import type {
  PersonaBuilderChatInput,
  PersonaBuilderChatResponse,
  PersonaBuilderDraft,
  PersonaBuilderMessage,
  PostAsPersonaInput,
  TeamActionCard,
  TeamBrainConfig,
  TeamCardStatus,
  TeamChatOutcome,
  TeamChatOutcomeInput,
  TeamConnectionStatus,
  TeamConnectionTestResult,
  TeamLiveStream,
  TeamMessage,
  TeamPersona,
  TeamState,
  TeamTrigger,
  TriggerPersonaInput,
  TriggerPersonaResult,
  UpsertPersonaInput
} from '../teamTypes';

import type { ToolCallRecord } from '../types';

export type * from '../teamTypes';
export type { BotDraftEntry, BotDraftSession } from '../botDrafts';

export type BotDraftEvent =
  | { kind: 'draft_ready'; draftId: string; name: string }
  | { kind: 'draft_created'; draftId: string; persona: TeamPersona }
  | { kind: 'draft_error'; draftId: string; message: string };

/** @deprecated legacy alias until the Team panel renders store.personas */
export type PersonaId = string;

const BRAIN_CONFIG_KEY = 'clankers.teamBrainConfig.v1';
const LAST_SEEN_KEY = 'clankers.teamLastSeenAt.v1';
const REPLY_PENDING_TIMEOUT_MS = 90_000;
const MAX_RECENT_TRIGGERS = 50;
/** How long a finished trigger keeps the "activity" indicator lit. */
const TRIGGER_ACTIVITY_MS = 6_000;

function loadLastSeenAt(): string {
  try {
    if (typeof localStorage === 'undefined') return '';
    return localStorage.getItem(LAST_SEEN_KEY) ?? '';
  } catch {
    return '';
  }
}

function saveLastSeenAt(iso: string) {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(LAST_SEEN_KEY, iso);
  } catch {
    // ignore storage errors
  }
}

function loadBrainConfig(): TeamBrainConfig {
  try {
    if (typeof localStorage === 'undefined') return { ...DEFAULT_TEAM_BRAIN_CONFIG };
    const raw = localStorage.getItem(BRAIN_CONFIG_KEY);
    if (!raw) return { ...DEFAULT_TEAM_BRAIN_CONFIG };
    const parsed = JSON.parse(raw);
    return {
      mode: parsed?.mode === 'remote' ? 'remote' : 'local',
      remoteUrl: typeof parsed?.remoteUrl === 'string' ? parsed.remoteUrl : '',
      authToken: typeof parsed?.authToken === 'string' ? parsed.authToken : ''
    };
  } catch {
    return { ...DEFAULT_TEAM_BRAIN_CONFIG };
  }
}

function saveBrainConfig(config: TeamBrainConfig) {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(BRAIN_CONFIG_KEY, JSON.stringify(config));
  } catch {
    // ignore storage errors
  }
}

/** ACP updates resend the call with empty/null fields; keep what the initial call already told us. */
function mergeToolCall(prev: ToolCallRecord, next: ToolCallRecord): ToolCallRecord {
  const genericTitle = !next.title || next.title === 'Tool call';
  return {
    ...prev,
    title: genericTitle && prev.title ? prev.title : next.title,
    kind: next.kind || prev.kind,
    status: next.status || prev.status,
    input: next.input ?? prev.input,
    output: next.output ?? prev.output,
    diff: next.diff ?? prev.diff
  };
}

function errMessage(e: unknown): string {
  return (e as any)?.message || 'Team backend unreachable';
}

class TeamStore {
  private rawPersonas = $state<TeamPersona[]>([]);
  messages = $state<TeamMessage[]>([]);
  chatOutcomes = $state<TeamChatOutcome[]>([]);
  selectedPersona = $state<string>('all');
  builderOpen = $state(false);
  draftSessions = $state<BotDraftSession[]>(loadBotDraftSessions());
  activeDraftId = $state<string | null>(null);
  brainConfig = $state<TeamBrainConfig>(loadBrainConfig());
  connectionStatus = $state<TeamConnectionStatus>('disconnected');
  connectionError = $state<string | null>(null);
  isLoading = $state(false);
  runningPersonaIds = $state<string[]>([]);
  runningDetails = $state<Record<string, string>>({});
  replyPendingPersonaId = $state<string | null>(null);
  /** Card currently launching a chat (UI double-click guard). */
  startingCardId = $state<string | null>(null);
  /** ISO timestamp of the newest persona message the user has seen in the Team view. */
  lastSeenAt = $state<string>(loadLastSeenAt());
  /** Newest-first trigger records seen over WS or fetched per persona. */
  recentTriggers = $state<TeamTrigger[]>([]);
  /** Last trigger update, surfaced as a subtle activity line until it fades. */
  latestTriggerActivity = $state<TeamTrigger | null>(null);
  private triggerActivityTimer: ReturnType<typeof setTimeout> | null = null;
  /** In-flight replies keyed by persona id, fed by team_stream_* events. */
  liveStreams = $state<Record<string, TeamLiveStream>>({});

  private generation = 0;
  private initPromise: Promise<void> | null = null;
  private socket: WebSocket | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private replyTimer: ReturnType<typeof setTimeout> | null = null;
  private reconnectAttempts = 0;
  private hasOpenedSocket = false;
  /** Bumped on every WS runner / persona-reply event so in-flight POST handlers can detect races. */
  private runnerSeq = new Map<string, number>();
  private personaReplySeq = 0;
  private draftAborts = new Map<string, AbortController>();
  private draftListeners = new Set<(event: BotDraftEvent) => void>();

  private personasView = $derived.by(() =>
    this.rawPersonas.map((p) =>
      this.runningPersonaIds.includes(p.id) && p.status !== 'running'
        ? { ...p, status: 'running' as const }
        : p
    )
  );

  get personas(): TeamPersona[] {
    return this.personasView;
  }

  get isAnyRunning(): boolean {
    return this.runningPersonaIds.length > 0;
  }

  /** Active drafts shown in the Bots sidebar (excludes finalized sessions). */
  get sidebarDrafts(): BotDraftSession[] {
    return this.draftSessions.filter((d) => !d.createdPersona);
  }

  get activeDraft(): BotDraftSession | null {
    if (!this.activeDraftId) return null;
    return this.draftSessions.find((d) => d.id === this.activeDraftId) ?? null;
  }

  get hasUnreadDrafts(): boolean {
    return this.draftSessions.some((d) => !d.createdPersona && d.hasUnread);
  }

  get hasActiveDraftWork(): boolean {
    return this.draftSessions.some((d) => !d.createdPersona && (d.thinking || d.creating));
  }

  /** The builder doubles as the empty state, so it shows with zero personas even when not opened. */
  get builderVisible(): boolean {
    return (
      this.builderOpen ||
      this.activeDraftId !== null ||
      (!this.isLoading &&
        this.personas.length === 0 &&
        this.selectedPersona === 'all' &&
        this.connectionStatus !== 'error')
    );
  }

  private personaIdSet = $derived(new Set(this.rawPersonas.map((p) => p.id)));

  get pendingCount(): number {
    let count = 0;
    for (const msg of this.messages) {
      if (
        msg.actionCard?.status === 'pending' &&
        msg.personaId != null &&
        this.personaIdSet.has(msg.personaId)
      ) {
        count += 1;
      }
    }
    return count;
  }

  get filteredMessages(): TeamMessage[] {
    if (this.selectedPersona === 'all') {
      return this.messages.filter(
        (m) => m.authorKind === 'user' || (m.personaId != null && this.personaIdSet.has(m.personaId))
      );
    }
    const selected = this.selectedPersona;
    // Unscoped user messages predate 1:1 threads; they only belong to a bot's DM when it is the only bot.
    const includeLegacy = this.rawPersonas.length === 1;
    return this.messages.filter(
      (m) =>
        m.personaId === selected ||
        (includeLegacy && m.authorKind === 'user' && m.personaId == null)
    );
  }

  liveStreamFor(personaId: string): TeamLiveStream | undefined {
    const stream = this.liveStreams[personaId];
    if (!stream) return undefined;
    const hasContent = stream.text.length > 0 || stream.toolCalls.length > 0 || stream.thoughts.length > 0;
    return hasContent ? stream : undefined;
  }

  /** Streams to render in the current feed: the selected bot's, or every bot's in 'all'. */
  get visibleLiveStreams(): TeamLiveStream[] {
    if (this.selectedPersona !== 'all') {
      const stream = this.liveStreamFor(this.selectedPersona);
      return stream ? [stream] : [];
    }
    return Object.keys(this.liveStreams)
      .filter((id) => this.personaIdSet.has(id))
      .map((id) => this.liveStreamFor(id))
      .filter((s): s is TeamLiveStream => s !== undefined)
      .sort((a, b) => a.startedAt - b.startedAt);
  }

  /** Compat for the prototype Team panel. */
  get hasNonDefaultState(): boolean {
    return (
      this.messages.some((m) => m.authorKind === 'user') ||
      this.messages.some((m) => m.actionCard && m.actionCard.status !== 'pending')
    );
  }

  /** Persona messages newer than the last time the Team view was open. */
  get unreadCount(): number {
    const seen = this.lastSeenAt;
    let count = 0;
    for (const msg of this.messages) {
      if (
        msg.authorKind === 'persona' &&
        msg.personaId != null &&
        this.personaIdSet.has(msg.personaId) &&
        msg.createdAt > seen
      ) {
        count += 1;
      }
    }
    return count;
  }

  get hasUnread(): boolean {
    return this.unreadCount > 0;
  }

  unreadCountByPersona(personaId: string): number {
    const seen = this.lastSeenAt;
    let count = 0;
    for (const msg of this.messages) {
      if (msg.authorKind === 'persona' && msg.personaId === personaId && msg.createdAt > seen) {
        count += 1;
      }
    }
    return count;
  }

  /** Called while the Team workspace is visible so new messages don't count as unread. */
  markSeen(): void {
    let newest = this.lastSeenAt;
    for (const msg of this.messages) {
      if (msg.authorKind === 'persona' && msg.createdAt > newest) newest = msg.createdAt;
    }
    if (newest === this.lastSeenAt) return;
    this.lastSeenAt = newest;
    saveLastSeenAt(newest);
  }

  triggersForPersona(personaId: string | 'all'): TeamTrigger[] {
    if (personaId === 'all') return this.recentTriggers;
    return this.recentTriggers.filter((t) => t.personaId === personaId);
  }

  activeTriggerFor(personaId: string): TeamTrigger | undefined {
    return this.recentTriggers.find(
      (t) => t.personaId === personaId && (t.status === 'running' || t.status === 'queued')
    );
  }

  pendingCountByPersona(personaId: string): number {
    let count = 0;
    for (const msg of this.messages) {
      if (msg.personaId === personaId && msg.actionCard?.status === 'pending') count += 1;
    }
    return count;
  }

  getPersona(id?: string | null): TeamPersona | undefined {
    if (!id) return undefined;
    return this.personasView.find((p) => p.id === id);
  }

  isPersonaRunning(id: string): boolean {
    return this.runningPersonaIds.includes(id);
  }

  setFilter(filter: string): void {
    this.selectedPersona = filter;
    this.builderOpen = false;
    this.activeDraftId = null;
    this.pruneCompletedDrafts();
  }

  openPersonaBuilder(): void {
    this.selectedPersona = 'all';
    this.activeDraftId = null;
    this.builderOpen = true;
    this.pruneCompletedDrafts();
  }

  openDraft(draftId: string): void {
    const exists = this.draftSessions.some((d) => d.id === draftId);
    this.selectedPersona = 'all';
    this.builderOpen = true;
    this.activeDraftId = exists ? draftId : null;
    if (exists) {
      this.patchDraft(draftId, { hasUnread: false });
    }
    this.pruneCompletedDrafts(this.activeDraftId);
  }

  closePersonaBuilder(): void {
    this.builderOpen = false;
    this.activeDraftId = null;
    this.pruneCompletedDrafts();
  }

  markActiveDraftSeen(): void {
    if (!this.activeDraftId) return;
    const draft = this.draftSessions.find((d) => d.id === this.activeDraftId);
    if (!draft?.hasUnread) return;
    this.patchDraft(draft.id, { hasUnread: false });
  }

  onDraftEvent(listener: (event: BotDraftEvent) => void): () => void {
    this.draftListeners.add(listener);
    return () => {
      this.draftListeners.delete(listener);
    };
  }

  updateDraftInput(draftId: string, text: string): void {
    const existing = this.draftSessions.find((d) => d.id === draftId);
    if (!existing || existing.inputText === text) return;
    this.patchDraft(draftId, { inputText: text });
    saveBotDraftSessions(this.draftSessions);
  }

  async sendBuilderMessage(
    rawText: string,
    draftId?: string | null,
    opts?: { clearInput?: boolean }
  ): Promise<string | null> {
    const text = rawText.trim();
    if (!text) return null;

    let session = draftId ? this.draftSessions.find((d) => d.id === draftId) : undefined;
    if (session && (session.thinking || session.creating)) {
      return session.id;
    }

    if (!session || session.createdPersona) {
      if (session?.createdPersona) {
        this.removeDraftSession(session.id);
      }
      session = createBotDraftSession(text);
      this.draftSessions = [session, ...this.draftSessions];
      this.selectedPersona = 'all';
      this.builderOpen = true;
      this.activeDraftId = session.id;
    }

    const now = new Date().toISOString();
    const userEntry: BotDraftEntry = {
      id: newBuilderId('user'),
      role: 'user',
      content: text
    };
    const nextPatch: Partial<BotDraftSession> = {
      entries: [...session.entries, userEntry],
      errorText: null,
      hasUnread: false,
      updatedAt: now
    };
    if (opts?.clearInput) nextPatch.inputText = '';
    this.patchDraft(session.id, nextPatch);
    saveBotDraftSessions(this.draftSessions);

    await this.runBuilderRequest(session.id);
    return session.id;
  }

  async retryBuilderDraft(draftId: string): Promise<void> {
    const session = this.draftSessions.find((d) => d.id === draftId);
    if (!session || session.thinking || session.creating || session.createdPersona) return;
    if (!session.entries.some((e) => e.role === 'user')) return;
    await this.runBuilderRequest(draftId);
  }

  stopDraftThinking(draftId: string): void {
    const ctrl = this.draftAborts.get(draftId);
    if (ctrl) {
      this.draftAborts.delete(draftId);
      ctrl.abort();
    }
    this.patchDraft(draftId, { thinking: false });
  }

  discardDraft(draftId: string): void {
    const ctrl = this.draftAborts.get(draftId);
    if (ctrl) {
      this.draftAborts.delete(draftId);
      ctrl.abort();
    }
    this.removeDraftSession(draftId);
    if (this.activeDraftId === draftId) {
      this.activeDraftId = null;
    }
    saveBotDraftSessions(this.draftSessions);
  }

  async createPersonaFromDraft(
    draftId: string,
    draftOverride?: PersonaBuilderDraft
  ): Promise<TeamPersona | null> {
    const session = this.draftSessions.find((d) => d.id === draftId);
    const draft = draftOverride ?? session?.currentDraft ?? null;
    if (!session || !draft || session.creating || session.createdPersona) return null;

    this.patchDraft(draftId, { creating: true, errorText: null, hasUnread: false });
    try {
      const persona = await this.createPersona(draftToPersonaInput(draft));
      const latest = this.draftSessions.find((d) => d.id === draftId);
      if (latest) {
        const createdEntry: BotDraftEntry = {
          id: newBuilderId('created'),
          role: 'assistant',
          content: `**${persona.name}** (${persona.role}) is live in your bots! You can open their workspace to message them, run a check, or refine their setup anytime.`,
          createdPersona: persona
        };
        this.patchDraft(draftId, {
          entries: [...latest.entries, createdEntry],
          createdPersona: persona,
          creating: false,
          hasUnread: false,
          updatedAt: new Date().toISOString()
        });
        saveBotDraftSessions(this.draftSessions);
      }
      this.emitDraftEvent({ kind: 'draft_created', draftId, persona });
      return persona;
    } catch (err) {
      const message = err instanceof Error && err.message ? err.message : 'Failed to create bot';
      this.patchDraft(draftId, { creating: false, errorText: message });
      saveBotDraftSessions(this.draftSessions);
      this.emitDraftEvent({ kind: 'draft_error', draftId, message });
      return null;
    }
  }

  personaBuilderChat(
    input: PersonaBuilderChatInput,
    signal?: AbortSignal
  ): Promise<PersonaBuilderChatResponse> {
    return apiPersonaBuilderChat(this.target(), input, signal);
  }

  /** True when a chat was started from a Team card or already reported to the Brain. */
  isTrackedChat(chatId: string): boolean {
    return (
      this.chatOutcomes.some((o) => o.chatId === chatId) ||
      this.messages.some((m) => m.actionCard?.startedChatId === chatId)
    );
  }

  cardIdForChat(chatId: string): string | null {
    const msg = this.messages.find((m) => m.actionCard?.startedChatId === chatId);
    if (msg?.actionCard) return msg.actionCard.id;
    return this.chatOutcomes.find((o) => o.chatId === chatId)?.cardId ?? null;
  }

  // --- Lifecycle ---------------------------------------------------------------

  init(): Promise<void> {
    if (this.initPromise) return this.initPromise;
    const run = (async () => {
      await this.refresh();
      if (this.brainConfig.mode === 'remote') this.connectRemoteSocket();
    })();
    this.initPromise = run;
    void run.finally(() => {
      if (this.initPromise === run) this.initPromise = null;
    });
    return run;
  }

  async refresh(): Promise<void> {
    const gen = this.generation;
    this.isLoading = true;
    if (this.connectionStatus !== 'connected') this.connectionStatus = 'connecting';
    try {
      const state = await fetchTeamState(resolveTeamTarget(this.brainConfig));
      if (gen !== this.generation) return;
      this.applyState(state);
      this.connectionStatus = 'connected';
      this.connectionError = null;
    } catch (e) {
      if (gen !== this.generation) return;
      this.connectionStatus = 'error';
      this.connectionError = errMessage(e);
    } finally {
      if (gen === this.generation) this.isLoading = false;
    }
  }

  async setBrainConfig(config: TeamBrainConfig): Promise<void> {
    const next: TeamBrainConfig = {
      mode: config.mode,
      remoteUrl: normalizeRemoteUrl(config.remoteUrl),
      authToken: config.authToken.trim()
    };
    saveBrainConfig(next);
    this.disconnect();
    this.brainConfig = next;
    this.applyState({
      personas: [],
      messages: [],
      chatOutcomes: [],
      runner: { runningPersonaIds: [], lastTickAt: null }
    });
    this.selectedPersona = 'all';
    this.abortAllDraftRequests();
    this.recentTriggers = [];
    this.latestTriggerActivity = null;
    this.liveStreams = {};
    this.clearReplyPending();
    await this.refresh();
    if (next.mode === 'remote') this.connectRemoteSocket();
  }

  testConnection(config: TeamBrainConfig): Promise<TeamConnectionTestResult> {
    return apiTestConnection(config);
  }

  disconnect(): void {
    this.generation += 1;
    this.initPromise = null;
    this.hasOpenedSocket = false;
    this.reconnectAttempts = 0;
    this.closeSocket();
    if (this.triggerActivityTimer) {
      clearTimeout(this.triggerActivityTimer);
      this.triggerActivityTimer = null;
    }
    this.clearReplyPending();
    this.liveStreams = {};
    this.connectionStatus = 'disconnected';
    this.isLoading = false;
  }

  // --- Actions -----------------------------------------------------------------

  async sendUserMessage(text: string): Promise<void> {
    const trimmed = text.trim();
    if (!trimmed) return;
    const personaId = this.selectedPersona !== 'all' ? this.selectedPersona : undefined;
    const replySeqBefore = this.personaReplySeq;
    const res = await apiPostTeamMessage(this.target(), trimmed, personaId);
    this.upsertMessage(res.userMessage);
    // The persona reply can arrive over WS before the POST resolves; don't re-arm the indicator then.
    if (res.replyPending && this.personaReplySeq === replySeqBefore) {
      this.setReplyPending(personaId ?? 'all');
    }
  }

  /** Compat for the prototype Team panel. */
  postUserMessage(text: string): void {
    void this.sendUserMessage(text).catch((e) => {
      this.connectionError = errMessage(e);
    });
  }

  async markCardStarted(
    cardId: string,
    chatId: string | null,
    chatTitle?: string,
    projectName?: string | null
  ): Promise<void> {
    const before = this.findCard(cardId);
    if (!before) return;
    this.patchCard(cardId, { status: 'started', startedChatId: chatId });
    try {
      const card = await apiSetCardStatus(this.target(), cardId, 'started', chatId);
      this.applyCard(card);
    } catch (e) {
      this.connectionError = errMessage(e);
    }
    if (!chatId) return;
    await this.reportChatOutcome({
      chatId,
      title: chatTitle || before.title,
      projectName,
      status: 'started',
      cardId
    });
  }

  dismissCard(cardId: string): Promise<void> {
    return this.setCardStatus(cardId, 'dismissed');
  }

  restoreCard(cardId: string): Promise<void> {
    return this.setCardStatus(cardId, 'pending');
  }

  approveCard(cardId: string): Promise<void> {
    return this.setCardStatus(cardId, 'approved');
  }

  async triggerPersona(personaId: string, input: TriggerPersonaInput): Promise<TriggerPersonaResult> {
    const res = await triggerPersona(this.target(), personaId, input);
    // team_trigger_updated can arrive before the POST resolves; never overwrite the real record.
    const alreadyKnown = this.recentTriggers.some((t) => t.id === res.triggerId);
    if (res.status !== 'deduped' && res.triggerId && !alreadyKnown) {
      const now = new Date().toISOString();
      this.upsertTrigger({
        id: res.triggerId,
        personaId: res.personaId,
        source: input.source ?? 'manual',
        event: input.event,
        payload: input.payload ?? null,
        dedupeKey: input.dedupeKey ?? null,
        status: res.status === 'started' ? 'running' : 'queued',
        error: null,
        messageId: null,
        createdAt: now,
        startedAt: res.status === 'started' ? now : null,
        finishedAt: null
      });
    }
    return res;
  }

  async loadTriggers(personaId: string, limit = 20): Promise<void> {
    const triggers = await listTriggers(this.target(), personaId, limit);
    for (const t of [...triggers].reverse()) this.upsertTrigger(t, false);
  }

  async stopPersona(personaId: string): Promise<boolean> {
    const res = await stopPersona(this.target(), personaId);
    return res.stopped;
  }

  async postAsPersona(personaId: string, input: PostAsPersonaInput): Promise<TeamMessage> {
    const msg = await postAsPersona(this.target(), personaId, input);
    this.upsertMessage(msg);
    return msg;
  }

  async runPersona(personaId: string): Promise<void> {
    const target = this.target();
    const wasRunning = this.isPersonaRunning(personaId);
    const seqBefore = this.runnerSeq.get(personaId) ?? 0;
    // Mark before the await: the runner can finish (WS running:false) before the POST resolves.
    this.setRunning(personaId, true);
    const rollback = () => {
      if (!wasRunning && (this.runnerSeq.get(personaId) ?? 0) === seqBefore) {
        this.setRunning(personaId, false);
      }
    };
    try {
      const res = await apiRunPersona(target, personaId);
      if (!res.started) rollback();
    } catch (e) {
      rollback();
      throw e;
    }
  }

  async runAllPersonas(): Promise<void> {
    const target = this.target();
    const marked = this.rawPersonas
      .filter((p) => p.enabled && !this.isPersonaRunning(p.id))
      .map((p) => ({ id: p.id, seq: this.runnerSeq.get(p.id) ?? 0 }));
    for (const { id } of marked) this.setRunning(id, true);
    const rollback = (keep: Set<string>) => {
      for (const { id, seq } of marked) {
        if (!keep.has(id) && (this.runnerSeq.get(id) ?? 0) === seq) this.setRunning(id, false);
      }
    };
    try {
      const res = await apiRunAll(target);
      rollback(res.started ? new Set(res.personaIds) : new Set());
    } catch (e) {
      rollback(new Set());
      throw e;
    }
  }

  async createPersona(input: UpsertPersonaInput): Promise<TeamPersona> {
    const persona = await apiCreatePersona(this.target(), input);
    this.upsertPersona(persona);
    return persona;
  }

  async updatePersona(id: string, patch: Partial<UpsertPersonaInput>): Promise<TeamPersona> {
    const persona = await apiUpdatePersona(this.target(), id, patch);
    this.upsertPersona(persona);
    return persona;
  }

  async deletePersona(id: string): Promise<void> {
    await apiDeletePersona(this.target(), id);
    this.removePersona(id);
  }

  async reportChatOutcome(input: TeamChatOutcomeInput): Promise<void> {
    const optimistic: TeamChatOutcome = {
      chatId: input.chatId,
      title: input.title,
      projectName: input.projectName ?? null,
      status: input.status,
      summary: input.summary ?? null,
      cardId: input.cardId ?? null,
      updatedAt: new Date().toISOString()
    };
    this.upsertOutcome(optimistic);
    try {
      this.upsertOutcome(await apiPostChatOutcome(this.target(), input));
    } catch (e) {
      this.connectionError = errMessage(e);
    }
  }

  async resetDemo(): Promise<void> {
    const state = await apiResetTeam(this.target());
    this.applyState(state);
    this.selectedPersona = 'all';
    this.clearReplyPending();
  }

  // --- WS ----------------------------------------------------------------------

  handleWsEvent(ev: any): void {
    if (!ev || typeof ev.type !== 'string') return;
    switch (ev.type) {
      case 'team_message_created': {
        if (!ev.message) return;
        const msg = mapMessage(ev.message);
        this.upsertMessage(msg);
        if (msg.authorKind === 'persona') {
          this.personaReplySeq += 1;
          this.clearReplyPending();
          if (msg.personaId) this.clearLiveStream(msg.personaId);
        }
        return;
      }
      case 'team_card_updated': {
        if (ev.card) this.applyCard(mapCard(ev.card));
        return;
      }
      case 'team_persona_updated': {
        if (ev.persona) this.upsertPersona(mapPersona(ev.persona));
        return;
      }
      case 'team_persona_deleted': {
        if (typeof ev.persona_id === 'string') this.removePersona(ev.persona_id);
        return;
      }
      case 'team_runner_status': {
        if (typeof ev.persona_id !== 'string') return;
        this.runnerSeq.set(ev.persona_id, (this.runnerSeq.get(ev.persona_id) ?? 0) + 1);
        const detail = typeof ev.detail === 'string' && ev.detail.trim() ? ev.detail.trim() : null;
        this.setRunning(ev.persona_id, Boolean(ev.running), detail);
        if (!ev.running) this.clearLiveStream(ev.persona_id);
        return;
      }
      case 'team_trigger_updated': {
        if (!ev.trigger) return;
        const trigger = mapTrigger(ev.trigger);
        this.upsertTrigger(trigger);
        if (
          (trigger.status === 'done' || trigger.status === 'failed') &&
          this.liveStreams[trigger.personaId]?.triggerId === trigger.id
        ) {
          this.clearLiveStream(trigger.personaId);
        }
        return;
      }
      case 'team_stream_delta': {
        if (typeof ev.persona_id !== 'string' || typeof ev.delta !== 'string') return;
        const stream = this.streamFor(ev.persona_id, ev.trigger_id);
        this.setLiveStream({ ...stream, text: stream.text + ev.delta });
        return;
      }
      case 'team_stream_tool_call': {
        if (typeof ev.persona_id !== 'string' || !ev.tool_call || typeof ev.tool_call !== 'object') return;
        const toolCall = mapToolCall(ev.tool_call);
        if (!toolCall.id) return;
        const stream = this.streamFor(ev.persona_id, ev.trigger_id);
        const idx = stream.toolCalls.findIndex((tc) => tc.id === toolCall.id);
        const toolCalls =
          idx === -1
            ? [...stream.toolCalls, toolCall]
            : stream.toolCalls.map((tc, i) => (i === idx ? mergeToolCall(tc, toolCall) : tc));
        this.setLiveStream({ ...stream, toolCalls });
        return;
      }
      case 'team_stream_thought': {
        if (typeof ev.persona_id !== 'string' || typeof ev.thought !== 'string') return;
        const stream = this.streamFor(ev.persona_id, ev.trigger_id);
        this.setLiveStream({ ...stream, thoughts: [...stream.thoughts, ev.thought] });
        return;
      }
      case 'team_stream_route': {
        if (typeof ev.persona_id !== 'string') return;
        const route = mapTurnRoute(ev.route);
        if (!route) return;
        const stream = this.streamFor(ev.persona_id, ev.trigger_id);
        this.setLiveStream({ ...stream, route });
        return;
      }
      case 'team_reset': {
        this.liveStreams = {};
        void this.refresh();
        return;
      }
    }
  }

  // --- Internals ---------------------------------------------------------------

  private target() {
    return resolveTeamTarget(this.brainConfig);
  }

  /** Current stream for the persona, or a fresh one when a new trigger starts streaming. */
  private streamFor(personaId: string, rawTriggerId: unknown): TeamLiveStream {
    const triggerId = typeof rawTriggerId === 'string' ? rawTriggerId : '';
    const existing = this.liveStreams[personaId];
    if (existing && existing.triggerId === triggerId) return existing;
    return { personaId, triggerId, text: '', toolCalls: [], thoughts: [], route: null, startedAt: Date.now() };
  }

  private setLiveStream(stream: TeamLiveStream) {
    this.liveStreams = { ...this.liveStreams, [stream.personaId]: stream };
  }

  private clearLiveStream(personaId: string) {
    if (!(personaId in this.liveStreams)) return;
    const next = { ...this.liveStreams };
    delete next[personaId];
    this.liveStreams = next;
  }

  private emitDraftEvent(event: BotDraftEvent) {
    for (const listener of this.draftListeners) {
      try {
        listener(event);
      } catch {
        // isolate listener errors
      }
    }
  }

  private patchDraft(draftId: string, patch: Partial<BotDraftSession>) {
    const idx = this.draftSessions.findIndex((d) => d.id === draftId);
    if (idx === -1) return;
    const next = [...this.draftSessions];
    next[idx] = { ...next[idx], ...patch };
    this.draftSessions = next;
  }

  private removeDraftSession(draftId: string) {
    this.draftSessions = this.draftSessions.filter((d) => d.id !== draftId);
  }

  private pruneCompletedDrafts(keepId?: string | null) {
    if (!this.draftSessions.some((d) => d.createdPersona && d.id !== keepId)) return;
    this.draftSessions = this.draftSessions.filter((d) => !d.createdPersona || d.id === keepId);
  }

  private abortAllDraftRequests() {
    for (const [id, ctrl] of this.draftAborts.entries()) {
      ctrl.abort();
      this.patchDraft(id, { thinking: false });
    }
    this.draftAborts.clear();
  }

  private async runBuilderRequest(draftId: string): Promise<void> {
    const session = this.draftSessions.find((d) => d.id === draftId);
    if (!session) return;

    const history: PersonaBuilderMessage[] = session.entries
      .filter((e) => !e.createdPersona)
      .map((e) => ({ role: e.role, content: e.content }));

    const prevCtrl = this.draftAborts.get(draftId);
    prevCtrl?.abort();

    const ctrl = new AbortController();
    this.draftAborts.set(draftId, ctrl);
    this.patchDraft(draftId, {
      thinking: true,
      errorText: null,
      updatedAt: new Date().toISOString()
    });

    try {
      const res = await this.personaBuilderChat(
        {
          sessionId: session.sessionId,
          messages: history,
          draft: session.currentDraft
        },
        ctrl.signal
      );

      if (this.draftAborts.get(draftId) !== ctrl) return;
      const latest = this.draftSessions.find((d) => d.id === draftId);
      if (!latest) return;

      const nextDraft = res.draft ?? latest.currentDraft;
      const assistantEntry: BotDraftEntry = {
        id: newBuilderId('asst'),
        role: 'assistant',
        content: res.reply,
        draft: res.draft,
        suggestions: res.suggestions
      };
      const updatedSession: BotDraftSession = {
        ...latest,
        currentDraft: nextDraft,
        entries: [...latest.entries, assistantEntry],
        thinking: false,
        hasUnread: !(res.createNow && res.draft),
        updatedAt: new Date().toISOString()
      };
      this.patchDraft(draftId, updatedSession);
      this.draftAborts.delete(draftId);
      saveBotDraftSessions(this.draftSessions);

      if (res.createNow && res.draft) {
        await this.createPersonaFromDraft(draftId, res.draft);
      } else {
        this.emitDraftEvent({
          kind: 'draft_ready',
          draftId,
          name: draftDisplayName(updatedSession)
        });
      }
    } catch (err: any) {
      if (this.draftAborts.get(draftId) === ctrl) {
        this.draftAborts.delete(draftId);
      }
      if (err?.name === 'AbortError') {
        this.patchDraft(draftId, { thinking: false });
        return;
      }
      const message =
        err instanceof Error && err.message ? err.message : 'Could not reach Bot Builder';
      this.patchDraft(draftId, { thinking: false, errorText: message });
      saveBotDraftSessions(this.draftSessions);
      this.emitDraftEvent({ kind: 'draft_error', draftId, message });
    }
  }

  private applyState(state: TeamState) {
    this.rawPersonas = state.personas;
    this.messages = state.messages;
    this.chatOutcomes = state.chatOutcomes;
    this.runningPersonaIds = state.runner.runningPersonaIds;
    // A refresh can land after the final reply; drop streams for bots that are no longer running.
    const running = new Set(state.runner.runningPersonaIds);
    const stale = Object.keys(this.liveStreams).filter((id) => !running.has(id));
    for (const id of stale) this.clearLiveStream(id);
    if (this.selectedPersona !== 'all' && !state.personas.some((p) => p.id === this.selectedPersona)) {
      this.selectedPersona = 'all';
    }
  }

  private findCard(cardId: string): TeamActionCard | undefined {
    return this.messages.find((m) => m.actionCard?.id === cardId)?.actionCard ?? undefined;
  }

  private patchCard(cardId: string, patch: Partial<TeamActionCard>) {
    this.messages = this.messages.map((msg) =>
      msg.actionCard?.id === cardId ? { ...msg, actionCard: { ...msg.actionCard, ...patch } } : msg
    );
  }

  private applyCard(card: TeamActionCard) {
    this.messages = this.messages.map((msg) => {
      if (msg.actionCard?.id !== card.id) return msg;
      return { ...msg, actionCard: card };
    });
  }

  private upsertTrigger(trigger: TeamTrigger, announce = true) {
    const rest = this.recentTriggers.filter((t) => t.id !== trigger.id);
    this.recentTriggers = [trigger, ...rest]
      .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
      .slice(0, MAX_RECENT_TRIGGERS);
    if (!announce) return;
    this.latestTriggerActivity = trigger;
    if (this.triggerActivityTimer) clearTimeout(this.triggerActivityTimer);
    this.triggerActivityTimer = null;
    if (trigger.status === 'done' || trigger.status === 'failed') {
      this.triggerActivityTimer = setTimeout(() => {
        if (this.latestTriggerActivity?.id === trigger.id) this.latestTriggerActivity = null;
        this.triggerActivityTimer = null;
      }, TRIGGER_ACTIVITY_MS);
    }
  }

  private async setCardStatus(
    cardId: string,
    status: Exclude<TeamCardStatus, 'started'>
  ): Promise<void> {
    const before = this.findCard(cardId);
    if (!before) return;
    this.patchCard(cardId, { status });
    try {
      this.applyCard(await apiSetCardStatus(this.target(), cardId, status));
    } catch (e) {
      this.patchCard(cardId, { status: before.status });
      throw e;
    }
  }

  private upsertMessage(msg: TeamMessage) {
    const idx = this.messages.findIndex((m) => m.id === msg.id);
    if (idx === -1) {
      this.messages = [...this.messages, msg].sort((a, b) => a.createdAt.localeCompare(b.createdAt));
      return;
    }
    const next = [...this.messages];
    next[idx] = msg;
    this.messages = next;
  }

  private upsertPersona(persona: TeamPersona) {
    const idx = this.rawPersonas.findIndex((p) => p.id === persona.id);
    if (idx === -1) {
      this.rawPersonas = [...this.rawPersonas, persona];
      return;
    }
    const next = [...this.rawPersonas];
    next[idx] = persona;
    this.rawPersonas = next;
  }

  private removePersona(id: string) {
    this.rawPersonas = this.rawPersonas.filter((p) => p.id !== id);
    this.messages = this.messages.filter((m) => m.personaId !== id);
    this.recentTriggers = this.recentTriggers.filter((t) => t.personaId !== id);
    this.runningPersonaIds = this.runningPersonaIds.filter((x) => x !== id);
    this.clearLiveStream(id);
    if (this.selectedPersona === id) this.selectedPersona = 'all';
  }

  private upsertOutcome(outcome: TeamChatOutcome) {
    const rest = this.chatOutcomes.filter((o) => o.chatId !== outcome.chatId);
    this.chatOutcomes = [outcome, ...rest];
  }

  private setRunning(personaId: string, running: boolean, detail?: string | null) {
    const has = this.runningPersonaIds.includes(personaId);
    if (running && !has) this.runningPersonaIds = [...this.runningPersonaIds, personaId];
    if (!running && has) this.runningPersonaIds = this.runningPersonaIds.filter((x) => x !== personaId);
    if (!running) {
      if (personaId in this.runningDetails) {
        const next = { ...this.runningDetails };
        delete next[personaId];
        this.runningDetails = next;
      }
    } else if (detail) {
      this.runningDetails = { ...this.runningDetails, [personaId]: detail };
    }
  }

  private setReplyPending(personaId: string) {
    this.replyPendingPersonaId = personaId;
    if (this.replyTimer) clearTimeout(this.replyTimer);
    this.replyTimer = setTimeout(() => this.clearReplyPending(), REPLY_PENDING_TIMEOUT_MS);
  }

  private clearReplyPending() {
    this.replyPendingPersonaId = null;
    if (this.replyTimer) {
      clearTimeout(this.replyTimer);
      this.replyTimer = null;
    }
  }

  // --- Remote WebSocket --------------------------------------------------------

  private connectRemoteSocket() {
    if (this.brainConfig.mode !== 'remote') return;
    if (
      this.socket &&
      (this.socket.readyState === WebSocket.OPEN || this.socket.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    const gen = this.generation;
    let socket: WebSocket;
    try {
      socket = new WebSocket(getTeamWsUrl(this.target()));
    } catch (e) {
      // Invalid or missing URL is deterministic: surface it, don't retry.
      this.connectionStatus = 'error';
      this.connectionError = errMessage(e);
      return;
    }
    this.socket = socket;

    socket.onopen = () => {
      if (gen !== this.generation) return;
      this.reconnectAttempts = 0;
      if (this.pingTimer) clearInterval(this.pingTimer);
      this.pingTimer = setInterval(() => {
        if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ type: 'ping' }));
      }, 25_000);
      // Events missed while the socket was down are recovered by a full refresh.
      if (this.hasOpenedSocket || this.connectionStatus !== 'connected') void this.refresh();
      this.hasOpenedSocket = true;
    };

    socket.onmessage = (ev) => {
      if (gen !== this.generation || typeof ev.data !== 'string') return;
      try {
        const parsed = JSON.parse(ev.data);
        if (typeof parsed?.type === 'string' && parsed.type.startsWith('team_')) {
          this.handleWsEvent(parsed);
        }
      } catch {
        // ignore malformed frames
      }
    };

    socket.onclose = () => {
      // A stale socket must not touch timers owned by its successor.
      if (gen !== this.generation) return;
      if (this.socket === socket) this.socket = null;
      if (this.pingTimer) {
        clearInterval(this.pingTimer);
        this.pingTimer = null;
      }
      if (this.connectionStatus === 'connected') this.connectionStatus = 'disconnected';
      this.scheduleReconnect(gen);
    };
  }

  private scheduleReconnect(gen: number) {
    if (this.reconnectTimer || gen !== this.generation) return;
    const delay = Math.min(1000 * Math.pow(1.6, this.reconnectAttempts), 15_000);
    this.reconnectAttempts += 1;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      if (gen === this.generation) this.connectRemoteSocket();
    }, delay);
  }

  private closeSocket() {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.pingTimer) {
      clearInterval(this.pingTimer);
      this.pingTimer = null;
    }
    if (this.socket) {
      const socket = this.socket;
      this.socket = null;
      try {
        socket.close();
      } catch {
        // ignore
      }
    }
  }
}

export const teamStore = new TeamStore();
