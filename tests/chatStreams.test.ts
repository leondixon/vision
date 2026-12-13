import { describe, expect, test } from 'bun:test';
import {
  appendChatStreamDelta,
  appendChatStreamThought,
  clearStreamsBySource,
  endChatStream,
  mergeLoadedMessages,
  startChatStream,
  upsertChatStreamToolCall,
  type ChatStreamMap
} from '../src/lib/chatStreams';
import type { ChatMessage } from '../src/lib/types';

function makeMessage(id: string, chatId: string, content: string): ChatMessage {
  return {
    id,
    chat_id: chatId,
    role: 'assistant',
    content,
    model: 'neon',
    attachments: [],
    thoughts: [],
    tool_calls: [],
    context_items: [],
    created_at: '2026-12-13T00:00:00Z'
  };
}

describe('chatStreams per-chat state helpers', () => {
  test('tracks concurrent streams for multiple chats independently', () => {
    let streams: ChatStreamMap = {};
    streams = startChatStream(streams, 'chat-1', 'sse');
    streams = appendChatStreamDelta(streams, 'chat-1', 'Hello ');
    streams = appendChatStreamThought(streams, 'chat-1', 'Thinking A');

    streams = startChatStream(streams, 'chat-2', 'sse');
    streams = appendChatStreamDelta(streams, 'chat-2', 'World');
    streams = appendChatStreamDelta(streams, 'chat-1', 'there');
    streams = appendChatStreamThought(streams, 'chat-2', 'Thinking B');

    expect(streams['chat-1']?.content).toBe('Hello there');
    expect(streams['chat-1']?.thoughts).toEqual(['Thinking A']);
    expect(streams['chat-2']?.content).toBe('World');
    expect(streams['chat-2']?.thoughts).toEqual(['Thinking B']);
  });

  test('upserts and merges partial tool call updates per chat', () => {
    let streams: ChatStreamMap = startChatStream({}, 'chat-1', 'sse');
    streams = startChatStream(streams, 'chat-2', 'sse');

    streams = upsertChatStreamToolCall(streams, 'chat-1', {
      id: 'tc-1',
      title: 'Read file',
      kind: 'fs',
      status: 'running',
      input: { path: 'a.ts' }
    });
    streams = upsertChatStreamToolCall(streams, 'chat-1', {
      id: 'tc-1',
      title: '',
      kind: '',
      status: 'completed',
      output: 'ok'
    });

    expect(streams['chat-1']?.toolCalls).toHaveLength(1);
    expect(streams['chat-1']?.toolCalls[0]).toEqual({
      id: 'tc-1',
      title: 'Read file',
      kind: 'fs',
      status: 'completed',
      input: { path: 'a.ts' },
      output: 'ok',
      diff: undefined
    });
    expect(streams['chat-2']?.toolCalls).toEqual([]);
  });

  test('endChatStream removes only the finished chat', () => {
    let streams: ChatStreamMap = startChatStream({}, 'chat-1', 'sse');
    streams = startChatStream(streams, 'chat-2', 'sse');
    streams = appendChatStreamDelta(streams, 'chat-2', 'Still streaming');

    streams = endChatStream(streams, 'chat-1');

    expect(streams['chat-1']).toBeUndefined();
    expect(streams['chat-2']?.content).toBe('Still streaming');
    expect(endChatStream(streams, 'missing-chat')).toBe(streams);
  });

  test('clearStreamsBySource clears orphaned WS streams without touching SSE streams', () => {
    let streams: ChatStreamMap = startChatStream({}, 'chat-sse', 'sse');
    streams = appendChatStreamDelta(streams, 'chat-ws', 'remote delta', 'ws');

    const cleaned = clearStreamsBySource(streams, 'ws');

    expect(cleaned['chat-ws']).toBeUndefined();
    expect(cleaned['chat-sse']?.source).toBe('sse');
    expect(clearStreamsBySource(cleaned, 'ws')).toBe(cleaned);
  });

  test('mergeLoadedMessages preserves mid-fetch messages for the same chat without duplicates', () => {
    const m1 = makeMessage('m1', 'chat-1', 'First');
    const m2 = makeMessage('m2', 'chat-1', 'Second');
    const m3 = makeMessage('m3', 'chat-1', 'Arrived mid-fetch');
    const otherChat = makeMessage('m4', 'chat-2', 'Wrong chat');

    const merged = mergeLoadedMessages([m1, m2], [m2, m3, otherChat], 'chat-1');

    expect(merged.map((m) => m.id)).toEqual(['m1', 'm2', 'm3']);
  });
});
