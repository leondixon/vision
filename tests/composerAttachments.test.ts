import { describe, expect, test } from 'bun:test';
import {
  addChatAttachments,
  attachChatContextItem,
  clearChatContextItems,
  getChatAttachments,
  getChatContextItems,
  removeChatAttachments,
  removeChatContextItem,
  removeChatContextItemsByIds,
  restoreChatContextItems,
  updateChatAttachment,
  upsertChatContextItem,
  type ComposerAttachment
} from '../src/lib/composerAttachments';
import type { AttachedContextItem, Attachment } from '../src/lib/types';

function makeContextItem(overrides: Partial<AttachedContextItem> = {}): AttachedContextItem {
  return {
    id: overrides.id ?? 'linear:ENG-101',
    kind: overrides.kind ?? 'linear',
    ref_id: overrides.ref_id ?? 'ENG-101',
    title: overrides.title ?? 'ENG-101 Fix leak',
    subtitle: overrides.subtitle ?? 'In Progress',
    url: overrides.url ?? null,
    snippet: overrides.snippet ?? 'Details'
  };
}

function makePendingAttachment(overrides: Partial<ComposerAttachment> = {}): ComposerAttachment {
  return {
    key: overrides.key ?? 'att-1',
    name: overrides.name ?? 'screenshot.png',
    isImage: overrides.isImage ?? true,
    previewUrl: overrides.previewUrl ?? 'blob:preview-1',
    uploading: overrides.uploading ?? true,
    attachment: overrides.attachment ?? null
  };
}

describe('per-chat composer context items', () => {
  test('isolates attached context items between existing chats and new chat', () => {
    const issueA = makeContextItem({ id: 'linear:ENG-101', ref_id: 'ENG-101' });
    const issueB = makeContextItem({ id: 'linear:ENG-202', ref_id: 'ENG-202' });

    let byChat: Record<string, AttachedContextItem[]> = {};
    const resA = attachChatContextItem(byChat, 'chat-a', issueA);
    expect(resA.status).toBe('added');
    byChat = resA.byChat;

    // Switching to New Chat (null) or Chat B must not see Chat A's context.
    expect(getChatContextItems(byChat, null)).toEqual([]);
    expect(getChatContextItems(byChat, 'chat-b')).toEqual([]);
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([issueA]);

    // Attaching the same issue to Chat B is allowed independently of Chat A.
    const resB = attachChatContextItem(byChat, 'chat-b', issueA);
    expect(resB.status).toBe('added');
    byChat = resB.byChat;

    // Duplicate attach within the same chat is ignored.
    const dupA = attachChatContextItem(byChat, 'chat-a', issueA);
    expect(dupA.status).toBe('duplicate');

    // Attaching in New Chat and then resetting New Chat leaves Chat A and Chat B untouched.
    byChat = attachChatContextItem(byChat, null, issueB).byChat;
    expect(getChatContextItems(byChat, null)).toEqual([issueB]);
    byChat = clearChatContextItems(byChat, null);
    expect(getChatContextItems(byChat, null)).toEqual([]);
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([issueA]);
    expect(getChatContextItems(byChat, 'chat-b')).toEqual([issueA]);
  });

  test('replaces diff context items in place only for the target chat', () => {
    const diffV1 = makeContextItem({
      id: 'diff:main',
      kind: 'diff',
      ref_id: 'main',
      title: 'Git diff (v1)'
    });
    const diffV2 = makeContextItem({
      id: 'diff:main',
      kind: 'diff',
      ref_id: 'main',
      title: 'Git diff (v2)'
    });

    let byChat: Record<string, AttachedContextItem[]> = {};
    byChat = attachChatContextItem(byChat, 'chat-a', diffV1).byChat;
    byChat = attachChatContextItem(byChat, 'chat-b', diffV1).byChat;

    const updated = attachChatContextItem(byChat, 'chat-a', diffV2);
    expect(updated.status).toBe('updated');
    expect(getChatContextItems(updated.byChat, 'chat-a')[0].title).toBe('Git diff (v2)');
    expect(getChatContextItems(updated.byChat, 'chat-b')[0].title).toBe('Git diff (v1)');
  });

  test('removes only sent snapshot IDs and preserves newly added or other-chat items', () => {
    const item1 = makeContextItem({ id: 'linear:ENG-1', ref_id: 'ENG-1' });
    const item2 = makeContextItem({ id: 'linear:ENG-2', ref_id: 'ENG-2' });
    const otherChatItem = makeContextItem({ id: 'linear:ENG-3', ref_id: 'ENG-3' });

    let byChat: Record<string, AttachedContextItem[]> = {};
    byChat = attachChatContextItem(byChat, 'chat-a', item1).byChat;
    byChat = attachChatContextItem(byChat, 'chat-a', item2).byChat;
    byChat = attachChatContextItem(byChat, 'chat-b', otherChatItem).byChat;

    byChat = removeChatContextItemsByIds(byChat, 'chat-a', new Set([item1.id]));
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([item2]);
    expect(getChatContextItems(byChat, 'chat-b')).toEqual([otherChatItem]);

    byChat = removeChatContextItem(byChat, 'chat-a', item2.id);
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([]);
    expect('chat-a' in byChat).toBe(false);
  });

  test('upserts and restores context items within the specified chat only', () => {
    const first = makeContextItem({ id: 'side_chat:sc-1', kind: 'side_chat', ref_id: 'sc-1', title: 'v1' });
    const second = makeContextItem({ id: 'side_chat:sc-1', kind: 'side_chat', ref_id: 'sc-1', title: 'v2' });
    const extra = makeContextItem({ id: 'slack:C1', kind: 'slack', ref_id: 'C1' });

    let byChat: Record<string, AttachedContextItem[]> = {};
    byChat = upsertChatContextItem(byChat, 'chat-a', first);
    byChat = upsertChatContextItem(byChat, 'chat-a', second);
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([second]);
    expect(getChatContextItems(byChat, null)).toEqual([]);

    byChat = restoreChatContextItems(byChat, 'chat-a', [second, extra]);
    expect(getChatContextItems(byChat, 'chat-a')).toEqual([second, extra]);
  });
});

describe('per-chat composer file attachments', () => {
  test('isolates pending uploads per chat and updates uploads in their originating chat', () => {
    const attA = makePendingAttachment({ key: 'att-a', name: 'a.png', previewUrl: 'blob:a' });
    const attB = makePendingAttachment({ key: 'att-b', name: 'b.txt', isImage: false, previewUrl: undefined });
    const uploaded: Attachment = {
      id: 'srv-1',
      filename: 'srv-a.png',
      original_name: 'a.png',
      mime: 'image/png',
      size: 1024,
      url: '/attachments/srv-a.png',
      is_image: true,
      created_at: '2026-12-16T00:00:00Z'
    };

    let byChat: Record<string, ComposerAttachment[]> = {};
    byChat = addChatAttachments(byChat, 'chat-a', [attA]);
    byChat = addChatAttachments(byChat, 'chat-b', [attB]);

    expect(getChatAttachments(byChat, 'chat-a')).toHaveLength(1);
    expect(getChatAttachments(byChat, 'chat-b')).toHaveLength(1);
    expect(getChatAttachments(byChat, null)).toEqual([]);

    // Upload finishing for chat-a updates only chat-a.
    byChat = updateChatAttachment(byChat, 'chat-a', 'att-a', (item) => ({
      ...item,
      uploading: false,
      attachment: uploaded
    }));
    expect(getChatAttachments(byChat, 'chat-a')[0].uploading).toBe(false);
    expect(getChatAttachments(byChat, 'chat-a')[0].attachment).toEqual(uploaded);
    expect(getChatAttachments(byChat, 'chat-b')[0].uploading).toBe(true);

    // Clearing new chat does not remove existing chats' attachments.
    const clearedNew = removeChatAttachments(byChat, null);
    expect(clearedNew.removed).toEqual([]);
    expect(getChatAttachments(clearedNew.byChat, 'chat-a')).toHaveLength(1);

    // Removing a specific sent key returns it for URL cleanup and deletes empty chat buckets.
    const removed = removeChatAttachments(byChat, 'chat-a', new Set(['att-a']));
    expect(removed.removed).toHaveLength(1);
    expect(removed.removed[0].previewUrl).toBe('blob:a');
    expect(getChatAttachments(removed.byChat, 'chat-a')).toEqual([]);
    expect(getChatAttachments(removed.byChat, 'chat-b')).toEqual([attB]);
  });
});
