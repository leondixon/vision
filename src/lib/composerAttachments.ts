import { getComposerDraftKey } from './uiState';
import type { AttachedContextItem, Attachment } from './types';

export interface ComposerAttachment {
  key: string;
  name: string;
  isImage: boolean;
  previewUrl?: string;
  uploading: boolean;
  attachment: Attachment | null;
  error?: string;
  upload?: () => Promise<Attachment>;
}

export type ContextAttachResult = {
  byChat: Record<string, AttachedContextItem[]>;
  status: 'added' | 'updated' | 'duplicate';
};

export function getChatContextItems(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined
): AttachedContextItem[] {
  return byChat[getComposerDraftKey(chatId)] ?? [];
}

export function attachChatContextItem(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined,
  item: AttachedContextItem
): ContextAttachResult {
  const key = getComposerDraftKey(chatId);
  const current = byChat[key] ?? [];
  const existingIdx = current.findIndex(
    (c) => c.id === item.id || (c.kind === item.kind && c.ref_id === item.ref_id)
  );
  if (existingIdx >= 0) {
    if (item.kind === 'diff') {
      const next = [
        ...current.slice(0, existingIdx),
        item,
        ...current.slice(existingIdx + 1)
      ];
      return { byChat: { ...byChat, [key]: next }, status: 'updated' };
    }
    return { byChat, status: 'duplicate' };
  }
  return { byChat: { ...byChat, [key]: [...current, item] }, status: 'added' };
}

export function upsertChatContextItem(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined,
  item: AttachedContextItem,
  match?: (existing: AttachedContextItem) => boolean
): Record<string, AttachedContextItem[]> {
  const key = getComposerDraftKey(chatId);
  const current = byChat[key] ?? [];
  const predicate = match ?? ((c: AttachedContextItem) => c.id === item.id);
  return {
    ...byChat,
    [key]: [...current.filter((c) => !predicate(c)), item]
  };
}

export function removeChatContextItem(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined,
  id: string
): Record<string, AttachedContextItem[]> {
  const key = getComposerDraftKey(chatId);
  const current = byChat[key];
  if (!current || current.length === 0) return byChat;
  const next = current.filter((c) => c.id !== id);
  if (next.length === current.length) return byChat;
  if (next.length === 0) {
    const copy = { ...byChat };
    delete copy[key];
    return copy;
  }
  return { ...byChat, [key]: next };
}

export function removeChatContextItemsByIds(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined,
  ids: Set<string>
): Record<string, AttachedContextItem[]> {
  if (ids.size === 0) return byChat;
  const key = getComposerDraftKey(chatId);
  const current = byChat[key];
  if (!current || current.length === 0) return byChat;
  const next = current.filter((c) => !ids.has(c.id));
  if (next.length === current.length) return byChat;
  if (next.length === 0) {
    const copy = { ...byChat };
    delete copy[key];
    return copy;
  }
  return { ...byChat, [key]: next };
}

export function clearChatContextItems(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined
): Record<string, AttachedContextItem[]> {
  const key = getComposerDraftKey(chatId);
  if (!(key in byChat)) return byChat;
  const copy = { ...byChat };
  delete copy[key];
  return copy;
}

export function restoreChatContextItems(
  byChat: Record<string, AttachedContextItem[]>,
  chatId: string | null | undefined,
  items: AttachedContextItem[]
): Record<string, AttachedContextItem[]> {
  if (items.length === 0) return byChat;
  const key = getComposerDraftKey(chatId);
  const merged = [...(byChat[key] ?? [])];
  for (const item of items) {
    const exists = merged.some(
      (c) => c.id === item.id || (c.kind === item.kind && c.ref_id === item.ref_id)
    );
    if (!exists) merged.push(item);
  }
  return { ...byChat, [key]: merged };
}

export function getChatAttachments(
  byChat: Record<string, ComposerAttachment[]>,
  chatId: string | null | undefined
): ComposerAttachment[] {
  return byChat[getComposerDraftKey(chatId)] ?? [];
}

export function addChatAttachments(
  byChat: Record<string, ComposerAttachment[]>,
  chatId: string | null | undefined,
  items: ComposerAttachment[]
): Record<string, ComposerAttachment[]> {
  if (items.length === 0) return byChat;
  const key = getComposerDraftKey(chatId);
  const current = byChat[key] ?? [];
  return { ...byChat, [key]: [...current, ...items] };
}

export function updateChatAttachment(
  byChat: Record<string, ComposerAttachment[]>,
  chatId: string | null | undefined,
  attachmentKey: string,
  updater: (item: ComposerAttachment) => ComposerAttachment
): Record<string, ComposerAttachment[]> {
  const key = getComposerDraftKey(chatId);
  const current = byChat[key];
  if (!current || !current.some((item) => item.key === attachmentKey)) return byChat;
  return {
    ...byChat,
    [key]: current.map((item) => (item.key === attachmentKey ? updater(item) : item))
  };
}

export function removeChatAttachments(
  byChat: Record<string, ComposerAttachment[]>,
  chatId: string | null | undefined,
  keys?: Set<string>
): { byChat: Record<string, ComposerAttachment[]>; removed: ComposerAttachment[] } {
  const key = getComposerDraftKey(chatId);
  const current = byChat[key];
  if (!current || current.length === 0) return { byChat, removed: [] };

  if (!keys) {
    const copy = { ...byChat };
    delete copy[key];
    return { byChat: copy, removed: current };
  }

  const removed: ComposerAttachment[] = [];
  const kept: ComposerAttachment[] = [];
  for (const item of current) {
    if (keys.has(item.key)) removed.push(item);
    else kept.push(item);
  }
  if (removed.length === 0) return { byChat, removed: [] };
  if (kept.length === 0) {
    const copy = { ...byChat };
    delete copy[key];
    return { byChat: copy, removed };
  }
  return { byChat: { ...byChat, [key]: kept }, removed };
}
