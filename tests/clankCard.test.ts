import { describe, expect, test } from 'bun:test';
import {
  applyBoardPostToSnapshot,
  clankStatusLabel,
  clankSummaryLine,
  formatSwarmStatusLabel,
  sortChatClanksForFeed,
  summarizeClankCard
} from '../src/lib/clankCard';
import type { SwarmBoardMessage, SwarmMeta, SwarmSnapshot } from '../src/lib/swarmTypes';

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

describe('clankStatusLabel / formatSwarmStatusLabel', () => {
  test('formats known and unknown statuses identically', () => {
    expect(clankStatusLabel('live')).toBe('Live');
    expect(clankStatusLabel('done')).toBe('Done');
    expect(clankStatusLabel('stopped')).toBe('Stopped');
    expect(clankStatusLabel('paused')).toBe('Paused');
    expect(clankStatusLabel('')).toBe('Clank');

    expect(formatSwarmStatusLabel('LIVE')).toBe('Live');
    expect(formatSwarmStatusLabel('done')).toBe('Done');
    expect(formatSwarmStatusLabel('stopped')).toBe('Stopped');
    expect(formatSwarmStatusLabel('running')).toBe('Running');
    expect(formatSwarmStatusLabel('')).toBe('Clank');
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

describe('summarizeClankCard', () => {
  test('includes attentionCount and attention notice when attentionCount > 0', () => {
    const meta = makeSwarm({ active_members: 3, head_seq: 10 });
    const summary = summarizeClankCard(meta, null, { attentionCount: 2 });
    expect(summary.statusLabel).toBe('Live');
    expect(summary.attentionCount).toBe(2);
    expect(summary.hasAttention).toBe(true);
    expect(summary.summaryLine).toBe('2 need attention · 3 active · 10 posts');

    const single = summarizeClankCard(meta, null, { attentionCount: 1 });
    expect(single.summaryLine).toBe('1 needs attention · 3 active · 10 posts');

    const none = summarizeClankCard(meta);
    expect(none.attentionCount).toBe(0);
    expect(none.hasAttention).toBe(false);
    expect(none.summaryLine).toBe('3 active · 10 posts');
    expect(none.liveStatus).toBeNull();
  });

  test('surfaces trimmed liveStatus from snapshot overview or meta', () => {
    const meta = makeSwarm({
      live_status: {
        text: '  Reviewing NEX-153 and NEX-142  ',
        updated_at: '2026-12-16T16:00:00Z'
      }
    });
    expect(summarizeClankCard(meta).liveStatus).toBe('Reviewing NEX-153 and NEX-142');

    const snapshot = {
      meta,
      overview: {
        title: meta.title,
        status: 'live',
        live_status: {
          text: 'Integrating reviewed commits on main',
          updated_at: '2026-12-16T16:05:00Z'
        },
        goal: { title: 'Goal', line: '' },
        threads: [],
        team: [],
        screenshots: [],
        tasks_done: 1,
        tasks_total: 2,
        active_member_count: 2,
        board_count: 4
      }
    } as unknown as SwarmSnapshot;
    expect(summarizeClankCard(meta, snapshot).liveStatus).toBe(
      'Integrating reviewed commits on main'
    );

    const blankMeta = makeSwarm({
      live_status: { text: '   ', updated_at: '2026-12-16T16:00:00Z' }
    });
    expect(summarizeClankCard(blankMeta).liveStatus).toBeNull();
  });
});

describe('applyBoardPostToSnapshot', () => {
  function makeSnapshot(): SwarmSnapshot {
    const meta = makeSwarm({ id: 'clank-1', head_seq: 1 });
    return {
      meta,
      overview: {
        title: meta.title,
        status: 'live',
        goal: { title: 'Goal', line: 'Ship it' },
        tasks_done: 0,
        tasks_total: 1,
        threads: [],
        team: [],
        screenshots: [],
        board_count: 1,
        active_member_count: 2
      },
      plan: { goal: { title: 'Goal', line: 'Ship it' }, tasks: {}, threads: [] },
      members: [
        {
          name: 'worker-a',
          role: 'Engineer',
          group_name: null,
          added_by: 'coordinator',
          backend: 'agy',
          model: 'neon',
          effort: 'high',
          family: 'gemini',
          workspace_mode: 'share',
          workspace_path: '/tmp/a',
          git_branch: 'swarm/a',
          state: 'working',
          session_id: null,
          channels: ['main'],
          default_channel: 'main',
          mentions_only: false,
          last_read_seq: 1,
          last_post_seq: 1,
          last_post_at: '2026-12-15T10:00:00Z',
          last_error: null,
          quota_exhausted: false,
          activity: null,
          usage: {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            thinking_tokens: 0,
            cost_usd: 0,
            turns: 0
          },
          created_at: '2026-12-15T09:50:00Z',
          updated_at: '2026-12-15T10:00:00Z'
        }
      ],
      channels: [],
      board: [
        {
          seq: 1,
          channel: 'main',
          author: 'coordinator',
          text: '@worker-a start',
          mentions: ['worker-a'],
          channel_mentions: [],
          seq_refs: [],
          is_done: false,
          is_stall: false,
          screenshots: [],
          created_at: '2026-12-15T10:00:00Z'
        }
      ],
      graph: {
        nodes: [
          {
            id: 'coordinator',
            label: 'Coordinator',
            role: 'coordinator',
            backend: 'agy',
            model: 'host',
            family: 'other',
            state: 'working',
            added_by: '',
            group_name: null,
            post_count: 1
          },
          {
            id: 'worker-a',
            label: 'worker-a',
            role: 'Engineer',
            backend: 'agy',
            model: 'neon',
            family: 'gemini',
            state: 'working',
            added_by: 'coordinator',
            group_name: null,
            post_count: 0
          }
        ],
        edges: [
          { from: 'coordinator', to: 'worker-a', kind: 'spawn', count: 1, last_seq: null },
          { from: 'coordinator', to: 'worker-a', kind: 'mention', count: 1, last_seq: 1 }
        ]
      }
    };
  }

  test('increments post_count, creates and increments graph mention edges, skips @all, and deduplicates seq', () => {
    const snap = makeSnapshot();

    const msg2: SwarmBoardMessage = {
      seq: 2,
      channel: 'main',
      author: 'worker-a',
      text: '@coordinator @all done!',
      mentions: ['coordinator', 'all'],
      channel_mentions: [],
      seq_refs: [],
      is_done: true,
      is_stall: false,
      screenshots: [],
      created_at: '2026-12-15T10:05:00Z'
    };

    expect(applyBoardPostToSnapshot(snap, msg2)).toBe(true);
    expect(snap.board.length).toBe(2);
    expect(snap.meta.head_seq).toBe(2);
    expect(snap.overview.board_count).toBe(2);
    expect(snap.members[0].last_post_seq).toBe(2);
    expect(snap.members[0].last_post_at).toBe('2026-12-15T10:05:00Z');
    expect(snap.graph.nodes.find((n) => n.id === 'worker-a')?.post_count).toBe(1);

    // New mention edge worker-a -> coordinator created; @all skipped
    expect(
      snap.graph.edges.find(
        (e) => e.kind === 'mention' && e.from === 'worker-a' && e.to === 'coordinator'
      )
    ).toEqual({
      from: 'worker-a',
      to: 'coordinator',
      kind: 'mention',
      count: 1,
      last_seq: 2
    });
    expect(snap.graph.edges.some((e) => e.to === 'all')).toBe(false);

    // Duplicate seq 2 is ignored (no double increment)
    expect(applyBoardPostToSnapshot(snap, msg2)).toBe(false);
    expect(snap.graph.nodes.find((n) => n.id === 'worker-a')?.post_count).toBe(1);
    expect(
      snap.graph.edges.find(
        (e) => e.kind === 'mention' && e.from === 'worker-a' && e.to === 'coordinator'
      )?.count
    ).toBe(1);

    // Subsequent mention on an existing edge increments count and updates last_seq
    const msg3: SwarmBoardMessage = {
      seq: 3,
      channel: 'main',
      author: 'coordinator',
      text: '@worker-a follow up',
      mentions: ['worker-a'],
      channel_mentions: [],
      seq_refs: [],
      is_done: false,
      is_stall: false,
      screenshots: [],
      created_at: '2026-12-15T10:06:00Z'
    };
    expect(applyBoardPostToSnapshot(snap, msg3)).toBe(true);
    expect(snap.graph.nodes.find((n) => n.id === 'coordinator')?.post_count).toBe(2);
    expect(
      snap.graph.edges.find(
        (e) => e.kind === 'mention' && e.from === 'coordinator' && e.to === 'worker-a'
      )
    ).toEqual({
      from: 'coordinator',
      to: 'worker-a',
      kind: 'mention',
      count: 2,
      last_seq: 3
    });
  });
});
