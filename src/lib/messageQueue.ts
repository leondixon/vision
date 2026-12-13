import type { AttachedContextItem, Attachment } from './types';

export interface QueuedMessage {
  id: string;
  chatId: string;
  content: string;
  attachments: Attachment[];
  contextItems: AttachedContextItem[];
  model: string;
  agentId: string;
  createdAt: number;
}

export type MessageQueueMap = Record<string, QueuedMessage[]>;

export function getChatQueue(
  queues: MessageQueueMap,
  chatId: string | null | undefined
): QueuedMessage[] {
  if (!chatId) return [];
  return queues[chatId] ?? [];
}

export function enqueueChatMessage(
  queues: MessageQueueMap,
  message: QueuedMessage
): MessageQueueMap {
  const existing = queues[message.chatId] ?? [];
  return {
    ...queues,
    [message.chatId]: [...existing, message]
  };
}

export function dequeueChatMessage(
  queues: MessageQueueMap,
  chatId: string
): { next: QueuedMessage | null; queues: MessageQueueMap } {
  const existing = queues[chatId];
  if (!existing || existing.length === 0) {
    return { next: null, queues };
  }
  const [next, ...rest] = existing;
  if (rest.length === 0) {
    const nextQueues = { ...queues };
    delete nextQueues[chatId];
    return { next, queues: nextQueues };
  }
  return {
    next,
    queues: {
      ...queues,
      [chatId]: rest
    }
  };
}

export function removeQueuedMessage(
  queues: MessageQueueMap,
  chatId: string,
  messageId: string
): { removed: QueuedMessage | null; queues: MessageQueueMap } {
  const existing = queues[chatId];
  if (!existing || existing.length === 0) {
    return { removed: null, queues };
  }
  const idx = existing.findIndex((m) => m.id === messageId);
  if (idx < 0) {
    return { removed: null, queues };
  }
  const removed = existing[idx];
  const rest = [...existing.slice(0, idx), ...existing.slice(idx + 1)];
  if (rest.length === 0) {
    const nextQueues = { ...queues };
    delete nextQueues[chatId];
    return { removed, queues: nextQueues };
  }
  return {
    removed,
    queues: {
      ...queues,
      [chatId]: rest
    }
  };
}

export function clearChatQueue(queues: MessageQueueMap, chatId: string): MessageQueueMap {
  if (!(chatId in queues)) return queues;
  const next = { ...queues };
  delete next[chatId];
  return next;
}

export function summarizeQueuedMessage(
  message: Pick<QueuedMessage, 'content' | 'attachments' | 'contextItems'>
): string {
  const normalized = message.content.replace(/\s+/g, ' ').trim();
  if (normalized.length > 0) {
    return normalized;
  }
  const parts: string[] = [];
  if (message.attachments.length > 0) {
    parts.push(
      message.attachments.length === 1
        ? message.attachments[0].original_name || '1 attachment'
        : `${message.attachments.length} attachments`
    );
  }
  if (message.contextItems.length > 0) {
    parts.push(
      message.contextItems.length === 1
        ? message.contextItems[0].title || '1 context item'
        : `${message.contextItems.length} context items`
    );
  }
  return parts.join(' · ') || 'Queued message';
}
