import { getApiBase, getAuthToken } from './api';
import type {
  AskGrokBotRequest,
  CreateGrokBotRequest,
  GrokBot,
  GrokBotConfig,
  GrokBotRequest,
  UpdateGrokBotConfigRequest,
  UpdateGrokBotRequest
} from './types';

const BASE = '/api/integrations/grok-bot';

/** Thrown for non-2xx responses so callers can tell "endpoint missing" (404) from real failures. */
export class GrokBotApiError extends Error {
  status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = 'GrokBotApiError';
    this.status = status;
  }
}

async function grokReq<T>(path: string, init?: RequestInit): Promise<T> {
  const headers: Record<string, string> = {};
  // Only declare JSON when a body is sent: axum rejects an empty body with a JSON content-type.
  if (init?.body !== undefined && init?.body !== null) headers['Content-Type'] = 'application/json';
  const token = getAuthToken();
  if (token) headers['Authorization'] = `Bearer ${token}`;
  const res = await fetch(`${getApiBase()}${BASE}${path}`, { ...init, headers });
  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const body = await res.json();
      if (body?.error) msg = body.error;
    } catch {
      // ignore non-JSON error body
    }
    throw new GrokBotApiError(msg, res.status);
  }
  return res.json() as Promise<T>;
}

const enc = encodeURIComponent;

function jsonInit(method: string, body?: unknown): RequestInit {
  return body === undefined ? { method } : { method, body: JSON.stringify(body) };
}

export function getGrokBotConfig(): Promise<GrokBotConfig> {
  return grokReq<GrokBotConfig>('/config');
}

export function updateGrokBotConfig(body: UpdateGrokBotConfigRequest): Promise<GrokBotConfig> {
  return grokReq<GrokBotConfig>('/config', jsonInit('PATCH', body));
}

export function startGrokBotTunnel(): Promise<GrokBotConfig> {
  return grokReq<GrokBotConfig>('/tunnel/start', jsonInit('POST'));
}

export function stopGrokBotTunnel(): Promise<GrokBotConfig> {
  return grokReq<GrokBotConfig>('/tunnel/stop', jsonInit('POST'));
}

export function listGrokBots(): Promise<GrokBot[]> {
  return grokReq<GrokBot[]>('/bots');
}

export function createGrokBot(body: CreateGrokBotRequest): Promise<GrokBot> {
  return grokReq<GrokBot>('/bots', jsonInit('POST', body));
}

export function updateGrokBot(id: string, body: UpdateGrokBotRequest): Promise<GrokBot> {
  return grokReq<GrokBot>(`/bots/${enc(id)}`, jsonInit('PATCH', body));
}

export function deleteGrokBot(id: string): Promise<{ deleted: boolean }> {
  return grokReq<{ deleted: boolean }>(`/bots/${enc(id)}`, jsonInit('DELETE'));
}

export function askGrokBot(id: string, body: AskGrokBotRequest): Promise<GrokBotRequest> {
  return grokReq<GrokBotRequest>(`/bots/${enc(id)}/ask`, jsonInit('POST', body));
}

export function listGrokBotRequests(limit = 20): Promise<GrokBotRequest[]> {
  return grokReq<GrokBotRequest[]>(`/requests?limit=${limit}`);
}

export const GROK_ROUTINE_PROMPT =
  'Create a webhook-triggered routine named "Clankers Ask". When triggered, read "prompt" (and optional "payload") from the JSON body, complete the request, then send an HTTP POST to "callback_url" with header "Authorization: Bearer <callback_token>" and JSON body {"answer": "<your full response>", "summary": "<1-line summary>"}.';

export function slugifyGrokBotName(name: string): string {
  return name
    .toLowerCase()
    .trim()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}
