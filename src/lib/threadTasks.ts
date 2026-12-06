import { isTrivialStatusText, stripAcpActivityMarkers } from './markdown';
import type {
  Bot,
  ThreadMessage,
  ThreadParticipant,
  ThreadWorkflow,
  WorkingBot
} from './types';

export type ThreadTaskStatus = 'pending' | 'in_progress' | 'needs_input' | 'done' | 'failed';

export interface ThreadTaskItem {
  id: string;
  botId: string;
  botName: string;
  botShape: string;
  botColor: string;
  status: ThreadTaskStatus;
  title: string;
  detail: string;
  messageId?: string;
  createdAt: string;
}

const DEFAULT_BOT_SHAPE = 'hexagon';
const DEFAULT_BOT_COLOR = '#4d9bff';
const DEFAULT_BOT_NAME = 'Agent';

const STATUS_PRIORITY: Record<ThreadTaskStatus, number> = {
  in_progress: 0,
  needs_input: 1,
  pending: 2,
  failed: 3,
  done: 4
};

function cleanText(raw: unknown): string {
  if (typeof raw !== 'string') return '';
  return stripAcpActivityMarkers(raw).trim();
}

function cleanSingleLine(raw: unknown): string {
  return cleanText(raw).replace(/\s+/g, ' ').trim();
}

function stripHandoffPrefix(raw: string): string {
  return raw
    .replace(/^picking\s+(?:this\s+)?up\s+from\s+@?[^—–-]+[—–-]\s*/i, '')
    .trim();
}

function isGenericTaskTitle(text: string): boolean {
  const cleaned = cleanSingleLine(text).toLowerCase().replace(/[.!…:\s]+$/g, '');
  if (!cleaned) return true;
  if (isTrivialStatusText(cleaned)) return true;
  return (
    cleaned === 'working on task' ||
    cleaned === 'working in thread' ||
    cleaned === 'picking up task' ||
    cleaned === 'in progress' ||
    cleaned === 'completed task'
  );
}

function mapHandoffStatus(rawStatus: unknown): ThreadTaskStatus {
  const normalized = String(rawStatus ?? 'completed').trim().toLowerCase();
  if (normalized === 'in_progress' || normalized === 'working') return 'in_progress';
  if (normalized === 'blocked' || normalized === 'needs_input') return 'needs_input';
  if (normalized === 'failed' || normalized === 'cancelled' || normalized === 'canceled') {
    return 'failed';
  }
  return 'done';
}

function mapStatusUpdateStatus(rawStatus: unknown): ThreadTaskStatus {
  const normalized = String(rawStatus ?? 'completed').trim().toLowerCase();
  if (normalized === 'working' || normalized === 'in_progress') return 'in_progress';
  if (normalized === 'blocked' || normalized === 'needs_input') return 'needs_input';
  if (normalized === 'failed' || normalized === 'cancelled' || normalized === 'canceled') {
    return 'failed';
  }
  return 'done';
}

function mapWorkflowTaskStatus(rawStatus: unknown): ThreadTaskStatus {
  const normalized = String(rawStatus ?? 'pending').trim().toLowerCase();
  if (normalized === 'in_progress' || normalized === 'working' || normalized === 'active') {
    return 'in_progress';
  }
  if (normalized === 'done' || normalized === 'completed' || normalized === 'complete') {
    return 'done';
  }
  if (normalized === 'needs_input' || normalized === 'blocked' || normalized === 'waiting') {
    return 'needs_input';
  }
  if (normalized === 'failed' || normalized === 'cancelled' || normalized === 'canceled') {
    return 'failed';
  }
  return 'pending';
}

function getRequestId(msg: ThreadMessage): string {
  const metaReq =
    typeof msg.metadata?.request_id === 'string' ? msg.metadata.request_id.trim() : '';
  const msgReq = typeof msg.request_id === 'string' ? msg.request_id.trim() : '';
  return msgReq || metaReq;
}

interface BotLookupEntry {
  id: string;
  name: string;
  shape: string;
  color: string;
}

function resolveBotIdentity(
  candidate: {
    botId?: string | null;
    botName?: string | null;
    botShape?: string | null;
    botColor?: string | null;
  },
  botById: Map<string, BotLookupEntry>,
  botByName: Map<string, BotLookupEntry>
): { botId: string; botName: string; botShape: string; botColor: string } {
  const rawId = candidate.botId?.trim() || '';
  const rawName = candidate.botName?.trim() || '';
  const found =
    (rawId ? botById.get(rawId) : undefined) ??
    (rawName ? botByName.get(rawName.toLowerCase()) : undefined);

  const botId = rawId || found?.id || rawName || 'agent';
  const botName = rawName || found?.name || DEFAULT_BOT_NAME;
  const botShape = candidate.botShape?.trim() || found?.shape || DEFAULT_BOT_SHAPE;
  const botColor = candidate.botColor?.trim() || found?.color || DEFAULT_BOT_COLOR;

  return { botId, botName, botShape, botColor };
}

function toTimestampMs(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? 0 : ms;
}

function matchesBotOwner(
  task: { botId: string; botName: string },
  identity: { botId: string; botName: string }
): boolean {
  if (task.botId && identity.botId && task.botId === identity.botId) return true;
  if (
    task.botName &&
    identity.botName &&
    task.botName.trim().toLowerCase() === identity.botName.trim().toLowerCase()
  ) {
    return true;
  }
  return false;
}

interface InternalTaskItem extends ThreadTaskItem {
  isLive?: boolean;
  orderIndex: number;
}

export function deriveThreadTasks(
  messages: ThreadMessage[],
  workingBots: WorkingBot[],
  participants: ThreadParticipant[],
  workflow?: ThreadWorkflow | null,
  allBots: Bot[] = []
): ThreadTaskItem[] {
  const botById = new Map<string, BotLookupEntry>();
  const botByName = new Map<string, BotLookupEntry>();
  for (const b of allBots) {
    const entry: BotLookupEntry = {
      id: b.id,
      name: b.name,
      shape: b.shape,
      color: b.color
    };
    if (b.id) botById.set(b.id, entry);
    if (b.name) botByName.set(b.name.trim().toLowerCase(), entry);
  }
  for (const p of participants) {
    const entry: BotLookupEntry = {
      id: p.bot_id,
      name: p.name,
      shape: p.shape,
      color: p.color
    };
    if (p.bot_id) botById.set(p.bot_id, entry);
    if (p.name) botByName.set(p.name.trim().toLowerCase(), entry);
  }

  // Primary path: High-level Goal tasks from workflow.tasks in exact logical plan order
  const workflowTasks = workflow?.tasks ?? [];
  if (workflowTasks.length > 0) {
    const latestMsgIdByBotId = new Map<string, string>();
    const latestMsgIdByBotName = new Map<string, string>();

    for (const msg of messages) {
      if (msg.sender_type !== 'bot') continue;
      const meta = msg.metadata;
      const toBotObj =
        meta?.to_bot && typeof meta.to_bot === 'object'
          ? (meta.to_bot as Record<string, any>)
          : null;
      const candidateBotId = String(
        meta?.to_bot_id ?? toBotObj?.id ?? meta?.bot_id ?? msg.sender_bot_id ?? ''
      ).trim();
      const candidateBotName = String(
        meta?.to_bot_name ?? toBotObj?.name ?? meta?.bot_name ?? msg.sender_name ?? ''
      ).trim();

      if (candidateBotId) {
        latestMsgIdByBotId.set(candidateBotId, msg.id);
      }
      if (candidateBotName) {
        latestMsgIdByBotName.set(candidateBotName.toLowerCase(), msg.id);
      }
    }

    const baseCreatedAt = workflow?.updated_at ?? '';
    const planItems: ThreadTaskItem[] = workflowTasks
      .map((wt, idx) => {
        const title = cleanSingleLine(wt.title);
        if (!title) return null;
        const identity = resolveBotIdentity(
          {
            botId: wt.owner_bot_id,
            botName: wt.owner_bot_name
          },
          botById,
          botByName
        );
        const linkedMessageId =
          (identity.botId ? latestMsgIdByBotId.get(identity.botId) : undefined) ??
          (identity.botName
            ? latestMsgIdByBotName.get(identity.botName.trim().toLowerCase())
            : undefined);

        const item: ThreadTaskItem = {
          id: wt.id?.trim() || `workflow-task-${idx + 1}`,
          botId: identity.botId,
          botName: identity.botName,
          botShape: identity.botShape,
          botColor: identity.botColor,
          status: mapWorkflowTaskStatus(wt.status),
          title,
          detail: title,
          messageId: linkedMessageId,
          createdAt: baseCreatedAt
        };
        return item;
      })
      .filter((t): t is ThreadTaskItem => t !== null);

    if (planItems.length > 0) {
      const seenLiveKeys = new Set<string>();
      for (const wb of workingBots) {
        const identity = resolveBotIdentity(
          {
            botId: wb.bot_id ?? wb.id,
            botName: wb.name,
            botShape: wb.shape,
            botColor: wb.color
          },
          botById,
          botByName
        );
        const key = identity.botId
          ? `id:${identity.botId}`
          : `name:${identity.botName.toLowerCase()}`;
        if (seenLiveKeys.has(key)) continue;
        seenLiveKeys.add(key);

        const activity = cleanSingleLine(wb.activity);
        const existingInProgress = planItems.find(
          (t) => t.status === 'in_progress' && matchesBotOwner(t, identity)
        );
        if (existingInProgress) {
          if (activity && !isGenericTaskTitle(activity)) {
            existingInProgress.detail = activity;
          }
          continue;
        }

        const firstPending = planItems.find(
          (t) => t.status === 'pending' && matchesBotOwner(t, identity)
        );
        if (firstPending) {
          firstPending.status = 'in_progress';
          if (activity && !isGenericTaskTitle(activity)) {
            firstPending.detail = activity;
          }
        }
      }

      return planItems;
    }
  }

  // Fallback for legacy threads without workflow.tasks
  const participantById = botById;
  const participantByName = botByName;

  const items: InternalTaskItem[] = [];
  const handoffById = new Map<string, InternalTaskItem>();
  const handoffRequestIds = new Set<string>();
  const handoffBotRequestKeys = new Set<string>();
  const statusUpdateByBotReq = new Map<string, InternalTaskItem>();

  let maxMsgCreatedAt = '';
  let orderCounter = 0;

  // Pass 1: handoff_pickup messages (delegated bot subtasks)
  for (const msg of messages) {
    if (msg.created_at && msg.created_at > maxMsgCreatedAt) {
      maxMsgCreatedAt = msg.created_at;
    }
    const meta = msg.metadata;
    if (!meta || meta.kind !== 'handoff_pickup') continue;

    const toBotObj =
      meta.to_bot && typeof meta.to_bot === 'object' ? (meta.to_bot as Record<string, any>) : null;
    const identity = resolveBotIdentity(
      {
        botId: (meta.to_bot_id ?? toBotObj?.id ?? msg.sender_bot_id) as string | null,
        botName: (meta.to_bot_name ?? toBotObj?.name ?? msg.sender_name) as string | null,
        botShape: (meta.to_bot_shape ?? toBotObj?.shape ?? msg.sender_shape) as string | null,
        botColor: (meta.to_bot_color ?? toBotObj?.color ?? msg.sender_color) as string | null
      },
      participantById,
      participantByName
    );

    const status = mapHandoffStatus(meta.status);
    const taskSummary = cleanSingleLine(meta.task_summary);
    const outcomeSummary = cleanSingleLine(meta.outcome_summary);
    const cleanedContent = cleanText(msg.content);
    const contentFallback = cleanSingleLine(stripHandoffPrefix(cleanedContent));

    const title =
      status === 'in_progress'
        ? taskSummary || contentFallback || 'Working on task'
        : taskSummary || outcomeSummary || contentFallback || 'Completed task';

    const detail =
      status !== 'in_progress' && outcomeSummary
        ? outcomeSummary
        : cleanedContent || taskSummary || outcomeSummary || title;

    const reqId = getRequestId(msg);
    if (reqId) {
      handoffRequestIds.add(reqId);
      handoffBotRequestKeys.add(`${identity.botId}::${reqId}`);
    }

    const item: InternalTaskItem = {
      id: `handoff:${msg.id}`,
      botId: identity.botId,
      botName: identity.botName,
      botShape: identity.botShape,
      botColor: identity.botColor,
      status,
      title,
      detail,
      messageId: msg.id,
      createdAt: msg.created_at,
      orderIndex: orderCounter++
    };

    const existing = handoffById.get(item.id);
    if (!existing || toTimestampMs(item.createdAt) >= toTimestampMs(existing.createdAt)) {
      handoffById.set(item.id, item);
    }
  }

  for (const item of handoffById.values()) {
    items.push(item);
  }

  // Pass 2: status_update messages for bots/turns not already represented by a handoff_pickup with the same request_id
  for (const msg of messages) {
    const meta = msg.metadata;
    if (!meta || meta.kind !== 'status_update') continue;

    const identity = resolveBotIdentity(
      {
        botId: (meta.bot_id ?? msg.sender_bot_id) as string | null,
        botName: (meta.bot_name ?? msg.sender_name) as string | null,
        botShape: (meta.bot_shape ?? msg.sender_shape) as string | null,
        botColor: (meta.bot_color ?? msg.sender_color) as string | null
      },
      participantById,
      participantByName
    );

    const reqId = getRequestId(msg);
    if (reqId) {
      const botReqKey = `${identity.botId}::${reqId}`;
      if (handoffBotRequestKeys.has(botReqKey)) {
        continue;
      }
      if (!msg.sender_bot_id && !meta.bot_id && handoffRequestIds.has(reqId)) {
        continue;
      }
    }

    const summary = cleanSingleLine(meta.summary);
    const cleanedContent = cleanText(msg.content);
    const contentLine = cleanSingleLine(cleanedContent);
    const title = summary || contentLine;
    if (!title) continue;

    const status = mapStatusUpdateStatus(meta.status);
    const detail = cleanText(meta.summary) || cleanedContent || title;

    const item: InternalTaskItem = {
      id: `status:${msg.id}`,
      botId: identity.botId,
      botName: identity.botName,
      botShape: identity.botShape,
      botColor: identity.botColor,
      status,
      title,
      detail,
      messageId: msg.id,
      createdAt: msg.created_at,
      orderIndex: orderCounter++
    };

    if (reqId) {
      const botReqKey = `${identity.botId}::${reqId}`;
      const prev = statusUpdateByBotReq.get(botReqKey);
      if (!prev || toTimestampMs(item.createdAt) >= toTimestampMs(prev.createdAt)) {
        statusUpdateByBotReq.set(botReqKey, item);
      }
    } else {
      items.push(item);
    }
  }

  for (const item of statusUpdateByBotReq.values()) {
    items.push(item);
  }

  // Pass 3: Merge live workingBots
  const seenLiveBotKeys = new Set<string>();
  const nowIso = new Date().toISOString();
  const liveCreatedAt =
    maxMsgCreatedAt && toTimestampMs(maxMsgCreatedAt) > toTimestampMs(nowIso)
      ? maxMsgCreatedAt
      : nowIso;

  const liveAdditions: InternalTaskItem[] = [];

  for (const wb of workingBots) {
    const identity = resolveBotIdentity(
      {
        botId: wb.bot_id ?? wb.id,
        botName: wb.name,
        botShape: wb.shape,
        botColor: wb.color
      },
      participantById,
      participantByName
    );

    const botKey = identity.botId
      ? `id:${identity.botId}`
      : `name:${identity.botName.toLowerCase()}`;
    if (seenLiveBotKeys.has(botKey)) continue;
    seenLiveBotKeys.add(botKey);

    const activity = cleanSingleLine(wb.activity);
    const existingInProgress = items.find(
      (task) =>
        task.status === 'in_progress' &&
        (task.botId === identity.botId ||
          task.botName.trim().toLowerCase() === identity.botName.trim().toLowerCase())
    );

    if (existingInProgress) {
      if (activity && !isGenericTaskTitle(activity)) {
        if (isGenericTaskTitle(existingInProgress.title)) {
          existingInProgress.title = activity;
        }
        if (
          !existingInProgress.detail ||
          isGenericTaskTitle(existingInProgress.detail) ||
          existingInProgress.detail === existingInProgress.title
        ) {
          existingInProgress.detail = activity;
        }
      }
      continue;
    }

    const liveTitle = activity || 'Working in thread…';
    liveAdditions.push({
      id: `live:${identity.botId}`,
      botId: identity.botId,
      botName: identity.botName,
      botShape: identity.botShape,
      botColor: identity.botColor,
      status: 'in_progress',
      title: liveTitle,
      detail: liveTitle,
      createdAt: liveCreatedAt,
      isLive: true,
      orderIndex: orderCounter++
    });
  }

  const combined = [...liveAdditions, ...items];

  // Deduplicate by id (keep first occurrence if already merged, or newest)
  const dedupedById = new Map<string, InternalTaskItem>();
  for (const item of combined) {
    if (!dedupedById.has(item.id)) {
      dedupedById.set(item.id, item);
    }
  }

  const sorted = Array.from(dedupedById.values()).sort((a, b) => {
    const pDiff = STATUS_PRIORITY[a.status] - STATUS_PRIORITY[b.status];
    if (pDiff !== 0) return pDiff;

    const tDiff = toTimestampMs(b.createdAt) - toTimestampMs(a.createdAt);
    if (tDiff !== 0) return tDiff;

    if (Boolean(a.isLive) !== Boolean(b.isLive)) {
      return a.isLive ? -1 : 1;
    }

    return b.orderIndex - a.orderIndex;
  });

  return sorted.map(({ isLive: _isLive, orderIndex: _orderIndex, ...task }) => task);
}
