import type {
  ActionCardItem,
  ActiveRunSummary,
  AgentTaskItem,
  AntigravityUsageResponse,
  AppSettings,
  Artifact,
  Attachment,
  Bot,
  BotCodeExecResponse,
  BotCodeFileContentResponse,
  BotCodeTreeResponse,
  BotJobRun,
  BotLesson,
  BotMember,
  BotTrigger,
  CreateBotTriggerReq,
  UpdateBotTriggerReq,
  CloudComputerStatusResponse,
  CloudTestResponse,
  ComputerFileResponse,
  ComputerLog,
  ComputerStateResponse,
  Connector,
  CreateArtifactRequest,
  CreateLessonReq,
  EvalSummaryResponse,
  GuideDocState,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  LibraryResponse,
  LspDefinitionResponse,
  LspDiagnosticsResponse,
  LspHoverResponse,
  LspStatusResponse,
  LspSymbolsResponse,
  MacAppStatus,
  MacQueryResponse,
  MergeWorktreeResponse,
  Message,
  PrGuideAskRequest,
  PrGuideAskResponse,
  PrGuideDiffResponse,
  PrGuideMode,
  PrGuideResponse,
  Project,
  Routine,
  SearchResults,
  Skill,
  TeachTaskReq,
  TeachTaskResponse,
  Thread,
  ThreadDecision,
  ThreadParticipant,
  ThreadWorkflow,
  ThreadWorktreeStatus,
  ThreadMessage,
  UpdateLessonReq,
  AddLinearReactionReq,
  CreateLinearIssueReq,
  LinearComment,
  LinearIssue,
  LinearIssueDetail,
  LinearNotification,
  LinearReaction,
  LinearRepoMapping,
  LinearViewer,
  LinearWorkspaceSnapshot,
  LinearAwaitingInput,
  AskLinearTeamReq,
  AskLinearTeamResponse,
  CheckLinearAwaitingResponse,
  LinearWebhookConfig,
  MentionSearchResponse,
  StartLinearWorkReq,
  StartLinearWorkResponse,
  SyncLinearSolutionReq,
  UpdateLinearIssueReq,
  UpsertLinearRepoMappingReq,
  UpdatesResponse,
  VaultEntry,
  WorkspaceFileContentResponse,
  WorkspaceFilesResponse
} from './types';

let baseUrl = 'http://127.0.0.1:47821';
let authToken = '';

export async function initApiBase(): Promise<string> {
  if (window.clankers?.getBackendUrl) {
    baseUrl = await window.clankers.getBackendUrl();
  } else if ((import.meta as any).env?.DEV && !window.clankers) {
    const rawPort = new URLSearchParams(window.location.search).get('backendPort');
    if (rawPort && /^\d{4,5}$/.test(rawPort)) {
      const port = Number(rawPort);
      if (port >= 1024 && port <= 65535) {
        baseUrl = `http://127.0.0.1:${port}`;
      }
    }
  }
  if (window.clankers?.getAuthToken) {
    try {
      authToken = (await window.clankers.getAuthToken()) || '';
    } catch {
      authToken = '';
    }
  }
  return baseUrl;
}

export function getApiBase(): string {
  return baseUrl;
}

export function resolveAttachmentUrl(url: string): string {
  const full =
    url.startsWith('http://') || url.startsWith('https://') ? url : `${baseUrl}${url}`;
  if (!authToken) return full;
  const sep = full.includes('?') ? '&' : '?';
  return `${full}${sep}token=${encodeURIComponent(authToken)}`;
}

/**
 * Resolve a `/preview/{preview_token}` path (or raw token) against the backend origin.
 * SECURITY: NEVER append `CLANKERS_AUTH_TOKEN` (`?token=`) to `/preview/` URLs —
 * preview routes authenticate solely via their per-artifact `preview_token`.
 */
export function resolvePreviewUrl(previewPathOrToken: string | null | undefined): string | null {
  if (!previewPathOrToken) return null;
  const trimmed = previewPathOrToken.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('http://') || trimmed.startsWith('https://')) {
    return trimmed;
  }
  const path = trimmed.startsWith('/preview/')
    ? trimmed
    : `/preview/${encodeURIComponent(trimmed)}`;
  return `${baseUrl.replace(/\/+$/, '')}${path}`;
}

function buildAuthHeaders(extra?: HeadersInit): Record<string, string> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json'
  };
  if (authToken) {
    headers['Authorization'] = `Bearer ${authToken}`;
  }
  if (extra) {
    if (extra instanceof Headers) {
      extra.forEach((value, key) => {
        headers[key] = value;
      });
    } else if (Array.isArray(extra)) {
      for (const [key, value] of extra) {
        headers[key] = value;
      }
    } else {
      Object.assign(headers, extra);
    }
  }
  return headers;
}

async function parseErrorResponse(res: Response): Promise<string> {
  try {
    const text = (await res.text()).trim();
    if (!text) return `HTTP ${res.status}`;
    try {
      const parsed = JSON.parse(text);
      if (parsed && typeof parsed === 'object') {
        if (typeof parsed.error === 'string' && parsed.error.trim()) return parsed.error.trim();
        if (typeof parsed.message === 'string' && parsed.message.trim()) return parsed.message.trim();
      }
    } catch {
      // Not JSON — return raw text
    }
    return text;
  } catch {
    return `HTTP ${res.status}`;
  }
}

async function jsonFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${baseUrl}${path}`, {
    ...init,
    headers: buildAuthHeaders(init?.headers)
  });
  if (!res.ok) {
    throw new Error(await parseErrorResponse(res));
  }
  return res.json() as Promise<T>;
}

function dispatchSsePart(part: string, onEvent: (ev: any) => void) {
  for (const line of part.split('\n')) {
    if (line.startsWith('data:')) {
      const payload = line.slice(5).trim();
      if (!payload) continue;
      try {
        onEvent(JSON.parse(payload));
      } catch {
        // ignore keep-alive or malformed lines
      }
    }
  }
}

export interface ContextUsageResponse {
  active_tokens: number;
  source: 'claude_live' | 'acp_estimated' | 'none';
  turns: number;
}

export const api = {
  listBots: (includeHidden = false) =>
    jsonFetch<Bot[]>(includeHidden ? '/api/bots?include_hidden=true' : '/api/bots'),
  createBot: (body: {
    name: string;
    shape: string;
    color: string;
    description?: string;
    system_prompt?: string;
    role?: string;
    provider?: string | null;
    model?: string | null;
    working_dir?: string | null;
    antigravity_model?: string | null;
    is_private?: boolean;
    section?: string | null;
  }) => jsonFetch<Bot>('/api/bots', { method: 'POST', body: JSON.stringify(body) }),
  updateBot: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Bot>(`/api/bots/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteBot: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/bots/${id}`, { method: 'DELETE' }),

  listMessages: (botId: string) => jsonFetch<Message[]>(`/api/bots/${botId}/messages`),
  editMessage: (msgId: string, content: string) =>
    jsonFetch<Message>(`/api/messages/${msgId}`, {
      method: 'PATCH',
      body: JSON.stringify({ content })
    }),
  deleteMessage: (msgId: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/messages/${msgId}`, { method: 'DELETE' }),
  clearMessages: (botId: string) =>
    jsonFetch<{ deleted: number }>(`/api/bots/${botId}/messages`, { method: 'DELETE' }),
  toggleReaction: (msgId: string, emoji: string) =>
    jsonFetch<Message>(`/api/messages/${msgId}/reactions`, {
      method: 'POST',
      body: JSON.stringify({ emoji })
    }),
  answerCard: (msgId: string, option_index: number) =>
    jsonFetch<{ message: Message; label: string }>(`/api/messages/${msgId}/card-answer`, {
      method: 'POST',
      body: JSON.stringify({ option_index })
    }),

  uploadAttachment: (botId: string, file: { name: string; mime: string; base64: string; source?: string }) =>
    jsonFetch<Attachment>(`/api/bots/${botId}/attachments`, {
      method: 'POST',
      body: JSON.stringify(file)
    }),
  deleteAttachment: (filename: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/attachments/${encodeURIComponent(filename)}`, {
      method: 'DELETE'
    }),
  getLibrary: (botId: string) => jsonFetch<LibraryResponse>(`/api/bots/${botId}/library`),

  listRoutines: (botId: string) => jsonFetch<Routine[]>(`/api/bots/${botId}/routines`),
  createRoutine: (botId: string, body: { title: string; schedule_label: string; prompt: string; enabled?: boolean; interval_minutes?: number }) =>
    jsonFetch<Routine>(`/api/bots/${botId}/routines`, { method: 'POST', body: JSON.stringify(body) }),
  updateRoutine: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Routine>(`/api/routines/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteRoutine: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/routines/${id}`, { method: 'DELETE' }),
  runRoutine: (id: string) =>
    jsonFetch<{ message: Message; bot: Bot }>(`/api/routines/${id}/run`, { method: 'POST' }),

  listSkills: (botId: string) => jsonFetch<Skill[]>(`/api/bots/${botId}/skills`),
  createSkill: (botId: string, body: { name: string; description: string; instructions: string }) =>
    jsonFetch<Skill>(`/api/bots/${botId}/skills`, { method: 'POST', body: JSON.stringify(body) }),
  updateSkill: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Skill>(`/api/skills/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteSkill: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/skills/${id}`, { method: 'DELETE' }),

  listConnectors: () => jsonFetch<Connector[]>('/api/connectors'),
  toggleConnector: (id: string) =>
    jsonFetch<Connector>(`/api/connectors/${id}/toggle`, { method: 'POST' }),
  saveConnectorCredentials: (id: string, body: { token?: string; config_json?: string }) =>
    jsonFetch<Connector>(`/api/connectors/${id}/credentials`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  listBotConnectors: (botId: string) => jsonFetch<Connector[]>(`/api/bots/${botId}/connectors`),
  addBotConnector: (botId: string, body: { app_id: string; name: string; subtitle?: string; category?: string; icon_key?: string }) =>
    jsonFetch<Connector>(`/api/bots/${botId}/connectors`, { method: 'POST', body: JSON.stringify(body) }),
  deleteConnector: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/connectors/${id}`, { method: 'DELETE' }),

  listVault: (botId?: string) =>
    jsonFetch<VaultEntry[]>(botId ? `/api/vault?bot_id=${encodeURIComponent(botId)}` : '/api/vault'),
  createVault: (body: { bot_id?: string | null; label: string; url?: string; username: string; password: string }) =>
    jsonFetch<VaultEntry>('/api/vault', { method: 'POST', body: JSON.stringify(body) }),
  updateVaultEntry: (id: string, body: { label?: string; url?: string; username?: string; password?: string }) =>
    jsonFetch<VaultEntry>(`/api/vault/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteVault: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/vault/${id}`, { method: 'DELETE' }),

  getSettings: () => jsonFetch<AppSettings>('/api/settings'),
  patchSettings: (body: Partial<AppSettings>) =>
    jsonFetch<AppSettings>('/api/settings', { method: 'PATCH', body: JSON.stringify(body) }),

  getIntegrationsStatus: () => jsonFetch<IntegrationsStatusResponse>('/api/integrations/status'),
  getIntegrationModels: (refresh = false) =>
    jsonFetch<IntegrationsModelsResponse>(
      refresh ? '/api/integrations/models?refresh=true' : '/api/integrations/models'
    ),
  getAntigravityUsage: (refresh = false) =>
    jsonFetch<AntigravityUsageResponse>(
      refresh
        ? '/api/integrations/antigravity/usage?refresh=true'
        : '/api/integrations/antigravity/usage'
    ),
  testIntegration: (integration: 'antigravity' | 'claude_code' = 'antigravity') =>
    jsonFetch<{ ok: boolean; message: string; check: IntegrationCheck }>('/api/integrations/test', {
      method: 'POST',
      body: JSON.stringify({ integration })
    }),

  listThreads: () => jsonFetch<Thread[]>('/api/threads'),
  getThread: (id: string) => jsonFetch<Thread>(`/api/threads/${id}`),
  createThread: (body: {
    title: string;
    slug?: string;
    topic?: string;
    participant_ids: string[];
    project_ids?: string[];
    created_by_bot_id?: string | null;
    origin_message_id?: string | null;
    initial_message?: string;
    acp_working_dir?: string | null;
  }) => jsonFetch<Thread>('/api/threads', { method: 'POST', body: JSON.stringify(body) }),
  listProjects: () => jsonFetch<Project[]>('/api/projects'),
  createProject: (body: {
    name: string;
    description?: string;
    path?: string | null;
    color?: string;
  }) => jsonFetch<Project>('/api/projects', { method: 'POST', body: JSON.stringify(body) }),
  updateProject: (
    id: string,
    body: {
      name?: string;
      description?: string;
      path?: string;
      color?: string;
    }
  ) => jsonFetch<Project>(`/api/projects/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteProject: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/projects/${id}`, { method: 'DELETE' }),
  addThreadProject: (threadId: string, project_id: string) =>
    jsonFetch<{ project: Project; thread: Thread }>(`/api/threads/${threadId}/projects`, {
      method: 'POST',
      body: JSON.stringify({ project_id })
    }),
  removeThreadProject: (threadId: string, projectId: string) =>
    jsonFetch<{ thread: Thread }>(`/api/threads/${threadId}/projects/${projectId}`, {
      method: 'DELETE'
    }),
  updateThread: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Thread>(`/api/threads/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteThread: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/threads/${id}`, { method: 'DELETE' }),
  getThreadWorktree: (threadId: string) =>
    jsonFetch<ThreadWorktreeStatus>(`/api/threads/${threadId}/worktree`),
  mergeThreadWorktree: (threadId: string) =>
    jsonFetch<MergeWorktreeResponse>(`/api/threads/${threadId}/worktree/merge`, {
      method: 'POST'
    }),
  removeThreadWorktree: (threadId: string, force = false) =>
    jsonFetch<{ ok: boolean; message: string }>(
      `/api/threads/${threadId}/worktree${force ? '?force=true' : ''}`,
      { method: 'DELETE' }
    ),
  listThreadMessages: (threadId: string) =>
    jsonFetch<ThreadMessage[]>(`/api/threads/${threadId}/messages`),
  editThreadMessage: (msgId: string, content: string) =>
    jsonFetch<ThreadMessage>(`/api/thread-messages/${msgId}`, {
      method: 'PATCH',
      body: JSON.stringify({ content })
    }),
  deleteThreadMessage: (msgId: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/thread-messages/${msgId}`, { method: 'DELETE' }),
  regenerateThreadMessageStream: (
    threadId: string,
    messageId: string,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) =>
    api.streamSse(
      `/api/threads/${threadId}/messages/regenerate/stream`,
      { message_id: messageId },
      onEvent,
      signal
    ),
  uploadThreadAttachment: (
    threadId: string,
    file: { name: string; mime: string; base64: string; source?: string }
  ) =>
    jsonFetch<Attachment>(`/api/threads/${threadId}/attachments`, {
      method: 'POST',
      body: JSON.stringify(file)
    }),
  summarizeThread: (threadId: string) =>
    jsonFetch<{ message: ThreadMessage; thread: Thread }>(`/api/threads/${threadId}/summarize`, {
      method: 'POST'
    }),
  toggleThreadReaction: (msgId: string, emoji: string) =>
    jsonFetch<ThreadMessage>(`/api/thread-messages/${msgId}/reactions`, {
      method: 'POST',
      body: JSON.stringify({ emoji })
    }),
  listSideThreads: (parentThreadId: string) =>
    jsonFetch<Thread[]>(`/api/threads/${parentThreadId}/side-threads`),
  createSideThread: (
    parentThreadId: string,
    body: {
      title?: string;
      topic?: string;
      parent_message_id?: string | null;
      participant_ids?: string[];
      initial_message?: string;
    }
  ) =>
    jsonFetch<Thread>(`/api/threads/${parentThreadId}/side-threads`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  postSideThreadDecision: (sideThreadId: string, content: string) =>
    jsonFetch<{ message: ThreadMessage; parent_thread: Thread }>(
      `/api/threads/${sideThreadId}/post-decision`,
      {
        method: 'POST',
        body: JSON.stringify({ content })
      }
    ),

  listThreadDecisions: (threadId: string, sideThreadId?: string) =>
    jsonFetch<ThreadDecision[]>(
      sideThreadId
        ? `/api/threads/${threadId}/decisions?side_thread_id=${encodeURIComponent(sideThreadId)}`
        : `/api/threads/${threadId}/decisions`
    ),
  createThreadDecision: (
    threadId: string,
    body: {
      title: string;
      summary?: string;
      side_thread_id?: string | null;
      source_message_id?: string | null;
      category?: 'product' | 'technical' | string;
      refines_layer?: 'goal' | 'product' | 'technical' | null;
      refines_section?: string | null;
      proposed_change?: string | null;
    }
  ) =>
    jsonFetch<ThreadDecision>(`/api/threads/${threadId}/decisions`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  updateDecision: (
    decisionId: string,
    body: {
      title?: string;
      summary?: string;
      status?: 'open' | 'resolved';
      resolution?: string;
      post_to_main?: boolean;
      category?: 'product' | 'technical' | string;
      refines_layer?: 'goal' | 'product' | 'technical' | null;
      refines_section?: string | null;
      proposed_change?: string | null;
    }
  ) =>
    jsonFetch<{
      decision: ThreadDecision;
      main_message: ThreadMessage | null;
      parent_thread: Thread | null;
      ready_for_spec?: boolean;
      ready_to_resume?: boolean;
    }>(`/api/decisions/${decisionId}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteDecision: (decisionId: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/decisions/${decisionId}`, { method: 'DELETE' }),
  openDecisionSubChat: (decisionId: string) =>
    jsonFetch<{ decision: ThreadDecision; thread: Thread; messages: ThreadMessage[] }>(
      `/api/decisions/${decisionId}/sub-chat`,
      { method: 'POST' }
    ),

  search: (q: string) => jsonFetch<SearchResults>(`/api/search?q=${encodeURIComponent(q)}`),

  getComputerState: (botId: string) =>
    jsonFetch<ComputerStateResponse>(`/api/bots/${botId}/computer`),
  readComputerFile: (botId: string, path: string) =>
    jsonFetch<ComputerFileResponse>(
      `/api/bots/${botId}/computer/file?path=${encodeURIComponent(path)}`
    ),
  setComputerStatus: (botId: string, status: 'awake' | 'sleeping' | string) =>
    jsonFetch<ComputerStateResponse>(`/api/bots/${botId}/computer/status`, {
      method: 'POST',
      body: JSON.stringify({ status })
    }),
  execComputer: (botId: string, body: { command: string; working_dir?: string }) =>
    jsonFetch<{ log: ComputerLog; requires_approval: boolean; bot: Bot }>(
      `/api/bots/${botId}/computer/exec`,
      { method: 'POST', body: JSON.stringify(body) }
    ),
  approveComputerLog: (botId: string, logId: string) =>
    jsonFetch<{ log: ComputerLog; bot: Bot }>(
      `/api/bots/${botId}/computer/logs/${logId}/approve`,
      { method: 'POST' }
    ),
  rejectComputerLog: (botId: string, logId: string) =>
    jsonFetch<{ log: ComputerLog }>(
      `/api/bots/${botId}/computer/logs/${logId}/reject`,
      { method: 'POST' }
    ),

  getCloudComputerStatus: () =>
    jsonFetch<CloudComputerStatusResponse>('/api/computer/cloud/status'),
  startCloudComputer: () =>
    jsonFetch<CloudComputerStatusResponse>('/api/computer/cloud/start', { method: 'POST' }),
  stopCloudComputer: () =>
    jsonFetch<CloudComputerStatusResponse>('/api/computer/cloud/stop', { method: 'POST' }),
  testCloudComputer: () =>
    jsonFetch<CloudTestResponse>('/api/computer/cloud/test', { method: 'POST' }),

  listBotMembers: (botId: string) => jsonFetch<BotMember[]>(`/api/bots/${botId}/members`),
  addBotMember: (botId: string, body: { name: string; email?: string; role?: string }) =>
    jsonFetch<BotMember>(`/api/bots/${botId}/members`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  updateBotMemberRole: (botId: string, memberId: string, role: string) =>
    jsonFetch<BotMember>(`/api/bots/${botId}/members/${memberId}`, {
      method: 'PATCH',
      body: JSON.stringify({ role })
    }),
  deleteBotMember: (botId: string, memberId: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/bots/${botId}/members/${memberId}`, {
      method: 'DELETE'
    }),

  teachTask: (botId: string, body: TeachTaskReq) =>
    jsonFetch<TeachTaskResponse>(`/api/bots/${botId}/teach`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  getMacStatus: () => jsonFetch<MacAppStatus[]>('/api/macos/status'),
  queryMacApp: (body: { app: string; query?: string }) =>
    jsonFetch<MacQueryResponse>('/api/macos/query', {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  getUpdates: (since?: string) =>
    jsonFetch<UpdatesResponse>(
      since ? `/api/events/updates?since=${encodeURIComponent(since)}` : '/api/events/updates'
    ),
  listActiveRuns: () => jsonFetch<ActiveRunSummary[]>('/api/runs/active'),
  listActionCards: () => jsonFetch<ActionCardItem[]>('/api/action-cards'),
  listAgentTasks: () => jsonFetch<AgentTaskItem[]>('/api/agents/tasks'),
  updateThreadWorkflow: (threadId: string, body: Partial<ThreadWorkflow>) =>
    jsonFetch<{ thread: Thread }>(`/api/threads/${threadId}/workflow`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  decideThreadSwarm: (threadId: string, action: 'accept' | 'dismiss') =>
    jsonFetch<{ ok: boolean; thread: Thread; started: boolean }>(
      `/api/threads/${encodeURIComponent(threadId)}/workflow/swarm-decision`,
      {
        method: 'POST',
        body: JSON.stringify({ action })
      }
    ),
  draftThreadSpecStream: (
    threadId: string,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) => api.streamSse(`/api/threads/${threadId}/workflow/draft-spec`, undefined, onEvent, signal),
  approveThreadSpecStream: (
    threadId: string,
    body: { spec_markdown?: string },
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) => api.streamSse(`/api/threads/${threadId}/workflow/approve-spec`, body, onEvent, signal),
  startImplementingStream: (
    threadId: string,
    body: Record<string, unknown>,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) =>
    api.streamSse(
      `/api/threads/${threadId}/workflow/start-implementing`,
      body,
      onEvent,
      signal
    ),
  requestSpecChangesStream: (
    threadId: string,
    feedback: string,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) =>
    api.streamSse(
      `/api/threads/${threadId}/workflow/request-changes`,
      { feedback },
      onEvent,
      signal
    ),
  resumeThreadWorkflowStream: (
    threadId: string,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ) => api.streamSse(`/api/threads/${threadId}/workflow/resume`, undefined, onEvent, signal),
  stopThreadRun: (threadId: string) =>
    jsonFetch<{ stopped: boolean }>(`/api/threads/${threadId}/stop`, { method: 'POST' }),
  stopBotRun: (botId: string) =>
    jsonFetch<{ stopped: boolean }>(`/api/bots/${botId}/stop`, { method: 'POST' }),
  getBotContext: (botId: string) =>
    jsonFetch<ContextUsageResponse>(`/api/bots/${botId}/context`),
  getThreadContext: (threadId: string) =>
    jsonFetch<ContextUsageResponse>(`/api/threads/${threadId}/context`),
  resetBotContext: (botId: string) =>
    jsonFetch<{ ok: boolean; evicted_sessions: number }>(`/api/bots/${botId}/context/reset`, {
      method: 'POST'
    }),
  resetThreadContext: (threadId: string) =>
    jsonFetch<{ ok: boolean; evicted_sessions: number }>(
      `/api/threads/${threadId}/context/reset`,
      { method: 'POST' }
    ),

  // ---- Artifacts & Workspace Files ----

  listArtifacts: (scopeType?: string, scopeId?: string | null) => {
    const params = new URLSearchParams();
    if (scopeType) params.set('scope_type', scopeType);
    if (scopeId) params.set('scope_id', scopeId);
    const qs = params.toString();
    return jsonFetch<Artifact[]>(qs ? `/api/artifacts?${qs}` : '/api/artifacts');
  },
  createArtifact: (body: CreateArtifactRequest) =>
    jsonFetch<Artifact>('/api/artifacts', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  getArtifact: (id: string) => jsonFetch<Artifact>(`/api/artifacts/${encodeURIComponent(id)}`),
  deleteArtifact: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/artifacts/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),

  listLessons: (botId?: string | null, projectId?: string | null) => {
    const qs = new URLSearchParams();
    if (botId) qs.set('bot_id', botId);
    if (projectId) qs.set('project_id', projectId);
    const q = qs.toString();
    return jsonFetch<BotLesson[]>(`/api/lessons${q ? `?${q}` : ''}`);
  },
  createLesson: (body: CreateLessonReq) =>
    jsonFetch<BotLesson>('/api/lessons', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  updateLesson: (id: string, body: UpdateLessonReq) =>
    jsonFetch<BotLesson>(`/api/lessons/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteLesson: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/lessons/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),
  getEvalSummary: (projectId?: string | null) => {
    const qs = projectId ? `?project_id=${encodeURIComponent(projectId)}` : '';
    return jsonFetch<EvalSummaryResponse>(`/api/eval/summary${qs}`);
  },
  listWorkspaceFiles: (params: {
    scope_type?: string;
    scope_id?: string | null;
    root?: string | null;
    subpath?: string | null;
  }) => {
    const qs = new URLSearchParams();
    if (params.scope_type) qs.set('scope_type', params.scope_type);
    if (params.scope_id) qs.set('scope_id', params.scope_id);
    if (params.root) qs.set('root', params.root);
    if (params.subpath) qs.set('subpath', params.subpath);
    const q = qs.toString();
    return jsonFetch<WorkspaceFilesResponse>(
      q ? `/api/workspace/files?${q}` : '/api/workspace/files'
    );
  },
  readWorkspaceFile: (params: {
    path: string;
    scope_type?: string;
    scope_id?: string | null;
    root?: string | null;
  }) => {
    const qs = new URLSearchParams();
    qs.set('path', params.path);
    if (params.scope_type) qs.set('scope_type', params.scope_type);
    if (params.scope_id) qs.set('scope_id', params.scope_id);
    if (params.root) qs.set('root', params.root);
    return jsonFetch<WorkspaceFileContentResponse>(`/api/workspace/file?${qs.toString()}`);
  },
  getLspStatus: (params: {
    path: string;
    root?: string | null;
    scope_type?: string;
    scope_id?: string | null;
  }) => {
    const qs = new URLSearchParams();
    qs.set('path', params.path);
    if (params.root) qs.set('root', params.root);
    if (params.scope_type) qs.set('scope_type', params.scope_type);
    if (params.scope_id) qs.set('scope_id', params.scope_id);
    return jsonFetch<LspStatusResponse>(`/api/lsp/status?${qs.toString()}`);
  },
  getLspSymbols: (body: {
    path: string;
    root?: string | null;
    scope_type?: string;
    scope_id?: string | null;
  }) =>
    jsonFetch<LspSymbolsResponse>('/api/lsp/symbols', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  getLspHover: (body: {
    path: string;
    line: number;
    character: number;
    root?: string | null;
    scope_type?: string;
    scope_id?: string | null;
  }) =>
    jsonFetch<LspHoverResponse>('/api/lsp/hover', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  getLspDefinition: (body: {
    path: string;
    line: number;
    character: number;
    root?: string | null;
    scope_type?: string;
    scope_id?: string | null;
  }) =>
    jsonFetch<LspDefinitionResponse>('/api/lsp/definition', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  getLspDiagnostics: (body: {
    path: string;
    root?: string | null;
    scope_type?: string;
    scope_id?: string | null;
  }) =>
    jsonFetch<LspDiagnosticsResponse>('/api/lsp/diagnostics', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  async fetchAttachmentText(url: string): Promise<string> {
    const full =
      url.startsWith('http://') || url.startsWith('https://') ? url : `${baseUrl}${url}`;
    const headers: Record<string, string> = {};
    if (authToken) headers['Authorization'] = `Bearer ${authToken}`;
    const res = await fetch(full, { headers });
    if (!res.ok) {
      throw new Error(await parseErrorResponse(res));
    }
    return res.text();
  },

  getPrGuide: (params?: {
    scope_type?: 'global' | 'thread' | 'bot';
    scope_id?: string | null;
    root?: string | null;
    mode?: PrGuideMode;
  }) => {
    const qs = new URLSearchParams();
    if (params?.scope_type) qs.set('scope_type', params.scope_type);
    if (params?.scope_id) qs.set('scope_id', params.scope_id);
    if (params?.root) qs.set('root', params.root);
    if (params?.mode) qs.set('mode', params.mode);
    const q = qs.toString();
    return jsonFetch<PrGuideResponse>(`/api/workspace/guide${q ? `?${q}` : ''}`);
  },

  getPrGuideDiff: (params: {
    scope_type?: 'global' | 'thread' | 'bot';
    scope_id?: string | null;
    root?: string | null;
    mode?: PrGuideMode;
    path: string;
  }) => {
    const qs = new URLSearchParams();
    if (params.scope_type) qs.set('scope_type', params.scope_type);
    if (params.scope_id) qs.set('scope_id', params.scope_id);
    if (params.root) qs.set('root', params.root);
    if (params.mode) qs.set('mode', params.mode);
    qs.set('path', params.path);
    return jsonFetch<PrGuideDiffResponse>(`/api/workspace/guide/diff?${qs.toString()}`);
  },

  askPrGuideQuestion: (body: PrGuideAskRequest) =>
    jsonFetch<PrGuideAskResponse>('/api/workspace/guide/ask', {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  updateGuideReview: (payload: {
    scope_type: string;
    scope_id?: string | null;
    repo_root?: string | null;
    path?: string | null;
    update_id?: string | null;
    reviewed: boolean;
  }) =>
    jsonFetch<{ ok: boolean; guide_doc: GuideDocState | null }>('/api/workspace/guide/review', {
      method: 'POST',
      body: JSON.stringify(payload)
    }),

  // Linear Source-of-Truth API
  getLinearStatus: () =>
    jsonFetch<{ connected: boolean; has_token: boolean }>('/api/linear/status'),

  connectLinear: (api_key: string) =>
    jsonFetch<{ ok: boolean; viewer: LinearViewer; workspace?: LinearWorkspaceSnapshot | null }>(
      '/api/linear/connect',
      {
        method: 'POST',
        body: JSON.stringify({ api_key })
      }
    ),

  disconnectLinear: () =>
    jsonFetch<{ ok: boolean; connected: boolean }>('/api/linear/connect', {
      method: 'DELETE'
    }),

  getLinearWorkspace: () => jsonFetch<LinearWorkspaceSnapshot>('/api/linear/workspace'),

  listLinearIssues: (params?: {
    team_id?: string | null;
    project_id?: string | null;
    cycle_id?: string | null;
    assignee?: string | null;
    state_type?: string | null;
    q?: string | null;
    limit?: number;
  }) => {
    const qs = new URLSearchParams();
    if (params?.team_id) qs.set('team_id', params.team_id);
    if (params?.project_id) qs.set('project_id', params.project_id);
    if (params?.cycle_id) qs.set('cycle_id', params.cycle_id);
    if (params?.assignee) qs.set('assignee', params.assignee);
    if (params?.state_type && params.state_type !== 'all') qs.set('state_type', params.state_type);
    if (params?.q?.trim()) qs.set('q', params.q.trim());
    if (params?.limit) qs.set('limit', String(params.limit));
    const suffix = qs.toString() ? `?${qs.toString()}` : '';
    return jsonFetch<LinearIssue[]>(`/api/linear/issues${suffix}`);
  },

  createLinearIssue: (req: CreateLinearIssueReq) =>
    jsonFetch<LinearIssue>('/api/linear/issues', {
      method: 'POST',
      body: JSON.stringify(req)
    }),

  getLinearIssue: (issueId: string) =>
    jsonFetch<LinearIssueDetail>(`/api/linear/issues/${encodeURIComponent(issueId)}`),

  updateLinearIssue: (issueId: string, req: UpdateLinearIssueReq) =>
    jsonFetch<LinearIssue>(`/api/linear/issues/${encodeURIComponent(issueId)}`, {
      method: 'PATCH',
      body: JSON.stringify(req)
    }),

  archiveLinearIssue: (issueId: string, trash = false) =>
    jsonFetch<{ ok?: boolean; archived?: boolean; deleted?: boolean }>(
      `/api/linear/issues/${encodeURIComponent(issueId)}${trash ? '?trash=true' : ''}`,
      { method: 'DELETE' }
    ),

  createLinearComment: (issueId: string, body: string, parentId?: string | null) =>
    jsonFetch<LinearComment>(`/api/linear/issues/${encodeURIComponent(issueId)}/comments`, {
      method: 'POST',
      body: JSON.stringify(parentId ? { body, parent_id: parentId } : { body })
    }),

  updateLinearComment: (commentId: string, body: string) =>
    jsonFetch<LinearComment>(`/api/linear/comments/${encodeURIComponent(commentId)}`, {
      method: 'PATCH',
      body: JSON.stringify({ body })
    }),

  deleteLinearComment: (commentId: string) =>
    jsonFetch<{ ok?: boolean; deleted?: boolean }>(
      `/api/linear/comments/${encodeURIComponent(commentId)}`,
      { method: 'DELETE' }
    ),

  addLinearReaction: (req: AddLinearReactionReq) =>
    jsonFetch<LinearReaction>('/api/linear/reactions', {
      method: 'POST',
      body: JSON.stringify(req)
    }),

  removeLinearReaction: (reactionId: string) =>
    jsonFetch<{ ok?: boolean; deleted?: boolean }>(
      `/api/linear/reactions/${encodeURIComponent(reactionId)}`,
      { method: 'DELETE' }
    ),

  listLinearNotifications: (limit = 40) =>
    jsonFetch<LinearNotification[]>(`/api/linear/notifications?limit=${limit}`),

  markLinearNotificationRead: (notificationId: string) =>
    jsonFetch<{ ok?: boolean; id?: string; read_at?: string | null }>(
      `/api/linear/notifications/${encodeURIComponent(notificationId)}/read`,
      { method: 'POST' }
    ),

  searchMentions: (q: string) =>
    jsonFetch<MentionSearchResponse>(`/api/mentions/search?q=${encodeURIComponent(q)}`),

  listLinearMappings: () => jsonFetch<LinearRepoMapping[]>('/api/linear/mappings'),

  upsertLinearMapping: (req: UpsertLinearRepoMappingReq) =>
    jsonFetch<LinearRepoMapping>('/api/linear/mappings', {
      method: 'PUT',
      body: JSON.stringify(req)
    }),

  deleteLinearMapping: (scopeType: 'team' | 'project', scopeId: string) =>
    jsonFetch<{ deleted: boolean }>(
      `/api/linear/mappings/${encodeURIComponent(scopeType)}/${encodeURIComponent(scopeId)}`,
      { method: 'DELETE' }
    ),

  startLinearWork: (issueId: string, req: StartLinearWorkReq) =>
    jsonFetch<StartLinearWorkResponse>(
      `/api/linear/issues/${encodeURIComponent(issueId)}/start-work`,
      {
        method: 'POST',
        body: JSON.stringify(req)
      }
    ),

  syncLinearSolution: (issueId: string, req: SyncLinearSolutionReq) =>
    jsonFetch<{
      ok: boolean;
      comment: LinearComment;
      state_updated: boolean;
      merged: boolean;
    }>(`/api/linear/issues/${encodeURIComponent(issueId)}/sync-solution`, {
      method: 'POST',
      body: JSON.stringify(req)
    }),

  askLinearTeam: (issueId: string, req: AskLinearTeamReq) =>
    jsonFetch<AskLinearTeamResponse>(
      `/api/linear/issues/${encodeURIComponent(issueId)}/ask`,
      {
        method: 'POST',
        body: JSON.stringify(req)
      }
    ),

  listLinearAwaiting: (params?: { thread_id?: string; status?: string }) => {
    const qs = new URLSearchParams();
    if (params?.thread_id) qs.set('thread_id', params.thread_id);
    if (params?.status) qs.set('status', params.status);
    const suffix = qs.toString() ? `?${qs.toString()}` : '';
    return jsonFetch<LinearAwaitingInput[]>(`/api/linear/awaiting${suffix}`);
  },

  checkLinearAwaiting: (id: string) =>
    jsonFetch<CheckLinearAwaitingResponse>(
      `/api/linear/awaiting/${encodeURIComponent(id)}/check`,
      { method: 'POST' }
    ),

  cancelLinearAwaiting: (id: string) =>
    jsonFetch<{ ok: boolean; awaiting?: LinearAwaitingInput }>(
      `/api/linear/awaiting/${encodeURIComponent(id)}`,
      {
        method: 'DELETE'
      }
    ),

  getLinearWebhookConfig: () =>
    jsonFetch<LinearWebhookConfig>('/api/linear/webhook-config'),

  updateLinearWebhookConfig: (secret: string | null) =>
    jsonFetch<LinearWebhookConfig>('/api/linear/webhook-config', {
      method: 'PATCH',
      body: JSON.stringify({ secret })
    }),

  listAllSkills: () => jsonFetch<Skill[]>('/api/skills'),

  listBotTriggers: (botId: string) =>
    jsonFetch<BotTrigger[]>(`/api/bots/${encodeURIComponent(botId)}/triggers`),

  createBotTrigger: (botId: string, req: CreateBotTriggerReq) =>
    jsonFetch<BotTrigger>(`/api/bots/${encodeURIComponent(botId)}/triggers`, {
      method: 'POST',
      body: JSON.stringify(req)
    }),

  updateBotTrigger: (triggerId: string, req: UpdateBotTriggerReq) =>
    jsonFetch<BotTrigger>(`/api/triggers/${encodeURIComponent(triggerId)}`, {
      method: 'PATCH',
      body: JSON.stringify(req)
    }),

  deleteBotTrigger: (triggerId: string) =>
    jsonFetch<{ ok: boolean }>(`/api/triggers/${encodeURIComponent(triggerId)}`, {
      method: 'DELETE'
    }),

  runBotTrigger: (triggerId: string, payload?: unknown) =>
    jsonFetch<{ ok: boolean; run: BotJobRun }>(
      `/api/triggers/${encodeURIComponent(triggerId)}/run`,
      {
        method: 'POST',
        body: JSON.stringify(payload !== undefined ? { payload } : {})
      }
    ),

  listBotJobRuns: (botId: string) =>
    jsonFetch<BotJobRun[]>(`/api/bots/${encodeURIComponent(botId)}/job-runs`),

  getBotCode: (botId: string) =>
    jsonFetch<BotCodeTreeResponse>(`/api/bots/${encodeURIComponent(botId)}/code`),

  readBotCodeFile: (botId: string, relPath: string) =>
    jsonFetch<BotCodeFileContentResponse>(
      `/api/bots/${encodeURIComponent(botId)}/code/file?path=${encodeURIComponent(relPath)}`
    ),

  writeBotCodeFile: (botId: string, path: string, content: string) =>
    jsonFetch<{ ok: boolean; rel_path: string; size: number }>(
      `/api/bots/${encodeURIComponent(botId)}/code/file`,
      {
        method: 'PUT',
        body: JSON.stringify({ path, content })
      }
    ),

  deleteBotCodeFile: (botId: string, relPath: string) =>
    jsonFetch<{ ok: boolean; deleted: boolean }>(
      `/api/bots/${encodeURIComponent(botId)}/code/file?path=${encodeURIComponent(relPath)}`,
      { method: 'DELETE' }
    ),

  execBotCode: (botId: string, req: { path?: string; command?: string }) =>
    jsonFetch<BotCodeExecResponse>(
      `/api/bots/${encodeURIComponent(botId)}/code/exec`,
      {
        method: 'POST',
        body: JSON.stringify(req)
      }
    ),

  async streamSse(
    path: string,
    body: unknown,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ): Promise<void> {
    const res = await fetch(`${baseUrl}${path}`, {
      method: 'POST',
      headers: buildAuthHeaders(),
      body: body !== undefined ? JSON.stringify(body) : undefined,
      signal
    });
    await readSseResponse(res, onEvent);
  },

  async subscribeSse(
    path: string,
    onEvent: (ev: any) => void,
    signal?: AbortSignal
  ): Promise<void> {
    const res = await fetch(`${baseUrl}${path}`, {
      method: 'GET',
      headers: buildAuthHeaders(),
      signal
    });
    await readSseResponse(res, onEvent);
  }
};

async function readSseResponse(res: Response, onEvent: (ev: any) => void): Promise<void> {
  if (!res.ok) {
    throw new Error(await parseErrorResponse(res));
  }
  if (!res.body) {
    throw new Error(`Stream failed: ${res.status}`);
  }
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';

  while (true) {
    const { value, done } = await reader.read();
    if (done) {
      buffer += decoder.decode().replace(/\r\n/g, '\n');
      break;
    }
    buffer += decoder.decode(value, { stream: true }).replace(/\r\n/g, '\n');
    const parts = buffer.split('\n\n');
    buffer = parts.pop() || '';
    for (const part of parts) {
      dispatchSsePart(part, onEvent);
    }
  }

  if (buffer.trim()) {
    for (const part of buffer.split('\n\n')) {
      if (part.trim()) {
        dispatchSsePart(part, onEvent);
      }
    }
  }
}
