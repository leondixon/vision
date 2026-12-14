import { describe, expect, test } from 'bun:test';
import { clankStatusLabel, clankSummaryLine, sortChatClanksForFeed } from '../src/lib/clankCard';
import type { SwarmMeta, SwarmSnapshot } from '../src/lib/swarmTypes';

function makeSwarm(overrides: Partial<SwarmMeta> = {}): SwarmMeta {
  return {
    id: 'clank-1',
    title: 'Build feature',
    repo_root: '/repo',
    chat_id: 'chat-1',
    status: 'live',
    head_seq: 0,
    active_members: 0,
    created_at: '2026-12-14T20:00:00Z',
    updated_at: '2026-12-14T20:00:00Z',
    ...overrides
  };
}

describe('clankStatusLabel', () => {
  test('formats known and unknown statuses', () => {
    expect(clankStatusLabel('live')).toBe('Live');
    expect(clankStatusLabel('done')).toBe('Done');
    expect(clankStatusLabel('stopped')).toBe('Stopped');
    expect(clankStatusLabel('paused')).toBe('Paused');
    expect(clankStatusLabel('')).toBe('Clank');
  });
});

describe('clankSummaryLine', () => {
  test('shows starting up for a fresh live clank with no members or posts', () => {
    expect(clankSummaryLine(makeSwarm())).toBe('Starting up…');
  });

  test('shows fallback for a finished clank with no posts or agents', () => {
    expect(clankSummaryLine(makeSwarm({ status: 'done' }))).toBe('Open to inspect state');
  });

  test('combines active members and posts from meta', () => {
    expect(clankSummaryLine(makeSwarm({ active_members: 3, head_seq: 12 }))).toBe(
      '3 active · 12 posts'
    );
    expect(clankSummaryLine(makeSwarm({ status: 'done', active_members: 1, head_seq: 1 }))).toBe(
      '1 agent · 1 post'
    );
  });

  test('prefers matching snapshot task progress and counts', () => {
    const meta = makeSwarm({ id: 'clank-1', active_members: 2, head_seq: 5 });
    const snapshot = {
      meta,
      overview: {
        id: 'clank-1',
        title: 'Build feature',
        status: 'live',
        goal: null,
        threads: [],
        team: [],
        screenshots: [],
        tasks_done: 2,
        tasks_total: 4,
        active_member_count: 3,
        board_count: 7
      }
    } as unknown as SwarmSnapshot;

    expect(clankSummaryLine(meta, snapshot)).toBe('3 active · 2/4 tasks · 7 posts');
  });

  test('ignores snapshot belonging to a different clank', () => {
    const meta = makeSwarm({ id: 'clank-1', active_members: 1, head_seq: 2 });
    const otherSnapshot = {
      meta: makeSwarm({ id: 'clank-other' }),
      overview: {
        tasks_done: 3,
        tasks_total: 3,
        active_member_count: 5,
        board_count: 99
      }
    } as unknown as SwarmSnapshot;

    expect(clankSummaryLine(meta, otherSnapshot)).toBe('1 active · 2 posts');
  });
});

describe('sortChatClanksForFeed', () => {
  test('orders clanks oldest to newest so the latest is at the bottom', () => {
    const newer = makeSwarm({ id: 'b', created_at: '2026-12-14T21:00:00Z' });
    const older = makeSwarm({ id: 'a', created_at: '2026-12-14T20:00:00Z' });
    expect(sortChatClanksForFeed([newer, older]).map((s) => s.id)).toEqual(['a', 'b']);
  });
});
