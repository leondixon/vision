import type { SwarmMeta, SwarmSnapshot } from './swarmTypes';

export function clankStatusLabel(status: string): string {
  const normalized = (status || '').toLowerCase();
  if (normalized === 'live') return 'Live';
  if (normalized === 'done') return 'Done';
  if (normalized === 'stopped') return 'Stopped';
  return normalized ? normalized.charAt(0).toUpperCase() + normalized.slice(1) : 'Clank';
}

/**
 * Compact 1-line status summary for the inline Clank launcher card in chat.
 * Intentionally concise so full clank state lives in the Clank UI drawer.
 */
export function clankSummaryLine(swarm: SwarmMeta, snapshot?: SwarmSnapshot | null): string {
  const parts: string[] = [];
  const isLive = swarm.status === 'live';
  const matchedSnap = snapshot && snapshot.meta.id === swarm.id ? snapshot : null;

  const activeMembers = matchedSnap?.overview.active_member_count ?? swarm.active_members ?? 0;
  if (activeMembers > 0) {
    parts.push(isLive ? `${activeMembers} active` : `${activeMembers} ${activeMembers === 1 ? 'agent' : 'agents'}`);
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
