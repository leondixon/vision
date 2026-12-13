import { describe, expect, test } from 'bun:test';
import {
  clearChatQueue,
  dequeueChatMessage,
  enqueueChatMessage,
  getChatQueue,
  removeQueuedMessage,
  summarizeQueuedMessage,
  type MessageQueueMap,
  type QueuedMessage
} from '../src/lib/messageQueue';
import type { AttachedContextItem, Attachment } from '../src/lib/types';

function makeQueued(overrides: Partial<QueuedMessage> = {}): QueuedMessage {
  return {
    id: overrides.id ?? 'q-1',
    chatId: overrides.chatId ?? 'chat-a',
    content: overrides.content ?? 'Follow up message',
    attachments: overrides.attachments ?? [],
    contextItems: overrides.contextItems ?? [],
    model: overrides.model ?? 'neon',
    agentId: overrides.agentId ?? 'agy',
    createdAt: overrides.createdAt ?? 1000
  };
}

describe('messageQueue', () => {
  test('enqueues and dequeues messages in FIFO order per chat', () => {
    let queues: MessageQueueMap = {};
    const m1 = makeQueued({ id: 'q-1', chatId: 'chat-a', content: 'First' });
    const m2 = makeQueued({ id: 'q-2', chatId: 'chat-a', content: 'Second' });
    const mOther = makeQueued({ id: 'q-3', chatId: 'chat-b', content: 'Other chat' });

    queues = enqueueChatMessage(queues, m1);
    queues = enqueueChatMessage(queues, m2);
    queues = enqueueChatMessage(queues, mOther);

    expect(getChatQueue(queues, 'chat-a').map((m) => m.id)).toEqual(['q-1', 'q-2']);
    expect(getChatQueue(queues, 'chat-b').map((m) => m.id)).toEqual(['q-3']);
    expect(getChatQueue(queues, null)).toEqual([]);

    const first = dequeueChatMessage(queues, 'chat-a');
    expect(first.next?.id).toBe('q-1');
    expect(getChatQueue(first.queues, 'chat-a').map((m) => m.id)).toEqual(['q-2']);
    expect(getChatQueue(first.queues, 'chat-b').map((m) => m.id)).toEqual(['q-3']);

    const second = dequeueChatMessage(first.queues, 'chat-a');
    expect(second.next?.id).toBe('q-2');
    expect('chat-a' in second.queues).toBe(false);

    const empty = dequeueChatMessage(second.queues, 'chat-a');
    expect(empty.next).toBeNull();
    expect(empty.queues).toBe(second.queues);
  });

  test('removes a specific queued message without affecting others', () => {
    let queues: MessageQueueMap = {};
    queues = enqueueChatMessage(queues, makeQueued({ id: 'q-1', content: 'One' }));
    queues = enqueueChatMessage(queues, makeQueued({ id: 'q-2', content: 'Two' }));
    queues = enqueueChatMessage(queues, makeQueued({ id: 'q-3', content: 'Three' }));

    const removedMid = removeQueuedMessage(queues, 'chat-a', 'q-2');
    expect(removedMid.removed?.id).toBe('q-2');
    expect(getChatQueue(removedMid.queues, 'chat-a').map((m) => m.id)).toEqual(['q-1', 'q-3']);

    const missing = removeQueuedMessage(removedMid.queues, 'chat-a', 'q-missing');
    expect(missing.removed).toBeNull();
    expect(missing.queues).toBe(removedMid.queues);

    const r1 = removeQueuedMessage(removedMid.queues, 'chat-a', 'q-1');
    const r3 = removeQueuedMessage(r1.queues, 'chat-a', 'q-3');
    expect(r3.removed?.id).toBe('q-3');
    expect('chat-a' in r3.queues).toBe(false);
  });

  test('clears all queued messages for a single chat only', () => {
    let queues: MessageQueueMap = {};
    queues = enqueueChatMessage(queues, makeQueued({ id: 'q-1', chatId: 'chat-a' }));
    queues = enqueueChatMessage(queues, makeQueued({ id: 'q-2', chatId: 'chat-b' }));

    const cleared = clearChatQueue(queues, 'chat-a');
    expect(getChatQueue(cleared, 'chat-a')).toEqual([]);
    expect(getChatQueue(cleared, 'chat-b').map((m) => m.id)).toEqual(['q-2']);
    expect(clearChatQueue(cleared, 'chat-a')).toBe(cleared);
  });

  test('summarizes text, attachment-only, and context-only queued messages', () => {
    const att: Attachment = {
      id: 'att-1',
      filename: 'shot.png',
      original_name: 'screenshot.png',
      mime: 'image/png',
      size: 1234,
      url: '/api/attachments/shot.png',
      is_image: true,
      created_at: '2026-01-01T00:00:00Z'
    };
    const ctx: AttachedContextItem = {
      id: 'ctx-1',
      kind: 'linear',
      ref_id: 'ENG-1',
      title: 'ENG-1 Fix queue',
      snippet: 'Details'
    };

    expect(
      summarizeQueuedMessage({
        content: '  Check   this\nout  ',
        attachments: [],
        contextItems: []
      })
    ).toBe('Check this out');

    expect(
      summarizeQueuedMessage({
        content: '   ',
        attachments: [att],
        contextItems: []
      })
    ).toBe('screenshot.png');

    expect(
      summarizeQueuedMessage({
        content: '',
        attachments: [att, { ...att, id: 'att-2' }],
        contextItems: [ctx]
      })
    ).toBe('2 attachments · ENG-1 Fix queue');
  });
});
