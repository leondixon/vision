import type {
  IntegrationsModelsResponse,
  ProviderModelOption,
  ProviderModelsGroup
} from './types';

export interface ModelSelectGroup {
  label: string;
  models: ProviderModelOption[];
}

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
  providerModels: IntegrationsModelsResponse | null
): ProviderModelsGroup | null {
  return providerModels?.antigravity ?? null;
}

export function formatModelLabel(
  modelId: string | null | undefined,
  providerModels: IntegrationsModelsResponse | null
): string {
  const id = (modelId || '').trim();
  if (!id || id.toLowerCase() === 'neon') return 'Neon';
  if (id.toLowerCase() === 'hydrogen') return 'Hydrogen';
  const agy = providerModels?.antigravity?.models.find((m) => m.id === id);
  if (agy) return agy.name || agy.id;
  const claude = providerModels?.claude_code?.models.find((m) => m.id === id);
  if (claude) return claude.name || claude.id;
  return id;
}
