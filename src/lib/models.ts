import type {
  AgentStatusView,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  ProviderModelOption,
  ProviderModelsGroup
} from './types';

export type EffortLevel = 'minimal' | 'low' | 'medium' | 'high' | 'xhigh' | 'max';

export interface EffortOption {
  id: EffortLevel;
  label: string;
}

export interface EffortVariant {
  id: EffortLevel;
  label: string;
  modelId: string;
}

export const EFFORT_LEVELS: EffortOption[] = [
  { id: 'minimal', label: 'Minimal' },
  { id: 'low', label: 'Low' },
  { id: 'medium', label: 'Medium' },
  { id: 'high', label: 'High' },
  { id: 'xhigh', label: 'Extra High' },
  { id: 'max', label: 'Maximum' }
];

const EFFORT_RANK: Record<EffortLevel, number> = {
  minimal: 0,
  low: 1,
  medium: 2,
  high: 3,
  xhigh: 4,
  max: 5
};

export interface ModelSelectGroup {
  label: string;
  models: ProviderModelOption[];
}

export interface ModelFamily {
  key: string;
  label: string;
  agentId?: string;
  isDefault: boolean;
  variants: Partial<Record<EffortLevel, string>>;
  supportedEfforts: EffortVariant[];
  fallbackModelId: string;
}

export type ModelBrand = 'gemini' | 'claude' | 'grok' | 'default';

export function getModelBrand(modelIdOrLabel: string | null | undefined): ModelBrand {
  const s = (modelIdOrLabel || '').trim().toLowerCase();
  if (!s) return 'default';
  if (/claude|fable|sonnet|opus|haiku/i.test(s)) return 'claude';
  if (/gemini|\b(neon|carbon|helium|hydrogen|argon)\b/i.test(s)) return 'gemini';
  if (/grok/i.test(s)) return 'grok';
  return 'default';
}

export function isOrchestratorModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /orchestrator/i.test(model.id) || /orchestrator/i.test(model.name);
}

/** Retired models hidden from pickers (still parsed/displayed for legacy chats). */
export function isRetiredModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /\bhydrogen\b/i.test(model.id) || /\bhydrogen\b/i.test(model.name);
}

/** High-powered models eligible to act as the main Orchestrator in Orchestration mode. */
export function isOrchestratorCapableFamily(
  fam: Pick<ModelFamily, 'key' | 'label' | 'fallbackModelId'>
): boolean {
  const hay = `${fam.label} ${fam.key} ${fam.fallbackModelId}`.toLowerCase();
  return /\b(neon|carbon|fable|opus)\b/.test(hay);
}

export function isGeminiModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /gemini/i.test(model.id) || /gemini/i.test(model.name);
}

export function isClaudeModel(model: {
  id?: string;
  name?: string;
  key?: string;
  label?: string;
  fallbackModelId?: string;
}): boolean {
  const hay = `${model.id ?? ''} ${model.name ?? ''} ${model.key ?? ''} ${model.label ?? ''} ${model.fallbackModelId ?? ''}`;
  return /\b(claude|fable|opus|sonnet|haiku)\b/i.test(hay);
}

export function groupAntigravityModels(models: ProviderModelOption[]): ModelSelectGroup[] | null {
  const filtered = models.filter((m) => !isOrchestratorModel(m) && !isRetiredModel(m));
  if (filtered.length === 0) return null;
  const geminiModels = filtered.filter(isGeminiModel);
  const otherModels = filtered.filter((m) => !isGeminiModel(m));
  const groups: ModelSelectGroup[] = [];
  if (geminiModels.length > 0) {
    groups.push({ label: 'Gemini Models', models: geminiModels });
  }
  if (otherModels.length > 0) {
    groups.push({ label: 'Other Models', models: otherModels });
  }
  return groups;
}

export function getAntigravityModels(
  providerModels: IntegrationsModelsResponse | null
): ProviderModelsGroup | null {
  return providerModels?.antigravity ?? null;
}

const ALIAS_LABELS: Record<string, string> = {
  carbon: 'Gemini 4 Carbon',
  neon: 'Gemini 4 Neon',
  helium: 'Gemini 4 Helium',
  hydrogen: 'Gemini 4 Hydrogen',
  fable: 'Claude Fable',
  opus: 'Claude Opus',
  sonnet: 'Claude Sonnet',
  haiku: 'Claude Haiku',
  'mock-default': 'Mock ACP Agent',
  'mock-fast': 'Mock Fast'
};

const DEFAULT_CLAUDE_EFFORTS: EffortLevel[] = ['low', 'medium', 'high', 'xhigh', 'max'];

function modelPowerRank(fam: ModelFamily): number {
  const hay = `${fam.label} ${fam.key} ${fam.fallbackModelId}`.toLowerCase();
  // Gemini tiers (strongest first: Carbon -> Neon -> Helium -> Hydrogen)
  if (/\bcarbon\b/.test(hay)) return 0;
  if (/\bneon\b/.test(hay)) return 1;
  if (/\bhelium\b/.test(hay)) return 2;
  if (/\bhydrogen\b/.test(hay)) return 3;
  if (/\bgemini\b/.test(hay)) return 4;
  // Claude tiers (strongest first: Fable -> Opus -> Sonnet -> Haiku)
  if (/\bfable\b/.test(hay)) return 10;
  if (/\bopus\b/.test(hay)) return 11;
  if (/\bsonnet\b/.test(hay)) return 12;
  if (/\bhaiku\b/.test(hay)) return 13;
  if (/\bclaude\b/.test(hay)) return 14;
  return 20;
}

export function sortModelFamiliesByPower(families: ModelFamily[]): ModelFamily[] {
  return families
    .map((fam, idx) => ({ fam, idx, rank: modelPowerRank(fam) }))
    .sort((a, b) => a.rank - b.rank || a.idx - b.idx)
    .map((entry) => entry.fam);
}

function buildStaticClaudeFamily(
  alias: string,
  label: string,
  agentId: string,
  isDefault: boolean
): ModelFamily {
  const variants: Partial<Record<EffortLevel, string>> = {};
  const supportedEfforts: EffortVariant[] = DEFAULT_CLAUDE_EFFORTS.map((level) => {
    const modelId = `${alias}-${level}`;
    variants[level] = modelId;
    return {
      id: level,
      label: formatEffortLabel(level),
      modelId
    };
  });
  return {
    key: familyKey(label),
    label,
    agentId,
    isDefault,
    variants,
    supportedEfforts,
    fallbackModelId: `${alias}-medium`
  };
}

function normalizeEffortToken(raw: string): EffortLevel | null {
  const lower = raw.trim().toLowerCase().replace(/[\s_-]+/g, '');
  if (lower === 'minimal' || lower === 'min') return 'minimal';
  if (lower === 'low') return 'low';
  if (lower === 'medium' || lower === 'med' || lower === 'standard') return 'medium';
  if (lower === 'high') return 'high';
  if (lower === 'xhigh' || lower === 'extrahigh' || lower === 'veryhigh') return 'xhigh';
  if (lower === 'max' || lower === 'maximum' || lower === 'thinking' || lower === 'deep') return 'max';
  return null;
}

export function formatEffortLabel(level: EffortLevel): string {
  return EFFORT_LEVELS.find((e) => e.id === level)?.label ?? 'Medium';
}

export function parseModelEffort(raw: string): { baseName: string; effort: EffortLevel | null } {
  const trimmed = raw.trim();
  if (!trimmed) return { baseName: 'Gemini 4 Neon', effort: null };

  const alias = ALIAS_LABELS[trimmed.toLowerCase()];
  if (alias) return { baseName: alias, effort: null };

  // Match parenthetical effort suffix like "Gemini 4 Neon (XHigh)", "Claude Opus 5.5 (High)"
  const parenMatch = trimmed.match(
    /^(.+?)\s*\((minimal|min|low|medium|med|high|xhigh|extra[\s-]?high|very[\s-]?high|max|maximum|thinking)\)\s*$/i
  );
  if (parenMatch) {
    const base = parenMatch[1].trim();
    return {
      baseName: ALIAS_LABELS[base.toLowerCase()] ?? base,
      effort: normalizeEffortToken(parenMatch[2])
    };
  }

  // Match hyphen/underscore effort suffix like "gemini-4-neon-xhigh", "claude-opus-5-5-low"
  const dashMatch = trimmed.match(
    /^(.+?)[-_](minimal|min|low|medium|med|high|xhigh|extra[-_]?high|very[-_]?high|max|maximum)$/i
  );
  if (dashMatch) {
    const base = dashMatch[1].trim();
    const prettyBase =
      ALIAS_LABELS[base.toLowerCase()] ??
      base
        .split(/[-_]+/)
        .filter(Boolean)
        .map((w) => (/^\d/.test(w) ? w : w.charAt(0).toUpperCase() + w.slice(1)))
        .join(' ');
    return {
      baseName: prettyBase,
      effort: normalizeEffortToken(dashMatch[2])
    };
  }

  // Strip trailing "(latest)" for cleaner display
  const cleanLatest = trimmed.replace(/\s*\(latest\)\s*$/i, '').trim();
  return {
    baseName: ALIAS_LABELS[cleanLatest.toLowerCase()] ?? cleanLatest,
    effort: null
  };
}

function familyKey(label: string): string {
  return label
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
}

function groupOptionsIntoFamilies(
  options: ProviderModelOption[],
  agentId?: string
): ModelFamily[] {
  const byKey = new Map<string, ModelFamily>();
  const order: string[] = [];

  for (const opt of options) {
    const id = opt.id.trim();
    if (!id || isOrchestratorModel(opt) || isRetiredModel(opt)) continue;
    const parsedName = parseModelEffort(opt.name || id);
    const parsedId = parseModelEffort(id);
    const label = parsedName.baseName || parsedId.baseName || id;
    const effort = parsedName.effort ?? parsedId.effort;
    const key = familyKey(label);

    let fam = byKey.get(key);
    if (!fam) {
      fam = {
        key,
        label,
        ...(agentId ? { agentId } : {}),
        isDefault: Boolean(opt.is_default),
        variants: {},
        supportedEfforts: [],
        fallbackModelId: id
      };
      byKey.set(key, fam);
      order.push(key);
    } else if (opt.is_default) {
      fam.isDefault = true;
    }

    if (effort) {
      fam.variants[effort] = id;
      if (opt.is_default || (effort === 'medium' && !fam.isDefault)) {
        fam.fallbackModelId = id;
      }
    } else {
      fam.fallbackModelId = id;
    }
  }

  return order.map((k) => {
    const fam = byKey.get(k)!;
    const efforts = (Object.entries(fam.variants) as [EffortLevel, string][])
      .filter(([, modelId]) => Boolean(modelId))
      .sort(([a], [b]) => EFFORT_RANK[a] - EFFORT_RANK[b])
      .map(([id, modelId]) => ({
        id,
        label: formatEffortLabel(id),
        modelId
      }));
    fam.supportedEfforts = efforts;
    return fam;
  });
}

export function buildModelFamiliesForAgent(
  agentId: string,
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = []
): ModelFamily[] {
  const id = (agentId || 'agy').trim().toLowerCase();

  if (id === 'mock') {
    return [
      {
        key: 'mock-acp-agent',
        label: 'Mock ACP Agent',
        agentId: 'mock',
        isDefault: true,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'mock-default'
      },
      {
        key: 'mock-fast',
        label: 'Mock Fast',
        agentId: 'mock',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'mock-fast'
      }
    ];
  }

  if (id === 'claude' || id === 'claude-cli') {
    const live = providerModels?.claude_code?.models ?? [];
    if (live.length > 0) {
      const fams = sortModelFamiliesByPower(groupOptionsIntoFamilies(live, id)).map((fam) => {
        if (fam.supportedEfforts.length >= 2) return fam;
        // Ensure Claude aliases always expose reasoning effort stops even if a static/legacy list returned bare IDs.
        const base = parseModelEffort(fam.fallbackModelId).baseName.toLowerCase();
        const alias = ['fable', 'opus', 'sonnet', 'haiku'].find(
          (tier) => base.includes(tier) || fam.fallbackModelId.toLowerCase() === tier
        );
        if (!alias) return fam;
        const variants: Partial<Record<EffortLevel, string>> = {};
        const supportedEfforts: EffortVariant[] = DEFAULT_CLAUDE_EFFORTS.map((level) => {
          const modelId = `${alias}-${level}`;
          variants[level] = modelId;
          return { id: level, label: formatEffortLabel(level), modelId };
        });
        return {
          ...fam,
          variants,
          supportedEfforts,
          fallbackModelId: `${alias}-medium`
        };
      });
      if (!fams.some((f) => f.isDefault) && fams.length > 0) {
        const sonnet = fams.find((f) => /sonnet/i.test(f.label));
        (sonnet ?? fams[0]).isDefault = true;
      }
      return fams;
    }
    return [
      buildStaticClaudeFamily('fable', 'Claude Fable', id, false),
      buildStaticClaudeFamily('opus', 'Claude Opus', id, false),
      buildStaticClaudeFamily('sonnet', 'Claude Sonnet', id, true),
      buildStaticClaudeFamily('haiku', 'Claude Haiku', id, false)
    ];
  }

  if (id === 'agy') {
    const live = getAntigravityModels(providerModels)?.models ?? [];
    if (live.length > 0) {
      const fams = sortModelFamiliesByPower(groupOptionsIntoFamilies(live, 'agy'));
      if (!fams.some((f) => f.isDefault) && fams.length > 0) {
        const neon = fams.find((f) => /neon/i.test(f.label));
        (neon ?? fams[0]).isDefault = true;
      }
      return fams;
    }
    return [
      {
        key: 'gemini-4-carbon',
        label: 'Gemini 4 Carbon',
        agentId: 'agy',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'carbon'
      },
      {
        key: 'gemini-4-neon',
        label: 'Gemini 4 Neon',
        agentId: 'agy',
        isDefault: true,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'neon'
      },
      {
        key: 'gemini-4-helium',
        label: 'Gemini 4 Helium',
        agentId: 'agy',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'helium'
      }
    ];
  }

  // Custom ACP agent from registry
  const custom = agents.find((a) => a.id === agentId);
  const defModel = custom?.default_model?.trim() || 'default';
  const parsed = parseModelEffort(defModel);
  return [
    {
      key: familyKey(parsed.baseName || defModel),
      label: parsed.baseName || defModel,
      agentId,
      isDefault: true,
      variants: {},
      supportedEfforts: [],
      fallbackModelId: defModel
    }
  ];
}

function isAgentEnabled(agents: AgentStatusView[], id: string): boolean {
  const normalized = id.trim().toLowerCase();
  const match = agents.find((a) => a.id.trim().toLowerCase() === normalized);
  return match ? match.enabled : true;
}

export function isAntigravityProviderDetected(
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = [],
  integrations: IntegrationsStatusResponse | null = null
): boolean {
  if (!isAgentEnabled(agents, 'agy')) return false;
  if (providerModels?.antigravity) return Boolean(providerModels.antigravity.available);
  if (integrations?.antigravity) return Boolean(integrations.antigravity.available);
  const agyAgent = agents.find((a) => a.id.trim().toLowerCase() === 'agy');
  if (agyAgent) return Boolean(agyAgent.available);
  return true;
}

export function isClaudeProviderDetected(
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = [],
  integrations: IntegrationsStatusResponse | null = null
): boolean {
  const claudeAgent = agents.find((a) => {
    const id = a.id.trim().toLowerCase();
    return id === 'claude' || id === 'claude-cli';
  });
  if (claudeAgent && !claudeAgent.enabled) return false;
  if (providerModels?.claude_code) return Boolean(providerModels.claude_code.available);
  if (integrations?.claude_code) return Boolean(integrations.claude_code.available);
  return false;
}

export function resolveClaudeAgentId(agents: AgentStatusView[] = []): string {
  const match = agents.find((a) => {
    const id = a.id.trim().toLowerCase();
    return (id === 'claude' || id === 'claude-cli') && a.enabled;
  });
  return match?.id ?? 'claude';
}

/**
 * Combines models across all detected providers:
 * - Only Antigravity (Gemini) detected -> all Antigravity models (including Claude models via its membership).
 * - Both Antigravity and Claude detected -> non-Claude models from Antigravity + Claude models from Claude Code.
 * - Only Claude detected -> Claude models from Claude Code.
 * - Any additional enabled & available custom ACP agents are appended.
 */
export function buildUnifiedModelFamilies(
  providerModels: IntegrationsModelsResponse | null,
  agents: AgentStatusView[] = [],
  integrations: IntegrationsStatusResponse | null = null
): ModelFamily[] {
  const agyDetected = isAntigravityProviderDetected(providerModels, agents, integrations);
  const claudeDetected = isClaudeProviderDetected(providerModels, agents, integrations);
  const claudeAgentId = resolveClaudeAgentId(agents);

  const combined: ModelFamily[] = [];

  if (agyDetected && claudeDetected) {
    const agyFamilies = buildModelFamiliesForAgent('agy', providerModels, agents).filter(
      (f) => !isClaudeModel(f)
    );
    const claudeFamilies = buildModelFamiliesForAgent(claudeAgentId, providerModels, agents).map(
      (f) => ({ ...f, isDefault: false })
    );
    combined.push(...agyFamilies, ...claudeFamilies);
  } else if (agyDetected) {
    combined.push(...buildModelFamiliesForAgent('agy', providerModels, agents));
  } else if (claudeDetected) {
    combined.push(...buildModelFamiliesForAgent(claudeAgentId, providerModels, agents));
  }

  for (const agent of agents) {
    const id = agent.id.trim().toLowerCase();
    if (!agent.enabled || !agent.available) continue;
    if (id === 'agy' || id === 'claude' || id === 'claude-cli') continue;
    const extra = buildModelFamiliesForAgent(agent.id, providerModels, agents).map((f) => ({
      ...f,
      isDefault: false
    }));
    combined.push(...extra);
  }

  if (combined.length === 0) {
    combined.push(...buildModelFamiliesForAgent('agy', providerModels, agents));
  }

  let seenDefault = false;
  return combined.map((fam) => {
    if (fam.isDefault && !seenDefault) {
      seenDefault = true;
      return fam;
    }
    if (fam.isDefault) {
      return { ...fam, isDefault: false };
    }
    return fam;
  });
}

function closestEffortVariant(
  supported: EffortVariant[],
  desired: EffortLevel
): EffortVariant | null {
  if (supported.length === 0) return null;
  const exact = supported.find((v) => v.id === desired);
  if (exact) return exact;

  const desiredRank = EFFORT_RANK[desired];
  let best = supported[0];
  let bestDist = Math.abs(EFFORT_RANK[best.id] - desiredRank);
  for (let i = 1; i < supported.length; i++) {
    const cand = supported[i];
    const dist = Math.abs(EFFORT_RANK[cand.id] - desiredRank);
    if (dist < bestDist) {
      best = cand;
      bestDist = dist;
    }
  }
  return best;
}

export function resolveModelForEffort(family: ModelFamily, effort: EffortLevel): string {
  const best = closestEffortVariant(family.supportedEfforts, effort);
  return best ? best.modelId : family.fallbackModelId;
}

export function resolveEffortForModel(
  modelId: string,
  family: ModelFamily | null,
  fallbackEffort: EffortLevel
): EffortVariant | null {
  if (!family || family.supportedEfforts.length < 2) return null;
  const lower = modelId.trim().toLowerCase();

  const exactById = family.supportedEfforts.find((v) => v.modelId.toLowerCase() === lower);
  if (exactById) return exactById;

  const parsed = parseModelEffort(modelId).effort;
  if (parsed) {
    return closestEffortVariant(family.supportedEfforts, parsed);
  }

  return closestEffortVariant(family.supportedEfforts, fallbackEffort);
}

export function findFamilyForModel(
  modelId: string,
  families: ModelFamily[],
  preferredAgentId?: string
): ModelFamily | null {
  const target = modelId.trim();
  if (!target) return families.find((f) => f.isDefault) ?? families[0] ?? null;
  const lower = target.toLowerCase();
  const pref = preferredAgentId?.trim().toLowerCase();

  const ordered = pref
    ? [
        ...families.filter((f) => f.agentId?.toLowerCase() === pref),
        ...families.filter((f) => f.agentId?.toLowerCase() !== pref)
      ]
    : families;

  for (const fam of ordered) {
    if (fam.fallbackModelId.toLowerCase() === lower) return fam;
    for (const v of fam.supportedEfforts) {
      if (v.modelId.toLowerCase() === lower) return fam;
    }
  }

  const parsed = parseModelEffort(target);
  const targetKey = familyKey(parsed.baseName);
  const byKey =
    ordered.find((f) => f.key === targetKey) ??
    ordered.find((f) => f.label.toLowerCase().includes(lower) || lower.includes(f.key));
  if (byKey) return byKey;

  // Cross-provider Claude tier fallback (e.g. "claude-opus-5-5-high" -> "Claude Opus")
  const parsedLower = parsed.baseName.toLowerCase();
  for (const tier of ['fable', 'opus', 'sonnet', 'haiku']) {
    if (parsedLower.includes(tier)) {
      const match = ordered.find((f) => f.label.toLowerCase().includes(tier));
      if (match) return match;
    }
  }

  return null;
}

export function formatModelLabel(
  modelId: string | null | undefined,
  providerModels: IntegrationsModelsResponse | null
): string {
  const id = (modelId || '').trim();
  if (!id) return 'Gemini 4 Neon';
  const agy = providerModels?.antigravity?.models.find((m) => m.id === id);
  if (agy) return parseModelEffort(agy.name || agy.id).baseName;
  const claude = providerModels?.claude_code?.models.find((m) => m.id === id);
  if (claude) return parseModelEffort(claude.name || claude.id).baseName;
  return parseModelEffort(id).baseName;
}
