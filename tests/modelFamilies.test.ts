import { describe, expect, test } from 'bun:test';
import {
  buildModelFamiliesForAgent,
  formatEffortLabel,
  parseModelEffort,
  resolveEffortForModel,
  resolveModelForEffort
} from '../src/lib/models';
import type { IntegrationsModelsResponse } from '../src/lib/types';

const liveAgyModels: IntegrationsModelsResponse = {
  antigravity: {
    provider: 'antigravity',
    available: true,
    source: 'acp',
    current_model_id: 'gemini-4-neon-high',
    error: null,
    models: [
      { id: 'gemini-4-neon-high', name: 'Gemini 4 Neon (High)', provider: 'antigravity', is_default: true },
      { id: 'gemini-4-neon-xhigh', name: 'Gemini 4 Neon (XHigh)', provider: 'antigravity' },
      { id: 'gemini-4-neon-medium', name: 'Gemini 4 Neon (Medium)', provider: 'antigravity' },
      { id: 'gemini-4-neon-low', name: 'Gemini 4 Neon (Low)', provider: 'antigravity' },
      { id: 'gemini-4-carbon-medium', name: 'Gemini 4 Carbon (Medium)', provider: 'antigravity' },
      { id: 'gemini-4-carbon-high', name: 'Gemini 4 Carbon (High)', provider: 'antigravity' },
      { id: 'gemini-4-carbon-low', name: 'Gemini 4 Carbon (Low)', provider: 'antigravity' },
      { id: 'gemini-4-hydrogen-high', name: 'Gemini 4 Hydrogen (High)', provider: 'antigravity' },
      { id: 'gemini-4-hydrogen-xhigh', name: 'Gemini 4 Hydrogen (XHigh)', provider: 'antigravity' },
      { id: 'gemini-4-hydrogen-medium', name: 'Gemini 4 Hydrogen (Medium)', provider: 'antigravity' },
      { id: 'gemini-4-hydrogen-low', name: 'Gemini 4 Hydrogen (Low)', provider: 'antigravity' },
      { id: 'gemini-pro-orchestrator-neon', name: 'Orchestrator (Neon)', provider: 'antigravity' },
      { id: 'gemini-pro-orchestrator', name: 'Orchestrator (Carbon)', provider: 'antigravity' },
      { id: 'gemini-pro-orchestrator-argon', name: 'Orchestrator (Argon)', provider: 'antigravity' },
      { id: 'claude-opus-5-5-low', name: 'Claude Opus 5.5 (Low)', provider: 'antigravity' },
      { id: 'claude-opus-5-5-medium', name: 'Claude Opus 5.5 (Medium)', provider: 'antigravity' },
      { id: 'claude-opus-5-5-high', name: 'Claude Opus 5.5 (High)', provider: 'antigravity' },
      { id: 'claude-sonnet-5-5-low', name: 'Claude Sonnet 5.5 (Low)', provider: 'antigravity' },
      { id: 'claude-sonnet-5-5-medium', name: 'Claude Sonnet 5.5 (Medium)', provider: 'antigravity' },
      { id: 'claude-sonnet-5-5-high', name: 'Claude Sonnet 5.5 (High)', provider: 'antigravity' }
    ]
  },
  claude_code: {
    provider: 'claude_code',
    available: true,
    source: 'static',
    current_model_id: null,
    error: null,
    models: []
  },
  fetched_at: '2026-12-13T00:00:00Z'
};

describe('model family & supported effort grouping', () => {
  test('deduplicates all effort suffixes including XHigh and populates per-model supportedEfforts', () => {
    const families = buildModelFamiliesForAgent('agy', liveAgyModels, []);
    const labels = families.map((f) => f.label);

    expect(labels).toEqual([
      'Gemini 4 Neon',
      'Gemini 4 Carbon',
      'Gemini 4 Hydrogen',
      'Claude Opus 5.5',
      'Claude Sonnet 5.5'
    ]);

    expect(
      families.some(
        (f) => /orchestrator/i.test(f.label) || /orchestrator/i.test(f.fallbackModelId)
      )
    ).toBe(false);

    const neon = families.find((f) => f.label === 'Gemini 4 Neon')!;
    expect(neon.isDefault).toBe(true);
    expect(neon.supportedEfforts.map((e) => e.id)).toEqual(['low', 'medium', 'high', 'xhigh']);

    const carbon = families.find((f) => f.label === 'Gemini 4 Carbon')!;
    expect(carbon.supportedEfforts.map((e) => e.id)).toEqual(['low', 'medium', 'high']);

    const hydrogen = families.find((f) => f.label === 'Gemini 4 Hydrogen')!;
    expect(hydrogen.supportedEfforts.map((e) => e.id)).toEqual(['low', 'medium', 'high', 'xhigh']);

    const opus = families.find((f) => f.label === 'Claude Opus 5.5')!;
    expect(opus.supportedEfforts.map((e) => e.id)).toEqual(['low', 'medium', 'high']);
  });

  test('clamps unsupported effort to nearest supported effort when switching models', () => {
    const families = buildModelFamiliesForAgent('agy', liveAgyModels, []);
    const carbon = families.find((f) => f.label === 'Gemini 4 Carbon')!;
    expect(resolveModelForEffort(carbon, 'xhigh')).toBe('gemini-4-carbon-high');
    expect(resolveModelForEffort(carbon, 'low')).toBe('gemini-4-carbon-low');
  });

  test('formats all effort levels in full English and parses full-English effort names', () => {
    expect(formatEffortLabel('minimal')).toBe('Minimal');
    expect(formatEffortLabel('low')).toBe('Low');
    expect(formatEffortLabel('medium')).toBe('Medium');
    expect(formatEffortLabel('high')).toBe('High');
    expect(formatEffortLabel('xhigh')).toBe('Extra High');
    expect(formatEffortLabel('max')).toBe('Maximum');

    const families = buildModelFamiliesForAgent('agy', liveAgyModels, []);
    const neon = families.find((f) => f.label === 'Gemini 4 Neon')!;
    expect(neon.supportedEfforts.map((e) => e.label)).toEqual([
      'Low',
      'Medium',
      'High',
      'Extra High'
    ]);

    const resolved = resolveEffortForModel('gemini-4-neon-xhigh', neon, 'medium');
    expect(resolved?.label).toBe('Extra High');

    expect(parseModelEffort('Gemini 4 Neon (Extra High)')).toEqual({
      baseName: 'Gemini 4 Neon',
      effort: 'xhigh'
    });
    expect(parseModelEffort('Claude Opus 5.5 (Maximum)')).toEqual({
      baseName: 'Claude Opus 5.5',
      effort: 'max'
    });
    expect(parseModelEffort('gemini-4-neon-maximum')).toEqual({
      baseName: 'Gemini 4 Neon',
      effort: 'max'
    });
  });
});
