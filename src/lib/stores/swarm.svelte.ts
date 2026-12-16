import { untrack } from 'svelte';
import * as swarmApi from '../swarmApi';
import { resolveAttachmentUrl } from '../api';
import { applyBoardPostToSnapshot } from '../clankCard';
import {
  resolveSwarmMemberAvatar,
  resolveSwarmMemberAvatars,
  type SwarmMemberAvatar
} from '../robotAvatars';
import type {
  AddSwarmMemberRequest,
  AddSwarmMemberResponse,
  SwarmBackendKind,
  SwarmBoardFocus,
  SwarmBoardMessage,
  SwarmChannel,
  SwarmEvent,
  SwarmEventPayload,
  SwarmMember,
  SwarmMemberState,
  SwarmMembersFilter,
  SwarmMeta,
  SwarmModelsResponse,
  SwarmSnapshot,
  SwarmSubTab,
  SwarmVisualState
} from '../swarmTypes';
import { wsClient } from '../ws';

export type SwarmAlert =
  | { kind: 'stall'; swarm_id: string; seq: number; target: string; reason: string; at: number }
  | { kind: 'quota'; swarm_id: string; member: string; pool: string; detail: string; at: number };

export type SwarmAlertListener = (alert: SwarmAlert) => void;

export interface SwarmBoardViewState {
  searchQuery: string;
  postFilter: string;
  authorFilter: string | null;
  scrollTop: number;
}

export const DEFAULT_SWARM_BOARD_VIEW_STATE: SwarmBoardViewState = {
  searchQuery: '',
  postFilter: 'all',
  authorFilter: null,
  scrollTop: 0
};

const SNAPSHOT_REFRESH_DEBOUNCE_MS = 500;
const LIST_REFRESH_DEBOUNCE_MS = 200;
const MAX_ALERTS = 50;
/** A working member with no activity update for this long is treated as stalled. */
const STALE_WORKING_MS = 5 * 60_000;
const CLOCK_TICK_MS = 30_000;

export const SWARM_STATE_GLYPH: Record<SwarmVisualState, string> = {
  working: '●',
  waiting: '○',
  stopped: '■',
  killed: '✕',
  attention: '▲'
};

export const SWARM_STATE_LABEL: Record<SwarmVisualState, string> = {
  working: 'Working',
  waiting: 'Waiting',
  stopped: 'Stopped',
  killed: 'Killed',
  attention: 'Needs attention'
};

const URGENCY: Record<SwarmVisualState, number> = {
  attention: 0,
  working: 1,
  waiting: 2,
  stopped: 3,
  killed: 4
};

export function swarmUrgency(v: SwarmVisualState): number {
  return URGENCY[v];
}

/** "just now", "4m ago", "2h ago", "3d ago" — empty for unparsable input. */
export function relativeTime(iso: string | null | undefined, nowMs: number): string {
  const t = iso ? Date.parse(iso) : NaN;
  if (Number.isNaN(t)) return '';
  const secs = Math.max(0, (nowMs - t) / 1000);
  if (secs < 45) return 'just now';
  if (secs < 3600) return `${Math.max(1, Math.round(secs / 60))}m ago`;
  if (secs < 86_400) return `${Math.floor(secs / 3600)}h ago`;
  return `${Math.floor(secs / 86_400)}d ago`;
}

/** Most recent sign of life for a member: its last post or last activity update. */
export function lastActiveAt(m: Pick<SwarmMember, 'last_post_at' | 'activity'>): string | null {
  const post = timeOf(m.last_post_at ?? undefined);
  const act = timeOf(m.activity?.updated_at);
  if (!post && !act) return null;
  return post >= act ? m.last_post_at : (m.activity?.updated_at ?? null);
}

/** Image source for a screenshot path, or null when it can't be previewed. */
export function swarmShotSrc(path: string): string | null {
  const p = path.trim();
  if (!p) return null;
  if (/^(https?:|data:image\/|blob:)/i.test(p)) return p;
  if (p.startsWith('/api/')) return resolveAttachmentUrl(p);
  if (p.startsWith('file://')) return p;
  if (p.startsWith('/')) return `file://${encodeURI(p)}`;
  return null;
}

/** Remaining-quota strings like "40%" or "40% left" → 40; null when not a percentage. */
export function parseQuotaPct(s: string | null | undefined): number | null {
  const m = s ? /(\d+(?:\.\d+)?)\s*%/.exec(s) : null;
  return m ? Math.max(0, Math.min(100, Number(m[1]))) : null;
}

export function quotaLevel(pct: number | null): 'ok' | 'low' | 'critical' | 'unknown' {
  if (pct === null) return 'unknown';
  if (pct > 50) return 'ok';
  if (pct >= 15) return 'low';
  return 'critical';
}

function errMsg(e: unknown, fallback: string): string {
  return (e as { message?: string } | null)?.message || fallback;
}

function timeOf(iso: string | undefined): number {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? 0 : t;
}

function sortSwarms(list: SwarmMeta[]): SwarmMeta[] {
  return [...list].sort((a, b) => {
    const d = timeOf(b.created_at) - timeOf(a.created_at);
    if (d !== 0) return d;
    return timeOf(b.updated_at) - timeOf(a.updated_at);
  });
}

function upsertByName<T extends { name: string }>(list: T[], item: T): T[] {
  const idx = list.findIndex((x) => x.name === item.name);
  if (idx < 0) return [...list, item];
  return [...list.slice(0, idx), item, ...list.slice(idx + 1)];
}

export class SwarmStore {
  // --- Swarm list ---
  swarms = $state<SwarmMeta[]>([]);
  loadingList = $state(false);
  listError = $state<string | null>(null);

  // --- Selected swarm snapshot ---
  selectedSwarmId = $state<string | null>(null);
  snapshot = $state<SwarmSnapshot | null>(null);
  loadingSnapshot = $state(false);
  snapshotError = $state<string | null>(null);

  // --- Model catalog ---
  modelsCatalog = $state<SwarmModelsResponse | null>(null);
  loadingModels = $state(false);
  modelsError = $state<string | null>(null);

  // --- View state ---
  activeSubTab = $state<SwarmSubTab>('overview');
  /** Board channel filter: a channel name (default `main`) or `all`. */
  selectedChannel = $state<string>('main');

  // --- Misc ---
  /** Last error from a user-triggered action (post / stop / kill / ...). */
  actionError = $state<string | null>(null);
  /** Recent stall / quota alerts across all swarms (newest last). */
  alerts = $state<SwarmAlert[]>([]);
  /** Pending deep link into the Board; the Board consumes and clears it. */
  boardFocus = $state<SwarmBoardFocus | null>(null);
  /** Members tab filter, settable from the header / Overview attention chips. */
  membersFilter = $state<SwarmMembersFilter>('all');
  /** Text for the panel's single polite `role="status"` region. */
  announcement = $state('');
  /** Coarse clock (30s) so relative times and the stale-working check stay fresh. */
  nowMs = $state(Date.now());

  // --- Chat scoping ---
  currentChatId = $state<string | null>(null);
  private allowUnscopedSelection = $state(false);

  // --- Derived ---
  /** Every known swarm, including CLI-launched clanks with `chat_id === null`. */
  allSwarms = $derived<SwarmMeta[]>(this.swarms);
  chatSwarms = $derived<SwarmMeta[]>(
    this.currentChatId ? this.swarms.filter((s) => s.chat_id === this.currentChatId) : []
  );
  activeSwarmMeta = $derived<SwarmMeta | null>(
    this.allowUnscopedSelection
      ? (this.swarms.find((s) => s.id === this.selectedSwarmId) ??
          (this.snapshot && this.snapshot.meta.id === this.selectedSwarmId
            ? this.snapshot.meta
            : null))
      : (this.chatSwarms.find((s) => s.id === this.selectedSwarmId) ??
          (this.snapshot &&
          this.snapshot.meta.id === this.selectedSwarmId &&
          this.currentChatId !== null &&
          this.snapshot.meta.chat_id === this.currentChatId
            ? this.snapshot.meta
            : null))
  );
  liveSwarmCount = $derived(this.chatSwarms.filter((s) => s.status === 'live').length);
  hasLiveSwarm = $derived(this.liveSwarmCount > 0);
  chatAlerts = $derived<SwarmAlert[]>(
    this.alerts.filter((a) => this.chatSwarms.some((s) => s.id === a.swarm_id))
  );
  /** Total count of members/alerts needing attention across all swarms. */
  totalAttentionCount = $derived.by(() => {
    const swarmIds = new Set<string>();
    for (const s of this.swarms) swarmIds.add(s.id);
    for (const a of this.alerts) swarmIds.add(a.swarm_id);
    if (this.snapshot) swarmIds.add(this.snapshot.meta.id);
    let total = 0;
    for (const id of swarmIds) {
      total += this.attentionCountForSwarm(id);
    }
    return total;
  });
  /** Stall alerts for the selected swarm, newest per target. */
  private stallAlertAt = $derived.by(() => {
    const map = new Map<string, number>();
    for (const a of this.alerts) {
      if (a.kind === 'stall' && a.swarm_id === this.selectedSwarmId) {
        map.set(a.target, Math.max(map.get(a.target) ?? 0, a.at));
      }
    }
    return map;
  });
  /** member name -> human-readable reason it needs attention (absent when fine). */
  attentionByName = $derived.by(() => {
    const map = new Map<string, string>();
    for (const m of this.snapshot?.members ?? []) {
      const reason = this.computeAttention(m);
      if (reason) map.set(m.name, reason);
    }
    return map;
  });
  /** Non-killed workers bucketed by visual state (attention wins over the raw state). */
  memberCounts = $derived.by(() => {
    const counts: Record<SwarmVisualState, number> = {
      working: 0,
      waiting: 0,
      stopped: 0,
      killed: 0,
      attention: 0
    };
    for (const m of this.snapshot?.members ?? []) {
      if (m.name === 'coordinator') continue;
      counts[this.visualState(m)] += 1;
    }
    return counts;
  });
  /** Board messages of the active snapshot filtered by `selectedChannel`. */
  boardMessages = $derived<SwarmBoardMessage[]>(
    (this.snapshot?.board ?? []).filter(
      (m) => this.selectedChannel === 'all' || m.channel === this.selectedChannel
    )
  );

  private lastAlertAt = 0;
  private announceTimer: ReturnType<typeof setTimeout> | null = null;
  private clockTimer: ReturnType<typeof setInterval> | null = null;
  private clockUsers = 0;
  private boardReadMarks = new Map<string, number>();
  private autoSelected = false;
  private snapshotRequestId = 0;
  private snapshotTimer: ReturnType<typeof setTimeout> | null = null;
  private listTimer: ReturnType<typeof setTimeout> | null = null;
  private selectedByChat = new Map<string, string>();
  private subTabByChat = new Map<string, SwarmSubTab>();
  private channelByChat = new Map<string, string>();
  private boardViewStateBySwarm = new Map<string, SwarmBoardViewState>();
  private alertListeners = new Set<SwarmAlertListener>();

  /** Subscribe to new stall/quota alerts as they arrive. Returns an unsubscribe function. */
  onAlert(listener: SwarmAlertListener): () => void {
    this.alertListeners.add(listener);
    return () => {
      this.alertListeners.delete(listener);
    };
  }

  /** Count distinct targets/members needing attention for a specific swarm. */
  attentionCountForSwarm(swarmId: string | null | undefined): number {
    if (!swarmId) return 0;
    const targets = new Set<string>();
    for (const alert of this.alerts) {
      if (alert.swarm_id !== swarmId) continue;
      targets.add(alert.kind === 'stall' ? alert.target : alert.member);
    }
    if (this.snapshot && this.snapshot.meta.id === swarmId) {
      for (const name of this.attentionByName.keys()) {
        targets.add(name);
      }
    }
    return targets.size;
  }

  /** Total attention count across all swarms linked to `chatId`. */
  attentionCountForChat(chatId: string | null | undefined): number {
    if (!chatId) return 0;
    let total = 0;
    for (const swarm of this.swarms) {
      if (swarm.chat_id === chatId) {
        total += this.attentionCountForSwarm(swarm.id);
      }
    }
    return total;
  }

  /** Persisted Board tab UI state (`searchQuery`, `postFilter`, `authorFilter`, `scrollTop`) per swarm. */
  getBoardViewState(swarmId: string | null | undefined): SwarmBoardViewState {
    if (!swarmId) return { ...DEFAULT_SWARM_BOARD_VIEW_STATE };
    const saved = this.boardViewStateBySwarm.get(swarmId);
    return saved ? { ...saved } : { ...DEFAULT_SWARM_BOARD_VIEW_STATE };
  }

  setBoardViewState(swarmId: string, patch: Partial<SwarmBoardViewState>): void {
    if (!swarmId) return;
    const current = this.getBoardViewState(swarmId);
    this.boardViewStateBySwarm.set(swarmId, { ...current, ...patch });
  }

  clearBoardViewState(swarmId: string): void {
    this.boardViewStateBySwarm.delete(swarmId);
  }

  /** Newest swarm linked to the given chat, if any. */
  linkedSwarmForChat(chatId: string | null | undefined): SwarmMeta | null {
    if (!chatId) return null;
    return this.swarms.find((s) => s.chat_id === chatId) ?? null;
  }

  /** All swarms linked to the given chat, newest first. */
  swarmsForChat(chatId: string | null | undefined): SwarmMeta[] {
    if (!chatId) return [];
    return this.swarms.filter((s) => s.chat_id === chatId);
  }

  // ---------------------------------------------------------------------------
  // Attention & display state
  // ---------------------------------------------------------------------------

  private computeAttention(m: SwarmMember): string | null {
    if (m.state === 'killed') return null;
    if (m.last_error) return 'error';
    if (m.quota_exhausted) return 'quota exhausted';
    const stallAt = this.stallAlertAt.get(m.name);
    if (stallAt && stallAt > timeOf(m.last_post_at ?? undefined)) return 'stalled';
    if (m.state === 'working') {
      const since = timeOf(m.activity?.updated_at) || timeOf(m.updated_at);
      if (since && this.nowMs - since > STALE_WORKING_MS) return 'no activity for 5m+';
    }
    return null;
  }

  /** Reason the member needs attention, or null. */
  attention(member: Pick<SwarmMember, 'name'> | string): string | null {
    const name = typeof member === 'string' ? member : member.name;
    return this.attentionByName.get(name) ?? null;
  }

  visualState(m: { name: string; state: SwarmMemberState }): SwarmVisualState {
    if (m.state === 'killed') return 'killed';
    return this.attentionByName.has(m.name) ? 'attention' : m.state;
  }

  memberByName(name: string): SwarmMember | null {
    return this.snapshot?.members.find((m) => m.name === name) ?? null;
  }

  /** Distinct themed robot avatars for every member of the active clank. */
  memberAvatars = $derived.by<Record<string, SwarmMemberAvatar>>(() => {
    const snap = this.snapshot;
    if (!snap) return {};
    const names: string[] = ['coordinator'];
    for (const m of snap.members) names.push(m.name);
    for (const c of snap.overview.team) names.push(c.name);
    for (const t of snap.overview.threads) {
      for (const task of t.tasks) names.push(task.member);
    }
    return resolveSwarmMemberAvatars(snap.meta.id, names);
  });

  memberAvatar(name: string): SwarmMemberAvatar {
    const hit = this.memberAvatars[name];
    if (hit) return hit;
    return resolveSwarmMemberAvatar(this.snapshot?.meta.id ?? 'clank', name);
  }

  /** Start the shared 30s clock; returns a release function (ref-counted). */
  useClock(): () => void {
    this.clockUsers += 1;
    if (!this.clockTimer) {
      this.nowMs = Date.now();
      this.clockTimer = setInterval(() => (this.nowMs = Date.now()), CLOCK_TICK_MS);
    }
    return () => {
      this.clockUsers = Math.max(0, this.clockUsers - 1);
      if (this.clockUsers === 0 && this.clockTimer) {
        clearInterval(this.clockTimer);
        this.clockTimer = null;
      }
    };
  }

  /** Polite screen-reader announcement; re-announces identical text by clearing first. */
  announce(text: string) {
    if (this.announceTimer) clearTimeout(this.announceTimer);
    this.announcement = '';
    this.announceTimer = setTimeout(() => {
      this.announceTimer = null;
      this.announcement = text;
    }, 60);
  }

  /** Switch to the Board and ask it to jump to a post (`seq`) or filter by `author`. */
  focusBoard(focus: SwarmBoardFocus) {
    this.boardFocus = { ...focus };
    this.setActiveSubTab('board');
  }

  /** Switch to Members, optionally filtered to members needing attention. */
  openMembers(filter: SwarmMembersFilter = 'all') {
    this.membersFilter = filter;
    this.setActiveSubTab('members');
  }

  /** Board seq the user had read up to when they last left the Board for this swarm. */
  boardReadMark(swarmId: string): number | undefined {
    return this.boardReadMarks.get(swarmId);
  }

  setBoardReadMark(swarmId: string, seq: number) {
    this.boardReadMarks.set(swarmId, Math.max(seq, this.boardReadMarks.get(swarmId) ?? 0));
  }

  // ---------------------------------------------------------------------------
  // Loading
  // ---------------------------------------------------------------------------

  async refreshSwarms(): Promise<void> {
    this.loadingList = true;
    try {
      const list = await swarmApi.listSwarms();
      this.swarms = sortSwarms(list);
      this.listError = null;
      if (this.selectedSwarmId && !this.swarms.some((s) => s.id === this.selectedSwarmId)) {
        this.selectedSwarmId = null;
        this.snapshot = null;
        this.autoSelected = false;
        this.allowUnscopedSelection = false;
      }
      if (!this.allowUnscopedSelection) {
        await this.syncForChat(this.currentChatId);
      } else if (this.selectedSwarmId && !this.snapshot) {
        await this.refreshSnapshot(this.selectedSwarmId);
      }
    } catch (e) {
      this.listError = errMsg(e, 'Failed to load clanks');
    } finally {
      this.loadingList = false;
    }
  }

  async selectSwarm(id: string | null, opts: { auto?: boolean } = {}): Promise<void> {
    this.autoSelected = !!opts.auto;
    if (id && this.currentChatId && !opts.auto) {
      this.selectedByChat.set(this.currentChatId, id);
    }
    if (id === this.selectedSwarmId) {
      if (id && !this.snapshot) await this.refreshSnapshot(id);
      return;
    }
    this.selectedSwarmId = id;
    this.snapshot = null;
    this.snapshotError = null;
    this.actionError = null;
    this.boardFocus = null;
    this.membersFilter = 'all';
    const savedChannel = this.currentChatId ? this.channelByChat.get(this.currentChatId) : undefined;
    this.selectedChannel = savedChannel ?? 'main';
    this.clearSnapshotTimer();
    if (id) {
      await this.refreshSnapshot(id);
    } else {
      this.loadingSnapshot = false;
    }
  }

  /**
   * Select any swarm by ID, including CLI-launched clanks (`chat_id === null`)
   * or clanks belonging to another chat.
   */
  async selectAnySwarm(swarmId: string): Promise<void> {
    if (!swarmId) return;
    this.allowUnscopedSelection = true;
    await this.selectSwarm(swarmId, { auto: false });
  }

  /**
   * Scope the active swarm selection strictly to `chatId`.
   * If `chatId` has linked swarms, selects the remembered or newest one for this chat.
   * If `chatId` is null (new chat) or has no linked swarms, clears the selection — never
   * falls back to another chat's swarm.
   */
  async syncForChat(chatId: string | null | undefined): Promise<void> {
    const nextChat = chatId ?? null;
    const chatChanged = nextChat !== this.currentChatId;
    this.currentChatId = nextChat;
    if (chatChanged) {
      this.allowUnscopedSelection = false;
    }

    if (chatChanged) {
      this.activeSubTab = (nextChat ? this.subTabByChat.get(nextChat) : undefined) ?? 'overview';
      this.selectedChannel = (nextChat ? this.channelByChat.get(nextChat) : undefined) ?? 'main';
      this.actionError = null;
    }

    const scoped = this.swarmsForChat(nextChat);
    if (scoped.length === 0) {
      if (this.selectedSwarmId !== null || this.snapshot !== null) {
        await this.selectSwarm(null, { auto: true });
      }
      return;
    }

    const rememberedId = nextChat ? this.selectedByChat.get(nextChat) : undefined;
    const preferred =
      (rememberedId && scoped.find((s) => s.id === rememberedId)) || scoped[0];
    const currentStillInChat =
      this.selectedSwarmId !== null && scoped.some((s) => s.id === this.selectedSwarmId);

    const shouldSwitch =
      chatChanged ||
      !currentStillInChat ||
      (this.autoSelected && this.selectedSwarmId !== preferred.id);

    if (shouldSwitch && this.selectedSwarmId !== preferred.id) {
      await this.selectSwarm(preferred.id, { auto: true });
    } else if (this.selectedSwarmId && !this.snapshot) {
      await this.refreshSnapshot(this.selectedSwarmId);
    }
  }

  /** Reload the full snapshot. `quiet` skips loading flags (used for debounced WS-driven syncs). */
  async refreshSnapshot(id?: string, opts: { quiet?: boolean } = {}): Promise<void> {
    const swarmId = id ?? this.selectedSwarmId;
    if (!swarmId) return;
    const requestId = ++this.snapshotRequestId;
    const showLoading = !opts.quiet && this.snapshot?.meta.id !== swarmId;
    if (showLoading) this.loadingSnapshot = true;
    try {
      const snap = await swarmApi.getSwarm(swarmId);
      if (requestId !== this.snapshotRequestId || this.selectedSwarmId !== swarmId) return;
      this.snapshot = snap;
      this.snapshotError = null;
      this.applyMeta(snap.meta);
    } catch (e) {
      if (requestId !== this.snapshotRequestId || this.selectedSwarmId !== swarmId) return;
      this.snapshotError = errMsg(e, 'Failed to load clank');
    } finally {
      if (requestId === this.snapshotRequestId) this.loadingSnapshot = false;
    }
  }

  async refreshModels(all = false): Promise<void> {
    this.loadingModels = true;
    try {
      this.modelsCatalog = await swarmApi.listSwarmModels(all);
      this.modelsError = null;
    } catch (e) {
      this.modelsError = errMsg(e, 'Failed to load clank models');
    } finally {
      this.loadingModels = false;
    }
  }

  // ---------------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------------

  /**
   * Post a board message to the selected swarm. Uses WS `swarm:post` when connected
   * (the `board_post` event echoes back), otherwise REST. `channel` defaults to the selected
   * channel (or the swarm default when viewing `all`).
   */
  async postMessage(text: string, channel?: string, author = 'coordinator'): Promise<boolean> {
    const swarmId = this.selectedSwarmId;
    const body = text.trim();
    if (!swarmId || !body) return false;
    const rawChannel = channel ?? this.selectedChannel;
    const resolvedChannel = rawChannel && rawChannel !== 'all' ? rawChannel : undefined;
    this.actionError = null;
    if (wsClient.isConnected) {
      const sent = wsClient.sendSwarmPost({
        swarm_id: swarmId,
        author,
        text: body,
        channel: resolvedChannel ?? null
      });
      if (sent) return true;
    }
    try {
      const msg = await swarmApi.postBoardMessage(swarmId, {
        author,
        text: body,
        channel: resolvedChannel ?? null
      });
      this.applyBoardPost(swarmId, msg);
      return true;
    } catch (e) {
      this.actionError = errMsg(e, 'Failed to post message');
      return false;
    }
  }

  async stopActiveSwarm(): Promise<boolean> {
    const swarmId = this.selectedSwarmId;
    if (!swarmId) return false;
    this.actionError = null;
    try {
      const meta = await swarmApi.stopSwarm(swarmId);
      this.applyMeta(meta);
      this.patchSnapshot(swarmId, (s) => {
        s.meta = { ...s.meta, ...meta };
        s.overview.status = meta.status;
      });
      void this.refreshSnapshot(swarmId, { quiet: true });
      return true;
    } catch (e) {
      this.actionError = errMsg(e, 'Failed to stop clank');
      return false;
    }
  }

  async renameActiveSwarm(title: string): Promise<void> {
    const swarmId = this.selectedSwarmId;
    const next = title.trim();
    if (!swarmId || !next) return;
    this.actionError = null;
    try {
      const meta = await swarmApi.updateSwarmTitle(swarmId, next);
      this.applyMeta(meta);
      this.patchSnapshot(swarmId, (s) => {
        s.meta.title = meta.title;
        s.overview.title = meta.title;
      });
    } catch (e) {
      this.actionError = errMsg(e, 'Failed to rename clank');
    }
  }

  async deleteSwarm(id: string): Promise<void> {
    this.actionError = null;
    try {
      await swarmApi.deleteSwarm(id);
      this.clearBoardViewState(id);
      this.swarms = this.swarms.filter((s) => s.id !== id);
      if (this.selectedSwarmId === id) {
        this.selectedSwarmId = null;
        this.snapshot = null;
        this.autoSelected = false;
        this.allowUnscopedSelection = false;
        await this.syncForChat(this.currentChatId);
      }
    } catch (e) {
      this.actionError = errMsg(e, 'Failed to delete clank');
    }
  }

  async killMember(name: string): Promise<boolean> {
    const swarmId = this.selectedSwarmId;
    if (!swarmId) return false;
    this.actionError = null;
    try {
      await swarmApi.killSwarmMember(swarmId, name);
      void this.refreshSnapshot(swarmId, { quiet: true });
      return true;
    } catch (e) {
      this.actionError = errMsg(e, `Failed to kill ${name}`);
      return false;
    }
  }

  async changeMemberModel(
    name: string,
    model: string,
    backend?: SwarmBackendKind,
    effort?: string,
    reason?: string
  ): Promise<boolean> {
    const swarmId = this.selectedSwarmId;
    if (!swarmId) return false;
    this.actionError = null;
    try {
      const member = await swarmApi.changeSwarmMemberModel(swarmId, name, {
        model,
        backend,
        effort,
        reason
      });
      this.patchSnapshot(swarmId, (s) => {
        s.members = upsertByName(s.members, member);
      });
      this.scheduleSnapshotRefresh(swarmId);
      return true;
    } catch (e) {
      this.actionError = errMsg(e, `Failed to change model for ${name}`);
      return false;
    }
  }

  async addMember(req: AddSwarmMemberRequest): Promise<AddSwarmMemberResponse | null> {
    const swarmId = this.selectedSwarmId;
    if (!swarmId) return null;
    this.actionError = null;
    try {
      const res = await swarmApi.addSwarmMember(swarmId, req);
      this.patchSnapshot(swarmId, (s) => {
        for (const m of res.members) s.members = upsertByName(s.members, m);
        for (const p of res.posts) {
          if (!s.board.some((b) => b.seq === p.seq)) s.board = [...s.board, p];
        }
      });
      this.scheduleSnapshotRefresh(swarmId);
      return res;
    } catch (e) {
      this.actionError = errMsg(e, 'Failed to add member');
      return null;
    }
  }

  setActiveSubTab(tab: SwarmSubTab) {
    this.activeSubTab = tab;
    if (this.currentChatId) {
      this.subTabByChat.set(this.currentChatId, tab);
    }
  }

  setSelectedChannel(channel: string) {
    this.selectedChannel = channel || 'main';
    if (this.currentChatId) {
      this.channelByChat.set(this.currentChatId, this.selectedChannel);
    }
  }

  clearChatViewState(chatId: string) {
    this.selectedByChat.delete(chatId);
    this.subTabByChat.delete(chatId);
    this.channelByChat.delete(chatId);
  }

  dismissAlert(at: number) {
    this.alerts = this.alerts.filter((a) => a.at !== at);
  }

  // ---------------------------------------------------------------------------
  // WebSocket events
  // ---------------------------------------------------------------------------

  /** Handle a `swarm:event` payload (`{ swarm_id, event }`). */
  handleWsEvent(payload: SwarmEventPayload): void {
    if (!payload || typeof payload.swarm_id !== 'string' || !payload.event) return;
    const { swarm_id: swarmId, event } = payload;

    this.applyEventToList(swarmId, event);

    if (event.type === 'stall_alert') {
      this.pushAlert({
        kind: 'stall',
        swarm_id: swarmId,
        seq: event.seq,
        target: event.target,
        reason: event.reason,
        at: Date.now()
      });
    } else if (event.type === 'quota_warning') {
      this.pushAlert({
        kind: 'quota',
        swarm_id: swarmId,
        member: event.member,
        pool: event.pool,
        detail: event.detail,
        at: Date.now()
      });
    }

    if (swarmId === this.selectedSwarmId && this.snapshot) {
      this.applyEventToSnapshot(swarmId, event);
    }
  }

  /** Re-sync everything after a WS reconnect (events may have been missed). */
  resyncAfterReconnect(): void {
    void this.refreshSwarms();
    if (this.selectedSwarmId) void this.refreshSnapshot(this.selectedSwarmId, { quiet: true });
  }

  // ---------------------------------------------------------------------------
  // Internals
  // ---------------------------------------------------------------------------

  private pushAlert(alert: SwarmAlert) {
    // `at` doubles as a unique key, so keep it strictly monotonic.
    this.lastAlertAt = Math.max(Date.now(), this.lastAlertAt + 1);
    const saved: SwarmAlert = { ...alert, at: this.lastAlertAt };
    this.alerts = [...this.alerts, saved].slice(-MAX_ALERTS);
    for (const listener of this.alertListeners) {
      try {
        listener(saved);
      } catch {
        // isolate listener errors
      }
    }
    if (typeof window !== 'undefined' && typeof CustomEvent !== 'undefined') {
      try {
        window.dispatchEvent(new CustomEvent<SwarmAlert>('clankers:swarm-alert', { detail: saved }));
      } catch {
        // ignore synthetic environment dispatch errors
      }
    }
  }

  private applyMeta(meta: SwarmMeta) {
    const idx = this.swarms.findIndex((s) => s.id === meta.id);
    if (idx < 0) {
      this.swarms = sortSwarms([...this.swarms, meta]);
    } else {
      this.swarms = [...this.swarms.slice(0, idx), { ...this.swarms[idx], ...meta }, ...this.swarms.slice(idx + 1)];
    }
  }

  private patchMeta(swarmId: string, patch: (m: SwarmMeta) => SwarmMeta): boolean {
    const idx = this.swarms.findIndex((s) => s.id === swarmId);
    if (idx < 0) return false;
    this.swarms = [...this.swarms.slice(0, idx), patch(this.swarms[idx]), ...this.swarms.slice(idx + 1)];
    return true;
  }

  private patchSnapshot(swarmId: string, fn: (s: SwarmSnapshot) => void) {
    if (!this.snapshot || this.snapshot.meta.id !== swarmId) return;
    fn(this.snapshot);
  }

  private applyBoardPost(swarmId: string, message: SwarmBoardMessage) {
    this.patchMeta(swarmId, (m) => ({
      ...m,
      head_seq: Math.max(m.head_seq, message.seq),
      updated_at: message.created_at || m.updated_at
    }));
    this.patchSnapshot(swarmId, (s) => {
      applyBoardPostToSnapshot(s, message);
    });
  }

  /** Update list metadata (status, head_seq, active_members, title) for any swarm. */
  private applyEventToList(swarmId: string, event: SwarmEvent) {
    const known = this.swarms.some((s) => s.id === swarmId);
    if (!known) {
      // Swarm created elsewhere (CLI / another client): pull the list.
      this.scheduleListRefresh();
      return;
    }
    switch (event.type) {
      case 'title_updated':
        this.patchMeta(swarmId, (m) => ({ ...m, title: event.title }));
        break;
      case 'swarm_status':
        this.patchMeta(swarmId, (m) => ({ ...m, status: event.status }));
        break;
      case 'live_status_updated':
        this.patchMeta(swarmId, (m) => ({
          ...m,
          live_status: event.live_status,
          updated_at: event.live_status?.updated_at ?? m.updated_at
        }));
        break;
      case 'board_post':
        this.patchMeta(swarmId, (m) => ({
          ...m,
          head_seq: Math.max(m.head_seq, event.message.seq),
          updated_at: event.message.created_at || m.updated_at
        }));
        break;
      case 'member_added':
        this.patchMeta(swarmId, (m) => ({ ...m, active_members: m.active_members + 1 }));
        break;
      case 'member_state':
        if (event.state === 'killed') {
          if (swarmId === this.selectedSwarmId && this.snapshot) {
            // recomputed from the snapshot in applyEventToSnapshot
          } else {
            this.scheduleListRefresh();
          }
        }
        break;
      default:
        break;
    }
  }

  private applyEventToSnapshot(swarmId: string, event: SwarmEvent) {
    const snap = this.snapshot;
    if (!snap) return;
    switch (event.type) {
      case 'title_updated':
        snap.meta.title = event.title;
        snap.overview.title = event.title;
        break;
      case 'plan_updated':
        snap.plan = event.plan;
        snap.overview = event.overview;
        break;
      case 'board_post':
        this.applyBoardPost(swarmId, event.message);
        break;
      case 'member_added':
        snap.members = upsertByName(snap.members, event.member);
        this.syncActiveMemberCount(swarmId);
        this.scheduleSnapshotRefresh(swarmId);
        break;
      case 'member_state': {
        this.updateMember(snap, event.name, (m) => {
          m.state = event.state;
          m.last_error = event.last_error;
          m.quota_exhausted = event.quota_exhausted;
          if (event.state !== 'working') m.activity = null;
        });
        for (const card of snap.overview.team) {
          if (card.name === event.name) {
            card.state = event.state;
            if (event.state !== 'working') card.activity = null;
          }
        }
        for (const node of snap.graph.nodes) {
          if (node.id === event.name) node.state = event.state;
        }
        if (event.state === 'killed') {
          this.syncActiveMemberCount(swarmId);
          this.scheduleSnapshotRefresh(swarmId);
        }
        break;
      }
      case 'member_activity':
        this.updateMember(snap, event.name, (m) => {
          m.activity = event.activity;
        });
        for (const card of snap.overview.team) {
          if (card.name === event.name) card.activity = event.activity;
        }
        break;
      case 'member_model_changed':
        this.updateMember(snap, event.name, (m) => {
          m.backend = event.backend;
          m.model = event.model;
          m.effort = event.effort;
        });
        for (const card of snap.overview.team) {
          if (card.name === event.name) {
            card.backend = event.backend;
            card.model = event.model;
          }
        }
        for (const node of snap.graph.nodes) {
          if (node.id === event.name) {
            node.backend = event.backend;
            node.model = event.model;
          }
        }
        // The event carries no `family`; re-fetch so cross-family switches stay accurate.
        this.scheduleSnapshotRefresh(swarmId);
        break;
      case 'member_usage':
        this.updateMember(snap, event.name, (m) => {
          m.usage = event.usage;
        });
        break;
      case 'channel_created':
      case 'channel_updated':
        snap.channels = this.upsertChannel(snap.channels, event.channel);
        break;
      case 'swarm_status':
        snap.meta.status = event.status;
        snap.overview.status = event.status;
        break;
      case 'live_status_updated':
        snap.meta.live_status = event.live_status;
        snap.overview.live_status = event.live_status;
        if (event.live_status?.updated_at) {
          snap.meta.updated_at = event.live_status.updated_at;
        }
        break;
      default:
        break;
    }
  }

  private updateMember(snap: SwarmSnapshot, name: string, fn: (m: SwarmMember) => void) {
    const member = snap.members.find((m) => m.name === name);
    if (member) fn(member);
  }

  private upsertChannel(list: SwarmChannel[], channel: SwarmChannel): SwarmChannel[] {
    const idx = list.findIndex((c) => c.name === channel.name);
    if (idx < 0) return [...list, channel];
    return [...list.slice(0, idx), channel, ...list.slice(idx + 1)];
  }

  private syncActiveMemberCount(swarmId: string) {
    const snap = this.snapshot;
    if (!snap || snap.meta.id !== swarmId) return;
    const active = snap.members.filter((m) => m.state !== 'killed').length;
    snap.meta.active_members = active;
    snap.overview.active_member_count = active;
    this.patchMeta(swarmId, (m) => ({ ...m, active_members: active }));
  }

  private scheduleSnapshotRefresh(swarmId: string) {
    if (this.snapshotTimer) clearTimeout(this.snapshotTimer);
    this.snapshotTimer = setTimeout(() => {
      this.snapshotTimer = null;
      if (this.selectedSwarmId === swarmId) {
        void this.refreshSnapshot(swarmId, { quiet: true });
      }
    }, SNAPSHOT_REFRESH_DEBOUNCE_MS);
  }

  private clearSnapshotTimer() {
    if (this.snapshotTimer) {
      clearTimeout(this.snapshotTimer);
      this.snapshotTimer = null;
    }
  }

  private scheduleListRefresh() {
    if (this.listTimer) return;
    this.listTimer = setTimeout(() => {
      this.listTimer = null;
      untrack(() => {
        void this.refreshSwarms();
      });
    }, LIST_REFRESH_DEBOUNCE_MS);
  }
}

export const swarmStore = new SwarmStore();
