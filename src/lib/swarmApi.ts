import { getApiBase, getAuthToken } from './api';
import type {
  AddSwarmMemberRequest,
  AddSwarmMemberResponse,
  CreateSwarmChannelRequest,
  CreateSwarmRequest,
  PostBoardMessageRequest,
  SwarmBoardMessage,
  SwarmBoardQuery,
  SwarmBoardResponse,
  SwarmChannel,
  SwarmGraph,
  SwarmMember,
  SwarmMembersResponse,
  SwarmMeta,
  SwarmModelsResponse,
  SwarmOverview,
  SwarmSnapshot,
  SwitchSwarmModelRequest
} from './swarmTypes';

async function swarmReq<T>(path: string, init?: RequestInit): Promise<T> {
  const headers: Record<string, string> = {};
  // Only declare JSON when a body is sent: axum rejects an empty body with a JSON content-type.
  if (init?.body !== undefined && init?.body !== null) headers['Content-Type'] = 'application/json';
  const token = getAuthToken();
  if (token) headers['Authorization'] = `Bearer ${token}`;
  const res = await fetch(`${getApiBase()}${path}`, {
    ...init,
    headers: { ...headers, ...(init?.headers as Record<string, string> | undefined) }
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

const enc = encodeURIComponent;

function qs(params: Record<string, string | number | boolean | undefined | null>): string {
  const usp = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v === undefined || v === null || v === '') continue;
    usp.set(k, String(v));
  }
  const s = usp.toString();
  return s ? `?${s}` : '';
}

// --- Lifecycle ---------------------------------------------------------------

export function listSwarms(chatId?: string | null): Promise<SwarmMeta[]> {
  return swarmReq<SwarmMeta[]>(`/api/swarms${qs({ chat_id: chatId ?? undefined })}`);
}

export function getSwarm(id: string): Promise<SwarmSnapshot> {
  return swarmReq<SwarmSnapshot>(`/api/swarms/${enc(id)}`);
}

export function createSwarm(body: CreateSwarmRequest = {}): Promise<SwarmMeta> {
  return swarmReq<SwarmMeta>('/api/swarms', { method: 'POST', body: JSON.stringify(body) });
}

export function updateSwarmTitle(id: string, title: string, caller?: string): Promise<SwarmMeta> {
  return swarmReq<SwarmMeta>(`/api/swarms/${enc(id)}/title`, {
    method: 'PUT',
    body: JSON.stringify({ title, caller })
  });
}

export function updateSwarmLiveStatus(
  id: string,
  text: string,
  caller?: string
): Promise<SwarmMeta> {
  return swarmReq<SwarmMeta>(`/api/swarms/${enc(id)}/status`, {
    method: 'PUT',
    body: JSON.stringify({ text, caller })
  });
}

export function stopSwarm(id: string): Promise<SwarmMeta> {
  return swarmReq<SwarmMeta>(`/api/swarms/${enc(id)}/stop`, { method: 'POST' });
}

export function deleteSwarm(id: string): Promise<{ deleted: boolean; id: string }> {
  return swarmReq(`/api/swarms/${enc(id)}`, { method: 'DELETE' });
}

export function listSwarmModels(all = false): Promise<SwarmModelsResponse> {
  return swarmReq<SwarmModelsResponse>(`/api/swarms/models${all ? '?all=true' : ''}`);
}

// --- Overview / Board / Channels --------------------------------------------

export function getSwarmOverview(id: string): Promise<SwarmOverview> {
  return swarmReq<SwarmOverview>(`/api/swarms/${enc(id)}/overview`);
}

export function getSwarmBoard(id: string, params: SwarmBoardQuery = {}): Promise<SwarmBoardResponse> {
  const query = qs({
    since: params.since,
    seqs: params.seqs?.length ? params.seqs.join(',') : undefined,
    channel: params.channel,
    author: params.author,
    search: params.search,
    limit: params.limit,
    as: params.as
  });
  return swarmReq<SwarmBoardResponse>(`/api/swarms/${enc(id)}/board${query}`);
}

export function postBoardMessage(
  id: string,
  body: PostBoardMessageRequest
): Promise<SwarmBoardMessage> {
  return swarmReq<SwarmBoardMessage>(`/api/swarms/${enc(id)}/board`, {
    method: 'POST',
    body: JSON.stringify(body)
  });
}

export function listSwarmChannels(id: string): Promise<SwarmChannel[]> {
  return swarmReq<SwarmChannel[]>(`/api/swarms/${enc(id)}/channels`);
}

export function createSwarmChannel(
  id: string,
  body: CreateSwarmChannelRequest
): Promise<SwarmChannel> {
  return swarmReq<SwarmChannel>(`/api/swarms/${enc(id)}/channels`, {
    method: 'POST',
    body: JSON.stringify(body)
  });
}

// --- Members -----------------------------------------------------------------

export function listSwarmMembers(
  id: string,
  includeKilled = true
): Promise<SwarmMembersResponse> {
  return swarmReq<SwarmMembersResponse>(
    `/api/swarms/${enc(id)}/members?include_killed=${includeKilled ? 'true' : 'false'}`
  );
}

export function addSwarmMember(
  id: string,
  body: AddSwarmMemberRequest
): Promise<AddSwarmMemberResponse> {
  return swarmReq<AddSwarmMemberResponse>(`/api/swarms/${enc(id)}/members`, {
    method: 'POST',
    body: JSON.stringify(body)
  });
}

export function changeSwarmMemberModel(
  id: string,
  name: string,
  body: SwitchSwarmModelRequest
): Promise<SwarmMember> {
  return swarmReq<SwarmMember>(`/api/swarms/${enc(id)}/members/${enc(name)}/model`, {
    method: 'PATCH',
    body: JSON.stringify(body)
  });
}

export function killSwarmMember(
  id: string,
  name: string,
  caller?: string
): Promise<{ killed: string[] }> {
  return swarmReq(`/api/swarms/${enc(id)}/members/${enc(name)}`, {
    method: 'DELETE',
    body: JSON.stringify(caller ? { caller } : {})
  });
}

// --- Graph -------------------------------------------------------------------

export function getSwarmGraph(id: string): Promise<SwarmGraph> {
  return swarmReq<SwarmGraph>(`/api/swarms/${enc(id)}/graph`);
}
