import type {
  AppSettings,
  Attachment,
  Bot,
  Connector,
  LibraryResponse,
  Message,
  Routine,
  SearchResults,
  Skill,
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
  listBots: () => jsonFetch<Bot[]>('/api/bots'),
  createBot: (body: { name: string; shape: string; color: string; description?: string; system_prompt?: string }) =>
    jsonFetch<Bot>('/api/bots', { method: 'POST', body: JSON.stringify(body) }),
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

  search: (q: string) => jsonFetch<SearchResults>(`/api/search?q=${encodeURIComponent(q)}`),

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
