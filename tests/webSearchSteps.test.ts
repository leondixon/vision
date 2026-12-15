import { describe, expect, test } from 'bun:test';
import {
  classifyToolCall,
  diffLineStats,
  extractEditedFiles,
  faviconUrl,
  parseWebSearchResults,
  summarizeToolSteps,
  toolStep,
  urlDomain
} from '../src/lib/toolSteps';
import { renderMarkdown } from '../src/lib/markdown';
import type { ToolCallRecord } from '../src/lib/types';

function tc(partial: Partial<ToolCallRecord>): ToolCallRecord {
  return { id: Math.random().toString(36).slice(2), title: '', kind: '', status: 'completed', ...partial };
}

describe('classifyToolCall', () => {
  test('separates web searches from page fetches', () => {
    expect(classifyToolCall(tc({ kind: 'fetch', title: '"svelte runes"', input: { query: 'svelte runes' } }))).toBe(
      'web_search'
    );
    expect(classifyToolCall(tc({ kind: 'fetch', title: 'Fetch https://svelte.dev', input: { url: 'https://svelte.dev' } }))).toBe(
      'web_fetch'
    );
    expect(classifyToolCall(tc({ kind: 'other', title: 'Searching the web' }))).toBe('web_search');
  });

  test('keeps code search, reads, edits and commands distinct', () => {
    expect(classifyToolCall(tc({ kind: 'search', input: { pattern: 'foo' } }))).toBe('search');
    expect(classifyToolCall(tc({ kind: 'read', input: { file_path: '/a.ts' } }))).toBe('read');
    expect(classifyToolCall(tc({ kind: 'edit', input: { file_path: '/a.ts' } }))).toBe('edit');
    expect(classifyToolCall(tc({ kind: 'execute', input: { command: 'ls' } }))).toBe('execute');
  });
});

describe('summarizeToolSteps', () => {
  test('reads by kind instead of a generic tool count', () => {
    const calls = [
      tc({ kind: 'fetch', input: { query: 'bun test' } }),
      ...Array.from({ length: 5 }, (_, i) => tc({ kind: 'fetch', input: { url: `https://example.com/${i}` } }))
    ];
    expect(summarizeToolSteps(calls)).toBe('Searched the web, read 5 pages');
  });

  test('counts distinct edited files and commands', () => {
    const calls = [
      tc({ kind: 'execute', input: { command: 'ls' } }),
      tc({ kind: 'execute', input: { command: 'pwd' } }),
      tc({ kind: 'execute', input: { command: 'git status' } }),
      tc({ kind: 'edit', input: { file_path: '/a.ts' } }),
      tc({ kind: 'edit', input: { file_path: '/a.ts' } }),
      tc({ kind: 'edit', input: { file_path: '/b.ts' } })
    ];
    expect(summarizeToolSteps(calls)).toBe('Ran 3 commands, edited 2 files');
  });
});

describe('parseWebSearchResults', () => {
  test('parses the Links JSON block from Claude WebSearch output', () => {
    const output =
      'Web search results for query: "svelte"\n\nLinks: [{"title":"Svelte docs","url":"https://svelte.dev/docs"},{"title":"Kit","url":"https://www.kit.svelte.dev/"}]\n\nSummary text https://svelte.dev/docs';
    expect(parseWebSearchResults(output)).toEqual([
      { title: 'Svelte docs', url: 'https://svelte.dev/docs', domain: 'svelte.dev' },
      { title: 'Kit', url: 'https://www.kit.svelte.dev/', domain: 'kit.svelte.dev' }
    ]);
  });

  test('accepts structured result arrays and ignores non-http URLs', () => {
    const output = {
      results: [
        { title: 'One', url: 'https://one.example/a' },
        { title: 'Bad', url: 'javascript:alert(1)' },
        { name: 'Two', link: 'http://two.example' }
      ]
    };
    expect(parseWebSearchResults(output).map((r) => r.domain)).toEqual(['one.example', 'two.example']);
  });

  test('falls back to markdown links in plain text', () => {
    expect(parseWebSearchResults('See [Bun](https://bun.sh/docs).')).toEqual([
      { title: 'Bun', url: 'https://bun.sh/docs', domain: 'bun.sh' }
    ]);
  });
});

describe('toolStep', () => {
  test('exposes the query for searches and the domain for fetches', () => {
    const search = toolStep(tc({ kind: 'fetch', title: '"rust async"', input: { query: 'rust async' } }));
    expect(search.kind).toBe('web_search');
    expect(search.detail).toBe('rust async');

    const fetch = toolStep(
      tc({ kind: 'fetch', status: 'failed', input: { url: 'https://www.tokio.rs/tokio/tutorial' } })
    );
    expect(fetch.kind).toBe('web_fetch');
    expect(fetch.domain).toBe('tokio.rs');
    expect(fetch.failed).toBe(true);
  });
});

describe('url helpers', () => {
  test('only produce favicons/domains for http(s)', () => {
    expect(urlDomain('https://www.example.com/x')).toBe('example.com');
    expect(urlDomain('file:///etc/passwd')).toBeNull();
    expect(faviconUrl('https://example.com/a/b?c')).toBe('https://example.com/favicon.ico');
    expect(faviconUrl('data:text/html,hi')).toBeNull();
  });
});

describe('extractEditedFiles', () => {
  test('counts lines from edit/write inputs and merges per path', () => {
    const files = extractEditedFiles([
      tc({ kind: 'edit', input: { file_path: '/r/a.ts', old_string: 'x\ny', new_string: 'x\ny\nz' } }),
      tc({ kind: 'edit', input: { file_path: '/r/a.ts', old_string: 'q', new_string: 'r' } }),
      tc({ kind: 'edit', input: { file_path: '/r/b.ts', content: 'one\ntwo\n' } }),
      tc({ kind: 'edit', status: 'failed', input: { file_path: '/r/c.ts', content: 'nope' } }),
      tc({ kind: 'read', input: { file_path: '/r/d.ts' } })
    ]);
    expect(files).toEqual([
      { path: '/r/a.ts', added: 4, removed: 3 },
      { path: '/r/b.ts', added: 2, removed: null }
    ]);
  });

  test('reads per-file stats from unified diffs', () => {
    const diff = [
      'diff --git a/src/x.ts b/src/x.ts',
      '--- a/src/x.ts',
      '+++ b/src/x.ts',
      '@@ -1,2 +1,2 @@',
      '-old',
      '+new',
      '+more',
      'diff --git a/y.md b/y.md',
      '--- a/y.md',
      '+++ b/y.md',
      '@@ -1 +0,0 @@',
      '-gone'
    ].join('\n');
    expect(diffLineStats(diff)).toEqual([
      { path: 'src/x.ts', added: 2, removed: 1 },
      { path: 'y.md', added: 0, removed: 1 }
    ]);
    expect(extractEditedFiles([tc({ kind: 'other', diff })]).map((f) => f.path)).toEqual(['src/x.ts', 'y.md']);
  });
});

describe('markdown domain chips', () => {
  test('render bare URLs and citation links as grey domain chips when enabled', () => {
    const html = renderMarkdown(
      'See https://www.example.com/a?b=1 and [1](https://docs.rs/tokio) but keep [Svelte docs](https://svelte.dev/docs).',
      { domainChips: true }
    );
    expect(html).toContain(
      '<a href="https://www.example.com/a?b=1" target="_blank" rel="noopener noreferrer" data-md-link="true" class="md-domain-chip" title="https://www.example.com/a?b=1">example.com</a>'
    );
    expect(html).toContain('class="md-domain-chip" title="https://docs.rs/tokio">docs.rs</a>');
    expect(html).toContain(
      '<a href="https://svelte.dev/docs" target="_blank" rel="noopener noreferrer" data-md-link="true">Svelte docs</a>'
    );
  });

  test('stay off by default so other surfaces render plain links', () => {
    const html = renderMarkdown('Bare https://example.com/path here');
    expect(html).not.toContain('md-domain-chip');
    expect(html).toContain('>https://example.com/path</a>');
  });

  test('never chip file links or code', () => {
    const html = renderMarkdown('`https://example.com` and [a.rs](file:///repo/a.rs)', { domainChips: true });
    expect(html).not.toContain('md-domain-chip');
  });
});
