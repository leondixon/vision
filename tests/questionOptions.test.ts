import { describe, expect, test } from 'bun:test';
import {
  clearQuestionCardState,
  extractQuestionOptions,
  extractQuestionOptionsWithRemainder,
  formatQuestionAnswers,
  getQuestionCardState,
  parseFormattedQuestionAnswers,
  saveQuestionCardState,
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

    const summaryMentioningOption = [
      'Replaced the single-line `<input>` for the "Other" option in QuestionOptionsCard.svelte with an auto-resizing `<textarea>` so longer replies wrap and grow vertically instead of overflowing horizontally:',
      '- **Auto-resizing `<textarea>`**: Starts at 1 row and grows up to 160px.',
      '- **Top-aligned badge & wrapping styles**: Keeps the number badge aligned with the first line.',
      '- **Multi-line keyboard navigation**: Enter submits, Shift+Enter inserts a newline.'
    ].join('\n');
    expect(extractQuestionOptions(summaryMentioningOption)).toEqual([]);

    const summaryMentioningSelectAndDirection = [
      'Updated the select dropdown and scroll direction handling:',
      '- Fixed focus outline on the select trigger',
      '- Preserved scroll direction during resize'
    ].join('\n');
    expect(extractQuestionOptions(summaryMentioningSelectAndDirection)).toEqual([]);
  });

  test('still extracts explicit choice prompts without a trailing question mark', () => {
    const md = [
      'Would you like me to implement this? Specifically',
      '1. Deterministic unique robot avatar + color per agent',
      '2. Avatars in the Clank UI'
    ].join('\n');
    const qs = extractQuestionOptions(md);
    expect(qs).toHaveLength(1);
    expect(qs[0].options).toHaveLength(2);

    const optionsHeader = ['Here are your options:', '- Keep current behavior', '- Switch to new layout'].join('\n');
    expect(extractQuestionOptions(optionsHeader)).toHaveLength(1);
  });

  test('strips redundant [1], (1), [A] prefixes from bulleted and standalone option labels', () => {
    const md = [
      'When you say "my team around me can start chatting with me", who do you mean?',
      '- [1] (Recommended) Just my AI personas (PM, engineer, QA, etc.)',
      '- [2] Both my AI personas and real human coworkers',
      '- [3] Primarily real human coworkers',
      '- [4] Other (write your answer)',
      '',
      'Where should git repos, worktrees, and coding sessions actually run?',
      '- [1] (Recommended) Hybrid: VM runs personas & synced state, coding sessions can still run locally on Mac',
      '- [2] Everything on the VM (git repos, worktrees, and coding agents all live in the cloud)',
      '- [3] Flexible per-project (some repos on VM, some on Mac)'
    ].join('\n');

    const { questions, remainingMarkdown } = extractQuestionOptionsWithRemainder(md);
    expect(questions).toHaveLength(2);
    expect(questions[0].options.map((o) => o.label)).toEqual([
      '(Recommended) Just my AI personas (PM, engineer, QA, etc.)',
      'Both my AI personas and real human coworkers',
      'Primarily real human coworkers'
    ]);
    expect(questions[0].options[0].recommended).toBe(true);
    expect(questions[1].options.map((o) => o.label)).toEqual([
      '(Recommended) Hybrid: VM runs personas & synced state, coding sessions can still run locally on Mac',
      'Everything on the VM (git repos, worktrees, and coding agents all live in the cloud)',
      'Flexible per-project (some repos on VM, some on Mac)'
    ]);
    expect(remainingMarkdown).toBe('');
  });

  test('supports standalone bracketed [1] option lists and preserves non-question prose', () => {
    const md = [
      'I checked the cache layer and found two options.',
      '',
      '```ts',
      'const mode = "fast";',
      '```',
      '',
      'Which approach do you prefer?',
      '[1] In-memory LRU cache (Recommended)',
      '[2] SQLite-backed cache'
    ].join('\n');

    const { questions, remainingMarkdown } = extractQuestionOptionsWithRemainder(md);
    expect(questions).toHaveLength(1);
    expect(questions[0].question).toBe('Which approach do you prefer?');
    expect(questions[0].options.map((o) => o.label)).toEqual([
      'In-memory LRU cache (Recommended)',
      'SQLite-backed cache'
    ]);
    expect(remainingMarkdown).toBe(
      [
        'I checked the cache layer and found two options.',
        '',
        '```ts',
        'const mode = "fast";',
        '```'
      ].join('\n')
    );
  });

  test('strips extracted question blocks for nested and trailing-question forms while keeping intro prose', () => {
    const nested = [
      'Before we start, a quick check:',
      '',
      '1. **Single-user vs. Multiplayer?**',
      '   - (1) Single-user (Recommended)',
      '   - (2) Multiplayer'
    ].join('\n');

    const nestedRes = extractQuestionOptionsWithRemainder(nested);
    expect(nestedRes.questions).toHaveLength(1);
    expect(nestedRes.questions[0].options.map((o) => o.label)).toEqual([
      'Single-user (Recommended)',
      'Multiplayer'
    ]);
    expect(nestedRes.remainingMarkdown).toBe('Before we start, a quick check:');

    const trailing = [
      'A. Keep existing API',
      'B. Migrate to v2',
      '',
      'Which approach do you prefer?'
    ].join('\n');

    const trailingRes = extractQuestionOptionsWithRemainder(trailing);
    expect(trailingRes.questions).toHaveLength(1);
    expect(trailingRes.remainingMarkdown).toBe('');

    const indexedBullets = [
      '- [1] (Recommended) Thick colored left accent border on rounded cards',
      '- [2] Colored / tinted full borders on cards',
      '',
      'Which border style did you mean?'
    ].join('\n');

    const indexedRes = extractQuestionOptionsWithRemainder(indexedBullets);
    expect(indexedRes.questions).toHaveLength(1);
    expect(indexedRes.questions[0].question).toBe('Which border style did you mean?');
    expect(indexedRes.questions[0].options).toHaveLength(2);
    expect(indexedRes.remainingMarkdown).toBe('');
  });
});

describe('formatQuestionAnswers', () => {
  test('formats single-question preset and custom Other replies as structured Q&A for the chat', () => {
    const qs = extractQuestionOptions('Pick a mode:\n1. Fast\n2. Thorough');
    const presetReply = formatQuestionAnswers(qs, {
      [qs[0].id]: { kind: 'preset', optionIndex: 0, text: 'Fast' }
    });
    expect(presetReply).toBe('1. Pick a mode\n   Fast');
    expect(parseFormattedQuestionAnswers(presetReply)).toEqual([
      { index: 1, question: 'Pick a mode', answer: 'Fast' }
    ]);

    const otherReply = formatQuestionAnswers(qs, {
      [qs[0].id]: { kind: 'other', text: 'Balanced mode please' }
    });
    expect(otherReply).toBe('1. Pick a mode\n   Balanced mode please');
    expect(parseFormattedQuestionAnswers(otherReply)).toEqual([
      { index: 1, question: 'Pick a mode', answer: 'Balanced mode please' }
    ]);

    const multiLineReply = formatQuestionAnswers(qs, {
      [qs[0].id]: { kind: 'other', text: 'First line\nSecond line' }
    });
    expect(multiLineReply).toBe('1. Pick a mode\n   First line\n   Second line');
    expect(parseFormattedQuestionAnswers(multiLineReply)).toEqual([
      { index: 1, question: 'Pick a mode', answer: 'First line\nSecond line' }
    ]);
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

  test('strips (Recommended) and [1] prefixes from formatted answers and parses Q&A replies cleanly', () => {
    const legacyReply = [
      '1. When you say "my team around me can start chatting with me", who do you mean?',
      '   [1] (Recommended) Just my AI personas (PM, engineer, QA, etc.)',
      '',
      '2. Where should git repos, worktrees, and coding sessions actually run?',
      '   [1] (Recommended) Hybrid: VM runs personas & synced state, coding sessions can still run locally on Mac'
    ].join('\n');

    expect(parseFormattedQuestionAnswers(legacyReply)).toEqual([
      {
        index: 1,
        question: 'When you say "my team around me can start chatting with me", who do you mean?',
        answer: 'Just my AI personas (PM, engineer, QA, etc.)'
      },
      {
        index: 2,
        question: 'Where should git repos, worktrees, and coding sessions actually run?',
        answer:
          'Hybrid: VM runs personas & synced state, coding sessions can still run locally on Mac'
      }
    ]);

    expect(parseFormattedQuestionAnswers('Just a normal user message')).toBeNull();
    expect(parseFormattedQuestionAnswers('1. First item\n2. Second item')).toBeNull();

    const qs = extractQuestionOptions(
      'Pick a mode:\n- (Recommended) Fast\n- Thorough'
    );
    expect(
      formatQuestionAnswers(qs, {
        [qs[0].id]: { kind: 'preset', optionIndex: 0, text: '(Recommended) Fast' }
      })
    ).toBe('1. Pick a mode\n   Fast');
  });
});

describe('question card state persistence', () => {
  test('persists selected answers, drafts, page index, and collapsed state independently per message', () => {
    const key = `test.questionCardState.${Date.now()}`;
    const storeMap = new Map<string, string>();
    const prevLocalStorage = (globalThis as any).localStorage;
    (globalThis as any).localStorage = {
      getItem: (k: string) => storeMap.get(k) ?? null,
      setItem: (k: string, v: string) => storeMap.set(k, v),
      removeItem: (k: string) => storeMap.delete(k)
    };

    try {
      saveQuestionCardState(
        'msg-chat-a',
        {
          currentIndex: 1,
          collapsed: false,
          answers: {
            'q-1': { kind: 'preset', optionIndex: 0, text: 'Fast' },
            'q-2': { kind: 'other', text: 'Custom hybrid' }
          },
          otherDrafts: { 'q-2': 'Custom hybrid' }
        },
        key
      );

      saveQuestionCardState(
        'msg-chat-b',
        {
          currentIndex: 0,
          collapsed: true,
          answers: { 'q-1': { kind: 'preset', optionIndex: 1, text: 'Thorough' } },
          otherDrafts: {}
        },
        key
      );

      expect(getQuestionCardState('msg-chat-a', key)).toEqual({
        currentIndex: 1,
        collapsed: false,
        answers: {
          'q-1': { kind: 'preset', optionIndex: 0, text: 'Fast' },
          'q-2': { kind: 'other', text: 'Custom hybrid' }
        },
        otherDrafts: { 'q-2': 'Custom hybrid' }
      });

      expect(getQuestionCardState('msg-chat-b', key)).toEqual({
        currentIndex: 0,
        collapsed: true,
        answers: { 'q-1': { kind: 'preset', optionIndex: 1, text: 'Thorough' } },
        otherDrafts: {}
      });

      clearQuestionCardState('msg-chat-a', key);
      expect(getQuestionCardState('msg-chat-a', key)).toBeNull();
      expect(getQuestionCardState('msg-chat-b', key)?.collapsed).toBe(true);
    } finally {
      (globalThis as any).localStorage = prevLocalStorage;
    }
  });
});
