import {
  DEFAULT_TEAM_BRAIN_CONFIG,
  apiCreatePersona,
  apiDeletePersona,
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
  mapCard,
  mapMessage,
  mapPersona,
  normalizeRemoteUrl,
  resolveTeamTarget
} from '../teamApi';
import type {
  TeamActionCard,
  TeamBrainConfig,
  TeamChatOutcome,
  TeamChatOutcomeInput,
  TeamConnectionStatus,
  TeamConnectionTestResult,
  TeamMessage,
  TeamPersona,
  TeamState,
  UpsertPersonaInput
} from '../teamTypes';

export type * from '../teamTypes';

/** @deprecated legacy alias until the Team panel renders store.personas */
export type PersonaId = string;

const BRAIN_CONFIG_KEY = 'clankers.teamBrainConfig.v1';
const REPLY_PENDING_TIMEOUT_MS = 90_000;

// Legacy static roster kept only until the Team panel renders store.personas.
export const TEAM_PERSONAS: Record<string, TeamPersona> = {
  pm: legacyPersona('pm', 'Maya', 'PM', 'MY', '#5e6ad2', 'online'),
  eng: legacyPersona('eng', 'Devon', 'Tech Lead', 'DV', '#3fb950', 'online'),
  qa: legacyPersona('qa', 'Sora', 'QA', 'SR', '#f59e0b', 'idle')
};
export const TEAM_PERSONA_LIST: TeamPersona[] = Object.values(TEAM_PERSONAS);

function legacyPersona(
  id: string,
  name: string,
  role: string,
  initials: string,
  accent: string,
  status: TeamPersona['status']
): TeamPersona {
  return {
    id,
    name,
    role,
    initials,
    accent,
    status,
    systemPrompt: '',
    enabled: true,
    scheduleMinutes: 0,
    sources: [],
    lastRunAt: null,
    isBuiltin: true
  };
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

function errMessage(e: unknown): string {
  return (e as any)?.message || 'Team backend unreachable';
}

class TeamStore {
  private rawPersonas = $state<TeamPersona[]>([]);
  messages = $state<TeamMessage[]>([]);
  chatOutcomes = $state<TeamChatOutcome[]>([]);
  selectedPersona = $state<string>('all');
  brainConfig = $state<TeamBrainConfig>(loadBrainConfig());
  connectionStatus = $state<TeamConnectionStatus>('disconnected');
  connectionError = $state<string | null>(null);
  isLoading = $state(false);
  runningPersonaIds = $state<string[]>([]);
  replyPendingPersonaId = $state<string | null>(null);
  /** Card currently launching a chat (UI double-click guard). */
  startingCardId = $state<string | null>(null);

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

  get pendingCount(): number {
    let count = 0;
    for (const msg of this.messages) {
      if (msg.actionCard?.status === 'pending') count += 1;
    }
    return count;
  }

  get filteredMessages(): TeamMessage[] {
    if (this.selectedPersona === 'all') return this.messages;
    return this.messages.filter(
      (m) => m.authorKind === 'user' || m.personaId === this.selectedPersona
    );
  }

  /** Compat for the prototype Team panel. */
  get hasNonDefaultState(): boolean {
    return (
      this.messages.some((m) => m.authorKind === 'user') ||
      this.messages.some((m) => m.actionCard && m.actionCard.status !== 'pending')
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
        this.setRunning(ev.persona_id, Boolean(ev.running));
        return;
      }
      case 'team_reset': {
        void this.refresh();
        return;
      }
    }
  }

  // --- Internals ---------------------------------------------------------------

  private target() {
    return resolveTeamTarget(this.brainConfig);
  }

  private applyState(state: TeamState) {
    this.rawPersonas = state.personas;
    this.messages = state.messages;
    this.chatOutcomes = state.chatOutcomes;
    this.runningPersonaIds = state.runner.runningPersonaIds;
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

  private async setCardStatus(cardId: string, status: 'pending' | 'dismissed'): Promise<void> {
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
    this.runningPersonaIds = this.runningPersonaIds.filter((x) => x !== id);
    if (this.selectedPersona === id) this.selectedPersona = 'all';
  }

  private upsertOutcome(outcome: TeamChatOutcome) {
    const rest = this.chatOutcomes.filter((o) => o.chatId !== outcome.chatId);
    this.chatOutcomes = [outcome, ...rest];
  }

  private setRunning(personaId: string, running: boolean) {
    const has = this.runningPersonaIds.includes(personaId);
    if (running && !has) this.runningPersonaIds = [...this.runningPersonaIds, personaId];
    if (!running && has) this.runningPersonaIds = this.runningPersonaIds.filter((x) => x !== personaId);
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
