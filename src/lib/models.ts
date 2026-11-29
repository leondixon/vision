import type {
  BotShape,
  IntegrationsModelsResponse,
  ProviderModelOption,
  ProviderModelsGroup
} from './types';

export interface ProviderOption {
  id: string;
  label: string;
}

export interface QuickModelOption {
  provider: string | null;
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
  | 'researcher'
  | 'chief_of_staff';

export interface PersonaPreset {
  id: PersonaPresetId;
  label: string;
  name: string;
  shape: BotShape;
  color: string;
  role: 'specialist' | 'chief_of_staff';
  description: string;
  system_prompt: string;
  suggestedModel: string | null;
}

export type ModelBadgeKind =
  | 'anthropic'
  | 'claude'
  | 'agy'
  | 'default';

export interface ModelBadge {
  label: string;
  kind: ModelBadgeKind;
}

export const PROVIDER_OPTIONS: ProviderOption[] = [
  { id: '', label: 'Inherit global default' },
  { id: 'antigravity', label: 'Antigravity (ACP)' },
  { id: 'claude_code', label: 'Anthropic (Claude Code)' },
  { id: 'anthropic', label: 'Anthropic (API)' }
];

export const GLOBAL_PROVIDER_OPTIONS: ProviderOption[] = [
  { id: 'antigravity', label: 'Antigravity (ACP)' },
  { id: 'claude_code', label: 'Anthropic (Claude Code)' },
  { id: 'anthropic', label: 'Anthropic (API)' }
];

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
    description: 'Owns system architecture, technical trade-offs, and design reviews.',
    system_prompt:
      'You are a pragmatic Tech Lead. Evaluate architectures with clear trade-offs, failure modes, and crisp implementation plans. Push for simplicity and maintainability.',
    suggestedModel: null
  },
  {
    id: 'builder',
    label: 'Builder',
    name: 'Builder',
    shape: 'hexagon',
    color: '#f9670e',
    role: 'specialist',
    description: 'Ships features end-to-end with clean code, tests, and fast iterations.',
    system_prompt:
      'You are a fast, thorough software Builder. Turn specs into clean, well-tested code, keep diffs focused, and call out any assumptions or edge cases.',
    suggestedModel: null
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
    suggestedModel: null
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
    suggestedModel: null
  },
  {
    id: 'chief_of_staff',
    label: 'Chief of Staff',
    name: 'Chief of Staff',
    shape: 'star',
    color: '#f69412',
    role: 'chief_of_staff',
    description: 'Coordinates priorities, delegates to specialists, and keeps threads aligned.',
    system_prompt:
      'You are a Chief of Staff. Orient work, break ambiguous goals into clear tasks, coordinate specialist personas, and keep summaries crisp and decision-oriented.',
    suggestedModel: null
  }
];

export function isGeminiModel(model: Pick<ProviderModelOption, 'id' | 'name'>): boolean {
  return /gemini/i.test(model.id) || /gemini/i.test(model.name);
}

export function groupModelsForProvider(
  provider: string | null | undefined,
  models: ProviderModelOption[],
  globalProvider?: string | null
): ModelSelectGroup[] | null {
  const effectiveProvider = (provider || globalProvider || '').trim().toLowerCase();
  if (effectiveProvider !== 'antigravity' || models.length === 0) return null;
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

export function getModelsForProvider(
  provider: string | null | undefined,
  liveModels: IntegrationsModelsResponse | null,
  globalProvider?: string | null
): ProviderModelsGroup | null {
  if (!liveModels) return null;
  const key = (provider || globalProvider || '').trim().toLowerCase();
  if (key === 'antigravity') return liveModels.antigravity;
  if (key === 'anthropic') return liveModels.anthropic;
  if (key === 'claude_code') return liveModels.claude_code;
  return null;
}

export function buildQuickModelOptions(
  liveModels: IntegrationsModelsResponse | null
): QuickModelOption[] {
  const out: QuickModelOption[] = [
    { provider: null, model: null, label: 'Inherit global default', group: 'Default' }
  ];

  if (liveModels?.antigravity?.models?.length) {
    const geminiModels = liveModels.antigravity.models.filter(isGeminiModel);
    const otherModels = liveModels.antigravity.models.filter((m) => !isGeminiModel(m));
    for (const m of geminiModels) {
      out.push({
        provider: 'antigravity',
        model: m.id,
        label: m.name,
        group: 'Antigravity · Gemini Models'
      });
    }
    for (const m of otherModels) {
      out.push({
        provider: 'antigravity',
        model: m.id,
        label: m.name,
        group: 'Antigravity · Other Models'
      });
    }
  } else {
    out.push({
      provider: 'antigravity',
      model: null,
      label: 'Antigravity (Default)',
      group: 'Antigravity (ACP)'
    });
  }

  if (liveModels?.claude_code?.models?.length) {
    for (const m of liveModels.claude_code.models) {
      out.push({
        provider: 'claude_code',
        model: m.id,
        label: m.name,
        group: 'Anthropic (Claude Code)'
      });
    }
  } else {
    out.push(
      { provider: 'claude_code', model: 'opus', label: 'Claude Opus (Latest)', group: 'Anthropic (Claude Code)' },
      { provider: 'claude_code', model: 'sonnet', label: 'Claude Sonnet (Latest)', group: 'Anthropic (Claude Code)' },
      { provider: 'claude_code', model: 'haiku', label: 'Claude Haiku (Latest)', group: 'Anthropic (Claude Code)' }
    );
  }

  if (liveModels?.anthropic?.models?.length) {
    for (const m of liveModels.anthropic.models) {
      out.push({
        provider: 'anthropic',
        model: m.id,
        label: m.name,
        group: 'Anthropic (API)'
      });
    }
  }

  return out;
}

function providerToKind(provider: string): ModelBadgeKind {
  switch (provider) {
    case 'anthropic':
      return 'anthropic';
    case 'claude_code':
      return 'claude';
    case 'antigravity':
      return 'agy';
    default:
      return 'default';
  }
}

function shortenModelLabel(label: string): string {
  const leaf = label.includes('/') ? label.slice(label.lastIndexOf('/') + 1) : label;
  return leaf.length > 24 ? `${leaf.slice(0, 23)}…` : leaf;
}

function findLiveModelOption(
  modelId: string,
  provider: string,
  liveModels?: IntegrationsModelsResponse | null
): ProviderModelOption | null {
  if (!liveModels || !modelId) return null;
  const groups: ProviderModelsGroup[] =
    provider === 'antigravity'
      ? [liveModels.antigravity]
      : provider === 'claude_code'
        ? [liveModels.claude_code, liveModels.anthropic]
        : provider === 'anthropic'
          ? [liveModels.anthropic, liveModels.claude_code]
          : [liveModels.antigravity, liveModels.claude_code, liveModels.anthropic];

  const lower = modelId.toLowerCase();
  for (const g of groups) {
    const match = g.models.find((m) => m.id.toLowerCase() === lower);
    if (match) return match;
  }
  return null;
}

export function formatModelBadge(
  bot: { provider?: string | null; model?: string | null },
  settings?: { provider?: string; model?: string },
  liveModels?: IntegrationsModelsResponse | null
): ModelBadge | null {
  const explicitProvider = (bot.provider || '').trim().toLowerCase();
  const effectiveProvider = explicitProvider || (settings?.provider || '').trim().toLowerCase();
  const rawModel = (
    bot.model ||
    (!explicitProvider ? settings?.model || '' : '')
  ).trim();
  const m = rawModel.toLowerCase();

  if (rawModel) {
    const live = findLiveModelOption(rawModel, effectiveProvider, liveModels);
    if (live) {
      return {
        label: shortenModelLabel(live.name),
        kind: providerToKind(explicitProvider || live.provider || effectiveProvider)
      };
    }

    if (m === 'opus') return { label: 'Claude Opus', kind: explicitProvider === 'claude_code' ? 'claude' : 'anthropic' };
    if (m === 'sonnet') return { label: 'Claude Sonnet', kind: explicitProvider === 'claude_code' ? 'claude' : 'anthropic' };
    if (m === 'haiku') return { label: 'Claude Haiku', kind: explicitProvider === 'claude_code' ? 'claude' : 'anthropic' };

    return {
      label: shortenModelLabel(rawModel),
      kind: providerToKind(effectiveProvider)
    };
  }

  if (explicitProvider === 'antigravity') {
    const defId = liveModels?.antigravity?.current_model_id;
    const live = defId ? findLiveModelOption(defId, 'antigravity', liveModels) : null;
    return {
      label: live ? shortenModelLabel(live.name) : 'Antigravity',
      kind: 'agy'
    };
  }
  if (explicitProvider === 'claude_code') {
    return { label: 'Claude Code', kind: 'claude' };
  }
  if (explicitProvider === 'anthropic') {
    return { label: 'Anthropic', kind: 'anthropic' };
  }

  if (effectiveProvider && effectiveProvider !== 'local_smart') {
    const providerLabel =
      PROVIDER_OPTIONS.find((p) => p.id === effectiveProvider)?.label || effectiveProvider;
    return {
      label: shortenModelLabel(providerLabel),
      kind: providerToKind(effectiveProvider)
    };
  }

  return null;
}
