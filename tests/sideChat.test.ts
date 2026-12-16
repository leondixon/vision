import { describe, expect, test } from 'bun:test';
import {
  buildQuestionSideChatQuote,
  buildQuoteContextItem,
  buildSideChatOutcomeContextItem,
  buildSideChatSeedContextItem,
  buildSideChatTitle,
  computeSelectionPopoverPosition,
  extractDefaultOutcome,
  formatInlineQuote,
  formatQuotePreview,
  getSideChatDraftKey,
  insertInlineQuote
} from '../src/lib/sideChat';

describe('sideChat helpers', () => {
  test('getSideChatDraftKey namespaces pending side chats away from main chat drafts', () => {
    expect(getSideChatDraftKey('chat-42')).toBe('sidechat:chat-42');
    expect(getSideChatDraftKey('  chat-42  ')).toBe('sidechat:chat-42');
    expect(getSideChatDraftKey(null)).toBe('sidechat:__pending__');
    expect(getSideChatDraftKey('')).toBe('sidechat:__pending__');
  });

  test('formatQuotePreview collapses whitespace and truncates cleanly', () => {
    expect(formatQuotePreview('  hello\n   world  ')).toBe('hello world');
    expect(formatQuotePreview('abcdefghij', 6)).toBe('abcde…');
    expect(formatQuotePreview('   ')).toBe('');
  });

  test('buildSideChatTitle builds a readable title from quoted text', () => {
    expect(buildSideChatTitle('If "team" means your own AI personas')).toBe(
      'Side chat: If "team" means your own AI personas'
    );
    expect(buildSideChatTitle('')).toBe('Side chat');
  });

  test('buildQuoteContextItem creates a quote context item with metadata', () => {
    const item = buildQuoteContextItem('Validate single-user loop first', {
      sourceMessageId: 'msg-42',
      id: 'quote:fixed'
    });
    expect(item.id).toBe('quote:fixed');
    expect(item.kind).toBe('quote');
    expect(item.ref_id).toBe('msg-42');
    expect(item.title).toBe('"Validate single-user loop first"');
    expect(item.subtitle).toBe('Quote');
    expect(item.snippet).toBe('Validate single-user loop first');
    expect(item.metadata).toEqual({
      quoted_text: 'Validate single-user loop first',
      source_message_id: 'msg-42'
    });
  });

  test('buildSideChatOutcomeContextItem includes both original quote and outcome', () => {
    const item = buildSideChatOutcomeContextItem(
      'If "team" means your own AI personas',
      'Start with single-user AI personas on one VM and defer multi-tenancy.',
      { sideChatId: 'chat-side-1' }
    );
    expect(item.id).toBe('side_chat:chat-side-1');
    expect(item.kind).toBe('side_chat');
    expect(item.ref_id).toBe('chat-side-1');
    expect(item.title).toContain('Outcome:');
    expect(item.snippet).toContain('> If "team" means your own AI personas');
    expect(item.snippet).toContain('Side chat outcome:');
    expect(item.snippet).toContain('Start with single-user AI personas on one VM');
    expect(item.metadata).toEqual({
      side_chat_id: 'chat-side-1',
      quoted_text: 'If "team" means your own AI personas',
      outcome: 'Start with single-user AI personas on one VM and defer multi-tenancy.'
    });
  });

  test('buildSideChatSeedContextItem includes parent title, quote, and recent messages', () => {
    const item = buildSideChatSeedContextItem(
      'validate this on a single personal VM',
      'Architecture Planning',
      [
        { role: 'user', content: 'How should we deploy Clankers?' },
        { role: 'assistant', content: 'Start with a single VM before multiplayer.' }
      ]
    );
    expect(item.kind).toBe('custom');
    expect(item.snippet).toContain('Main chat: Architecture Planning');
    expect(item.snippet).toContain('> validate this on a single personal VM');
    expect(item.snippet).toContain('User: How should we deploy Clankers?');
    expect(item.snippet).toContain('Assistant: Start with a single VM before multiplayer.');
  });

  test('extractDefaultOutcome returns the latest non-empty assistant response', () => {
    const outcome = extractDefaultOutcome([
      { role: 'user', content: 'Question 1' },
      { role: 'assistant', content: 'First answer' },
      { role: 'user', content: 'Follow up' },
      { role: 'assistant', content: 'Final decision: use single VM.' }
    ]);
    expect(outcome).toBe('Final decision: use single VM.');
    expect(extractDefaultOutcome([{ role: 'user', content: 'Only user' }])).toBe('');
  });

  test('computeSelectionPopoverPosition places toolbar above when space allows and flips below near top', () => {
    const container = { top: 0, left: 0, right: 800, bottom: 600, width: 800, height: 600 };
    const popover = { width: 176, height: 36 };

    const above = computeSelectionPopoverPosition(
      { top: 200, left: 300, right: 500, bottom: 224, width: 200, height: 24 },
      container,
      popover
    );
    expect(above.placement).toBe('above');
    expect(above.top).toBe(200 - 36 - 8);
    expect(above.left).toBe(400 - 88);

    const below = computeSelectionPopoverPosition(
      { top: 20, left: 10, right: 90, bottom: 44, width: 80, height: 24 },
      container,
      popover
    );
    expect(below.placement).toBe('below');
    expect(below.top).toBe(44 + 8);
    expect(below.left).toBe(8);
  });

  test('buildQuestionSideChatQuote formats question, optional selection, and numbered options', () => {
    const withSelected = buildQuestionSideChatQuote({
      question: 'Who should be able to chat with you?',
      selectedOption: '(Recommended) Just my AI personas',
      options: ['(Recommended) Just my AI personas', 'Both AI personas and human coworkers']
    });
    expect(withSelected).toBe(
      [
        'Question: Who should be able to chat with you?',
        'Selected option: (Recommended) Just my AI personas',
        'Options:',
        '1. (Recommended) Just my AI personas',
        '2. Both AI personas and human coworkers'
      ].join('\n')
    );

    const withoutSelected = buildQuestionSideChatQuote({
      question: 'Pick a mode',
      options: ['Fast', 'Thorough']
    });
    expect(withoutSelected).not.toContain('Selected option:');
    expect(withoutSelected).toContain('1. Fast');
    expect(withoutSelected).toContain('2. Thorough');
  });

  test('buildSideChatSeedContextItem tailors instructions for question refinement', () => {
    const item = buildSideChatSeedContextItem(
      'Question: Pick a mode\nOptions:\n1. Fast\n2. Thorough',
      'Feature Design',
      [],
      { isQuestionRefinement: true }
    );
    expect(item.snippet).toContain('refine an answer to a question');
    expect(item.snippet).toContain('Main chat: Feature Design');
  });
});

describe('inline composer quoting', () => {
  test('formatInlineQuote collapses whitespace, sanitizes curly quotes, and truncates on word boundaries', () => {
    expect(formatInlineQuote('  Validate\n  single-user loop  ')).toBe('“Validate single-user loop”');
    expect(formatInlineQuote('   ')).toBe('');
    expect(formatInlineQuote('Uses “smart” quotes inside')).toBe('“Uses "smart" quotes inside”');

    const longPassage =
      'Option A (Recommended for writing on the same line) — Inline quoted text: inserts "<quoted text>" at the cursor';
    const formatted = formatInlineQuote(longPassage, 60);
    expect(formatted).toBe('“Option A (Recommended for writing on the same line)…”');
    expect(formatted.length).toBeLessThanOrEqual(62); // maxLen + 2 wrapping quotes
  });

  test('insertInlineQuote places quote inline so user can write next to it across multiple lines', () => {
    const first = insertInlineQuote('', 'Validate single-user loop first');
    expect(first).toEqual({
      text: '“Validate single-user loop first” ',
      cursorPos: '“Validate single-user loop first” '.length,
      inserted: true
    });

    // User types a comment next to quote 1, adds a newline, and inserts quote 2
    const afterFirstReply = `${first.text}Yes, let's do this.\n`;
    const second = insertInlineQuote(
      afterFirstReply,
      'Chat A attached context should not carry over into a New Chat',
      afterFirstReply.length,
      afterFirstReply.length
    );
    expect(second.inserted).toBe(true);
    expect(second.text).toBe(
      '“Validate single-user loop first” Yes, let\'s do this.\n“Chat A attached context should not carry over into a New…” '
    );
    expect(second.cursorPos).toBe(second.text.length);
  });

  test('insertInlineQuote handles mid-text spacing before spaces and newlines cleanly', () => {
    // Inserting right after a word before a newline adds leading and trailing space on the same line
    const beforeNewline = insertInlineQuote('Note\nSecond line', 'Key phrase', 4, 4);
    expect(beforeNewline.text).toBe('Note “Key phrase” \nSecond line');
    expect(beforeNewline.cursorPos).toBe('Note “Key phrase” '.length);

    // Inserting before an existing space avoids doubling spaces and moves caret past that space
    const beforeSpace = insertInlineQuote('See  later', 'Key phrase', 4, 4);
    expect(beforeSpace.text).toBe('See “Key phrase” later');
    expect(beforeSpace.cursorPos).toBe('See “Key phrase” '.length);

    // Empty quote is a no-op
    expect(insertInlineQuote('hello', '   ', 2, 2)).toEqual({
      text: 'hello',
      cursorPos: 2,
      inserted: false
    });
  });
});
