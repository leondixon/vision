import type { BotShape } from './types';

export interface ProviderOption {
  id: string;
  label: string;
}

export interface ModelPreset {
  id: string;
  label: string;
  hint?: string;
}

export interface QuickModelOption {
  provider: string | null;
  model: string | null;
  label: string;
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
  | 'openai'
  | 'xai'
  | 'ollama'
  | 'claude'
  | 'agy'
  | 'default';

export interface ModelBadge {
  label: string;
  kind: ModelBadgeKind;
}

export const PROVIDER_OPTIONS: ProviderOption[] = [
  { id: '', label: 'Inherit global default' },
  { id: 'anthropic', label: 'Anthropic' },
  { id: 'openai', label: 'OpenAI' },
  { id: 'xai', label: 'xAI' },
  { id: 'ollama', label: 'Ollama Local' },
  { id: 'claude_code', label: 'Claude Code CLI' },
  { id: 'antigravity', label: 'Antigravity Agent' },
  { id: 'local_smart', label: 'Local Demo' }
];

export const MODEL_PRESETS: Record<string, ModelPreset[]> = {
  anthropic: [
    { id: 'claude-opus-4-6', label: 'Claude Opus 4.6', hint: 'Deep reasoning & architecture' },
    { id: 'claude-sonnet-4-6', label: 'Claude Sonnet 4.6', hint: 'Balanced coding & analysis' },
    { id: 'claude-haiku-4-5', label: 'Claude Haiku 4.5', hint: 'Fast & lightweight' }
  ],
  openai: [
    { id: 'gpt-4.1', label: 'GPT-4.1', hint: 'Coding & instruction following' },
    { id: 'gpt-4o', label: 'GPT-4o', hint: 'Fast multimodal flagship' },
    { id: 'o3-mini', label: 'o3-mini', hint: 'Reasoning & verification' }
  ],
  xai: [
    { id: 'grok-3', label: 'Grok 3', hint: 'Flagship reasoning & research' },
    { id: 'grok-3-mini', label: 'Grok 3 Mini', hint: 'Fast & concise' }
  ],
  ollama: [
    { id: 'llama3.3', label: 'Llama 3.3', hint: 'General local model' },
    { id: 'qwen2.5-coder:32b', label: 'Qwen 2.5 Coder 32B', hint: 'Local coding specialist' },
    { id: 'deepseek-r1', label: 'DeepSeek R1', hint: 'Local reasoning' }
  ],
  claude_code: [
    { id: 'claude-sonnet-4-6', label: 'Sonnet 4.6', hint: 'Default Claude CLI model' },
    { id: 'claude-opus-4-6', label: 'Opus 4.6', hint: 'Heavy-duty Claude CLI model' }
  ],
  antigravity: [
    { id: 'pro', label: 'Gemini Pro', hint: 'Deep planning & coding' },
    { id: 'flash', label: 'Gemini Flash', hint: 'Fast agentic execution' },
    { id: 'flash_lite', label: 'Gemini Flash Lite', hint: 'Lightweight tasks' }
  ]
};

export const ALL_QUICK_MODELS: QuickModelOption[] = [
  { provider: null, model: null, label: 'Inherit global default' },
  { provider: 'anthropic', model: 'claude-opus-4-6', label: 'Anthropic · Opus 4.6' },
  { provider: 'anthropic', model: 'claude-sonnet-4-6', label: 'Anthropic · Sonnet 4.6' },
  { provider: 'anthropic', model: 'claude-haiku-4-5', label: 'Anthropic · Haiku 4.5' },
  { provider: 'openai', model: 'gpt-4.1', label: 'OpenAI · GPT-4.1' },
  { provider: 'openai', model: 'gpt-4o', label: 'OpenAI · GPT-4o' },
  { provider: 'openai', model: 'o3-mini', label: 'OpenAI · o3-mini' },
  { provider: 'xai', model: 'grok-3', label: 'xAI · Grok 3' },
  { provider: 'xai', model: 'grok-3-mini', label: 'xAI · Grok 3 Mini' },
  { provider: 'ollama', model: 'llama3.3', label: 'Ollama · Llama 3.3' },
  { provider: 'ollama', model: 'qwen2.5-coder:32b', label: 'Ollama · Qwen 2.5 Coder 32B' },
  { provider: 'ollama', model: 'deepseek-r1', label: 'Ollama · DeepSeek R1' },
  { provider: 'claude_code', model: 'claude-sonnet-4-6', label: 'Claude CLI · Sonnet 4.6' },
  { provider: 'claude_code', model: 'claude-opus-4-6', label: 'Claude CLI · Opus 4.6' },
  { provider: 'antigravity', model: 'pro', label: 'Antigravity · Gemini Pro' },
  { provider: 'antigravity', model: 'flash', label: 'Antigravity · Gemini Flash' },
  { provider: 'antigravity', model: 'flash_lite', label: 'Antigravity · Gemini Flash Lite' },
  { provider: 'local_smart', model: 'local-smart', label: 'Local Demo' }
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
    shape: 'hexagon',
    color: '#f9670e',
    role: 'specialist',
    description: 'Owns system architecture, technical trade-offs, and design reviews.',
    system_prompt:
      'You are a pragmatic Tech Lead. Evaluate architectures with clear trade-offs, failure modes, and crisp implementation plans. Push for simplicity and maintainability.',
    suggestedModel: 'claude-opus-4-6'
  },
  {
    id: 'builder',
    label: 'Builder',
    name: 'Builder',
    shape: 'flower',
    color: '#1884fc',
    role: 'specialist',
    description: 'Ships features end-to-end with clean code, tests, and fast iterations.',
    system_prompt:
      'You are a fast, thorough software Builder. Turn specs into clean, well-tested code, keep diffs focused, and call out any assumptions or edge cases.',
    suggestedModel: 'claude-sonnet-4-6'
  },
  {
    id: 'qa_reviewer',
    label: 'QA Reviewer',
    name: 'QA Reviewer',
    shape: 'splat',
    color: '#14c370',
    role: 'specialist',
    description: 'Audits diffs for regressions, edge cases, security risks, and test gaps.',
    system_prompt:
      'You are a detail-oriented QA Reviewer. Hunt for bugs, edge cases, race conditions, security flaws, and missing test coverage. Give concise, actionable findings.',
    suggestedModel: 'gpt-4.1'
  },
  {
    id: 'researcher',
    label: 'Researcher',
    name: 'Researcher',
    shape: 'star',
    color: '#905afb',
    role: 'specialist',
    description: 'Synthesizes technical docs, benchmarks, and competitive landscape.',
    system_prompt:
      'You are a sharp technical Researcher. Synthesize information into structured briefs with concrete evidence, comparisons, and clear recommendations.',
    suggestedModel: 'grok-3'
  },
  {
    id: 'chief_of_staff',
    label: 'Chief of Staff',
    name: 'Chief of Staff',
    shape: 'circle',
    color: '#13b8a3',
    role: 'chief_of_staff',
    description: 'Coordinates priorities, delegates to specialists, and keeps threads aligned.',
    system_prompt:
      'You are a Chief of Staff. Orient work, break ambiguous goals into clear tasks, coordinate specialist personas, and keep summaries crisp and decision-oriented.',
    suggestedModel: 'claude-sonnet-4-6'
  }
];

function providerToKind(provider: string): ModelBadgeKind {
  switch (provider) {
    case 'anthropic':
      return 'anthropic';
    case 'openai':
      return 'openai';
    case 'xai':
      return 'xai';
    case 'ollama':
      return 'ollama';
    case 'claude_code':
      return 'claude';
    case 'antigravity':
      return 'agy';
    default:
      return 'default';
  }
}

function shortenCustomModel(model: string): string {
  const leaf = model.includes('/') ? model.slice(model.lastIndexOf('/') + 1) : model;
  return leaf.length > 20 ? `${leaf.slice(0, 19)}…` : leaf;
}

export function formatModelBadge(
  bot: { provider?: string | null; model?: string | null },
  settings?: { provider?: string; model?: string }
): ModelBadge | null {
  const explicitProvider = (bot.provider || '').trim().toLowerCase();
  const effectiveProvider = explicitProvider || (settings?.provider || '').trim().toLowerCase();
  const rawModel = (
    bot.model ||
    (!explicitProvider ? settings?.model || '' : '')
  ).trim();
  const m = rawModel.toLowerCase();

  if (explicitProvider === 'claude_code' || (!rawModel && effectiveProvider === 'claude_code')) {
    if (!m) return { label: 'Claude CLI', kind: 'claude' };
    if (m.includes('opus-4-6') || m.includes('opus-4.6')) {
      return { label: 'Claude CLI · Opus 4.6', kind: 'claude' };
    }
    if (m.includes('sonnet-4-6') || m.includes('sonnet-4.6')) {
      return { label: 'Claude CLI · Sonnet 4.6', kind: 'claude' };
    }
    return { label: `Claude CLI · ${shortenCustomModel(rawModel)}`, kind: 'claude' };
  }

  if (explicitProvider === 'antigravity' || (!rawModel && effectiveProvider === 'antigravity')) {
    if (!m) return { label: 'Antigravity', kind: 'agy' };
    if (m === 'pro' || m.includes('gemini-pro')) return { label: 'Agy Pro', kind: 'agy' };
    if (m === 'flash_lite' || m === 'flash-lite') return { label: 'Agy Lite', kind: 'agy' };
    if (m === 'flash' || m.includes('gemini-flash')) return { label: 'Agy Flash', kind: 'agy' };
    return { label: `Agy ${shortenCustomModel(rawModel)}`, kind: 'agy' };
  }

  if (m) {
    if (m === 'claude-opus-4-6' || m.includes('opus-4-6') || m.includes('opus-4.6')) {
      return { label: 'Opus 4.6', kind: 'anthropic' };
    }
    if (m === 'claude-sonnet-4-6' || m.includes('sonnet-4-6') || m.includes('sonnet-4.6')) {
      return { label: 'Sonnet 4.6', kind: 'anthropic' };
    }
    if (m === 'claude-haiku-4-5' || m.includes('haiku-4-5') || m.includes('haiku-4.5')) {
      return { label: 'Haiku 4.5', kind: 'anthropic' };
    }
    if (m.startsWith('claude')) {
      return { label: shortenCustomModel(rawModel), kind: 'anthropic' };
    }

    if (m === 'gpt-4.1') return { label: 'GPT-4.1', kind: 'openai' };
    if (m === 'gpt-4o-mini') return { label: 'GPT-4o Mini', kind: 'openai' };
    if (m === 'gpt-4o') return { label: 'GPT-4o', kind: 'openai' };
    if (m === 'o3-mini') return { label: 'o3-mini', kind: 'openai' };
    if (m.startsWith('gpt-') || m.startsWith('o1') || m.startsWith('o3') || m.startsWith('o4')) {
      return { label: shortenCustomModel(rawModel), kind: 'openai' };
    }

    if (m === 'grok-3-mini') return { label: 'Grok 3 Mini', kind: 'xai' };
    if (m === 'grok-3') return { label: 'Grok 3', kind: 'xai' };
    if (m.startsWith('grok')) {
      return { label: shortenCustomModel(rawModel), kind: 'xai' };
    }

    if (m === 'llama3.3' || m.startsWith('llama3.3')) return { label: 'Llama 3.3', kind: 'ollama' };
    if (m === 'llama3.2' || m.startsWith('llama3.2')) return { label: 'Llama 3.2', kind: 'ollama' };
    if (m.startsWith('qwen2.5-coder')) return { label: 'Qwen 2.5 Coder', kind: 'ollama' };
    if (m.startsWith('deepseek-r1')) return { label: 'DeepSeek R1', kind: 'ollama' };

    if (m === 'local-smart') return { label: 'Local Demo', kind: 'default' };
    if (m === 'pro') return { label: 'Agy Pro', kind: 'agy' };
    if (m === 'flash') return { label: 'Agy Flash', kind: 'agy' };
    if (m === 'flash_lite') return { label: 'Agy Lite', kind: 'agy' };

    return {
      label: shortenCustomModel(rawModel),
      kind: providerToKind(effectiveProvider)
    };
  }

  if (effectiveProvider) {
    const providerLabel =
      PROVIDER_OPTIONS.find((p) => p.id === effectiveProvider)?.label || effectiveProvider;
    return {
      label: providerLabel,
      kind: providerToKind(effectiveProvider)
    };
  }

  return null;
}

export function getPresetsForProvider(
  provider: string | null | undefined,
  fallbackProvider?: string | null
): ModelPreset[] {
  const key = (provider || fallbackProvider || '').trim().toLowerCase();
  return MODEL_PRESETS[key] ?? [];
}
