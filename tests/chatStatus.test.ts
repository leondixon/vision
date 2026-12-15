import { describe, expect, test } from 'bun:test';
import {
  collectChatIdsNeedingInput,
  deriveChatSessionDisplay,
  deriveChatSessionStatus,
  getAnimationDelayOffset,
  getChatSessionStatusMeta,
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
