import type {
  AppSettings,
  Attachment,
  Bot,
  BotMember,
  ComputerLog,
  ComputerStateResponse,
  Connector,
  IntegrationCheck,
  IntegrationsStatusResponse,
  LibraryResponse,
  MacAppStatus,
  MacQueryResponse,
  Message,
  Routine,
  SearchResults,
  Skill,
  TeachTaskReq,
  TeachTaskResponse,
  Thread,
  ThreadMessage,
  UpdatesResponse,
  VaultEntry
} from './types';

let baseUrl = 'http://127.0.0.1:47821';

export async function initApiBase(): Promise<string> {
  if (window.clankers?.getBackendUrl) {
    baseUrl = await window.clankers.getBackendUrl();
  }
  return baseUrl;
}

export function getApiBase(): string {
  return baseUrl;
}

export function resolveAttachmentUrl(url: string): string {
  if (url.startsWith('http://') || url.startsWith('https://')) return url;
  return `${baseUrl}${url}`;
}

async function jsonFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(`${baseUrl}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers || {})
    }
  });
  if (!res.ok) {
    const text = await res.text();
    throw new Error(text || `HTTP ${res.status}`);
  }
  return res.json() as Promise<T>;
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
  }) => jsonFetch<Bot>('/api/bots', { method: 'POST', body: JSON.stringify(body) }),
  updateBot: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Bot>(`/api/bots/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteBot: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/bots/${id}`, { method: 'DELETE' }),

  listMessages: (botId: string) => jsonFetch<Message[]>(`/api/bots/${botId}/messages`),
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
  listBotConnectors: (botId: string) => jsonFetch<Connector[]>(`/api/bots/${botId}/connectors`),
  addBotConnector: (botId: string, body: { app_id: string; name: string; subtitle?: string; category?: string; icon_key?: string }) =>
    jsonFetch<Connector>(`/api/bots/${botId}/connectors`, { method: 'POST', body: JSON.stringify(body) }),
  deleteConnector: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/connectors/${id}`, { method: 'DELETE' }),

  listVault: (botId?: string) =>
    jsonFetch<VaultEntry[]>(botId ? `/api/vault?bot_id=${encodeURIComponent(botId)}` : '/api/vault'),
  createVault: (body: { bot_id?: string | null; label: string; url?: string; username: string; password: string }) =>
    jsonFetch<VaultEntry>('/api/vault', { method: 'POST', body: JSON.stringify(body) }),
  deleteVault: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/vault/${id}`, { method: 'DELETE' }),

  getSettings: () => jsonFetch<AppSettings>('/api/settings'),
  patchSettings: (body: Partial<AppSettings>) =>
    jsonFetch<AppSettings>('/api/settings', { method: 'PATCH', body: JSON.stringify(body) }),
  testProvider: () =>
    jsonFetch<{ ok: boolean; message: string }>('/api/settings/test-provider', { method: 'POST' }),

  getIntegrationsStatus: () => jsonFetch<IntegrationsStatusResponse>('/api/integrations/status'),
  testIntegration: (integration: 'claude_code' | 'antigravity' | 'anthropic') =>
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
    created_by_bot_id?: string | null;
    origin_message_id?: string | null;
    initial_message?: string;
  }) => jsonFetch<Thread>('/api/threads', { method: 'POST', body: JSON.stringify(body) }),
  updateThread: (id: string, body: Record<string, unknown>) =>
    jsonFetch<Thread>(`/api/threads/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteThread: (id: string) =>
    jsonFetch<{ deleted: boolean }>(`/api/threads/${id}`, { method: 'DELETE' }),
  addThreadParticipant: (threadId: string, bot_id: string, is_lead = false) =>
    jsonFetch<{ thread: Thread; system_message: ThreadMessage }>(
      `/api/threads/${threadId}/participants`,
      { method: 'POST', body: JSON.stringify({ bot_id, is_lead }) }
    ),
  removeThreadParticipant: (threadId: string, botId: string) =>
    jsonFetch<{ thread: Thread; system_message: ThreadMessage }>(
      `/api/threads/${threadId}/participants/${botId}`,
      { method: 'DELETE' }
    ),
  listThreadMessages: (threadId: string) =>
    jsonFetch<ThreadMessage[]>(`/api/threads/${threadId}/messages`),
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

  search: (q: string) => jsonFetch<SearchResults>(`/api/search?q=${encodeURIComponent(q)}`),

  getComputerState: (botId: string) =>
    jsonFetch<ComputerStateResponse>(`/api/bots/${botId}/computer`),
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

  listBotMembers: (botId: string) => jsonFetch<BotMember[]>(`/api/bots/${botId}/members`),
  addBotMember: (botId: string, body: { name: string; email?: string; role?: string }) =>
    jsonFetch<BotMember>(`/api/bots/${botId}/members`, {
      method: 'POST',
      body: JSON.stringify(body)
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

  async streamSse(
    path: string,
    body: unknown,
    onEvent: (ev: any) => void
  ): Promise<void> {
    const res = await fetch(`${baseUrl}${path}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: body !== undefined ? JSON.stringify(body) : undefined
    });
    if (!res.ok || !res.body) {
      throw new Error(`Stream failed: ${res.status}`);
    }
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    let buffer = '';

    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const parts = buffer.split('\n\n');
      buffer = parts.pop() || '';
      for (const part of parts) {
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
    }
  }
};
