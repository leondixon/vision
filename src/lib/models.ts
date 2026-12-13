import type {
  AgentStatusView,
  IntegrationsModelsResponse,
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
  isDefault: boolean;
  variants: Partial<Record<EffortLevel, string>>;
  supportedEfforts: EffortVariant[];
  fallbackModelId: string;
}

export function isOrchestratorModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /orchestrator/i.test(model.id) || /orchestrator/i.test(model.name);
}

export function isGeminiModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /gemini/i.test(model.id) || /gemini/i.test(model.name);
}

export function groupAntigravityModels(models: ProviderModelOption[]): ModelSelectGroup[] | null {
  const filtered = models.filter((m) => !isOrchestratorModel(m));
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
  neon: 'Gemini 4 Neon',
  carbon: 'Gemini 4 Carbon',
  hydrogen: 'Gemini 4 Hydrogen',
  opus: 'Claude Opus',
  sonnet: 'Claude Sonnet',
  haiku: 'Claude Haiku',
  'mock-default': 'Mock ACP Agent',
  'mock-fast': 'Mock Fast'
};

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

function groupOptionsIntoFamilies(options: ProviderModelOption[]): ModelFamily[] {
  const byKey = new Map<string, ModelFamily>();
  const order: string[] = [];

  for (const opt of options) {
    const id = opt.id.trim();
    if (!id || isOrchestratorModel(opt)) continue;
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
        isDefault: true,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'mock-default'
      },
      {
        key: 'mock-fast',
        label: 'Mock Fast',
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
      const fams = groupOptionsIntoFamilies(live);
      if (!fams.some((f) => f.isDefault) && fams.length > 0) {
        const sonnet = fams.find((f) => /sonnet/i.test(f.label));
        (sonnet ?? fams[0]).isDefault = true;
      }
      return fams;
    }
    return [
      {
        key: 'claude-sonnet',
        label: 'Claude Sonnet',
        isDefault: true,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'sonnet'
      },
      {
        key: 'claude-opus',
        label: 'Claude Opus',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'opus'
      },
      {
        key: 'claude-haiku',
        label: 'Claude Haiku',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'haiku'
      }
    ];
  }

  if (id === 'agy') {
    const live = getAntigravityModels(providerModels)?.models ?? [];
    if (live.length > 0) {
      const fams = groupOptionsIntoFamilies(live);
      if (!fams.some((f) => f.isDefault) && fams.length > 0) {
        const neon = fams.find((f) => /neon/i.test(f.label));
        (neon ?? fams[0]).isDefault = true;
      }
      return fams;
    }
    return [
      {
        key: 'gemini-4-neon',
        label: 'Gemini 4 Neon',
        isDefault: true,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'neon'
      },
      {
        key: 'gemini-4-carbon',
        label: 'Gemini 4 Carbon',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'carbon'
      },
      {
        key: 'gemini-4-hydrogen',
        label: 'Gemini 4 Hydrogen',
        isDefault: false,
        variants: {},
        supportedEfforts: [],
        fallbackModelId: 'hydrogen'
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
      isDefault: true,
      variants: {},
      supportedEfforts: [],
      fallbackModelId: defModel
    }
  ];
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
  families: ModelFamily[]
): ModelFamily | null {
  const target = modelId.trim();
  if (!target) return families.find((f) => f.isDefault) ?? families[0] ?? null;
  const lower = target.toLowerCase();

  for (const fam of families) {
    if (fam.fallbackModelId.toLowerCase() === lower) return fam;
    for (const v of fam.supportedEfforts) {
      if (v.modelId.toLowerCase() === lower) return fam;
    }
  }

  const parsed = parseModelEffort(target);
  const targetKey = familyKey(parsed.baseName);
  return (
    families.find((f) => f.key === targetKey) ??
    families.find((f) => f.label.toLowerCase().includes(lower) || lower.includes(f.key)) ??
    null
  );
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
