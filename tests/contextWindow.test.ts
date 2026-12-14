import { describe, expect, test } from 'bun:test';
import {
  estimateTokensFromMessages,
  formatExactTokenCount,
  formatTokenCount,
  inferModelContextWindow,
  resolveContextWindow
} from '../src/lib/contextWindow';
import { hydrateChatStreamSnapshot, setChatStreamUsage, startChatStream } from '../src/lib/chatStreams';
import type { ChatMessage, ContextWindowUsage } from '../src/lib/types';

function makeMessage(id: string, role: 'user' | 'assistant', content: string): ChatMessage {
  return {
    id,
    chat_id: 'chat-1',
    role,
    content,
    model: 'gemini-4-neon-high',
    attachments: [],
    thoughts: [],
    tool_calls: [],
    context_items: [],
    created_at: '2026-12-14T12:00:00Z'
  };
}

describe('contextWindow formatting and inference', () => {
  test('formats token counts cleanly', () => {
    expect(formatTokenCount(0)).toBe('0');
    expect(formatTokenCount(850)).toBe('850');
    expect(formatTokenCount(1_200)).toBe('1.2k');
    expect(formatTokenCount(11_927)).toBe('11.9k');
    expect(formatTokenCount(200_000)).toBe('200k');
    expect(formatTokenCount(1_000_000)).toBe('1M');
    expect(formatTokenCount(1_048_576)).toBe('1M');
    expect(formatTokenCount(2_097_152)).toBe('2M');
    expect(formatExactTokenCount(1_048_576)).toBe('1,048,576');
  });

  test('infers model context window sizes by model and agent', () => {
    expect(inferModelContextWindow('gemini-4-neon-high', 'agy')).toBe(1_048_576);
    expect(inferModelContextWindow('neon', 'agy')).toBe(1_048_576);
    expect(inferModelContextWindow('claude-opus-5-5-high', 'agy')).toBe(1_000_000);
    expect(inferModelContextWindow('sonnet', 'claude')).toBe(200_000);
    expect(inferModelContextWindow('gpt-5', 'codex')).toBe(400_000);
  });

  test('estimates tokens from messages when live usage is absent', () => {
    const msgs = [
      makeMessage('m1', 'user', 'a'.repeat(400)),
      makeMessage('m2', 'assistant', 'b'.repeat(800))
    ];
    expect(estimateTokensFromMessages(msgs)).toBe(300);
    expect(estimateTokensFromMessages(msgs, 'c'.repeat(200))).toBe(350);
  });
});

describe('resolveContextWindow', () => {
  test('resolves live ACP usage with turn breakdown', () => {
    const usage: ContextWindowUsage = {
      used: 11_927,
      size: 1_048_576,
      input_tokens: 11_906,
      output_tokens: 21,
      cached_read_tokens: 4_000,
      cached_write_tokens: 0,
      thought_tokens: 19,
      source: 'acp'
    };
    const res = resolveContextWindow({
      usage,
      modelId: 'gemini-4-neon-high',
      agentId: 'agy',
      messages: []
    });

    expect(res.used).toBe(11_927);
    expect(res.size).toBe(1_048_576);
    expect(res.formattedUsed).toBe('11.9k');
    expect(res.formattedSize).toBe('1M');
    expect(res.compactPctLabel).toBe('1%');
    expect(res.exactPctLabel).toBe('1.1%');
    expect(res.severity).toBe('normal');
    expect(res.isEstimated).toBe(false);
    expect(res.source).toBe('acp');
    expect(res.turnBreakdown).toEqual({
      inputTokens: 11_906,
      outputTokens: 21,
      cachedReadTokens: 4_000,
      cachedWriteTokens: 0,
      thoughtTokens: 19
    });
  });

  test('computes warning and critical severities accurately', () => {
    const warning = resolveContextWindow({
      usage: { used: 160_000, size: 200_000, source: 'acp' },
      modelId: 'sonnet',
      agentId: 'claude',
      messages: []
    });
    expect(warning.severity).toBe('warning');
    expect(warning.compactPctLabel).toBe('80%');

    const critical = resolveContextWindow({
      usage: { used: 185_000, size: 200_000, source: 'acp' },
      modelId: 'sonnet',
      agentId: 'claude',
      messages: []
    });
    expect(critical.severity).toBe('critical');
    expect(critical.compactPctLabel).toBe('93%');
  });

  test('falls back to estimated usage for existing history without live usage', () => {
    const res = resolveContextWindow({
      usage: null,
      modelId: 'sonnet',
      agentId: 'claude',
      messages: [makeMessage('m1', 'user', 'x'.repeat(4_000))]
    });

    expect(res.used).toBe(1_000);
    expect(res.size).toBe(200_000);
    expect(res.source).toBe('estimated');
    expect(res.isEstimated).toBe(true);
    expect(res.compactPctLabel).toBe('<1%');
    expect(res.summaryText).toContain('estimated');
  });

  test('returns idle 0% for empty chat', () => {
    const res = resolveContextWindow({
      usage: null,
      modelId: 'neon',
      agentId: 'agy',
      messages: []
    });

    expect(res.used).toBe(0);
    expect(res.size).toBe(1_048_576);
    expect(res.source).toBe('idle');
    expect(res.compactPctLabel).toBe('0%');
    expect(res.ringPct).toBe(0);
  });

  test('stream helpers retain and hydrate contextUsage', () => {
    const usage: ContextWindowUsage = { used: 50_000, size: 200_000, source: 'acp' };
    let streams = startChatStream({}, 'chat-1', 'sse', 1000);
    streams = setChatStreamUsage(streams, 'chat-1', usage);
    expect(streams['chat-1'].contextUsage).toEqual(usage);

    const hydrated = hydrateChatStreamSnapshot(
      {},
      {
        chat_id: 'chat-2',
        content: 'hello',
        thoughts: [],
        tool_calls: [],
        plan: [],
        context_usage: usage,
        started_at_ms: 2000
      }
    );
    expect(hydrated['chat-2'].contextUsage).toEqual(usage);
  });
});
