import type {
  AgentStatusView,
  AppSettings,
  IntegrationsModelsResponse,
  ProviderPermissionModeOption
} from './types';

export type PermissionSettingKey =
  | 'antigravity_permission_mode'
  | 'claude_permission_mode'
  | 'acp_permission_mode';

export interface PermissionModeOption {
  id: string;
  name: string;
  shortLabel?: string;
  description: string;
  isBypass?: boolean;
}

export const DEFAULT_ANTIGRAVITY_PERMISSION_MODES: PermissionModeOption[] = [
  {
    id: 'default',
    name: 'Default',
    description: 'Ask before edits and commands, per your permission settings.'
  },
  {
    id: 'accept-edits',
    name: 'Accept edits',
    description: 'Approve file edits in the workspace without asking.'
  },
  {
    id: 'auto',
    name: 'Auto',
    description: 'Approve edits and safe commands; ask before irreversible actions.'
  },
  {
    id: 'plan',
    name: 'Plan',
    description: 'Plan carefully before executing a task.'
  },
  {
    id: 'bypass',
    name: 'Turbo',
    shortLabel: 'Turbo',
    description: 'Auto-approve all edits and commands without asking.',
    isBypass: true
  }
];

export const DEFAULT_CLAUDE_PERMISSION_MODES: PermissionModeOption[] = [
  {
    id: 'default',
    name: 'Default',
    description: 'Ask before edits and commands.'
  },
  {
    id: 'acceptEdits',
    name: 'Accept edits',
    description: 'Auto-approve file edits in the workspace.'
  },
  {
    id: 'auto',
    name: 'Auto',
    description: 'Auto-approve safe actions; ask before risky ones.'
  },
  {
    id: 'plan',
    name: 'Plan',
    description: 'Plan carefully without making edits.'
  },
  {
    id: 'dontAsk',
    name: "Don't ask",
    description: 'Deny tools that would prompt instead of asking.'
  },
  {
    id: 'bypassPermissions',
    name: 'Bypass permissions',
    shortLabel: 'Bypass',
    description: 'Skip all permission prompts.',
    isBypass: true
  }
];

export const DEFAULT_GENERIC_ACP_PERMISSION_MODES: PermissionModeOption[] = [
  {
    id: 'default',
    name: 'Default',
    description: 'Ask before running tool actions.'
  },
  {
    id: 'bypass',
    name: 'Turbo',
    shortLabel: 'Turbo',
    description: 'Auto-approve all tool permission requests without asking.',
    isBypass: true
  }
];

function isClaudeAgent(agentId: string, agents: AgentStatusView[]): boolean {
  const normalized = (agentId || '').trim().toLowerCase();
  if (normalized === 'claude' || normalized === 'claude-cli') return true;
  const match = agents.find((a) => a.id.trim().toLowerCase() === normalized);
  return match?.transport === 'claude_cli';
}

export function getPermissionSettingKeyForAgent(
  agentId: string,
  agents: AgentStatusView[] = []
): PermissionSettingKey {
  const normalized = (agentId || 'agy').trim().toLowerCase();
  if (normalized === 'agy') return 'antigravity_permission_mode';
  if (isClaudeAgent(normalized, agents)) return 'claude_permission_mode';
  return 'acp_permission_mode';
}

function mapAntigravityLiveModes(live: ProviderPermissionModeOption[]): PermissionModeOption[] {
  const seen = new Set<string>();
  const mapped: PermissionModeOption[] = [];

  for (const item of live) {
    const id = (item.id || '').trim();
    if (!id) continue;
    const key = id.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);

    if (key === 'bypass' || key === 'turbo') {
      mapped.push({
        id: 'bypass',
        name: 'Turbo',
        shortLabel: 'Turbo',
        description:
          item.description?.trim() || 'Auto-approve all edits and commands without asking.',
        isBypass: true
      });
    } else {
      const fallback = DEFAULT_ANTIGRAVITY_PERMISSION_MODES.find(
        (m) => m.id.toLowerCase() === key
      );
      mapped.push({
        id,
        name: item.name?.trim() || fallback?.name || id,
        description: item.description?.trim() || fallback?.description || ''
      });
    }
  }

  if (mapped.length === 0) {
    return DEFAULT_ANTIGRAVITY_PERMISSION_MODES.map((m) => ({ ...m }));
  }

  if (!mapped.some((m) => m.id.toLowerCase() === 'bypass')) {
    mapped.push({
      id: 'bypass',
      name: 'Turbo',
      shortLabel: 'Turbo',
      description: 'Auto-approve all edits and commands without asking.',
      isBypass: true
    });
  }

  return mapped;
}

function mapClaudeLiveModes(live: ProviderPermissionModeOption[]): PermissionModeOption[] {
  const seen = new Set<string>();
  const mapped: PermissionModeOption[] = [];

  for (const item of live) {
    const id = (item.id || '').trim();
    if (!id) continue;
    const key = id.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);

    const fallback = DEFAULT_CLAUDE_PERMISSION_MODES.find((m) => m.id.toLowerCase() === key);
    const isBypass = key === 'bypasspermissions' || key === 'bypass';
    mapped.push({
      id,
      name: item.name?.trim() || fallback?.name || id,
      shortLabel: isBypass ? 'Bypass' : fallback?.shortLabel,
      description: item.description?.trim() || fallback?.description || '',
      isBypass: isBypass || undefined
    });
  }

  return mapped.length > 0 ? mapped : DEFAULT_CLAUDE_PERMISSION_MODES.map((m) => ({ ...m }));
}

export function getPermissionModesForAgent(
  agentId: string,
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = []
): PermissionModeOption[] {
  const normalized = (agentId || 'agy').trim().toLowerCase();

  if (normalized === 'agy') {
    const live = providerModels?.antigravity?.permission_modes ?? [];
    if (live.length > 0) {
      return mapAntigravityLiveModes(live);
    }
    return DEFAULT_ANTIGRAVITY_PERMISSION_MODES.map((m) => ({ ...m }));
  }

  if (isClaudeAgent(normalized, agents)) {
    const live = providerModels?.claude_code?.permission_modes ?? [];
    if (live.length > 0) {
      return mapClaudeLiveModes(live);
    }
    return DEFAULT_CLAUDE_PERMISSION_MODES.map((m) => ({ ...m }));
  }

  return DEFAULT_GENERIC_ACP_PERMISSION_MODES.map((m) => ({ ...m }));
}

export function resolveActivePermissionMode(
  agentId: string,
  settings: Pick<
    AppSettings,
    'antigravity_permission_mode' | 'claude_permission_mode' | 'acp_permission_mode'
  >,
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = []
): PermissionModeOption {
  const modes = getPermissionModesForAgent(agentId, providerModels, agents);
  const key = getPermissionSettingKeyForAgent(agentId, agents);
  const raw = (settings[key] || 'default').trim().toLowerCase();

  const exact = modes.find((m) => m.id.toLowerCase() === raw);
  if (exact) return exact;

  if (raw === 'turbo' || raw === 'bypass') {
    const bypassOpt = modes.find((m) => m.isBypass);
    if (bypassOpt) return bypassOpt;
  }

  return modes.find((m) => m.id === 'default') ?? modes[0];
}
