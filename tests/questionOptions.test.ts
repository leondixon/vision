import { describe, expect, test } from 'bun:test';
import {
  extractQuestionOptions,
  formatQuestionAnswers,
  type QuestionAnswer
} from '../src/lib/questionOptions';

describe('extractQuestionOptions', () => {
  test('extracts a single question with numbered options and detects Recommended', () => {
    const md = [
      'Ready to lock in the AOE-1 Spec and start building?',
      '',
      '1. **(Recommended)** Approve AOE-1 Spec + accept all 4 recommended Initiative defaults',
      '2. Approve AOE-1 Spec, but let me customize the 4 technical defaults below first',
      '3. Other (write your answer)'
    ].join('\n');

    const questions = extractQuestionOptions(md);
    expect(questions).toHaveLength(1);
    expect(questions[0].question).toBe('Ready to lock in the AOE-1 Spec and start building?');
    expect(questions[0].options).toHaveLength(2);
    expect(questions[0].options[0].recommended).toBe(true);
    expect(questions[0].options[0].label).toContain('Approve AOE-1 Spec');
    expect(questions[0].options[1].recommended).toBe(false);
  });

  test('extracts multiple questions from numbered questions with nested sub-options', () => {
    const md = [
      'Before we start, a few quick decisions:',
      '',
      '1. **Single-user vs. Multiplayer?**',
      '   - Single-user + AI personas (Recommended)',
      '   - Full multiplayer with auth',
      '',
      '2. **Where should execution run?**',
      '   - Cloud VM only',
      '   - Hybrid Cloud Brain + Local Mac',
      '',
      '3. **Notification style?**',
      '   - Concise proposals with action buttons',
      '   - Full chat updates'
    ].join('\n');

    const questions = extractQuestionOptions(md);
    expect(questions).toHaveLength(3);
    expect(questions[0].question).toBe('Single-user vs. Multiplayer?');
    expect(questions[0].options.map((o) => o.label)).toEqual([
      'Single-user + AI personas (Recommended)',
      'Full multiplayer with auth'
    ]);
    expect(questions[0].options[0].recommended).toBe(true);
    expect(questions[1].question).toBe('Where should execution run?');
    expect(questions[2].question).toBe('Notification style?');
  });

  test('extracts multiple questions from headings followed by bullet options', () => {
    const md = [
      '### 1. Which database should we use?',
      '- SQLite (Recommended)',
      '- PostgreSQL',
      '',
      '### 2. Include dark mode?',
      '- Yes, dark + light',
      '- Dark only'
    ].join('\n');

    const questions = extractQuestionOptions(md);
    expect(questions).toHaveLength(2);
    expect(questions[0].question).toBe('Which database should we use?');
    expect(questions[1].question).toBe('Include dark mode?');
  });

  test('extracts trailing question immediately after a numbered or lettered list', () => {
    const md = [
      'A. Keep the existing API shape',
      'B. Migrate to the new v2 endpoint',
      '',
      'Which approach do you prefer?'
    ].join('\n');

    const questions = extractQuestionOptions(md);
    expect(questions).toHaveLength(1);
    expect(questions[0].question).toBe('Which approach do you prefer?');
    expect(questions[0].options.map((o) => o.label)).toEqual([
      'Keep the existing API shape',
      'Migrate to the new v2 endpoint'
    ]);
  });

  test('does not trigger on regular summary lists or fenced code blocks', () => {
    const summary = [
      'I made the following changes:',
      '1. Fixed ordered list numbering in markdown.ts',
      '2. Added unit tests',
      '3. Verified all tests pass'
    ].join('\n');
    expect(extractQuestionOptions(summary)).toEqual([]);

    const codeOnly = [
      '```markdown',
      'Which option do you prefer?',
      '1. Option A',
      '2. Option B',
      '```'
    ].join('\n');
    expect(extractQuestionOptions(codeOnly)).toEqual([]);
  });
});

describe('formatQuestionAnswers', () => {
  test('formats single-question preset and custom Other replies directly', () => {
    const qs = extractQuestionOptions('Pick a mode:\n1. Fast\n2. Thorough');
    expect(
      formatQuestionAnswers(qs, {
        [qs[0].id]: { kind: 'preset', optionIndex: 0, text: 'Fast' }
      })
    ).toBe('Fast');

    expect(
      formatQuestionAnswers(qs, {
        [qs[0].id]: { kind: 'other', text: 'Balanced mode please' }
      })
    ).toBe('Balanced mode please');
  });

  test('formats multi-question answers and omits skipped questions', () => {
    const qs = extractQuestionOptions(
      '### 1. First question?\n- Alpha\n- Beta\n\n### 2. Second question?\n- One\n- Two\n\n### 3. Third question?\n- X\n- Y'
    );
    const answers: Record<string, QuestionAnswer> = {
      [qs[0].id]: { kind: 'preset', optionIndex: 0, text: 'Alpha' },
      [qs[2].id]: { kind: 'other', text: 'Custom Z' }
    };
    expect(formatQuestionAnswers(qs, answers)).toBe(
      '1. First question?\n   Alpha\n\n2. Third question?\n   Custom Z'
    );
  });
});
