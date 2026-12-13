import type { ChatMessage, PlanEntry, ToolCallRecord } from './types';

export type StreamSource = 'sse' | 'ws';

export interface ChatStreamState {
  chatId: string;
  content: string;
  thoughts: string[];
  toolCalls: ToolCallRecord[];
  plan: PlanEntry[];
  source: StreamSource;
  startedAt: number;
}

export type ChatStreamMap = Record<string, ChatStreamState>;

export function startChatStream(
  streams: ChatStreamMap,
  chatId: string,
  source: StreamSource,
  now = Date.now()
): ChatStreamMap {
  return {
    ...streams,
    [chatId]: {
      chatId,
      content: '',
      thoughts: [],
      toolCalls: [],
      plan: [],
      source,
      startedAt: now
    }
  };
}

export function appendChatStreamDelta(
  streams: ChatStreamMap,
  chatId: string,
  text: string,
  createSource?: StreamSource,
  now = Date.now()
): ChatStreamMap {
  const existing = streams[chatId];
  if (!existing) {
    if (!createSource) return streams;
    return {
      ...streams,
      [chatId]: {
        chatId,
        content: text,
        thoughts: [],
        toolCalls: [],
        plan: [],
        source: createSource,
        startedAt: now
      }
    };
  }
  return {
    ...streams,
    [chatId]: {
      ...existing,
      content: existing.content + text
    }
  };
}

export function appendChatStreamThought(
  streams: ChatStreamMap,
  chatId: string,
  text: string,
  createSource?: StreamSource,
  now = Date.now()
): ChatStreamMap {
  if (!text) return streams;
  const existing = streams[chatId];
  if (!existing) {
    if (!createSource) return streams;
    return {
      ...streams,
      [chatId]: {
        chatId,
        content: '',
        thoughts: [text],
        toolCalls: [],
        plan: [],
        source: createSource,
        startedAt: now
      }
    };
  }
  return {
    ...streams,
    [chatId]: {
      ...existing,
      thoughts: [...existing.thoughts, text]
    }
  };
}

export function setChatStreamPlan(
  streams: ChatStreamMap,
  chatId: string,
  entries: PlanEntry[],
  createSource?: StreamSource,
  now = Date.now()
): ChatStreamMap {
  const existing = streams[chatId];
  if (!existing) {
    if (!createSource) return streams;
    return {
      ...streams,
      [chatId]: {
        chatId,
        content: '',
        thoughts: [],
        toolCalls: [],
        plan: entries,
        source: createSource,
        startedAt: now
      }
    };
  }
  return {
    ...streams,
    [chatId]: {
      ...existing,
      plan: entries
    }
  };
}

export function upsertChatStreamToolCall(
  streams: ChatStreamMap,
  chatId: string,
  toolCall: ToolCallRecord,
  createSource?: StreamSource,
  now = Date.now()
): ChatStreamMap {
  const existing = streams[chatId];
  if (!existing) {
    if (!createSource) return streams;
    return {
      ...streams,
      [chatId]: {
        chatId,
        content: '',
        thoughts: [],
        toolCalls: [toolCall],
        plan: [],
        source: createSource,
        startedAt: now
      }
    };
  }

  const idx = existing.toolCalls.findIndex((tc) => tc.id === toolCall.id);
  let nextToolCalls: ToolCallRecord[];
  if (idx >= 0) {
    const prev = existing.toolCalls[idx];
    const merged: ToolCallRecord = {
      ...prev,
      ...toolCall,
      title: toolCall.title || prev.title,
      kind: toolCall.kind || prev.kind,
      status: toolCall.status || prev.status,
      input: toolCall.input !== undefined ? toolCall.input : prev.input,
      output: toolCall.output !== undefined ? toolCall.output : prev.output,
      diff: toolCall.diff !== undefined && toolCall.diff !== null ? toolCall.diff : prev.diff
    };
    nextToolCalls = [
      ...existing.toolCalls.slice(0, idx),
      merged,
      ...existing.toolCalls.slice(idx + 1)
    ];
  } else {
    nextToolCalls = [...existing.toolCalls, toolCall];
  }

  return {
    ...streams,
    [chatId]: {
      ...existing,
      toolCalls: nextToolCalls
    }
  };
}

export function endChatStream(streams: ChatStreamMap, chatId: string): ChatStreamMap {
  if (!(chatId in streams)) return streams;
  const next = { ...streams };
  delete next[chatId];
  return next;
}

export function clearStreamsBySource(
  streams: ChatStreamMap,
  source: StreamSource
): ChatStreamMap {
  let changed = false;
  const next: ChatStreamMap = {};
  for (const [chatId, entry] of Object.entries(streams)) {
    if (entry.source === source) {
      changed = true;
    } else {
      next[chatId] = entry;
    }
  }
  return changed ? next : streams;
}

export function isToolCallActive(toolCall: ToolCallRecord): boolean {
  const s = (toolCall.status || '').toLowerCase();
  return (
    s !== 'completed' &&
    s !== 'done' &&
    s !== 'ok' &&
    s !== 'failed' &&
    s !== 'error' &&
    s !== 'cancelled'
  );
}

export function getLatestToolCall(toolCalls: ToolCallRecord[]): ToolCallRecord | null {
  if (toolCalls.length === 0) return null;
  for (let i = toolCalls.length - 1; i >= 0; i--) {
    if (isToolCallActive(toolCalls[i])) {
      return toolCalls[i];
    }
  }
  return toolCalls[toolCalls.length - 1];
}

export function formatElapsedDuration(elapsedMs: number): string {
  const totalSeconds = Math.max(0, Math.floor(elapsedMs / 1000));
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const totalMinutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  if (totalMinutes < 60) {
    if (seconds === 0 || totalMinutes >= 10) {
      return `${totalMinutes}m`;
    }
    return `${totalMinutes}m ${seconds}s`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
}

export function extractStatusHeadline(text: string, maxLen = 96): string | null {
  const lines = text.split(/\r?\n/);
  for (const raw of lines) {
    const cleaned = raw
      .trim()
      .replace(/^#{1,6}\s+/, '')
      .replace(/^[-*•]\s+/, '')
      .replace(/\*\*(.+?)\*\*/g, '$1')
      .replace(/__(.+?)__/g, '$1')
      .replace(/`([^`]+)`/g, '$1')
      .replace(/\s+/g, ' ')
      .trim();
    if (!cleaned) continue;
    if (cleaned.length <= maxLen) return cleaned;
    return `${cleaned.slice(0, maxLen - 1).trimEnd()}…`;
  }
  return null;
}

export function deriveLiveStatusLabel(
  stream: Pick<ChatStreamState, 'toolCalls' | 'plan' | 'thoughts' | 'content'>
): string {
  for (let i = stream.toolCalls.length - 1; i >= 0; i--) {
    const tc = stream.toolCalls[i];
    if (isToolCallActive(tc)) {
      const label = (tc.title || tc.id || '').trim();
      if (label) return label;
    }
  }

  const activePlan = stream.plan.find(
    (entry) => (entry.status || '').toLowerCase() === 'in_progress'
  );
  if (activePlan?.content?.trim()) {
    return activePlan.content.trim();
  }

  for (let i = stream.thoughts.length - 1; i >= 0; i--) {
    const headline = extractStatusHeadline(stream.thoughts[i]);
    if (headline) return headline;
  }

  if (stream.toolCalls.length > 0) {
    const last = stream.toolCalls[stream.toolCalls.length - 1];
    const label = (last.title || last.id || '').trim();
    if (label) return label;
  }

  return stream.content.trim() ? 'Responding' : 'Thinking';
}

export function mergeLoadedMessages(
  loaded: ChatMessage[],
  current: ChatMessage[],
  chatId: string
): ChatMessage[] {
  const seen = new Set(loaded.map((m) => m.id));
  const extra = current.filter((m) => m.chat_id === chatId && !seen.has(m.id));
  if (extra.length === 0) return loaded;
  return [...loaded, ...extra];
}
