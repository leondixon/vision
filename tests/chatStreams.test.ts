import { describe, expect, test } from 'bun:test';
import {
  appendChatStreamDelta,
  appendChatStreamThought,
  clearStreamsBySource,
  deriveLiveStatusLabel,
  endChatStream,
  extractStatusHeadline,
  formatElapsedDuration,
  getLatestToolCall,
  mergeLoadedMessages,
  setChatStreamPlan,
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

  test('setChatStreamPlan tracks and replaces ACP task breakdowns per chat', () => {
    let streams: ChatStreamMap = startChatStream({}, 'chat-1', 'sse');
    streams = setChatStreamPlan(streams, 'chat-1', [
      { content: 'Inspect repo', status: 'in_progress', priority: 'high' },
      { content: 'Run tests', status: 'pending' }
    ]);

    expect(streams['chat-1']?.plan).toHaveLength(2);
    expect(streams['chat-1']?.plan[0].status).toBe('in_progress');

    streams = setChatStreamPlan(streams, 'chat-1', [
      { content: 'Inspect repo', status: 'completed', priority: 'high' },
      { content: 'Run tests', status: 'completed' }
    ]);

    expect(streams['chat-1']?.plan.every((p) => p.status === 'completed')).toBe(true);

    // WS-originated plan creates stream entry when createSource is provided
    streams = setChatStreamPlan(
      streams,
      'chat-2',
      [{ content: 'Remote step', status: 'in_progress' }],
      'ws'
    );
    expect(streams['chat-2']?.plan).toEqual([{ content: 'Remote step', status: 'in_progress' }]);
  });

  test('getLatestToolCall returns only the most recent active or last completed tool call', () => {
    expect(getLatestToolCall([])).toBeNull();

    const tc1 = { id: 'tc-1', title: 'Read file', kind: 'read', status: 'completed' };
    const tc2 = { id: 'tc-2', title: 'Edit file', kind: 'edit', status: 'in_progress' };
    const tc3 = { id: 'tc-3', title: 'Run tests', kind: 'execute', status: 'completed' };

    // Prefers the newest in-progress tool call even if another completed after it
    expect(getLatestToolCall([tc1, tc2, tc3])).toEqual(tc2);

    // When all tool calls are finished, returns the last one
    expect(getLatestToolCall([tc1, { ...tc2, status: 'completed' }, tc3])).toEqual(tc3);

    // When multiple tool calls are active, returns the newest active one
    const tc4 = { id: 'tc-4', title: 'Check git status', kind: 'execute', status: 'in_progress' };
    expect(getLatestToolCall([tc1, tc2, tc4])).toEqual(tc4);
  });

  test('formatElapsedDuration formats seconds, minutes, and hours concisely', () => {
    expect(formatElapsedDuration(-500)).toBe('0s');
    expect(formatElapsedDuration(0)).toBe('0s');
    expect(formatElapsedDuration(19_400)).toBe('19s');
    expect(formatElapsedDuration(60_000)).toBe('1m');
    expect(formatElapsedDuration(65_000)).toBe('1m 5s');
    expect(formatElapsedDuration(12 * 60_000 + 25_000)).toBe('12m');
    expect(formatElapsedDuration(60 * 60_000)).toBe('1h');
    expect(formatElapsedDuration(75 * 60_000)).toBe('1h 15m');
  });

  test('extractStatusHeadline strips markdown formatting and truncates long lines', () => {
    expect(extractStatusHeadline('\n## **Auditing** `step_sheet` and interface\nMore details')).toBe(
      'Auditing step_sheet and interface'
    );
    expect(extractStatusHeadline('   \n  ')).toBeNull();
    const long = extractStatusHeadline('a'.repeat(120), 20);
    expect(long).toBe(`${'a'.repeat(19)}…`);
  });

  test('deriveLiveStatusLabel prioritizes active tool, active plan, thought, last tool, then fallback', () => {
    expect(
      deriveLiveStatusLabel({ toolCalls: [], plan: [], thoughts: [], content: '' })
    ).toBe('Thinking');

    expect(
      deriveLiveStatusLabel({ toolCalls: [], plan: [], thoughts: [], content: 'Hello' })
    ).toBe('Responding');

    expect(
      deriveLiveStatusLabel({
        toolCalls: [{ id: 't1', title: 'Read package.json', kind: 'read', status: 'completed' }],
        plan: [],
        thoughts: ['**Auditing** villager-v2 Step 3'],
        content: ''
      })
    ).toBe('Auditing villager-v2 Step 3');

    expect(
      deriveLiveStatusLabel({
        toolCalls: [{ id: 't1', title: 'Read package.json', kind: 'read', status: 'completed' }],
        plan: [{ content: 'Verify build output', status: 'in_progress' }],
        thoughts: ['Earlier thought'],
        content: ''
      })
    ).toBe('Verify build output');

    expect(
      deriveLiveStatusLabel({
        toolCalls: [
          { id: 't1', title: 'Read package.json', kind: 'read', status: 'completed' },
          { id: 't2', title: 'Running bun test', kind: 'execute', status: 'in_progress' }
        ],
        plan: [{ content: 'Verify build output', status: 'in_progress' }],
        thoughts: ['Earlier thought'],
        content: ''
      })
    ).toBe('Running bun test');
  });

  test('records startedAt timestamp when stream begins', () => {
    const streams = startChatStream({}, 'chat-1', 'sse', 123456);
    expect(streams['chat-1']?.startedAt).toBe(123456);
  });
});
