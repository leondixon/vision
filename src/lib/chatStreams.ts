import type { ChatMessage, PlanEntry, ToolCallRecord } from './types';

export type StreamSource = 'sse' | 'ws';

export interface ChatStreamState {
  chatId: string;
  content: string;
  thoughts: string[];
  toolCalls: ToolCallRecord[];
  plan: PlanEntry[];
  source: StreamSource;
}

export type ChatStreamMap = Record<string, ChatStreamState>;

export function startChatStream(
  streams: ChatStreamMap,
  chatId: string,
  source: StreamSource
): ChatStreamMap {
  return {
    ...streams,
    [chatId]: {
      chatId,
      content: '',
      thoughts: [],
      toolCalls: [],
      plan: [],
      source
    }
  };
}

export function appendChatStreamDelta(
  streams: ChatStreamMap,
  chatId: string,
  text: string,
  createSource?: StreamSource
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
        source: createSource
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
  createSource?: StreamSource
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
        source: createSource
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
  createSource?: StreamSource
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
        source: createSource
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
  createSource?: StreamSource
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
        source: createSource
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

export function getLatestToolCall(toolCalls: ToolCallRecord[]): ToolCallRecord | null {
  if (toolCalls.length === 0) return null;
  for (let i = toolCalls.length - 1; i >= 0; i--) {
    const s = (toolCalls[i].status || '').toLowerCase();
    if (s !== 'completed' && s !== 'done' && s !== 'ok' && s !== 'failed' && s !== 'error' && s !== 'cancelled') {
      return toolCalls[i];
    }
  }
  return toolCalls[toolCalls.length - 1];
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
