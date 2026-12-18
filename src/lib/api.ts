import type {
  ActiveStreamSnapshot,
  AgentStatusView,
  AgentUpdatesStatusResponse,
  AntigravityUsageResponse,
  AppSettings,
  ApprovalRequestRecord,
  AttachedContextItem,
  Attachment,
  BrowserScreenshot,
  Chat,
  ChatGitStatus,
  ChatMarkdownFilesResponse,
  ChatMessage,
  ClaudeDesktopHandoff,
  ContextWindowUsage,
  CreateChatInput,
  CreateClaudeDesktopHandoffInput,
  CreateDocCommentInput,
  DiscoveredMcpServer,
  ImportMcpServersResponse,
  McpServerConfig,
  McpSignInSnapshot,
  UpsertMcpServerRequest,
  DocComment,
  ExternalIntegrationsStatus,
  FileViewerContent,
  ChangeGuideResponse,
  ChangeGuideScope,
  GitDiffResponse,
  HandoffPreviewResponse,
  HandoffRequest,
  HandoffResponse,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  LinearIssueDetailResponse,
  LinearIssuesResponse,
  MarkdownFileContent,
  PermissionRequestEvent,
  PlanEntry,
  Project,
  ProjectArtifactHintResponse,
  ProjectGitBranchesResponse,
  SearchResults,
  SetupStatus,
  SkillsResponse,
  SlackChannelsResponse,
  SlackHistoryResponse,
  CreateTerminalInput,
  TerminalBufferResponse,
  TerminalSessionInfo,
  ToolCallRecord,
  UiStateSnapshot,
  UpdateAgentsResponse,
  UpdateChatInput,
  UpdateClaudeDesktopHandoffInput,
  UpdateDocCommentInput,
  UpdateWorkItemInput,
  UpsertAgentRequest,
  UpsertWorkItemInput,
  WorkBoardSnapshot,
  WorkItem,
  WorkItemDetail,
  WorkNote,
  WorkspaceTrust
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
    const rawToken = new URLSearchParams(window.location.search).get('token');
    if (rawToken) {
      authToken = rawToken;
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

export function getAuthToken(): string {
  return authToken;
}

export function getWsUrl(): string {
  const wsBase = baseUrl.replace(/^http:\/\//i, 'ws://').replace(/^https:\/\//i, 'wss://');
  const url = `${wsBase}/api/ws`;
  if (!authToken) return url;
  return `${url}?token=${encodeURIComponent(authToken)}`;
}

export function resolveAttachmentUrl(url: string): string {
  if (url.startsWith('data:')) return url;
  const isAbsoluteHttp = url.startsWith('http://') || url.startsWith('https://');
  const full = isAbsoluteHttp ? url : `${baseUrl}${url}`;
  if (!authToken) return full;
  if (isAbsoluteHttp && !full.startsWith(`${baseUrl}/`) && full !== baseUrl) {
    return full;
  }
  if (/[?&]token=/.test(full)) return full;
  const sep = full.includes('?') ? '&' : '?';
  return `${full}${sep}token=${encodeURIComponent(authToken)}`;
}

export function resolveHtmlPreviewUrl(rawUrl: string, version?: string): string {
  const sep = rawUrl.includes('?') ? '&' : '?';
  let target = `${rawUrl}${sep}preview=1`;
  if (version) {
    target += `&_cb=${encodeURIComponent(version)}`;
  }
  return resolveAttachmentUrl(target);
}

function buildHeaders(extra?: HeadersInit): Record<string, string> {
  const headers: Record<string, string> = {
    'Content-Type': 'application/json'
  };
  if (authToken) {
    headers['Authorization'] = `Bearer ${authToken}`;
  }
  if (extra) {
    if (extra instanceof Headers) {
      extra.forEach((v, k) => {
        headers[k] = v;
      });
    } else if (Array.isArray(extra)) {
      for (const [k, v] of extra) headers[k] = v;
    } else {
      Object.assign(headers, extra);
    }
  }
  return headers;
}

async function req<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${baseUrl}${path}`, {
    ...init,
    headers: buildHeaders(init?.headers)
  });
  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const body = await res.json();
      if (body?.error) msg = body.error;
    } catch {
      // ignore non-JSON error body
    }
    throw new Error(msg);
  }
  return res.json() as Promise<T>;
}

export interface ChatStreamHandlers {
  onUserMessage?: (msg: ChatMessage) => void;
  onChatUpdated?: (chat: Chat) => void;
  onDelta?: (text: string) => void;
  onThought?: (text: string) => void;
  onToolCall?: (toolCall: ToolCallRecord) => void;
  onPlan?: (entries: PlanEntry[]) => void;
  onUsage?: (usage: ContextWindowUsage) => void;
  onDone?: (msg: ChatMessage | null) => void;
  onError?: (err: string) => void;
}

async function readSseStream(
  url: string,
  body: unknown,
  handlers: ChatStreamHandlers,
  signal?: AbortSignal
): Promise<void> {
  const res = await fetch(url, {
    method: 'POST',
    headers: buildHeaders({ Accept: 'text/event-stream' }),
    body: JSON.stringify(body),
    signal
  });

  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const data = await res.json();
      if (data?.error) msg = data.error;
    } catch {
      // ignore
    }
    throw new Error(msg);
  }

  const reader = res.body?.getReader();
  if (!reader) throw new Error('No response body');

  const decoder = new TextDecoder();
  let buffer = '';

  const dispatchEvent = (rawBlock: string) => {
    const lines = rawBlock.split(/\r?\n/);
    let eventName = 'message';
    const dataLines: string[] = [];
    for (const line of lines) {
      if (line.startsWith('event:')) {
        eventName = line.slice(6).trim();
      } else if (line.startsWith('data:')) {
        dataLines.push(line.slice(5).trimStart());
      }
    }
    if (dataLines.length === 0) return;
    const rawData = dataLines.join('\n');
    try {
      const parsed = JSON.parse(rawData);
      if (eventName === 'user_message') {
        handlers.onUserMessage?.(parsed as ChatMessage);
      } else if (eventName === 'chat_updated') {
        handlers.onChatUpdated?.(parsed as Chat);
      } else if (eventName === 'delta') {
        if (typeof parsed?.text === 'string') {
          handlers.onDelta?.(parsed.text);
        }
      } else if (eventName === 'thought') {
        if (typeof parsed?.text === 'string') {
          handlers.onThought?.(parsed.text);
        }
      } else if (eventName === 'tool_call') {
        if (parsed && typeof parsed === 'object') {
          handlers.onToolCall?.(parsed as ToolCallRecord);
        }
      } else if (eventName === 'plan') {
        if (Array.isArray(parsed?.entries)) {
          handlers.onPlan?.(parsed.entries as PlanEntry[]);
        }
      } else if (eventName === 'usage') {
        if (parsed && typeof parsed === 'object' && typeof parsed.size === 'number') {
          handlers.onUsage?.(parsed as ContextWindowUsage);
        }
      } else if (eventName === 'done') {
        handlers.onDone?.(parsed as ChatMessage | null);
      } else if (eventName === 'error') {
        handlers.onError?.(parsed?.error || 'Stream error');
      }
    } catch {
      // ignore malformed SSE JSON
    }
  };

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let idx: number;
    while ((idx = buffer.indexOf('\n\n')) !== -1) {
      const block = buffer.slice(0, idx);
      buffer = buffer.slice(idx + 2);
      if (block.trim()) dispatchEvent(block);
    }
  }
  if (buffer.trim()) {
    dispatchEvent(buffer);
  }
}

export const api = {
  // Chats
  listActiveStreams: () => req<ActiveStreamSnapshot[]>('/api/streams'),
  listChats: () => req<Chat[]>('/api/chats'),
  listChatsGitStatus: () => req<Record<string, ChatGitStatus>>('/api/chats/git-status'),
  createChat: (body: CreateChatInput) =>
    req<Chat>('/api/chats', { method: 'POST', body: JSON.stringify(body) }),
  updateChat: (id: string, body: UpdateChatInput) =>
    req<Chat>(`/api/chats/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteChat: (id: string) => req<{ deleted: boolean }>(`/api/chats/${id}`, { method: 'DELETE' }),

  // Markdown docs, universal file viewer & inline comments
  listChatMarkdownFiles: (chatId: string) =>
    req<ChatMarkdownFilesResponse>(`/api/chats/${chatId}/markdown-files`),
  readChatMarkdownFile: (chatId: string, path: string) =>
    req<MarkdownFileContent>(
      `/api/chats/${chatId}/markdown-files/read?path=${encodeURIComponent(path)}`
    ),
  readChatFile: (chatId: string, path: string) =>
    req<FileViewerContent>(
      `/api/chats/${chatId}/files/read?path=${encodeURIComponent(path)}`
    ),
  getChatFileRawUrl: (chatId: string, path: string, download = false, from?: string) => {
    const base = `/api/chats/${encodeURIComponent(chatId)}/files/raw?path=${encodeURIComponent(path)}${
      download ? '&download=1' : ''
    }${from ? `&from=${encodeURIComponent(from)}` : ''}`;
    return resolveAttachmentUrl(base);
  },
  getChatFilePreviewUrl: (chatId: string, path: string, version?: string) => {
    const base = `/api/chats/${encodeURIComponent(chatId)}/files/raw?path=${encodeURIComponent(path)}`;
    return resolveHtmlPreviewUrl(base, version);
  },
  listDocComments: async (chatId: string, filePath?: string): Promise<DocComment[]> => {
    const suffix = filePath ? `?file_path=${encodeURIComponent(filePath)}` : '';
    const res = await req<{ comments: DocComment[] }>(
      `/api/chats/${chatId}/doc-comments${suffix}`
    );
    return res.comments;
  },
  createDocComment: (chatId: string, input: CreateDocCommentInput) =>
    req<DocComment>(`/api/chats/${chatId}/doc-comments`, {
      method: 'POST',
      body: JSON.stringify(input)
    }),
  updateDocComment: (commentId: string, input: UpdateDocCommentInput) =>
    req<DocComment>(`/api/doc-comments/${commentId}`, {
      method: 'PATCH',
      body: JSON.stringify(input)
    }),
  deleteDocComment: async (commentId: string): Promise<void> => {
    await req<unknown>(`/api/doc-comments/${commentId}`, { method: 'DELETE' });
  },
  markDocCommentsSent: async (
    chatId: string,
    commentIds: string[],
    sentMessageId?: string | null
  ): Promise<DocComment[]> => {
    const res = await req<{ comments: DocComment[] }>(
      `/api/chats/${chatId}/doc-comments/mark-sent`,
      {
        method: 'POST',
        body: JSON.stringify({ comment_ids: commentIds, sent_message_id: sentMessageId ?? null })
      }
    );
    return res.comments;
  },

  // Messages
  listMessages: (chatId: string) => req<ChatMessage[]>(`/api/chats/${chatId}/messages`),
  clearMessages: (chatId: string) =>
    req<{ cleared: boolean }>(`/api/chats/${chatId}/messages`, { method: 'DELETE' }),
  updateMessage: (id: string, content: string) =>
    req<ChatMessage>(`/api/messages/${id}`, {
      method: 'PATCH',
      body: JSON.stringify({ content })
    }),
  deleteMessage: (id: string) =>
    req<{ deleted: boolean }>(`/api/messages/${id}`, { method: 'DELETE' }),
  stopChat: (chatId: string) =>
    req<{ stopped: boolean }>(`/api/chats/${chatId}/stop`, { method: 'POST' }),
  resetChatContext: (chatId: string) =>
    req<{ reset: boolean }>(`/api/chats/${chatId}/context/reset`, { method: 'POST' }),

  streamMessage: (
    chatId: string,
    body: {
      content: string;
      model?: string;
      agent_id?: string;
      attachments?: Attachment[];
      context_items?: AttachedContextItem[];
    },
    handlers: ChatStreamHandlers,
    signal?: AbortSignal
  ) => readSseStream(`${baseUrl}/api/chats/${chatId}/messages/stream`, body, handlers, signal),

  regenerateMessage: (
    chatId: string,
    body: { model?: string },
    handlers: ChatStreamHandlers,
    signal?: AbortSignal
  ) =>
    readSseStream(
      `${baseUrl}/api/chats/${chatId}/messages/regenerate/stream`,
      body,
      handlers,
      signal
    ),

  // Git Diff & Handoff
  getChatDiff: (chatId: string) => req<GitDiffResponse>(`/api/chats/${chatId}/diff`),
  getChatGuide: (chatId: string, scope: ChangeGuideScope = 'auto') =>
    req<ChangeGuideResponse>(
      `/api/chats/${chatId}/guide?scope=${encodeURIComponent(scope)}`
    ),
  generateChatGuide: (chatId: string, scope: ChangeGuideScope = 'auto') =>
    req<ChangeGuideResponse>(`/api/chats/${chatId}/guide/generate`, {
      method: 'POST',
      body: JSON.stringify({ scope })
    }),
  updateChatGuideReviewed: (chatId: string, diffFingerprint: string, reviewedFiles: string[]) =>
    req<{ ok: boolean }>(`/api/chats/${chatId}/guide/reviewed`, {
      method: 'PUT',
      body: JSON.stringify({ diff_fingerprint: diffFingerprint, reviewed_files: reviewedFiles })
    }),
  previewHandoff: (chatId: string) =>
    req<HandoffPreviewResponse>(`/api/chats/${chatId}/handoff/preview`, {
      method: 'POST',
      body: JSON.stringify({})
    }),
  createHandoff: (chatId: string, body: HandoffRequest) =>
    req<HandoffResponse>(`/api/chats/${chatId}/handoff`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  // Agents Registry
  listAgents: () => req<AgentStatusView[]>('/api/agents'),
  getAgentUpdates: (refresh = false) =>
    req<AgentUpdatesStatusResponse>(`/api/agents/updates?refresh=${refresh ? 'true' : 'false'}`),
  updateAgents: (agentIds?: string[]) =>
    req<UpdateAgentsResponse>('/api/agents/updates', {
      method: 'POST',
      body: JSON.stringify(agentIds && agentIds.length > 0 ? { agent_ids: agentIds } : {})
    }),
  createAgent: (body: UpsertAgentRequest) =>
    req<AgentStatusView>('/api/agents', { method: 'POST', body: JSON.stringify(body) }),
  updateAgent: (id: string, body: UpsertAgentRequest) =>
    req<AgentStatusView>(`/api/agents/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteAgent: (id: string) =>
    req<{ deleted: boolean }>(`/api/agents/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),

  // MCP Servers Registry
  listMcpServers: () => req<McpServerConfig[]>('/api/mcp'),
  createMcpServer: (body: UpsertMcpServerRequest) =>
    req<McpServerConfig>('/api/mcp', { method: 'POST', body: JSON.stringify(body) }),
  updateMcpServer: (id: string, body: Partial<UpsertMcpServerRequest>) =>
    req<McpServerConfig>(`/api/mcp/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteMcpServer: (id: string) =>
    req<{ deleted: boolean }>(`/api/mcp/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),
  importMcpServers: (payload: unknown) =>
    req<ImportMcpServersResponse>('/api/mcp/import', {
      method: 'POST',
      body: JSON.stringify(payload)
    }),
  discoverMcpServers: () => req<DiscoveredMcpServer[]>('/api/mcp/discover'),
  checkWorkspaceTrust: (target: { chatId: string | null; projectId: string | null }) => {
    const params = new URLSearchParams();
    if (target.chatId) params.set('chat_id', target.chatId);
    if (target.projectId) params.set('project_id', target.projectId);
    return req<WorkspaceTrust>(`/api/workspace-trust/check?${params}`);
  },
  getMcpSignIns: () => req<McpSignInSnapshot>('/api/mcp/sign-in'),
  checkMcpSignIns: (body: { chat_id?: string | null; project_id?: string | null }) =>
    req<McpSignInSnapshot>('/api/mcp/sign-in/check', { method: 'POST', body: JSON.stringify(body) }),
  startMcpSignIn: (server: string) =>
    req<{ url: string }>('/api/mcp/sign-in/start', { method: 'POST', body: JSON.stringify({ server }) }),
  skipMcpSignIn: (server: string) =>
    req<McpSignInSnapshot>('/api/mcp/sign-in/skip', { method: 'POST', body: JSON.stringify({ server }) }),
  listWorkspaceTrust: () => req<WorkspaceTrust[]>('/api/workspace-trust'),
  /** `trusted: null` forgets the decision so the user is asked again. */
  setWorkspaceTrust: (root: string, trusted: boolean | null) =>
    req<WorkspaceTrust[]>('/api/workspace-trust', {
      method: 'PUT',
      body: JSON.stringify({ root, trusted })
    }),

  // Permissions (ACP request_permission)
  listPermissions: () => req<PermissionRequestEvent[]>('/api/permissions'),
  respondPermission: (
    id: string,
    body: { outcome: 'selected' | 'cancelled'; option_id?: string }
  ) =>
    req<{ resolved: boolean }>(`/api/permissions/${encodeURIComponent(id)}/respond`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  // Approvals (Linear / Slack mutation gate)
  listApprovals: () => req<ApprovalRequestRecord[]>('/api/approvals'),
  respondApproval: (
    id: string,
    body: { decision: 'approve' | 'reject'; edited_payload?: any; reason?: string }
  ) =>
    req<ApprovalRequestRecord>(`/api/approvals/${encodeURIComponent(id)}/respond`, {
      method: 'POST',
      body: JSON.stringify(body)
    }),

  // Attachments
  uploadAttachment: (body: { name: string; mime: string; base64: string }) =>
    req<Attachment>('/api/attachments', { method: 'POST', body: JSON.stringify(body) }),
  uploadAttachmentRaw: (file: File) =>
    req<Attachment>(
      `/api/attachments/raw?name=${encodeURIComponent(file.name || 'attachment')}&mime=${encodeURIComponent(file.type || 'application/octet-stream')}`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: file
      }
    ),
  deleteAttachment: (filename: string) =>
    req<{ deleted: boolean }>(`/api/attachments/${encodeURIComponent(filename)}`, {
      method: 'DELETE'
    }),

  // Projects
  listProjects: () => req<Project[]>('/api/projects'),
  createProject: (body: {
    name: string;
    description?: string;
    path?: string | null;
    color?: string;
  }) => req<Project>('/api/projects', { method: 'POST', body: JSON.stringify(body) }),
  updateProject: (
    id: string,
    body: {
      name?: string;
      description?: string;
      path?: string;
      color?: string;
      default_branch?: string;
      default_use_worktree?: boolean;
    }
  ) => req<Project>(`/api/projects/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteProject: (id: string) =>
    req<{ deleted: boolean }>(`/api/projects/${id}`, { method: 'DELETE' }),
  getProjectBranches: (projectId: string) =>
    req<ProjectGitBranchesResponse>(
      `/api/projects/${encodeURIComponent(projectId)}/git/branches`
    ),

  // Settings
  getSettings: () => req<AppSettings>('/api/settings'),
  patchSettings: (body: Partial<AppSettings>) =>
    req<AppSettings>('/api/settings', { method: 'PATCH', body: JSON.stringify(body) }),

  // Search & Skills
  search: (q: string) => req<SearchResults>(`/api/search?q=${encodeURIComponent(q)}`),
  listSkills: (params?: { chatId?: string | null; projectId?: string | null; agentId?: string | null }) => {
    const qs = new URLSearchParams();
    if (params?.chatId) qs.set('chat_id', params.chatId);
    if (params?.projectId) qs.set('project_id', params.projectId);
    if (params?.agentId) qs.set('agent_id', params.agentId);
    const suffix = qs.toString() ? `?${qs.toString()}` : '';
    return req<SkillsResponse>(`/api/skills${suffix}`);
  },

  // Integrations
  getIntegrationsStatus: () => req<IntegrationsStatusResponse>('/api/integrations/status'),
  getIntegrationsModels: (refresh = false) =>
    req<IntegrationsModelsResponse>(`/api/integrations/models?refresh=${refresh ? 'true' : 'false'}`),
  testIntegration: (integration: 'antigravity' | 'claude_code') =>
    req<IntegrationCheck>('/api/integrations/test', {
      method: 'POST',
      body: JSON.stringify({ integration })
    }),
  getAntigravityUsage: (refresh = false) =>
    req<AntigravityUsageResponse>(
      `/api/integrations/antigravity/usage?refresh=${refresh ? 'true' : 'false'}`
    ),
  getClaudeUsage: (refresh = false) =>
    req<AntigravityUsageResponse>(
      `/api/integrations/claude/usage?refresh=${refresh ? 'true' : 'false'}`
    ),

  // External Integrations (Linear, Slack, Browser)
  getExternalStatus: () => req<ExternalIntegrationsStatus>('/api/integrations/external/status'),
  listLinearIssues: (params?: { q?: string; status?: string }) => {
    const qs = new URLSearchParams();
    if (params?.q) qs.set('q', params.q);
    if (params?.status) qs.set('status', params.status);
    const suffix = qs.toString() ? `?${qs.toString()}` : '';
    return req<LinearIssuesResponse>(`/api/integrations/linear/issues${suffix}`);
  },
  getLinearIssue: (id: string) =>
    req<LinearIssueDetailResponse>(`/api/integrations/linear/issues/${encodeURIComponent(id)}`),
  listSlackChannels: () => req<SlackChannelsResponse>('/api/integrations/slack/channels'),
  getSlackHistory: (channel: string, params?: { thread_ts?: string; limit?: number }) => {
    const qs = new URLSearchParams();
    if (params?.thread_ts) qs.set('thread_ts', params.thread_ts);
    if (params?.limit) qs.set('limit', String(params.limit));
    const suffix = qs.toString() ? `?${qs.toString()}` : '';
    return req<SlackHistoryResponse>(
      `/api/integrations/slack/channels/${encodeURIComponent(channel)}/history${suffix}`
    );
  },
  listBrowserScreenshots: (chatId?: string) => {
    const suffix = chatId ? `?chat_id=${encodeURIComponent(chatId)}` : '';
    return req<BrowserScreenshot[]>(`/api/integrations/browser/screenshots${suffix}`);
  },
  getSetupStatus: () => req<SetupStatus>('/api/setup/status'),
  installSetupTool: (id: string) =>
    req<SetupStatus>(`/api/setup/${encodeURIComponent(id)}/install`, { method: 'POST' }),
  signInSetupTool: (id: string) =>
    req<{ ok: boolean }>(`/api/setup/${encodeURIComponent(id)}/sign-in`, { method: 'POST' }),
  installPlaywright: () =>
    req<ExternalIntegrationsStatus>('/api/integrations/browser/install', {
      method: 'POST'
    }),

  // Interactive PTY Terminals
  listTerminals: (chatId?: string | null) => {
    const suffix = chatId ? `?chat_id=${encodeURIComponent(chatId)}` : '';
    return req<{ sessions: TerminalSessionInfo[] }>(`/api/terminals${suffix}`);
  },
  createTerminal: (body: CreateTerminalInput) =>
    req<TerminalSessionInfo>('/api/terminals', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  getTerminalBuffer: (id: string) =>
    req<TerminalBufferResponse>(`/api/terminals/${encodeURIComponent(id)}/buffer`),
  writeTerminalInput: (id: string, data: string) =>
    req<{ ok: boolean }>(`/api/terminals/${encodeURIComponent(id)}/input`, {
      method: 'POST',
      body: JSON.stringify({ data })
    }),
  resizeTerminal: (id: string, cols: number, rows: number) =>
    req<{ ok: boolean }>(`/api/terminals/${encodeURIComponent(id)}/resize`, {
      method: 'POST',
      body: JSON.stringify({ cols, rows })
    }),
  deleteTerminal: (id: string) =>
    req<{ ok: boolean }>(`/api/terminals/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),

  // Work-in-Flight Board
  listWork: (opts?: { projectId?: string | null; status?: string; includeDone?: boolean }) => {
    const params = new URLSearchParams();
    if (opts?.projectId) params.set('project_id', opts.projectId);
    if (opts?.status) params.set('status', opts.status);
    if (opts?.includeDone !== undefined) params.set('include_done', opts.includeDone ? 'true' : 'false');
    const qs = params.toString();
    return req<WorkBoardSnapshot>(`/api/work${qs ? `?${qs}` : ''}`);
  },
  getWorkItem: (id: string) =>
    req<WorkItemDetail>(`/api/work/${encodeURIComponent(id)}`),
  upsertWorkItem: (body: UpsertWorkItemInput) =>
    req<WorkItem>('/api/work', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  updateWorkItem: (id: string, body: UpdateWorkItemInput) =>
    req<WorkItem>(`/api/work/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteWorkItem: (id: string) =>
    req<void>(`/api/work/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),
  addWorkNote: (id: string, text: string, author?: string) =>
    req<WorkNote>(`/api/work/${encodeURIComponent(id)}/notes`, {
      method: 'POST',
      body: JSON.stringify({ text, author })
    }),

  // Claude Desktop Handoffs
  getProjectArtifactHint: (projectId: string) =>
    req<ProjectArtifactHintResponse>(
      `/api/projects/${encodeURIComponent(projectId)}/artifact-hint`
    ),
  listClaudeDesktopHandoffs: (opts?: { includeArchived?: boolean }) => {
    const suffix = opts?.includeArchived ? '?include_archived=true' : '';
    return req<{ handoffs: ClaudeDesktopHandoff[] }>(`/api/claude-desktop-handoffs${suffix}`);
  },
  createClaudeDesktopHandoff: (body: CreateClaudeDesktopHandoffInput) =>
    req<ClaudeDesktopHandoff>('/api/claude-desktop-handoffs', {
      method: 'POST',
      body: JSON.stringify(body)
    }),
  updateClaudeDesktopHandoff: (id: string, body: UpdateClaudeDesktopHandoffInput) =>
    req<ClaudeDesktopHandoff>(`/api/claude-desktop-handoffs/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body)
    }),
  deleteClaudeDesktopHandoff: (id: string) =>
    req<{ ok: boolean }>(`/api/claude-desktop-handoffs/${encodeURIComponent(id)}`, {
      method: 'DELETE'
    }),

  // `clankers ui` bridge: lets the CLI see what the user is looking at.
  reportUiState: (snapshot: UiStateSnapshot) =>
    req<UiStateSnapshot>('/api/ui/state', { method: 'POST', body: JSON.stringify(snapshot) })
};
