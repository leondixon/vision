import { describe, expect, test } from 'bun:test';
import {
  buildDocCommentsContextItem,
  buildDocRefinementPrompt,
  extractDocCommentIds,
  extractMessageMarkdownPaths,
  groupCommentsByBlock,
  isInternalAgentMarkdownPath,
  isMarkdownPath,
  matchCommentToBlock,
  splitMarkdownIntoBlocks,
  upsertDocRefinementPrompt
} from '../src/lib/docComments';
import { extractMarkdownHeadings } from '../src/lib/markdown';
import type { ChatMessage, DocComment } from '../src/lib/types';

const DOC = [
  '# Spec Audit', // 1
  '', // 2
  'Intro paragraph line one.', // 3
  'Intro paragraph line two.', // 4
  '', // 5
  '## Architecture', // 6
  '', // 7
  '- item one', // 8
  '- item two', // 9
  '', // 10
  '```ts', // 11
  '# not a heading', // 12
  'const a = 1;', // 13
  '```', // 14
  '', // 15
  '> quoted text', // 16
  '', // 17
  '| a | b |', // 18
  '| --- | --- |', // 19
  '| 1 | 2 |', // 20
  '', // 21
  '---', // 22
  '', // 23
  '## Architecture', // 24
  '', // 25
  'Second architecture section.' // 26
].join('\n');

function comment(overrides: Partial<DocComment> = {}): DocComment {
  return {
    id: 'c1',
    chat_id: 'chat',
    file_path: 'docs/spec-audit.md',
    quote: '',
    heading: null,
    block_index: null,
    line_start: null,
    line_end: null,
    body: 'Please clarify',
    status: 'open',
    sent_message_id: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...overrides
  };
}

function message(overrides: Partial<ChatMessage> = {}): ChatMessage {
  return {
    id: 'm1',
    chat_id: 'chat',
    role: 'assistant',
    content: '',
    model: null,
    attachments: [],
    thoughts: [],
    tool_calls: [],
    context_items: [],
    created_at: '2026-01-01T00:00:00Z',
    ...overrides
  };
}

describe('splitMarkdownIntoBlocks', () => {
  const blocks = splitMarkdownIntoBlocks(DOC);

  test('given a mixed document, when split, then kinds and 1-based line ranges are exact', () => {
    expect(blocks.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['heading', 1, 1],
      ['paragraph', 3, 4],
      ['heading', 6, 6],
      ['list', 8, 9],
      ['code', 11, 14],
      ['blockquote', 16, 16],
      ['table', 18, 20],
      ['hr', 22, 22],
      ['heading', 24, 24],
      ['paragraph', 26, 26]
    ]);
    expect(blocks.map((b) => b.blockIndex)).toEqual(blocks.map((_, i) => i));
  });

  test('given fenced code containing #, when split, then it is not treated as a heading', () => {
    expect(blocks.filter((b) => b.kind === 'heading')).toHaveLength(3);
    expect(blocks[4].raw).toContain('# not a heading');
  });

  test('given nested headings, when split, then blocks track the nearest heading', () => {
    expect(blocks[0].heading).toBe('Spec Audit');
    expect(blocks[1].heading).toBe('Spec Audit');
    expect(blocks[3].heading).toBe('Architecture');
    expect(blocks[9].heading).toBe('Architecture');
  });

  test('given duplicate headings, when split, then ids match extractMarkdownHeadings', () => {
    const ids = blocks.filter((b) => b.kind === 'heading').map((b) => b.headingId);
    expect(ids).toEqual(extractMarkdownHeadings(DOC).map((h) => h.id));
    expect(ids).toEqual(['spec-audit', 'architecture', 'architecture-2']);
    expect(blocks[8].html).toContain('id="architecture-2"');
  });

  test('given a block, when split, then raw is the source lines and html is rendered', () => {
    expect(blocks[1].raw).toBe('Intro paragraph line one.\nIntro paragraph line two.');
    expect(blocks[3].html).toContain('<ul>');
    expect(blocks[6].html).toContain('<table>');
  });

  test('given empty content or CRLF, when split, then handles both', () => {
    expect(splitMarkdownIntoBlocks('')).toEqual([]);
    const crlf = splitMarkdownIntoBlocks('# T\r\n\r\ntext\r\n');
    expect(crlf.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['heading', 1, 1],
      ['paragraph', 3, 3]
    ]);
  });

  test('given an unclosed fence, when split, then code runs to end of file', () => {
    const open = splitMarkdownIntoBlocks('text\n\n```\ncode\nmore');
    expect(open[1]).toMatchObject({ kind: 'code', lineStart: 3, lineEnd: 5 });
  });

  test('given a loose list with blank lines, when split, then it stays one block', () => {
    const loose = splitMarkdownIntoBlocks('- a\n\n- b\n\npara');
    expect(loose.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['list', 1, 3],
      ['paragraph', 5, 5]
    ]);
  });
});

describe('matchCommentToBlock', () => {
  const blocks = splitMarkdownIntoBlocks(DOC);

  test('given a quote, when matched, then the containing block wins over stale line numbers', () => {
    expect(matchCommentToBlock(comment({ quote: 'paragraph line two', line_start: 20 }), blocks)).toBe(1);
  });

  test('given markdown-formatted source, when the quote is rendered text, then it still matches', () => {
    const md = splitMarkdownIntoBlocks('Some **bold** statement here.');
    expect(matchCommentToBlock(comment({ quote: 'Some bold statement' }), md)).toBe(0);
  });

  test('given a quote in several blocks, when matched, then the one nearest block_index wins', () => {
    expect(matchCommentToBlock(comment({ quote: 'Architecture', block_index: 8 }), blocks)).toBe(8);
    expect(matchCommentToBlock(comment({ quote: 'Architecture', block_index: 2 }), blocks)).toBe(2);
  });

  test('given a quote spanning blocks, when matched, then it anchors on its first line', () => {
    const quote = 'Intro paragraph line two.\n\nsomething deleted';
    expect(matchCommentToBlock(comment({ quote }), blocks)).toBe(1);
  });

  test('given no matching quote, when line_start overlaps a block, then that block is used', () => {
    expect(matchCommentToBlock(comment({ quote: 'gone text', line_start: 12 }), blocks)).toBe(4);
    expect(matchCommentToBlock(comment({ line_start: 8, line_end: 9 }), blocks)).toBe(3);
  });

  test('given only block_index, when heading matches, then it anchors; otherwise orphaned', () => {
    expect(matchCommentToBlock(comment({ block_index: 3, heading: 'Architecture' }), blocks)).toBe(3);
    expect(matchCommentToBlock(comment({ block_index: 3, heading: 'Removed' }), blocks)).toBeNull();
    expect(matchCommentToBlock(comment({ block_index: 99, heading: 'Architecture' }), blocks)).toBeNull();
  });

  test('given no anchors or no blocks, when matched, then null', () => {
    expect(matchCommentToBlock(comment(), blocks)).toBeNull();
    expect(matchCommentToBlock(comment({ quote: 'x' }), [])).toBeNull();
  });
});

describe('groupCommentsByBlock', () => {
  test('given mixed comments, when grouped, then anchored and unanchored are split in order', () => {
    const blocks = splitMarkdownIntoBlocks(DOC);
    const a = comment({ id: 'a', quote: 'item two' });
    const b = comment({ id: 'b', quote: 'item one' });
    const c = comment({ id: 'c', quote: 'vanished', heading: 'Nope' });
    const { byBlock, unanchored } = groupCommentsByBlock([a, b, c], blocks);
    expect(byBlock.get(3)?.map((x) => x.id)).toEqual(['a', 'b']);
    expect(unanchored.map((x) => x.id)).toEqual(['c']);
  });
});

describe('context item and prompt builders', () => {
  const comments = [
    comment({ id: 'a', quote: 'quoted bit', heading: 'Architecture', line_start: 8, line_end: 9, body: 'Why?' }),
    comment({ id: 'b', body: 'General note' })
  ];

  test('given comments, when building the item, then it is a doc_comments item with metadata', () => {
    const item = buildDocCommentsContextItem('/ws/docs/spec-audit.md', 'docs/spec-audit.md', comments);
    expect(item).toMatchObject({
      kind: 'doc_comments',
      ref_id: '/ws/docs/spec-audit.md',
      title: 'spec-audit.md (2 comments)',
      subtitle: 'docs/spec-audit.md'
    });
    expect(item.snippet).toContain('> quoted bit');
    expect(item.snippet).toContain('under "Architecture", lines 8-9');
    expect(item.snippet).toContain('Why?');
    expect(item.metadata).toMatchObject({
      file_path: '/ws/docs/spec-audit.md',
      display_path: 'docs/spec-audit.md'
    });
    expect((item.metadata as { comments: unknown[] }).comments).toHaveLength(2);
  });

  test('given one comment, when titled, then singular', () => {
    const item = buildDocCommentsContextItem('a.md', 'a.md', [comments[0]]);
    expect(item.title).toBe('a.md (1 comment)');
  });

  test('given counts, when building the prompt, then pluralizes', () => {
    expect(buildDocRefinementPrompt('docs/spec-audit.md', [comments[0]])).toBe(
      'Please refine `docs/spec-audit.md` to address the 1 inline comment attached.'
    );
    expect(buildDocRefinementPrompt('docs/spec-audit.md', [...comments, comments[0]])).toBe(
      'Please refine `docs/spec-audit.md` to address the 3 inline comments attached.'
    );
  });
});

describe('isMarkdownPath', () => {
  test('given extensions, when checked, then md/markdown/mdx match case-insensitively', () => {
    expect(isMarkdownPath('a.md')).toBe(true);
    expect(isMarkdownPath('docs/A.MARKDOWN')).toBe(true);
    expect(isMarkdownPath('x.mdx')).toBe(true);
    expect(isMarkdownPath('a.ts')).toBe(false);
    expect(isMarkdownPath('md')).toBe(false);
  });
});

describe('extractMessageMarkdownPaths', () => {
  test('given tool calls, when extracted, then write/edit/read inputs and titles count', () => {
    const msg = message({
      tool_calls: [
        { id: '1', title: 'Write', kind: 'write', status: 'completed', input: { file_path: '/ws/docs/spec.md' } },
        { id: '2', title: 'Edit docs/plan.mdx', kind: 'edit', status: 'completed' },
        { id: '3', title: 'Read', kind: 'read', status: 'completed', input: { path: 'README.markdown' } },
        { id: '4', title: 'cat notes.md', kind: 'execute', status: 'completed', input: { path: 'notes.md' } },
        { id: '5', title: 'Write', kind: 'write', status: 'completed', input: { file_path: 'src/a.ts' } }
      ]
    });
    expect(extractMessageMarkdownPaths(msg)).toEqual([
      '/ws/docs/spec.md',
      'docs/plan.mdx',
      'README.markdown'
    ]);
  });

  test('given content, when extracted, then links, bare, inline-code and file:// paths are found without URLs', () => {
    const msg = message({
      content:
        'Created docs/spec-audit.md and `./SPEC.md#L10-L20`. See [notes](../specs/audit.md#L5), ' +
        'file:///Users/leon/My%20Docs/design.md#L3 and https://github.com/a/b/README.md. **/abs/x.md**'
    });
    expect(extractMessageMarkdownPaths(msg)).toEqual([
      'docs/spec-audit.md',
      './SPEC.md',
      '../specs/audit.md',
      '/Users/leon/My Docs/design.md',
      '/abs/x.md'
    ]);
  });

  test('given duplicates across tool calls and content, when extracted, then deduplicated', () => {
    const msg = message({
      content: 'Updated docs/spec.md again',
      tool_calls: [
        { id: '1', title: 'Write', kind: 'write', status: 'completed', input: { file_path: 'docs/spec.md' } }
      ]
    });
    expect(extractMessageMarkdownPaths(msg)).toEqual(['docs/spec.md']);
  });

  test('given internal skill or agent markdown files read or referenced, when extracted, then omitted', () => {
    const msg = message({
      content:
        'Followed AGENTS.md, AGENT.md, CLAUDE.md, and /Users/leon/.agents/skills/spec/SKILL.md. See docs/spec.md.',
      tool_calls: [
        { id: '1', title: 'Read', kind: 'read', status: 'completed', input: { file_path: '/ws/AGENTS.md' } },
        { id: '2', title: 'Read', kind: 'read', status: 'completed', input: { file_path: '/Users/leon/.agents/skills/spec/SKILL.md' } },
        { id: '3', title: 'Read /ws/.claude/commands/review.md', kind: 'read', status: 'completed' },
        { id: '4', title: 'Read', kind: 'read', status: 'completed', input: { path: '.github/instructions/style.md' } },
        { id: '5', title: 'Read', kind: 'read', status: 'completed', input: { path: 'docs/architecture.md' } }
      ]
    });
    expect(extractMessageMarkdownPaths(msg)).toEqual(['docs/architecture.md', 'docs/spec.md']);
  });

  test('given internal skill or agent markdown files edited or created, when extracted, then kept', () => {
    const msg = message({
      tool_calls: [
        { id: '1', title: 'Edit', kind: 'edit', status: 'completed', input: { file_path: 'AGENTS.md' } },
        { id: '2', title: 'Write', kind: 'write', status: 'completed', input: { file_path: '.agents/skills/foo/SKILL.md' } }
      ]
    });
    expect(extractMessageMarkdownPaths(msg)).toEqual(['AGENTS.md', '.agents/skills/foo/SKILL.md']);
  });
});

describe('isInternalAgentMarkdownPath', () => {
  test('matches agent instruction files and config directories but not regular docs', () => {
    expect(isInternalAgentMarkdownPath('AGENTS.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('/repo/AGENT.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('/repo/CLAUDE.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('/home/.agents/skills/tdd/SKILL.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('/home/.agents/skills/tdd/notes.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('/home/.gemini/antigravity-cli/builtin/skills/x/SKILL.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('.github/instructions/testing.md')).toBe(true);
    expect(isInternalAgentMarkdownPath('docs/spec.md')).toBe(false);
    expect(isInternalAgentMarkdownPath('README.md')).toBe(false);
    expect(isInternalAgentMarkdownPath('.github/PULL_REQUEST_TEMPLATE.md')).toBe(false);
  });
});

describe('splitMarkdownIntoBlocks fences', () => {
  test('given a 4-backtick fence containing a 3-backtick fence, when split, then it stays one code block', () => {
    const md = ['# T', '', '````md', '```ts', 'const a = 1;', '```', '# inner', '````', '', 'after'].join('\n');
    const blocks = splitMarkdownIntoBlocks(md);
    expect(blocks.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['heading', 1, 1],
      ['code', 3, 8],
      ['paragraph', 10, 10]
    ]);
    expect(blocks[2].heading).toBe('T');
  });

  test('given a line starting with an inline triple-backtick span, when split, then it is not a fence', () => {
    const md = '```foo``` is inline\n\nnext paragraph\n\n## Heading';
    const blocks = splitMarkdownIntoBlocks(md);
    expect(blocks.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['paragraph', 1, 1],
      ['paragraph', 3, 3],
      ['heading', 5, 5]
    ]);
  });

  test('given a fence with a longer closing run, when split, then it closes there', () => {
    const blocks = splitMarkdownIntoBlocks('```\ncode\n`````\n\ntext');
    expect(blocks.map((b) => [b.kind, b.lineStart, b.lineEnd])).toEqual([
      ['code', 1, 3],
      ['paragraph', 5, 5]
    ]);
  });
});

describe('doc comment chip and draft helpers', () => {
  test('given context items, when extracting ids, then only doc_comments metadata ids are returned once', () => {
    const items = [
      buildDocCommentsContextItem('a.md', 'a.md', [comment({ id: 'x' }), comment({ id: 'y' })]),
      buildDocCommentsContextItem('b.md', 'b.md', [comment({ id: 'y' }), comment({ id: 'z' })]),
      { id: 'q', kind: 'quote' as const, ref_id: 'q', title: '', subtitle: '', snippet: '' },
      { id: 'bad', kind: 'doc_comments' as const, ref_id: 'bad', title: '', subtitle: '', snippet: '', metadata: 'oops' }
    ];
    expect(extractDocCommentIds(items)).toEqual(['x', 'y', 'z']);
  });

  test('given an existing generated prompt, when re-staging, then it is replaced not duplicated', () => {
    const one = buildDocRefinementPrompt('docs/spec.md', [comment()]);
    const two = buildDocRefinementPrompt('docs/spec.md', [comment(), comment()]);
    expect(upsertDocRefinementPrompt(`my note\n\n${one}`, 'docs/spec.md', two)).toBe(`my note\n\n${two}`);
    expect(upsertDocRefinementPrompt('', 'docs/spec.md', two)).toBe(two);
    expect(upsertDocRefinementPrompt('draft  \n', 'docs/spec.md', two)).toBe(`draft\n\n${two}`);
  });

  test('given a prompt for another file, when staging, then both prompts are kept', () => {
    const other = buildDocRefinementPrompt('docs/other.md', [comment()]);
    const mine = buildDocRefinementPrompt('docs/spec.md', [comment()]);
    expect(upsertDocRefinementPrompt(other, 'docs/spec.md', mine)).toBe(`${other}\n\n${mine}`);
  });

  test('given regex characters in the path, when replacing, then they match literally', () => {
    const a = buildDocRefinementPrompt('a+b(1).md', [comment()]);
    const b = buildDocRefinementPrompt('a+b(1).md', [comment(), comment()]);
    expect(upsertDocRefinementPrompt(a, 'a+b(1).md', b)).toBe(b);
  });
});

