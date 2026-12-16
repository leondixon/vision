import type { SwarmBoardMessage, SwarmMeta, SwarmSnapshot } from './swarmTypes';

export interface ClankCardSummaryOptions {
  attentionCount?: number;
}

export interface ClankCardSummary {
  statusLabel: string;
  summaryLine: string;
  liveStatus: string | null;
  isLive: boolean;
  activeMembers: number;
  tasksDone: number;
  tasksTotal: number;
  postCount: number;
  attentionCount: number;
  hasAttention: boolean;
}

/**
 * Shared human-readable formatter for swarm/clank status strings
 * (eliminates duplicated status label mapping across components).
 */
export function formatSwarmStatusLabel(status: string): string {
  const normalized = (status || '').toLowerCase().trim();
  if (normalized === 'live') return 'Live';
  if (normalized === 'done') return 'Done';
  if (normalized === 'stopped') return 'Stopped';
  return normalized ? normalized.charAt(0).toUpperCase() + normalized.slice(1) : 'Clank';
}

export function clankStatusLabel(status: string): string {
  return formatSwarmStatusLabel(status);
}

/**
 * Compact 1-line status summary for the inline Clank launcher card in chat.
 * Intentionally concise so full clank state lives in the Clank UI drawer.
 */
export function clankSummaryLine(
  swarm: SwarmMeta,
  snapshot?: SwarmSnapshot | null,
  opts?: ClankCardSummaryOptions
): string {
  const parts: string[] = [];
  const isLive = swarm.status === 'live';
  const matchedSnap = snapshot && snapshot.meta.id === swarm.id ? snapshot : null;
  const attentionCount = Math.max(0, Math.floor(opts?.attentionCount ?? 0));

  if (attentionCount > 0) {
    parts.push(attentionCount === 1 ? '1 needs attention' : `${attentionCount} need attention`);
  }

  const activeMembers = matchedSnap?.overview.active_member_count ?? swarm.active_members ?? 0;
  if (activeMembers > 0) {
    parts.push(
      isLive
        ? `${activeMembers} active`
        : `${activeMembers} ${activeMembers === 1 ? 'agent' : 'agents'}`
    );
  }

  const tasksTotal = matchedSnap?.overview.tasks_total ?? 0;
  const tasksDone = matchedSnap?.overview.tasks_done ?? 0;
  if (tasksTotal > 0) {
    parts.push(`${tasksDone}/${tasksTotal} tasks`);
  }

  const posts = matchedSnap?.overview.board_count ?? swarm.head_seq ?? 0;
  if (posts > 0) {
    parts.push(`${posts} ${posts === 1 ? 'post' : 'posts'}`);
  }

  if (parts.length > 0) {
    return parts.join(' · ');
  }

  return isLive ? 'Starting up…' : 'Open to inspect state';
}

/**
 * Structured summary for `ClankLaunchCard` including optional attention count.
 */
export function summarizeClankCard(
  swarm: SwarmMeta,
  snapshot?: SwarmSnapshot | null,
  opts?: ClankCardSummaryOptions
): ClankCardSummary {
  const matchedSnap = snapshot && snapshot.meta.id === swarm.id ? snapshot : null;
  const isLive = swarm.status === 'live';
  const activeMembers = matchedSnap?.overview.active_member_count ?? swarm.active_members ?? 0;
  const tasksDone = matchedSnap?.overview.tasks_done ?? 0;
  const tasksTotal = matchedSnap?.overview.tasks_total ?? 0;
  const postCount = matchedSnap?.overview.board_count ?? swarm.head_seq ?? 0;
  const attentionCount = Math.max(0, Math.floor(opts?.attentionCount ?? 0));
  const rawLiveStatus =
    matchedSnap?.overview.live_status?.text ??
    matchedSnap?.meta.live_status?.text ??
    swarm.live_status?.text ??
    null;
  const liveStatus = rawLiveStatus?.trim() ? rawLiveStatus.trim() : null;

  return {
    statusLabel: formatSwarmStatusLabel(swarm.status),
    summaryLine: clankSummaryLine(swarm, snapshot, opts),
    liveStatus,
    isLive,
    activeMembers,
    tasksDone,
    tasksTotal,
    postCount,
    attentionCount,
    hasAttention: attentionCount > 0
  };
}

function parseIsoMs(iso: string | undefined): number {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? 0 : t;
}

/**
 * Order chat-linked clanks chronologically (oldest -> newest) so the latest
 * clank appears at the bottom of the chat feed right above the streaming row.
 */
export function sortChatClanksForFeed(swarms: SwarmMeta[]): SwarmMeta[] {
  return [...swarms].sort((a, b) => {
    const d = parseIsoMs(a.created_at) - parseIsoMs(b.created_at);
    if (d !== 0) return d;
    return a.id.localeCompare(b.id);
  });
}

/**
 * Patches an incoming `board_post` message into an existing `SwarmSnapshot`
 * (deduplicated by `seq`), updating board history, overview counts/screenshots,
 * member `last_post_*`, graph node `post_count`, and graph `mention` edges so
 * live posts stay consistent without a redundant full snapshot refetch.
 */
export function applyBoardPostToSnapshot(
  snapshot: SwarmSnapshot,
  message: SwarmBoardMessage
): boolean {
  if (snapshot.board.some((b) => b.seq === message.seq)) return false;

  snapshot.board = [...snapshot.board, message].sort((a, b) => a.seq - b.seq);
  snapshot.meta.head_seq = Math.max(snapshot.meta.head_seq, message.seq);
  snapshot.overview.board_count = snapshot.board.length;

  if (message.screenshots && message.screenshots.length > 0) {
    const existingKeys = new Set(snapshot.overview.screenshots.map((sh) => `${sh.seq}:${sh.path}`));
    const added = message.screenshots.filter((sh) => !existingKeys.has(`${sh.seq}:${sh.path}`));
    if (added.length > 0) {
      snapshot.overview.screenshots = [...snapshot.overview.screenshots, ...added];
    }
  }

  const authorMember = snapshot.members.find((m) => m.name === message.author);
  if (authorMember) {
    authorMember.last_post_seq = Math.max(authorMember.last_post_seq ?? 0, message.seq);
    if (message.created_at) authorMember.last_post_at = message.created_at;
  }

  for (const node of snapshot.graph.nodes) {
    if (node.id === message.author) {
      node.post_count += 1;
    }
  }

  if (message.mentions && message.mentions.length > 0) {
    let edgesChanged = false;
    const nextEdges = [...snapshot.graph.edges];
    for (const to of message.mentions) {
      if (!to || to === 'all') continue;
      const idx = nextEdges.findIndex(
        (e) => e.kind === 'mention' && e.from === message.author && e.to === to
      );
      if (idx >= 0) {
        const prev = nextEdges[idx];
        nextEdges[idx] = {
          ...prev,
          count: prev.count + 1,
          last_seq: Math.max(prev.last_seq ?? 0, message.seq)
        };
      } else {
        nextEdges.push({
          from: message.author,
          to,
          kind: 'mention',
          count: 1,
          last_seq: message.seq
        });
      }
      edgesChanged = true;
    }
    if (edgesChanged) {
      snapshot.graph.edges = nextEdges;
    }
  }

  return true;
}
