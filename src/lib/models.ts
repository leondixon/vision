import type {
  AgentEngine,
  AppSettings,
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
  | 'pi'
  | 'default';

export interface ModelBadge {
  label: string;
  kind: ModelBadgeKind;
}

export const PROVIDER_OPTIONS: ProviderOption[] = [
  { id: '', label: 'Inherit global default' },
  { id: 'claude_code', label: 'Anthropic (Claude Code)' },
  { id: 'antigravity', label: 'Antigravity (ACP)' },
  { id: 'pi', label: 'Pi (CLI / RPC)' },
  { id: 'anthropic', label: 'Anthropic (API)' }
];

export const GLOBAL_PROVIDER_OPTIONS: ProviderOption[] = [
  { id: 'claude_code', label: 'Anthropic (Claude Code)' },
  { id: 'antigravity', label: 'Antigravity (ACP)' },
  { id: 'pi', label: 'Pi (CLI / RPC)' },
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

function formatPiProviderGroupLabel(raw: string): string {
  const key = raw.trim().toLowerCase();
  if (!key) return 'Other Models';
  if (key === 'google' || key === 'google-gemini-cli' || key === 'google-antigravity') return 'Google / Gemini';
  if (key === 'openai-codex') return 'OpenAI Codex';
  if (key === 'openai') return 'OpenAI';
  if (key === 'anthropic') return 'Anthropic';
  if (key === 'xai') return 'xAI';
  if (key === 'openrouter') return 'OpenRouter';
  return key
    .split(/[-_]+/)
    .filter(Boolean)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(' ');
}

export function groupModelsForProvider(
  provider: string | null | undefined,
  models: ProviderModelOption[],
  globalProvider?: string | null
): ModelSelectGroup[] | null {
  const effectiveProvider = (provider || globalProvider || '').trim().toLowerCase();
  if (models.length === 0) return null;

  if (effectiveProvider === 'antigravity') {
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

  if (effectiveProvider === 'pi') {
    const map = new Map<string, ProviderModelOption[]>();
    for (const m of models) {
      const slashIdx = m.id.indexOf('/');
      const rawProv = slashIdx > 0 ? m.id.slice(0, slashIdx) : '';
      const label = formatPiProviderGroupLabel(rawProv);
      const list = map.get(label);
      if (list) list.push(m);
      else map.set(label, [m]);
    }
    const entries = Array.from(map.entries()).sort(([a], [b]) => {
      const aGem = /google|gemini/i.test(a) ? 0 : 1;
      const bGem = /google|gemini/i.test(b) ? 0 : 1;
      if (aGem !== bGem) return aGem - bGem;
      return a.localeCompare(b);
    });
    return entries.map(([label, list]) => ({ label, models: list }));
  }

  return null;
}

export function getModelsForProvider(
  provider: string | null | undefined,
  liveModels: IntegrationsModelsResponse | null,
  globalProvider?: string | null
): ProviderModelsGroup | null {
  if (!liveModels) return null;
  const key = (provider || globalProvider || '').trim().toLowerCase();
  if (key === 'antigravity') return liveModels.antigravity;
  if (key === 'pi') return liveModels.pi;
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
    case 'pi':
      return 'pi';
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
      : provider === 'pi'
        ? [liveModels.pi]
        : provider === 'claude_code'
          ? [liveModels.claude_code, liveModels.anthropic]
          : provider === 'anthropic'
            ? [liveModels.anthropic, liveModels.claude_code]
            : [liveModels.pi, liveModels.antigravity, liveModels.claude_code, liveModels.anthropic];

  const lower = modelId.toLowerCase();
  for (const g of groups) {
    if (!g?.models) continue;
    const match = g.models.find((m) => m.id.toLowerCase() === lower);
    if (match) return match;
  }
  return null;
}

export function isClaudeModelId(model: string): boolean {
  const m = model.trim().toLowerCase();
  if (!m || /\s/.test(m)) return false;
  return (
    m.includes('claude') ||
    m.includes('anthropic') ||
    m.startsWith('arn:aws:bedrock:') ||
    m === 'sonnet' ||
    m === 'opus' ||
    m === 'haiku' ||
    m.startsWith('sonnet[') ||
    m.startsWith('opus[') ||
    m.startsWith('haiku[')
  );
}

export function getEngineModels(
  engine: AgentEngine,
  liveModels: IntegrationsModelsResponse | null,
  claudeProvider?: string | null
): ProviderModelsGroup | null {
  if (!liveModels) return null;
  if (engine === 'antigravity') return liveModels.antigravity;
  if (engine === 'pi') return liveModels.pi;
  const prov = (claudeProvider || '').trim().toLowerCase();
  if (prov === 'anthropic') return liveModels.anthropic;
  return liveModels.claude_code;
}

export function getDefaultEngineModelId(
  engine: AgentEngine,
  settings?: Pick<AppSettings, 'provider' | 'model' | 'claude_model' | 'antigravity_model' | 'pi_model'> | null,
  liveModels?: IntegrationsModelsResponse | null
): string {
  if (engine === 'antigravity') {
    const configured = (settings?.antigravity_model || '').trim();
    if (configured) return configured;
    return liveModels?.antigravity?.current_model_id || 'flash';
  }
  if (engine === 'pi') {
    const configured = (settings?.pi_model || '').trim();
    if (configured) return configured;
    return liveModels?.pi?.current_model_id || '';
  }
  const configuredClaude = (settings?.claude_model || '').trim();
  if (configuredClaude) return configuredClaude;
  const fallbackModel = (settings?.model || '').trim();
  if (fallbackModel && isClaudeModelId(fallbackModel)) return fallbackModel;
  return liveModels?.claude_code?.current_model_id || 'sonnet';
}

export function getDefaultEngineModelLabel(
  engine: AgentEngine,
  settings?: Pick<AppSettings, 'provider' | 'model' | 'claude_model' | 'antigravity_model' | 'pi_model'> | null,
  liveModels?: IntegrationsModelsResponse | null
): string {
  const id = getDefaultEngineModelId(engine, settings, liveModels);
  const provider =
    engine === 'antigravity'
      ? 'antigravity'
      : engine === 'pi'
        ? 'pi'
        : settings?.provider === 'anthropic'
          ? 'anthropic'
          : 'claude_code';
  const live = findLiveModelOption(id, provider, liveModels);
  if (live) return live.name;
  const lower = id.toLowerCase();
  if (lower === 'opus') return 'Claude Opus (Latest)';
  if (lower === 'sonnet') return 'Claude Sonnet (Latest)';
  if (lower === 'haiku') return 'Claude Haiku (Latest)';
  if (engine === 'antigravity' && lower === 'flash') return 'Flash (ACP Default)';
  if (engine === 'pi') return id ? shortenModelLabel(id) : 'Pi Default';
  return id || (engine === 'antigravity' ? 'ACP Default' : 'Claude Sonnet (Latest)');
}

export function getEffectiveEngineModel(
  bot: {
    model?: string | null;
    claude_model?: string | null;
    antigravity_model?: string | null;
    pi_model?: string | null;
  },
  engine: AgentEngine,
  settings?: Pick<AppSettings, 'provider' | 'model' | 'claude_model' | 'antigravity_model' | 'pi_model'> | null,
  liveModels?: IntegrationsModelsResponse | null
): { modelId: string; isOverride: boolean } {
  if (engine === 'antigravity') {
    const ov = (bot.antigravity_model || '').trim();
    if (ov) return { modelId: ov, isOverride: true };
    return { modelId: getDefaultEngineModelId('antigravity', settings, liveModels), isOverride: false };
  }
  if (engine === 'pi') {
    const ov = (bot.pi_model || '').trim();
    if (ov) return { modelId: ov, isOverride: true };
    return { modelId: getDefaultEngineModelId('pi', settings, liveModels), isOverride: false };
  }
  const claudeOv = (bot.claude_model || '').trim();
  if (claudeOv) return { modelId: claudeOv, isOverride: true };
  const legacyModel = (bot.model || '').trim();
  if (legacyModel && isClaudeModelId(legacyModel)) {
    return { modelId: legacyModel, isOverride: true };
  }
  return { modelId: getDefaultEngineModelId('claude', settings, liveModels), isOverride: false };
}

export function buildEngineQuickModelOptions(
  engine: AgentEngine,
  liveModels: IntegrationsModelsResponse | null,
  settings?: Pick<AppSettings, 'provider' | 'model' | 'claude_model' | 'antigravity_model' | 'pi_model'> | null
): QuickModelOption[] {
  const defaultLabel = getDefaultEngineModelLabel(engine, settings, liveModels);
  const out: QuickModelOption[] = [
    {
      provider: null,
      model: null,
      label: `Default (${shortenModelLabel(defaultLabel)})`,
      group: 'Default'
    }
  ];

  if (engine === 'pi') {
    const piModels = liveModels?.pi?.models ?? [];
    if (piModels.length > 0) {
      const grouped = groupModelsForProvider('pi', piModels);
      if (grouped) {
        for (const grp of grouped) {
          for (const m of grp.models) {
            out.push({
              provider: 'pi',
              model: m.id,
              label: m.name,
              group: `Pi · ${grp.label}`
            });
          }
        }
      } else {
        for (const m of piModels) {
          out.push({
            provider: 'pi',
            model: m.id,
            label: m.name,
            group: 'Pi (RPC)'
          });
        }
      }
    }
    return out;
  }

  if (engine === 'antigravity') {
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
      out.push(
        { provider: 'antigravity', model: 'flash', label: 'Flash', group: 'Antigravity (ACP)' },
        { provider: 'antigravity', model: 'pro', label: 'Pro', group: 'Antigravity (ACP)' },
        { provider: 'antigravity', model: 'flash_lite', label: 'Flash Lite', group: 'Antigravity (ACP)' }
      );
    }
    return out;
  }

  const claudeProv = settings?.provider === 'anthropic' ? 'anthropic' : 'claude_code';
  const group = claudeProv === 'anthropic' ? liveModels?.anthropic : liveModels?.claude_code;
  const groupLabel = claudeProv === 'anthropic' ? 'Anthropic (API)' : 'Anthropic (Claude Code)';

  if (group?.models?.length) {
    for (const m of group.models) {
      out.push({
        provider: claudeProv,
        model: m.id,
        label: m.name,
        group: groupLabel
      });
    }
  } else {
    out.push(
      { provider: 'claude_code', model: 'opus', label: 'Claude Opus (Latest)', group: 'Anthropic (Claude Code)' },
      { provider: 'claude_code', model: 'sonnet', label: 'Claude Sonnet (Latest)', group: 'Anthropic (Claude Code)' },
      { provider: 'claude_code', model: 'haiku', label: 'Claude Haiku (Latest)', group: 'Anthropic (Claude Code)' }
    );
  }

  return out;
}

export function formatModelBadge(
  bot: {
    provider?: string | null;
    model?: string | null;
    claude_model?: string | null;
    antigravity_model?: string | null;
    pi_model?: string | null;
  },
  settings?: {
    agent_engine?: AgentEngine | string;
    provider?: string;
    model?: string;
    claude_model?: string;
    antigravity_model?: string;
    pi_model?: string;
  },
  liveModels?: IntegrationsModelsResponse | null
): ModelBadge | null {
  const isAntigravity = settings?.agent_engine === 'antigravity';
  const isPi = settings?.agent_engine === 'pi';

  if (isPi) {
    const rawModel = (
      bot.pi_model ||
      settings?.pi_model ||
      liveModels?.pi?.current_model_id ||
      ''
    ).trim();
    if (rawModel) {
      const live = findLiveModelOption(rawModel, 'pi', liveModels);
      return {
        label: live ? shortenModelLabel(live.name) : shortenModelLabel(rawModel),
        kind: 'pi'
      };
    }
    return { label: 'Pi', kind: 'pi' };
  }

  if (isAntigravity) {
    const rawModel = (
      bot.antigravity_model ||
      settings?.antigravity_model ||
      liveModels?.antigravity?.current_model_id ||
      ''
    ).trim();
    if (rawModel) {
      const live = findLiveModelOption(rawModel, 'antigravity', liveModels);
      return {
        label: live ? shortenModelLabel(live.name) : shortenModelLabel(rawModel),
        kind: 'agy'
      };
    }
    return { label: 'Antigravity', kind: 'agy' };
  }

  const explicitProvider = (bot.provider || '').trim().toLowerCase();
  const effectiveProvider =
    (explicitProvider && explicitProvider !== 'antigravity' && explicitProvider !== 'pi'
      ? explicitProvider
      : '') ||
    (settings?.provider &&
    settings.provider !== 'antigravity' &&
    settings.provider !== 'pi' &&
    settings.provider !== 'local_smart'
      ? settings.provider.trim().toLowerCase()
      : 'claude_code');

  const rawModel = (
    bot.claude_model ||
    (bot.model && (effectiveProvider !== 'claude_code' || isClaudeModelId(bot.model)) ? bot.model : '') ||
    settings?.claude_model ||
    (!explicitProvider && settings?.model && isClaudeModelId(settings.model) ? settings.model : '') ||
    'sonnet'
  ).trim();
  const m = rawModel.toLowerCase();

  if (rawModel) {
    const live = findLiveModelOption(rawModel, effectiveProvider, liveModels);
    if (live) {
      return {
        label: shortenModelLabel(live.name),
        kind: providerToKind(effectiveProvider)
      };
    }

    if (m === 'opus') return { label: 'Claude Opus', kind: effectiveProvider === 'anthropic' ? 'anthropic' : 'claude' };
    if (m === 'sonnet') return { label: 'Claude Sonnet', kind: effectiveProvider === 'anthropic' ? 'anthropic' : 'claude' };
    if (m === 'haiku') return { label: 'Claude Haiku', kind: effectiveProvider === 'anthropic' ? 'anthropic' : 'claude' };

    return {
      label: shortenModelLabel(rawModel),
      kind: providerToKind(effectiveProvider)
    };
  }

  if (effectiveProvider === 'anthropic') {
    return { label: 'Anthropic', kind: 'anthropic' };
  }
  return { label: 'Claude Code', kind: 'claude' };
}
