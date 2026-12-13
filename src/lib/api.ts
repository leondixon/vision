import type {
  AntigravityUsageResponse,
  AppSettings,
  Attachment,
  Chat,
  ChatMessage,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  Project,
  SearchResults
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
  listChats: () => req<Chat[]>('/api/chats'),
  createChat: (body: { title?: string; model?: string; project_id?: string | null }) =>
    req<Chat>('/api/chats', { method: 'POST', body: JSON.stringify(body) }),
  updateChat: (
    id: string,
    body: { title?: string; model?: string; project_id?: string; pinned?: boolean }
  ) => req<Chat>(`/api/chats/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteChat: (id: string) => req<{ deleted: boolean }>(`/api/chats/${id}`, { method: 'DELETE' }),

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
    body: { content: string; model?: string; attachments?: Attachment[] },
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

  // Attachments
  uploadAttachment: (body: { name: string; mime: string; base64: string }) =>
    req<Attachment>('/api/attachments', { method: 'POST', body: JSON.stringify(body) }),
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
    body: { name?: string; description?: string; path?: string; color?: string }
  ) => req<Project>(`/api/projects/${id}`, { method: 'PATCH', body: JSON.stringify(body) }),
  deleteProject: (id: string) =>
    req<{ deleted: boolean }>(`/api/projects/${id}`, { method: 'DELETE' }),

  // Settings
  getSettings: () => req<AppSettings>('/api/settings'),
  patchSettings: (body: Partial<AppSettings>) =>
    req<AppSettings>('/api/settings', { method: 'PATCH', body: JSON.stringify(body) }),

  // Search
  search: (q: string) => req<SearchResults>(`/api/search?q=${encodeURIComponent(q)}`),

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
    )
};
