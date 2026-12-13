import { resolveInitialBranch } from './gitBranches';
import type { Chat, Project, ProjectGitBranchesResponse } from './types';

export const LAST_CHAT_DEFAULTS_STORAGE_KEY = 'clankers.lastChatDefaults';

export interface ChatDefaults {
  agentId: string;
  model: string;
  projectId: string | null;
  branch: string | null;
  useWorktree: boolean;
}

function normalizeNonEmpty(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function loadLastChatDefaults(
  storageKey = LAST_CHAT_DEFAULTS_STORAGE_KEY
): Partial<ChatDefaults> | null {
  try {
    if (typeof localStorage === 'undefined') return null;
    const raw = localStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return null;

    const result: Partial<ChatDefaults> = {};
    const agentId = normalizeNonEmpty(parsed.agentId);
    if (agentId) result.agentId = agentId;

    const model = normalizeNonEmpty(parsed.model);
    if (model) result.model = model;

    if (parsed.projectId === null) {
      result.projectId = null;
    } else {
      const projectId = normalizeNonEmpty(parsed.projectId);
      if (projectId) result.projectId = projectId;
    }

    if (parsed.branch === null) {
      result.branch = null;
    } else {
      const branch = normalizeNonEmpty(parsed.branch);
      if (branch) result.branch = branch;
    }

    if (typeof parsed.useWorktree === 'boolean') {
      result.useWorktree = parsed.useWorktree;
    }

    return Object.keys(result).length > 0 ? result : null;
  } catch {
    return null;
  }
}

export function saveLastChatDefaults(
  defaults: ChatDefaults,
  storageKey = LAST_CHAT_DEFAULTS_STORAGE_KEY
): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(storageKey, JSON.stringify(defaults));
  } catch {
    // ignore storage errors
  }
}

export function findMostRecentChat(chats: Chat[]): Chat | null {
  let latest: Chat | null = null;
  let latestTs = '';
  for (const chat of chats) {
    const ts = chat.last_message_at || chat.updated_at || chat.created_at || '';
    if (!latest || ts.localeCompare(latestTs) > 0) {
      latest = chat;
      latestTs = ts;
    }
  }
  return latest;
}

export function extractChatDefaults(
  chat: Chat,
  projects: Project[],
  projectBranches: Record<string, ProjectGitBranchesResponse> = {},
  activeGitDiffBranch: string | null = null,
  fallbackAgentId = 'agy',
  fallbackModel = 'neon'
): ChatDefaults {
  const agentId = normalizeNonEmpty(chat.agent_id) ?? fallbackAgentId;
  const model = normalizeNonEmpty(chat.model) ?? fallbackModel;
  const project = chat.project_id ? projects.find((p) => p.id === chat.project_id) ?? null : null;
  const projectId = project ? project.id : null;

  if (!projectId) {
    return {
      agentId,
      model,
      projectId: null,
      branch: null,
      useWorktree: false
    };
  }

  const branchInfo = projectBranches[projectId];
  const useWorktree = Boolean(normalizeNonEmpty(chat.worktree_path));
  let branch: string | null;

  if (useWorktree) {
    // A worktree chat's `branch` is its ephemeral worktree branch; prefer the repo's
    // base/default branch for the next chat when available.
    branch =
      resolveInitialBranch(branchInfo, project?.default_branch) ??
      normalizeNonEmpty(chat.branch);
  } else {
    branch =
      normalizeNonEmpty(chat.branch) ??
      normalizeNonEmpty(activeGitDiffBranch) ??
      resolveInitialBranch(branchInfo, project?.default_branch);
  }

  return {
    agentId,
    model,
    projectId,
    branch,
    useWorktree
  };
}

export function resolveInitialChatDefaults(options: {
  savedDefaults: Partial<ChatDefaults> | null;
  chats: Chat[];
  projects: Project[];
  fallbackAgentId?: string;
  fallbackModel?: string;
}): ChatDefaults {
  const fallbackAgentId = normalizeNonEmpty(options.fallbackAgentId) ?? 'agy';
  const fallbackModel = normalizeNonEmpty(options.fallbackModel) ?? 'neon';
  const { savedDefaults, chats, projects } = options;

  const mostRecent = findMostRecentChat(chats);
  const fromMostRecent = mostRecent
    ? extractChatDefaults(mostRecent, projects, {}, null, fallbackAgentId, fallbackModel)
    : null;

  if (!savedDefaults) {
    return (
      fromMostRecent ?? {
        agentId: fallbackAgentId,
        model: fallbackModel,
        projectId: null,
        branch: null,
        useWorktree: false
      }
    );
  }

  const agentId = savedDefaults.agentId ?? fromMostRecent?.agentId ?? fallbackAgentId;
  const model = savedDefaults.model ?? fromMostRecent?.model ?? fallbackModel;

  let projectId: string | null;
  if (savedDefaults.projectId !== undefined) {
    projectId =
      savedDefaults.projectId && projects.some((p) => p.id === savedDefaults.projectId)
        ? savedDefaults.projectId
        : null;
  } else {
    projectId = fromMostRecent?.projectId ?? null;
  }

  if (!projectId) {
    return {
      agentId,
      model,
      projectId: null,
      branch: null,
      useWorktree: false
    };
  }

  const proj = projects.find((p) => p.id === projectId) ?? null;
  const sameAsRecent = projectId === fromMostRecent?.projectId;
  const useWorktree =
    savedDefaults.useWorktree ??
    (sameAsRecent ? fromMostRecent.useWorktree : Boolean(proj?.default_use_worktree));
  const branch =
    (savedDefaults.branch !== undefined ? savedDefaults.branch : null) ??
    (sameAsRecent ? fromMostRecent.branch : null) ??
    normalizeNonEmpty(proj?.default_branch);

  return {
    agentId,
    model,
    projectId,
    branch,
    useWorktree
  };
}

export function resolveNewChatDefaults(options: {
  presetProjectId?: string | null;
  activeChat: Chat | null;
  activeGitDiffBranch?: string | null;
  currentPending: ChatDefaults;
  projects: Project[];
  projectBranches: Record<string, ProjectGitBranchesResponse>;
  fallbackAgentId?: string;
  fallbackModel?: string;
}): ChatDefaults {
  const fallbackAgentId = normalizeNonEmpty(options.fallbackAgentId) ?? 'agy';
  const fallbackModel = normalizeNonEmpty(options.fallbackModel) ?? 'neon';
  const { presetProjectId, activeChat, activeGitDiffBranch, currentPending, projects, projectBranches } =
    options;

  const base: ChatDefaults = activeChat
    ? extractChatDefaults(
        activeChat,
        projects,
        projectBranches,
        activeGitDiffBranch ?? null,
        fallbackAgentId,
        fallbackModel
      )
    : (() => {
        const validProject =
          currentPending.projectId && projects.some((p) => p.id === currentPending.projectId)
            ? currentPending.projectId
            : null;
        return {
          agentId: normalizeNonEmpty(currentPending.agentId) ?? fallbackAgentId,
          model: normalizeNonEmpty(currentPending.model) ?? fallbackModel,
          projectId: validProject,
          branch: validProject ? normalizeNonEmpty(currentPending.branch) : null,
          useWorktree: validProject ? Boolean(currentPending.useWorktree) : false
        };
      })();

  if (presetProjectId === undefined) {
    return base;
  }

  const targetProject =
    presetProjectId && projects.some((p) => p.id === presetProjectId)
      ? projects.find((p) => p.id === presetProjectId) ?? null
      : null;

  if (!targetProject) {
    return {
      ...base,
      projectId: null,
      branch: null,
      useWorktree: false
    };
  }

  if (targetProject.id === base.projectId) {
    return base;
  }

  return {
    ...base,
    projectId: targetProject.id,
    branch: resolveInitialBranch(projectBranches[targetProject.id], targetProject.default_branch),
    useWorktree: Boolean(targetProject.default_use_worktree)
  };
}
