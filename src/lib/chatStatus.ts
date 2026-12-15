/**
 * Live chat session status, derived from runtime state (streams + pending
 * permissions/approvals). Pure TS so it can be unit-tested without a DOM.
 *
 * Priority: needs_input > running > ready.
 */
export type ChatSessionStatus = 'running' | 'needs_input' | 'ready';

export interface ChatSessionStatusInput {
  isStreaming: boolean;
  hasPendingInput: boolean;
}

export interface ChatSessionStatusMeta {
  label: string;
  ariaLabel: string;
}

export function deriveChatSessionStatus(input: ChatSessionStatusInput): ChatSessionStatus {
  if (input.hasPendingInput) return 'needs_input';
  if (input.isStreaming) return 'running';
  return 'ready';
}

const STATUS_META: Record<ChatSessionStatus, ChatSessionStatusMeta> = {
  running: { label: 'Running…', ariaLabel: 'Status: running' },
  needs_input: { label: 'Needs your input', ariaLabel: 'Status: needs your input' },
  ready: { label: 'Ready', ariaLabel: 'Status: ready' }
};

export function getChatSessionStatusMeta(status: ChatSessionStatus): ChatSessionStatusMeta {
  return STATUS_META[status] ?? STATUS_META.ready;
}

export interface ChatSessionDisplayInput extends ChatSessionStatusInput {
  isUnread?: boolean;
  isDisconnected?: boolean;
}

export interface ChatSessionDisplay {
  status: ChatSessionStatus;
  isUnread: boolean;
  isDisconnected: boolean;
  label: string;
  ariaLabel: string;
}

/**
 * Extends core session status (`running | needs_input | ready`) with
 * offline-honest disconnection and background-unread metadata for UI surfaces.
 */
export function deriveChatSessionDisplay(input: ChatSessionDisplayInput): ChatSessionDisplay {
  const status = deriveChatSessionStatus(input);
  const isDisconnected = Boolean(input.isDisconnected);
  if (isDisconnected) {
    return {
      status,
      isUnread: false,
      isDisconnected: true,
      label: 'Reconnecting…',
      ariaLabel: 'Status: reconnecting'
    };
  }
  const isUnread = Boolean(input.isUnread && status === 'ready');
  if (isUnread) {
    return {
      status,
      isUnread: true,
      isDisconnected: false,
      label: 'Unread reply',
      ariaLabel: 'Status: ready, unread reply'
    };
  }
  const meta = getChatSessionStatusMeta(status);
  return {
    status,
    isUnread: false,
    isDisconnected: false,
    label: meta.label,
    ariaLabel: meta.ariaLabel
  };
}

interface PendingPermissionLike {
  chat_id?: string | null;
}

interface PendingApprovalLike {
  chat_id?: string | null;
  status?: string;
}

/** Chat IDs with at least one pending permission request or pending approval. */
export function collectChatIdsNeedingInput(
  permissions: readonly PendingPermissionLike[],
  approvals: readonly PendingApprovalLike[]
): Set<string> {
  const ids = new Set<string>();
  for (const p of permissions) {
    if (p.chat_id) ids.add(p.chat_id);
  }
  for (const a of approvals) {
    if (a.status === 'pending' && a.chat_id) ids.add(a.chat_id);
  }
  return ids;
}

const DELAY_STEPS = 16;
const DELAY_STEP_SECONDS = 0.5;

/**
 * Deterministic negative CSS `animation-delay` (from `-0.0s` to `-7.5s`) so
 * multiple status icons (e.g. ready robot faces in the sidebar) don't animate
 * in eerie lockstep. Same seed always yields the same offset.
 */
export function getAnimationDelayOffset(seed?: string): string {
  if (!seed) return '-0.0s';
  // FNV-1a 32-bit
  let hash = 0x811c9dc5;
  for (let i = 0; i < seed.length; i++) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  const step = (hash >>> 0) % DELAY_STEPS;
  return `-${(step * DELAY_STEP_SECONDS).toFixed(1)}s`;
}
