import { describe, expect, test } from 'bun:test';
import {
  collectChatIdsNeedingInput,
  deriveChatSessionDisplay,
  deriveChatSessionStatus,
  deriveChatStatusBucket,
  getAnimationDelayOffset,
  getChatSessionStatusMeta,
  groupChatsByStatus,
  isChatHeldInUnread,
  pruneHeldUnreadChatIds,
  type ChatSessionStatus
} from '../src/lib/chatStatus';

describe('deriveChatSessionStatus', () => {
  test('prioritizes needs_input over running when both hasPendingInput and isStreaming are true', () => {
    expect(deriveChatSessionStatus({ isStreaming: true, hasPendingInput: true })).toBe('needs_input');
  });

  test('returns needs_input when hasPendingInput is true and isStreaming is false', () => {
    expect(deriveChatSessionStatus({ isStreaming: false, hasPendingInput: true })).toBe('needs_input');
  });

  test('returns running when isStreaming is true and hasPendingInput is false', () => {
    expect(deriveChatSessionStatus({ isStreaming: true, hasPendingInput: false })).toBe('running');
  });

  test('returns ready when both isStreaming and hasPendingInput are false', () => {
    expect(deriveChatSessionStatus({ isStreaming: false, hasPendingInput: false })).toBe('ready');
  });
});

describe('getChatSessionStatusMeta', () => {
  const statuses: ChatSessionStatus[] = ['running', 'needs_input', 'ready'];

  test('returns non-empty human-readable label and accessible ariaLabel for every status', () => {
    const labels = new Set<string>();
    const ariaLabels = new Set<string>();

    for (const status of statuses) {
      const meta = getChatSessionStatusMeta(status);
      expect(typeof meta.label).toBe('string');
      expect(meta.label.trim().length).toBeGreaterThan(0);
      expect(typeof meta.ariaLabel).toBe('string');
      expect(meta.ariaLabel.trim().length).toBeGreaterThan(0);
      expect(meta.ariaLabel.toLowerCase()).toContain('status');

      labels.add(meta.label);
      ariaLabels.add(meta.ariaLabel);
    }

    expect(labels.size).toBe(statuses.length);
    expect(ariaLabels.size).toBe(statuses.length);
  });

  test('returns expected copy for each status', () => {
    expect(getChatSessionStatusMeta('running')).toEqual({
      label: 'Running…',
      ariaLabel: 'Status: running'
    });
    expect(getChatSessionStatusMeta('needs_input')).toEqual({
      label: 'Needs your input',
      ariaLabel: 'Status: needs your input'
    });
    expect(getChatSessionStatusMeta('ready')).toEqual({
      label: 'Ready',
      ariaLabel: 'Status: ready'
    });
  });
});

describe('collectChatIdsNeedingInput', () => {
  test('returns an empty set for empty arrays', () => {
    const result = collectChatIdsNeedingInput([], []);
    expect(result).toBeInstanceOf(Set);
    expect(result.size).toBe(0);
  });

  test('collects chat IDs from permissions and only pending approvals', () => {
    const result = collectChatIdsNeedingInput(
      [{ chat_id: 'chat-perm-1' }, { chat_id: 'chat-perm-2' }],
      [
        { chat_id: 'chat-appr-pending', status: 'pending' },
        { chat_id: 'chat-appr-approved', status: 'approved' },
        { chat_id: 'chat-appr-rejected', status: 'rejected' },
        { chat_id: 'chat-appr-timed-out', status: 'timed_out' },
        { chat_id: 'chat-appr-missing-status' }
      ]
    );

    expect(Array.from(result).sort()).toEqual([
      'chat-appr-pending',
      'chat-perm-1',
      'chat-perm-2'
    ]);
  });

  test('deduplicates chat IDs across permissions and pending approvals', () => {
    const result = collectChatIdsNeedingInput(
      [{ chat_id: 'chat-1' }, { chat_id: 'chat-1' }, { chat_id: 'chat-2' }],
      [
        { chat_id: 'chat-1', status: 'pending' },
        { chat_id: 'chat-2', status: 'pending' },
        { chat_id: 'chat-3', status: 'pending' },
        { chat_id: 'chat-3', status: 'pending' }
      ]
    );

    expect(Array.from(result).sort()).toEqual(['chat-1', 'chat-2', 'chat-3']);
  });

  test('ignores entries with null, undefined, or empty chat_id', () => {
    const result = collectChatIdsNeedingInput(
      [{ chat_id: null }, { chat_id: undefined }, { chat_id: '' }, { chat_id: 'chat-valid' }],
      [
        { chat_id: null, status: 'pending' },
        { chat_id: undefined, status: 'pending' },
        { chat_id: '', status: 'pending' }
      ]
    );

    expect(Array.from(result)).toEqual(['chat-valid']);
  });
});

describe('getAnimationDelayOffset', () => {
  const CSS_DELAY_PATTERN = /^-(\d+\.\d)s$/;

  function parseOffsetSeconds(value: string): number {
    const match = CSS_DELAY_PATTERN.exec(value);
    expect(match).not.toBeNull();
    return -Number.parseFloat(match![1]);
  }

  test('is deterministic for the same seed', () => {
    const first = getAnimationDelayOffset('chat-alpha-123');
    const second = getAnimationDelayOffset('chat-alpha-123');
    expect(first).toBe(second);
  });

  test('handles undefined and empty seeds gracefully', () => {
    expect(getAnimationDelayOffset(undefined)).toBe('-0.0s');
    expect(getAnimationDelayOffset('')).toBe('-0.0s');
  });

  test('returns valid negative CSS second strings within [-7.5s, -0.0s] in 0.5s steps', () => {
    const seeds = Array.from({ length: 40 }, (_, i) => `chat-session-${i}`);
    for (const seed of seeds) {
      const offset = getAnimationDelayOffset(seed);
      const seconds = parseOffsetSeconds(offset);
      expect(seconds).toBeLessThanOrEqual(0);
      expect(seconds).toBeGreaterThanOrEqual(-7.5);
      // Verify 0.5s step quantization
      expect(Math.abs(seconds * 2 - Math.round(seconds * 2))).toBe(0);
    }
  });

  test('produces variation across different chat IDs', () => {
    const offsets = new Set(
      Array.from({ length: 24 }, (_, i) => getAnimationDelayOffset(`chat-id-${i}`))
    );
    expect(offsets.size).toBeGreaterThan(1);
  });
});

describe('deriveChatSessionDisplay', () => {
  test('reports reconnecting state honestly when disconnected', () => {
    expect(
      deriveChatSessionDisplay({ isStreaming: false, hasPendingInput: false, isDisconnected: true })
    ).toEqual({
      status: 'ready',
      isUnread: false,
      isDisconnected: true,
      label: 'Reconnecting…',
      ariaLabel: 'Status: reconnecting'
    });
  });

  test('reports unread reply only when ready and connected', () => {
    expect(
      deriveChatSessionDisplay({ isStreaming: false, hasPendingInput: false, isUnread: true })
    ).toEqual({
      status: 'ready',
      isUnread: true,
      isDisconnected: false,
      label: 'Unread reply',
      ariaLabel: 'Status: ready, unread reply'
    });

    expect(
      deriveChatSessionDisplay({ isStreaming: true, hasPendingInput: false, isUnread: true })
    ).toEqual({
      status: 'running',
      isUnread: false,
      isDisconnected: false,
      label: 'Running…',
      ariaLabel: 'Status: running'
    });
  });
});

describe('deriveChatStatusBucket', () => {
  test('maps needs_input and running ahead of unread and idle', () => {
    expect(deriveChatStatusBucket({ status: 'needs_input', isUnread: true })).toBe('needs_input');
    expect(deriveChatStatusBucket({ status: 'running', isUnread: true })).toBe('running');
    expect(deriveChatStatusBucket({ status: 'ready', isUnread: true })).toBe('unread');
    expect(deriveChatStatusBucket({ status: 'ready', isUnread: false })).toBe('idle');
    expect(deriveChatStatusBucket({ status: 'ready' })).toBe('idle');
  });
});

describe('groupChatsByStatus', () => {
  interface MockChat {
    id: string;
    status: ChatSessionStatus;
    unread?: boolean;
    time: number;
  }

  test('separates chats into Needs input, Running, Unread, and Idle in priority order and sorts by recency', () => {
    const chats: MockChat[] = [
      { id: 'idle-old', status: 'ready', time: 100 },
      { id: 'run-old', status: 'running', time: 200 },
      { id: 'unread-1', status: 'ready', unread: true, time: 300 },
      { id: 'input-1', status: 'needs_input', time: 150 },
      { id: 'idle-new', status: 'ready', time: 500 },
      { id: 'run-new', status: 'running', time: 400 }
    ];

    const groups = groupChatsByStatus(chats, {
      getStatus: (c) => c.status,
      isUnread: (c) => Boolean(c.unread),
      getTime: (c) => c.time
    });

    expect(groups.map((g) => ({ key: g.key, label: g.label, ids: g.chats.map((c) => c.id) }))).toEqual([
      { key: 'status-needs_input', label: 'Needs input', ids: ['input-1'] },
      { key: 'status-running', label: 'Running', ids: ['run-new', 'run-old'] },
      { key: 'status-unread', label: 'Unread', ids: ['unread-1'] },
      { key: 'status-idle', label: 'Idle', ids: ['idle-new', 'idle-old'] }
    ]);
  });

  test('omits empty status buckets', () => {
    const chats: MockChat[] = [
      { id: 'idle-1', status: 'ready', time: 100 },
      { id: 'run-1', status: 'running', time: 200 }
    ];

    const groups = groupChatsByStatus(chats, {
      getStatus: (c) => c.status,
      getTime: (c) => c.time
    });

    expect(groups.map((g) => g.label)).toEqual(['Running', 'Idle']);
  });
});

describe('held unread status bucket', () => {
  test('keeps an unread chat in Unread while actively viewed and releases it on click-off', () => {
    const held = new Set(['chat-a']);

    expect(
      isChatHeldInUnread({
        chatId: 'chat-a',
        heldUnreadChatIds: held,
        visibleChatIds: new Set(['chat-a']),
        status: 'ready'
      })
    ).toBe(true);

    // Clicking off onto another chat immediately releases chat-a to Idle
    expect(
      isChatHeldInUnread({
        chatId: 'chat-a',
        heldUnreadChatIds: held,
        visibleChatIds: new Set(['chat-b']),
        status: 'ready'
      })
    ).toBe(false);

    // Becoming active/running releases the held-unread override
    expect(
      isChatHeldInUnread({
        chatId: 'chat-a',
        heldUnreadChatIds: held,
        visibleChatIds: new Set(['chat-a']),
        status: 'running'
      })
    ).toBe(false);
  });

  test('prunes held unread chats when no longer visible, no longer ready, deleted, or disabled', () => {
    const held = new Set(['chat-a', 'chat-b', 'chat-c', 'chat-d']);

    // Nothing changes when all held chats remain valid
    expect(
      pruneHeldUnreadChatIds(new Set(['chat-a']), {
        enabled: true,
        visibleChatIds: new Set(['chat-a']),
        getStatus: () => 'ready',
        hasChat: () => true
      })
    ).toBeNull();

    // Removes chats that are not visible, running, or missing from the list
    const pruned = pruneHeldUnreadChatIds(held, {
      enabled: true,
      visibleChatIds: new Set(['chat-a', 'chat-b', 'chat-d']),
      getStatus: (id) => (id === 'chat-b' ? 'running' : 'ready'),
      hasChat: (id) => id !== 'chat-d'
    });
    expect(pruned).toEqual(new Set(['chat-a']));

    // Clears everything when status grouping is disabled
    expect(
      pruneHeldUnreadChatIds(new Set(['chat-a']), {
        enabled: false,
        visibleChatIds: new Set(['chat-a']),
        getStatus: () => 'ready',
        hasChat: () => true
      })
    ).toEqual(new Set());
  });
});
