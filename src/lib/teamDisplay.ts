import type { AgentStatusView } from './types';
import type { TeamActionCard, TeamPersona } from './teamTypes';

export function personaRuntimeLabel(persona: TeamPersona, agents: AgentStatusView[]): string {
  if (persona.runtime === 'cursor') return 'Grok';
  if (persona.runtime === 'acp') {
    if (!persona.agentId) return 'Agent';
    return agents.find((a) => a.id === persona.agentId)?.name ?? persona.agentId;
  }
  return 'LLM';
}

export function personaRuntimeDescription(persona: TeamPersona, agents: AgentStatusView[]): string {
  if (persona.runtime === 'cursor') return 'Grok via Cursor CLI';
  if (persona.runtime === 'acp') return `ACP agent: ${personaRuntimeLabel(persona, agents)}`;
  return 'LLM (Cloud Brain)';
}

export type PersonaHealth = 'running' | 'error' | 'online' | 'idle' | 'off';

export function personaHealth(persona: TeamPersona, running: boolean): PersonaHealth {
  if (running) return 'running';
  if (persona.lastError) return 'error';
  if (!persona.enabled) return 'off';
  return persona.status === 'idle' ? 'idle' : 'online';
}

export const PERSONA_HEALTH_LABELS: Record<PersonaHealth, string> = {
  running: 'Running',
  error: 'Last run failed',
  online: 'Online',
  idle: 'Idle',
  off: 'Disabled'
};

export function defaultCardActionLabel(card: TeamActionCard): string {
  switch (card.actionType) {
    case 'open_chat':
      return 'Open Chat';
    case 'open_url':
      return 'Open';
    case 'confirm':
      return 'Approve';
    case 'start_chat':
      return 'Start Chat';
  }
}

export function cardActionLabel(card: TeamActionCard): string {
  return card.actionLabel?.trim() || defaultCardActionLabel(card);
}

export function urlHost(raw: string | null | undefined): string | null {
  if (!raw) return null;
  try {
    const url = new URL(raw);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
    return url.host || null;
  } catch {
    return null;
  }
}

/** `/Users/me/Library/…/team/workspaces/pm` → `~/Library/…/team/workspaces/pm` for display only. */
export function shortenHomePath(path: string): string {
  return path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
}
