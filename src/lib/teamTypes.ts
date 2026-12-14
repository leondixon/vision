import type { AttachedContextItem } from './types';

export type TeamBrainMode = 'local' | 'remote';
export type TeamConnectionStatus = 'connected' | 'connecting' | 'disconnected' | 'error';
export type TeamCardStatus = 'pending' | 'started' | 'dismissed';
export type TeamCardKind = 'linear' | 'pr' | 'qa' | 'chat';
export type PersonaStatus = 'online' | 'idle' | 'running';
export type TeamChatOutcomeStatus = 'started' | 'active' | 'completed' | 'blocked';

export interface TeamBrainConfig {
  mode: TeamBrainMode;
  remoteUrl: string;
  authToken: string;
}

export interface TeamPersona {
  id: string;
  name: string;
  role: string;
  initials: string;
  accent: string;
  status: PersonaStatus;
  systemPrompt: string;
  enabled: boolean;
  scheduleMinutes: number;
  sources: string[];
  lastRunAt: string | null;
  isBuiltin: boolean;
}

export interface TeamActionCard {
  id: string;
  messageId: string;
  kind: TeamCardKind;
  refCode: string;
  title: string;
  summary: string;
  tags: string[];
  suggestedPrompt: string;
  contextItem?: AttachedContextItem | null;
  status: TeamCardStatus;
  startedChatId?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface TeamMessage {
  id: string;
  authorKind: 'persona' | 'user';
  personaId?: string | null;
  text: string;
  timestamp: string;
  createdAt: string;
  actionCard?: TeamActionCard | null;
}

export interface TeamChatOutcome {
  chatId: string;
  title: string;
  projectName?: string | null;
  status: TeamChatOutcomeStatus;
  summary?: string | null;
  cardId?: string | null;
  updatedAt: string;
}

export interface UpsertPersonaInput {
  name: string;
  role: string;
  initials?: string;
  accent?: string;
  systemPrompt: string;
  enabled?: boolean;
  scheduleMinutes?: number;
  sources?: string[];
}

export interface TeamConnectionTestResult {
  ok: boolean;
  latencyMs: number;
  message: string;
}

export interface TeamChatOutcomeInput {
  chatId: string;
  title: string;
  projectName?: string | null;
  status: TeamChatOutcomeStatus;
  summary?: string | null;
  cardId?: string | null;
}

export interface TeamRunnerState {
  runningPersonaIds: string[];
  lastTickAt: string | null;
}

export interface TeamState {
  personas: TeamPersona[];
  messages: TeamMessage[];
  chatOutcomes: TeamChatOutcome[];
  runner: TeamRunnerState;
}
