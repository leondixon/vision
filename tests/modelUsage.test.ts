import { describe, expect, test } from 'bun:test';
import {
  findUsageGroupForModel,
  formatBucketWindowLabel,
  formatCompactResetCountdown,
  formatGroupDisplayName,
  formatRelativeUpdated,
  formatResetCountdown,
  isClaudeQuotaGroup,
  resolveModelUsage
} from '../src/lib/usage';
import type {
  AntigravityQuotaBucket,
  AntigravityUsageResponse,
  IntegrationsModelsResponse
} from '../src/lib/types';

const providerModels: IntegrationsModelsResponse = {
  antigravity: {
    provider: 'antigravity',
    available: true,
    source: 'acp',
    current_model_id: 'gemini-4-neon-high',
    error: null,
    models: [
      { id: 'gemini-4-neon-high', name: 'Gemini 4 Neon (High)', provider: 'antigravity', is_default: true },
      { id: 'gemini-4-neon-xhigh', name: 'Gemini 4 Neon (XHigh)', provider: 'antigravity' },
      { id: 'claude-opus-5-5-high', name: 'Claude Opus 5.5 (High)', provider: 'antigravity' },
      { id: 'claude-sonnet-5-5-medium', name: 'Claude Sonnet 5.5 (Medium)', provider: 'antigravity' }
    ]
  },
  claude_code: {
    provider: 'claude_code',
    available: true,
    source: 'static',
    current_model_id: 'sonnet',
    error: null,
    models: []
  },
  fetched_at: '2026-12-13T13:55:00Z'
};

const sampleUsage: AntigravityUsageResponse = {
  available: true,
  description: 'Within each group, models share a weekly limit and a 5-hour limit.',
  fetched_at: '2026-12-13T13:55:00Z',
  error: null,
  groups: [
    {
      name: 'Gemini Models',
      description: 'Models within this group: Gemini 4 Neon, Gemini 4 Carbon, Gemini 4 Hydrogen',
      buckets: [
        {
          id: 'gemini-5h',
          name: 'Five Hour Limit Remaining',
          window: '5h',
          remaining_fraction: 0.8923,
          remaining_pct: 89.23,
          used_pct: 10.77,
          reset_time: '2026-12-13T16:10:23Z',
          description: 'You have used some of your 5-hour limit.'
        },
        {
          id: 'gemini-weekly',
          name: 'Weekly Limit Remaining',
          window: 'weekly',
          remaining_fraction: 0.7882,
          remaining_pct: 78.82,
          used_pct: 21.18,
          reset_time: '2026-12-15T11:15:28Z',
          description: 'You have used some of your weekly limit.'
        }
      ]
    },
    {
      name: 'Claude and GPT models',
      description: 'Models within this group: Claude Opus 5.5, Claude Sonnet 5.5',
      buckets: [
        {
          id: '3p-weekly',
          name: 'Weekly Limit Remaining',
          window: 'weekly',
          remaining_fraction: 1,
          remaining_pct: 100,
          used_pct: 0,
          reset_time: null,
          description: null
        },
        {
          id: '3p-5h',
          name: 'Five Hour Limit Remaining',
          window: '5h',
          remaining_fraction: 1,
          remaining_pct: 100,
          used_pct: 0,
          reset_time: null,
          description: null
        }
      ]
    }
  ]
};

describe('model-aware usage resolution', () => {
  test('matches Gemini models and Claude/GPT models to their respective quota groups', () => {
    const geminiGroup = findUsageGroupForModel('gemini-4-neon-xhigh', providerModels, sampleUsage.groups);
    expect(geminiGroup?.name).toBe('Gemini Models');

    const neonAliasGroup = findUsageGroupForModel('neon', providerModels, sampleUsage.groups);
    expect(neonAliasGroup?.name).toBe('Gemini Models');

    const claudeOpusGroup = findUsageGroupForModel('claude-opus-5-5-high', providerModels, sampleUsage.groups);
    expect(claudeOpusGroup?.name).toBe('Claude and GPT models');

    const claudeSonnetGroup = findUsageGroupForModel('claude-sonnet-5-5-medium', providerModels, sampleUsage.groups);
    expect(claudeSonnetGroup?.name).toBe('Claude and GPT models');
  });

  test('orders Weekly as outer ring and 5-hour as inner ring and reports accurate used percentages', () => {
    const resolved = resolveModelUsage({
      agentId: 'agy',
      modelId: 'gemini-4-neon-xhigh',
      providerModels,
      usage: sampleUsage
    });

    expect(resolved.supported).toBe(true);
    expect(resolved.available).toBe(true);
    expect(resolved.activeGroup?.name).toBe('Gemini Models');
    expect(resolved.otherGroups.map((g) => g.name)).toEqual(['Claude and GPT models']);
    expect(resolved.orderedBuckets.map((b) => b.window)).toEqual(['weekly', '5h']);
    expect(resolved.primaryRingPct).toBe(21);
    expect(resolved.secondaryRingPct).toBe(11);
    expect(resolved.summaryText).toContain('Gemini');
    expect(resolved.summaryText).not.toContain('Gemini Models');
    expect(resolved.summaryText).toContain('Weekly: 21% used');
    expect(resolved.summaryText).toContain('5-hour: 11% used');
  });

  test('reports exact 0% used when a model group has 100% remaining (no fake fallback)', () => {
    const resolved = resolveModelUsage({
      agentId: 'agy',
      modelId: 'claude-opus-5-5-high',
      providerModels,
      usage: sampleUsage
    });

    expect(resolved.activeGroup?.name).toBe('Claude and GPT models');
    expect(resolved.primaryRingPct).toBe(0);
    expect(resolved.secondaryRingPct).toBe(0);
    expect(resolved.summaryText).toContain('Claude');
    expect(resolved.summaryText).not.toContain('GPT');
    expect(resolved.summaryText).toContain('Weekly: 0% used');
    expect(resolved.summaryText).toContain('5-hour: 0% used');
  });

  test('handles single-bucket groups with no secondary ring', () => {
    const singleBucketUsage: AntigravityUsageResponse = {
      ...sampleUsage,
      groups: [
        {
          name: 'Gemini Models',
          description: 'Models within this group: Gemini 4 Neon',
          buckets: [sampleUsage.groups[0].buckets[1]]
        }
      ]
    };

    const resolved = resolveModelUsage({
      agentId: 'agy',
      modelId: 'gemini-4-neon-high',
      providerModels,
      usage: singleBucketUsage
    });

    expect(resolved.available).toBe(true);
    expect(resolved.primaryRingPct).toBe(21);
    expect(resolved.secondaryRingPct).toBeNull();
  });

  test('combines Antigravity Gemini and Other models under Gemini and sources Claude from Claude ACP', () => {
    const sampleClaudeUsage: AntigravityUsageResponse = {
      available: true,
      description: 'Claude Code subscription limits',
      fetched_at: '2026-12-13T13:56:00Z',
      error: null,
      groups: [
        {
          name: 'Claude',
          description: 'Claude Code subscription',
          buckets: [
            {
              id: 'claude-5h',
              name: '5-hour limit',
              window: '5h',
              remaining_fraction: 0.88,
              remaining_pct: 88,
              used_pct: 12,
              reset_time: '2026-12-13T18:00:00Z',
              description: null
            },
            {
              id: 'claude-weekly',
              name: 'Weekly limit',
              window: 'weekly',
              remaining_fraction: 0.75,
              remaining_pct: 75,
              used_pct: 25,
              reset_time: '2026-12-18T08:00:00Z',
              description: null
            }
          ]
        }
      ]
    };

    // Active agent is Antigravity (Gemini): Gemini section combines Gemini + Other models; Claude section uses Claude ACP
    const agyResolved = resolveModelUsage({
      agentId: 'agy',
      modelId: 'gemini-4-neon-xhigh',
      providerModels,
      usage: sampleUsage,
      claudeUsage: sampleClaudeUsage,
      claudeDetected: true,
      antigravityDetected: true
    });
    expect(agyResolved.sections.map((s) => s.name)).toEqual(['Gemini', 'Claude']);
    expect(agyResolved.sections[0].subgroups).toHaveLength(2);
    expect(agyResolved.sections[0].subgroups[0].label).toBeNull();
    expect(agyResolved.sections[0].subgroups[0].buckets.map((b) => b.id)).toEqual([
      'gemini-weekly',
      'gemini-5h'
    ]);
    expect(agyResolved.sections[0].subgroups[1].label).toBe('Other models');
    expect(agyResolved.sections[0].subgroups[1].buckets.map((b) => b.id)).toEqual([
      '3p-weekly',
      '3p-5h'
    ]);
    expect(agyResolved.sections[1].subgroups[0].buckets.map((b) => b.id)).toEqual([
      'claude-weekly',
      'claude-5h'
    ]);
    expect(agyResolved.sections[1].subgroups[0].buckets.map((b) => b.used_pct)).toEqual([25, 12]);

    // Active agent is Claude ACP: Claude section is primary and ring reflects Claude ACP usage (not Antigravity 3p)
    const claudeResolved = resolveModelUsage({
      agentId: 'claude',
      modelId: 'opus-high',
      providerModels,
      usage: sampleUsage,
      claudeUsage: sampleClaudeUsage,
      claudeDetected: true,
      antigravityDetected: true
    });
    expect(claudeResolved.supported).toBe(true);
    expect(claudeResolved.available).toBe(true);
    expect(claudeResolved.sections.map((s) => s.name)).toEqual(['Claude', 'Gemini']);
    expect(claudeResolved.primaryRingPct).toBe(25);
    expect(claudeResolved.secondaryRingPct).toBe(12);
    expect(claudeResolved.summaryText).toContain('Claude');
    expect(claudeResolved.summaryText).toContain('Weekly: 25% used');
    expect(claudeResolved.summaryText).toContain('5-hour: 12% used');

    // Without Claude ACP usage yet, Claude section does NOT fall back to Antigravity 3p quota
    const claudePending = resolveModelUsage({
      agentId: 'claude',
      modelId: 'sonnet-medium',
      providerModels,
      usage: sampleUsage,
      claudeUsage: null,
      claudeDetected: true,
      antigravityDetected: true
    });
    expect(claudePending.supported).toBe(true);
    expect(claudePending.available).toBe(false);
    expect(claudePending.sections[0].name).toBe('Claude');
    expect(claudePending.sections[0].subgroups).toEqual([]);
    expect(claudePending.sections[0].emptyMessage).toContain('Claude');

    // Non-Antigravity/non-Claude agents remain unsupported
    const mockResolved = resolveModelUsage({
      agentId: 'mock',
      modelId: 'mock-default',
      providerModels,
      usage: sampleUsage
    });
    expect(mockResolved.supported).toBe(false);
    expect(mockResolved.available).toBe(false);
  });

  test('formats bucket window labels, reset countdowns, and relative updated timestamps', () => {
    const weekly: AntigravityQuotaBucket = sampleUsage.groups[0].buckets[1];
    const fiveH: AntigravityQuotaBucket = sampleUsage.groups[0].buckets[0];
    const custom: AntigravityQuotaBucket = {
      id: 'daily-quota',
      name: 'Daily Limit Remaining',
      window: 'daily',
      remaining_fraction: 0.5,
      remaining_pct: 50,
      used_pct: 50,
      reset_time: null,
      description: null
    };

    expect(formatBucketWindowLabel(weekly)).toBe('Weekly limit');
    expect(formatBucketWindowLabel(fiveH)).toBe('5-hour limit');
    expect(formatBucketWindowLabel(custom)).toBe('Daily Limit');

    const nowMs = Date.parse('2026-12-13T13:55:00Z');
    expect(formatResetCountdown('2026-12-15T11:15:28Z', nowMs)).toBe('Resets in 1d 21h');
    expect(formatResetCountdown('2026-12-13T16:10:23Z', nowMs)).toBe('Resets in 2h 15m');
    expect(formatResetCountdown('2026-12-13T14:25:00Z', nowMs)).toBe('Resets in 30m');
    expect(formatResetCountdown('2026-12-13T13:55:30Z', nowMs)).toBe('Resets in <1m');
    expect(formatResetCountdown('2026-12-13T13:00:00Z', nowMs)).toBe('Resets soon');
    expect(formatResetCountdown(null, nowMs)).toBeNull();

    expect(formatRelativeUpdated('2026-12-13T13:54:30Z', nowMs)).toBe('Updated just now');
    expect(formatRelativeUpdated('2026-12-13T13:50:00Z', nowMs)).toBe('Updated 5m ago');
    expect(formatRelativeUpdated('2026-12-13T11:55:00Z', nowMs)).toBe('Updated 2h ago');

    expect(formatCompactResetCountdown('2026-12-15T11:15:28Z', nowMs)).toBe('1d 21h');
    expect(formatCompactResetCountdown('2026-12-13T16:10:23Z', nowMs)).toBe('2h 15m');
    expect(formatCompactResetCountdown('2026-12-13T13:00:00Z', nowMs)).toBe('soon');
  });

  test('normalizes quota group display names and identifies Claude groups', () => {
    expect(formatGroupDisplayName(sampleUsage.groups[0])).toBe('Gemini');
    expect(formatGroupDisplayName(sampleUsage.groups[1])).toBe('Claude');
    expect(isClaudeQuotaGroup(sampleUsage.groups[0])).toBe(false);
    expect(isClaudeQuotaGroup(sampleUsage.groups[1])).toBe(true);
  });
});
