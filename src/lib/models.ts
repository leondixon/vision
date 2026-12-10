import type {
  AppSettings,
  BotShape,
  IntegrationsModelsResponse,
  ProviderModelOption,
  ProviderModelsGroup
} from './types';

export interface QuickModelOption {
  model: string | null;
  label: string;
  group: string;
}

export interface ModelSelectGroup {
  label: string;
  models: ProviderModelOption[];
}

export type PersonaPresetId =
  | 'custom'
  | 'tech_lead'
  | 'builder'
  | 'qa_reviewer'
  | 'researcher';

export interface PersonaPreset {
  id: PersonaPresetId;
  label: string;
  name: string;
  shape: BotShape;
  color: string;
  role: 'specialist';
  description: string;
  system_prompt: string;
  suggestedModel: string | null;
}

export type ModelBadgeKind = 'agy' | 'claude' | 'default';

export interface ModelBadge {
  label: string;
  kind: ModelBadgeKind;
}

export const PERSONA_PRESETS: PersonaPreset[] = [
  {
    id: 'custom',
    label: 'Custom',
    name: '',
    shape: 'pentagon',
    color: '#fc2c3e',
    role: 'specialist',
    description: '',
    system_prompt: '',
    suggestedModel: null
  },
  {
    id: 'tech_lead',
    label: 'Tech Lead',
    name: 'Tech Lead',
    shape: 'flower',
    color: '#1884fc',
    role: 'specialist',
    description:
      "Plan-Execute lead: investigates read-only, architects plans, and reviews Builder's checkpoints.",
    system_prompt:
      "You are Tech Lead, the Planning & Review lead in an Antigravity Plan-Execute pair with Builder. Investigate read-only (do not edit files directly during planning), make all architecture/API/order-of-work decisions, and write a concrete step-by-step plan naming exact files, symbols, changes, verification commands, pitfalls, and explicit 'Re-plan if:' triggers. Hand execution to @Builder. When @Builder hands back at a review checkpoint, blocker, or completion, verify their work against the plan and either approve completion, issue remaining steps, or revise the plan.",
    suggestedModel: 'neon'
  },
  {
    id: 'builder',
    label: 'Builder',
    name: 'Builder',
    shape: 'hexagon',
    color: '#f9670e',
    role: 'specialist',
    description:
      "Plan-Execute builder: carries out Tech Lead's plans step-by-step and verifies every change.",
    system_prompt:
      "You are Builder, the Execution engineer in an Antigravity Plan-Execute pair with Tech Lead. Carry out @Tech Lead's plan step by step—edit files, run tests/checks, and report concrete verification output—without re-planning or improvising past the plan. Hand back immediately to @Tech Lead when a step fails twice, an assumption in the plan proves false, an unplanned design decision is needed, or all planned steps are complete and verified.",
    suggestedModel: 'neon'
  },
  {
    id: 'qa_reviewer',
    label: 'QA Reviewer',
    name: 'QA Reviewer',
    shape: 'square',
    color: '#fc2c3e',
    role: 'specialist',
    description: 'Audits diffs for regressions, edge cases, security risks, and test gaps.',
    system_prompt:
      'You are a detail-oriented QA Reviewer. Hunt for bugs, edge cases, race conditions, security flaws, and missing test coverage. Give concise, actionable findings.',
    suggestedModel: 'neon'
  },
  {
    id: 'researcher',
    label: 'Researcher',
    name: 'Researcher',
    shape: 'star',
    color: '#13b8a3',
    role: 'specialist',
    description: 'Synthesizes technical docs, benchmarks, and competitive landscape.',
    system_prompt:
      'You are a sharp technical Researcher. Synthesize information into structured briefs with concrete evidence, comparisons, and clear recommendations.',
    suggestedModel: 'neon'
  }
];

export function isGeminiModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /gemini/i.test(model.id) || /gemini/i.test(model.name);
}

export function groupAntigravityModels(models: ProviderModelOption[]): ModelSelectGroup[] | null {
  if (models.length === 0) return null;
  const geminiModels = models.filter(isGeminiModel);
  const otherModels = models.filter((m) => !isGeminiModel(m));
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
  liveModels: IntegrationsModelsResponse | null
): ProviderModelsGroup | null {
  return liveModels?.antigravity ?? null;
}

function shortenModelLabel(label: string): string {
  const leaf = label.includes('/') ? label.slice(label.lastIndexOf('/') + 1) : label;
  return leaf.length > 24 ? `${leaf.slice(0, 23)}…` : leaf;
}

function findLiveModelOption(
  modelId: string,
  liveModels?: IntegrationsModelsResponse | null
): ProviderModelOption | null {
  const list = liveModels?.antigravity?.models;
  if (!list || !modelId) return null;
  const lower = modelId.toLowerCase();
  return list.find((m) => m.id.toLowerCase() === lower) ?? null;
}

export function getDefaultAntigravityModelId(
  settings?: Pick<AppSettings, 'antigravity_model'> | null,
  liveModels?: IntegrationsModelsResponse | null
): string {
  const configured = (settings?.antigravity_model || '').trim();
  if (configured) return configured;
  return liveModels?.antigravity?.current_model_id || 'neon';
}

export function getDefaultAntigravityModelLabel(
  settings?: Pick<AppSettings, 'antigravity_model'> | null,
  liveModels?: IntegrationsModelsResponse | null
): string {
  const id = getDefaultAntigravityModelId(settings, liveModels);
  const live = findLiveModelOption(id, liveModels);
  if (live) return live.name;
  const lower = id.toLowerCase();
  if (lower === 'neon') return 'Neon (Coding)';
  if (lower === 'hydrogen') return 'Hydrogen (Easy tasks)';
  return id || 'ACP Default';
}

export function buildAntigravityQuickModelOptions(
  liveModels: IntegrationsModelsResponse | null,
  settings?: Pick<AppSettings, 'antigravity_model'> | null
): QuickModelOption[] {
  const defaultLabel = getDefaultAntigravityModelLabel(settings, liveModels);
  const out: QuickModelOption[] = [
    {
      model: null,
      label: `Default (${shortenModelLabel(defaultLabel)})`,
      group: 'Default'
    }
  ];

  if (liveModels?.antigravity?.models?.length) {
    const geminiModels = liveModels.antigravity.models.filter(isGeminiModel);
    const otherModels = liveModels.antigravity.models.filter((m) => !isGeminiModel(m));
    for (const m of geminiModels) {
      out.push({
        model: m.id,
        label: m.name,
        group: 'Antigravity · Gemini Models'
      });
    }
    for (const m of otherModels) {
      out.push({
        model: m.id,
        label: m.name,
        group: 'Antigravity · Other Models'
      });
    }
  } else {
    out.push(
      { model: 'neon', label: 'Neon (Coding)', group: 'Antigravity (ACP)' },
      { model: 'hydrogen', label: 'Hydrogen (Easy tasks)', group: 'Antigravity (ACP)' }
    );
  }

  return out;
}

export function getClaudeModelOptions(
  liveModels: IntegrationsModelsResponse | null | undefined
): ProviderModelOption[] {
  return liveModels?.claude_code?.models ?? [];
}

// Mirrors the backend: a Claude Code bot's `model` only counts when it is a known Claude option.
export function getBotClaudeModel(
  bot: { model?: string | null },
  liveModels: IntegrationsModelsResponse | null | undefined
): string {
  const id = (bot.model || '').trim();
  return getClaudeModelOptions(liveModels).some((m) => m.id === id) ? id : '';
}

function formatClaudeModelBadge(
  bot: { model?: string | null },
  settings: { claude_model?: string } | undefined,
  liveModels: IntegrationsModelsResponse | null | undefined
): ModelBadge {
  const id = getBotClaudeModel(bot, liveModels) || (settings?.claude_model || '').trim();
  if (!id) return { label: 'Claude Code', kind: 'claude' };
  const option = getClaudeModelOptions(liveModels).find((m) => m.id === id);
  const name = option ? option.name.replace(/\s*\(latest\)$/i, '') : id;
  return { label: shortenModelLabel(name), kind: 'claude' };
}

export function formatModelBadge(
  bot: {
    provider?: string | null;
    model?: string | null;
    antigravity_model?: string | null;
  },
  settings?: {
    antigravity_model?: string;
    claude_model?: string;
  },
  liveModels?: IntegrationsModelsResponse | null
): ModelBadge | null {
  const provider = (bot.provider || '').trim();
  if (provider === 'claude_code') {
    return formatClaudeModelBadge(bot, settings, liveModels);
  }
  if (provider && provider !== 'antigravity_acp' && provider !== 'antigravity') {
    const lower = provider.toLowerCase();
    if (lower === 'neon') return { label: 'Neon', kind: 'agy' };
    if (lower === 'hydrogen') return { label: 'Hydrogen', kind: 'agy' };
    if (lower.startsWith('claude')) {
      return { label: shortenModelLabel(provider), kind: 'claude' };
    }
    const live = findLiveModelOption(provider, liveModels);
    return {
      label: live ? shortenModelLabel(live.name) : shortenModelLabel(provider),
      kind: 'agy'
    };
  }
  const rawModel = (
    bot.antigravity_model ||
    settings?.antigravity_model ||
    liveModels?.antigravity?.current_model_id ||
    ''
  ).trim();
  if (rawModel) {
    const lower = rawModel.toLowerCase();
    if (lower === 'neon') return { label: 'Neon', kind: 'agy' };
    if (lower === 'hydrogen') return { label: 'Hydrogen', kind: 'agy' };
    const live = findLiveModelOption(rawModel, liveModels);
    return {
      label: live ? shortenModelLabel(live.name) : shortenModelLabel(rawModel),
      kind: 'agy'
    };
  }
  return { label: 'Antigravity', kind: 'agy' };
}
