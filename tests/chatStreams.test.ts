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
  hydrateChatStreamSnapshot,
  loadActiveChatId,
  mergeLoadedMessages,
  reconcileOptimisticUserMessage,
  resolveRestoredActiveChatId,
  saveActiveChatId,
  setChatStreamPlan,
  startChatStream,
  summarizeToolCall,
  upsertChatStreamToolCall,
  type ChatStreamMap
} from '../src/lib/chatStreams';
import { filterVisibleToolCalls, summarizeToolSteps } from '../src/lib/toolSteps';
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

  test('summarizeToolCall turns raw shell commands and file paths into concise summaries', () => {
    expect(
      summarizeToolCall({
        id: 't1',
        title:
          'git commit -m "feat(ui): remove repos list from sidebar and add edit action to repo dropdown" && export PATH="$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" && bun run check',
        kind: 'execute',
        status: 'completed'
      })
    ).toBe('Committing changes & running checks');

    expect(
      summarizeToolCall({
        id: 't2',
        title: 'cd /repo && export NODE_ENV=test && bun test tests/chatStreams.test.ts',
        kind: 'execute',
        status: 'in_progress'
      })
    ).toBe('Running tests');

    expect(
      summarizeToolCall({
        id: 't3',
        title: 'Read /Users/leon/Documents/coding/clankers/src/lib/components/ChatView.svelte',
        kind: 'read',
        status: 'in_progress'
      })
    ).toBe('Reading ChatView.svelte');

    expect(
      summarizeToolCall({
        id: 't4',
        title: 'Edit src/lib/chatStreams.ts',
        kind: 'edit',
        status: 'in_progress'
      })
    ).toBe('Editing chatStreams.ts');

    expect(
      summarizeToolCall({
        id: 't5',
        title: 'rg -n "TypingDots" src/',
        kind: 'execute',
        status: 'in_progress'
      })
    ).toBe('Searching codebase');

    expect(
      summarizeToolCall({
        id: 't6',
        title: 'export PATH="/usr/local/bin:$PATH"',
        kind: 'execute',
        status: 'in_progress'
      })
    ).toBe('Running command');
  });

  test('deriveLiveStatusLabel summarizes raw shell tool calls when active or completed', () => {
    expect(
      deriveLiveStatusLabel({
        toolCalls: [
          {
            id: 't1',
            title:
              'git commit -m "feat(ui): remove repos list from sidebar" && export PATH="$HOME/.bun/bin:$PATH" && bun run check',
            kind: 'execute',
            status: 'completed'
          }
        ],
        plan: [],
        thoughts: [],
        content: ''
      })
    ).toBe('Committing changes & running checks');
  });

  test('records startedAt timestamp when stream begins', () => {
    const streams = startChatStream({}, 'chat-1', 'sse', 123456);
    expect(streams['chat-1']?.startedAt).toBe(123456);
  });

  test('hydrateChatStreamSnapshot restores an in-progress session and continues with live WS deltas', () => {
    let streams: ChatStreamMap = {};
    streams = hydrateChatStreamSnapshot(streams, {
      chat_id: 'chat-1',
      content: 'Partial answer ',
      thoughts: ['Checking files'],
      tool_calls: [
        {
          id: 'tc-1',
          title: 'Read src/app.ts',
          kind: 'read',
          status: 'in_progress'
        }
      ],
      plan: [{ content: 'Inspect code', status: 'in_progress' }],
      started_at_ms: 1700000000000
    });

    expect(streams['chat-1']).toEqual({
      chatId: 'chat-1',
      content: 'Partial answer ',
      thoughts: ['Checking files'],
      toolCalls: [
        {
          id: 'tc-1',
          title: 'Read src/app.ts',
          kind: 'read',
          status: 'in_progress'
        }
      ],
      plan: [{ content: 'Inspect code', status: 'in_progress' }],
      source: 'ws',
      startedAt: 1700000000000
    });

    streams = appendChatStreamDelta(streams, 'chat-1', 'continued.', 'ws');
    streams = upsertChatStreamToolCall(
      streams,
      'chat-1',
      { id: 'tc-1', title: '', kind: '', status: 'completed', output: 'ok' },
      'ws'
    );

    expect(streams['chat-1']?.content).toBe('Partial answer continued.');
    expect(streams['chat-1']?.toolCalls[0]?.status).toBe('completed');
    expect(streams['chat-1']?.startedAt).toBe(1700000000000);
  });

  test('persists and restores activeChatId only when the chat still exists', () => {
    const storage = new Map<string, string>();
    const prevStorage = globalThis.localStorage;
    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      value: {
        getItem: (k: string) => storage.get(k) ?? null,
        setItem: (k: string, v: string) => {
          storage.set(k, v);
        },
        removeItem: (k: string) => {
          storage.delete(k);
        }
      }
    });
    const key = 'test.activeChatId';
    try {
      expect(loadActiveChatId(key)).toBeNull();

      saveActiveChatId('chat-42', key);
      expect(loadActiveChatId(key)).toBe('chat-42');
      expect(resolveRestoredActiveChatId(loadActiveChatId(key), [{ id: 'chat-42' }])).toBe(
        'chat-42'
      );
      expect(resolveRestoredActiveChatId(loadActiveChatId(key), [{ id: 'other' }])).toBeNull();

      saveActiveChatId(null, key);
      expect(loadActiveChatId(key)).toBeNull();
    } finally {
      Object.defineProperty(globalThis, 'localStorage', {
        configurable: true,
        value: prevStorage
      });
    }
  });

  test('reconciles optimistic pending user messages in-place and drops stale pending entries on reload', () => {
    const existing = makeMessage('msg-1', 'chat-1', 'Earlier');
    const pending: ChatMessage = {
      ...makeMessage('pending-1', 'chat-1', 'Hello!'),
      role: 'user',
      pending: true
    };
    const confirmed: ChatMessage = {
      ...makeMessage('msg-2', 'chat-1', 'Hello!'),
      role: 'user'
    };

    const reconciled = reconcileOptimisticUserMessage([existing, pending], 'pending-1', confirmed);
    expect(reconciled.map((m) => m.id)).toEqual(['msg-1', 'msg-2']);
    expect(reconciled[1].pending).toBeUndefined();

    // Deduplicates if confirmed message was already present
    const deduped = reconcileOptimisticUserMessage([existing, pending, confirmed], 'pending-1', confirmed);
    expect(deduped.map((m) => m.id)).toEqual(['msg-1', 'msg-2']);

    // mergeLoadedMessages ignores client-side pending placeholders when DB messages arrive
    const merged = mergeLoadedMessages([existing, confirmed], [existing, pending], 'chat-1');
    expect(merged.map((m) => m.id)).toEqual(['msg-1', 'msg-2']);
  });

  test('hides internal scheduler and task-polling tool calls from live status and summaries', () => {
    const readTool = { id: 't1', title: 'Read src/lib/schedule.ts', kind: 'read', status: 'completed' };
    const execTool = { id: 't2', title: 'rg schedule src/', kind: 'execute', status: 'completed' };
    const scheduleActive = { id: 't3', title: 'Run schedule', kind: 'other', status: 'in_progress' };
    const manageTaskActive = { id: 't4', title: 'Run manage_task', kind: 'other', status: 'in_progress' };
    const cronCreate = { id: 't5', title: 'CronCreate', kind: 'other', status: 'completed' };
    const wakeup = { id: 't6', title: 'ScheduleWakeup: check job', kind: '', status: 'in_progress' };

    // Live status skips active scheduler/polling tools and shows the active plan step instead
    expect(
      deriveLiveStatusLabel({
        toolCalls: [readTool, scheduleActive, manageTaskActive, wakeup],
        plan: [{ content: 'Build prototype UI', status: 'in_progress' }],
        thoughts: [],
        content: ''
      })
    ).toBe('Build prototype UI');

    // Without an active plan or thought, falls back to the last real tool call
    expect(
      deriveLiveStatusLabel({
        toolCalls: [readTool, { ...scheduleActive, status: 'completed' }, cronCreate],
        plan: [],
        thoughts: [],
        content: ''
      })
    ).toBe('Reading schedule.ts');

    // getLatestToolCall ignores scheduler tools
    expect(getLatestToolCall([readTool, scheduleActive, manageTaskActive])).toEqual(readTool);
    expect(getLatestToolCall([scheduleActive])).toBeNull();

    // filterVisibleToolCalls and summarizeToolSteps keep real tools mentioning "schedule"
    const visible = filterVisibleToolCalls([
      readTool,
      execTool,
      scheduleActive,
      manageTaskActive,
      cronCreate,
      wakeup
    ]);
    expect(visible).toEqual([readTool, execTool]);
    expect(
      summarizeToolSteps([readTool, execTool, scheduleActive, manageTaskActive, cronCreate, wakeup])
    ).toBe('Read 1 file, ran 1 command');
  });
});
