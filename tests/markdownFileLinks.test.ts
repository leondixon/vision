import { describe, expect, test } from 'bun:test';
import {
  handleMarkdownClickEvent,
  parseFileLinkHref,
  parseMarkdownFileHref,
  parseMarkdownPathRef,
  parseRelativeFileHref,
  renderMarkdown,
  renderThreadMarkdown
} from '../src/lib/markdown';

describe('file:// hyperlinks in markdown', () => {
  test('renders markdown file:// link with line range and clean basename label', () => {
    const md =
      'Check [routes.rs](file:///Users/leon/Documents/coding/clankers/backend/src/routes.rs#L753-L774) for the route.';
    const html = renderMarkdown(md);

    expect(html).toContain('class="md-file-link"');
    expect(html).toContain('data-md-file="true"');
    expect(html).toContain(
      'data-file-path="/Users/leon/Documents/coding/clankers/backend/src/routes.rs"'
    );
    expect(html).toContain('data-line-start="753"');
    expect(html).toContain('data-line-end="774"');
    expect(html).toContain(
      'title="/Users/leon/Documents/coding/clankers/backend/src/routes.rs:753-774"'
    );
    expect(html).toContain('>routes.rs</a>');
  });

  test('renders single-line #L42 file:// link without data-line-end', () => {
    const html = renderMarkdown('See [app.svelte.ts](file:///repo/src/lib/stores/app.svelte.ts#L42).');

    expect(html).toContain('data-md-file="true"');
    expect(html).toContain('data-file-path="/repo/src/lib/stores/app.svelte.ts"');
    expect(html).toContain('data-line-start="42"');
    expect(html).not.toContain('data-line-end=');
    expect(html).toContain('title="/repo/src/lib/stores/app.svelte.ts:42"');
    expect(html).toContain('>app.svelte.ts</a>');
  });

  test('renders file:// link without line numbers', () => {
    const html = renderMarkdown('Open [README.md](file:///Users/leon/project/README.md)');

    expect(html).toContain('data-md-file="true"');
    expect(html).toContain('data-file-path="/Users/leon/project/README.md"');
    expect(html).not.toContain('data-line-start=');
    expect(html).not.toContain('data-line-end=');
    expect(html).toContain('title="/Users/leon/project/README.md"');
    expect(html).toContain('>README.md</a>');
  });

  test('renders bare file:/// URLs as clean basename links', () => {
    const html = renderMarkdown(
      'Updated file:///Users/leon/Documents/coding/clankers/backend/src/routes.rs#L10-L25.'
    );

    expect(html).toContain('class="md-file-link"');
    expect(html).toContain('data-md-file="true"');
    expect(html).toContain(
      'data-file-path="/Users/leon/Documents/coding/clankers/backend/src/routes.rs"'
    );
    expect(html).toContain('data-line-start="10"');
    expect(html).toContain('data-line-end="25"');
    expect(html).toContain('>routes.rs</a>.');
  });

  test('URL-decodes percent-encoded spaces and characters in data-file-path and basename', () => {
    const html = renderMarkdown(
      'See [file:///Users/leon/My%20Projects/design%20notes.md#L12](file:///Users/leon/My%20Projects/design%20notes.md#L12)'
    );

    expect(html).toContain('data-file-path="/Users/leon/My Projects/design notes.md"');
    expect(html).toContain('data-line-start="12"');
    expect(html).toContain('title="/Users/leon/My Projects/design notes.md:12"');
    expect(html).toContain('>design notes.md</a>');
  });

  test('shortens full-path and file:// markdown labels to basename', () => {
    const absLabelHtml = renderMarkdown(
      '[/Users/leon/Documents/coding/clankers/src/lib/markdown.ts](file:///Users/leon/Documents/coding/clankers/src/lib/markdown.ts#L5)'
    );
    expect(absLabelHtml).toContain('>markdown.ts</a>');
    expect(absLabelHtml).not.toContain('>/Users/leon/');

    const inlineCodeAbsLabelHtml = renderMarkdown(
      '[`/Users/leon/Documents/coding/clankers/src/lib/markdown.ts`](file:///Users/leon/Documents/coding/clankers/src/lib/markdown.ts#L5)'
    );
    expect(inlineCodeAbsLabelHtml).toContain('>markdown.ts</a>');

    const fileSchemeLabelHtml = renderThreadMarkdown(
      '[file:///Users/leon/repo/ViewerPane.svelte](file:///Users/leon/repo/ViewerPane.svelte)'
    );
    expect(fileSchemeLabelHtml).toContain('>ViewerPane.svelte</a>');
  });

  test('preserves existing https:// links and bare https URLs intact', () => {
    const html = renderMarkdown(
      'Docs at [Svelte](https://svelte.dev/docs) and https://example.com/path#top plus [routes.rs](file:///repo/routes.rs#L3)'
    );

    expect(html).toContain(
      '<a href="https://svelte.dev/docs" target="_blank" rel="noopener noreferrer" data-md-link="true">Svelte</a>'
    );
    expect(html).toContain(
      '<a href="https://example.com/path#top" target="_blank" rel="noopener noreferrer" data-md-link="true">https://example.com/path#top</a>'
    );
    expect(html).toContain('data-md-file="true"');
    expect(html).toContain('data-file-path="/repo/routes.rs"');
  });

  test('does not turn file:/// inside inline code or fenced code blocks into links', () => {
    const html = renderMarkdown(
      'Inline `file:///repo/secret.rs` and:\n```txt\nfile:///repo/other.rs\n```'
    );

    expect(html).not.toContain('data-md-file="true"');
  });

  test('parseFileLinkHref handles inverted ranges and localhost prefix', () => {
    const parsed = parseFileLinkHref('file://localhost/tmp/foo%20bar.rs#L40-L12');
    expect(parsed).toEqual({
      href: 'file://localhost/tmp/foo%20bar.rs#L40-L12',
      filePath: '/tmp/foo bar.rs',
      lineStart: 12,
      lineEnd: 40,
      basename: 'foo bar.rs',
      title: '/tmp/foo bar.rs:12-40'
    });
  });

  test('handleMarkdownClickEvent intercepts data-md-file anchors and invokes onOpenFile', () => {
    let prevented = false;
    let stopped = false;
    let opened: { path: string; lineStart?: number; lineEnd?: number } | null = null;

    const fakeAnchor = {
      dataset: {
        mdFile: 'true',
        filePath: '/Users/leon/Documents/coding/clankers/backend/src/routes.rs',
        lineStart: '753',
        lineEnd: '774'
      },
      getAttribute: (name: string) =>
        name === 'href'
          ? 'file:///Users/leon/Documents/coding/clankers/backend/src/routes.rs#L753-L774'
          : null
    };

    const fakeEvent = {
      target: {
        closest: (selector: string) => (selector === 'a[data-md-file="true"]' ? fakeAnchor : null)
      },
      preventDefault: () => {
        prevented = true;
      },
      stopPropagation: () => {
        stopped = true;
      }
    } as unknown as MouseEvent;

    const handled = handleMarkdownClickEvent(fakeEvent, {
      onOpenFile: (path, lineStart, lineEnd) => {
        opened = { path, lineStart, lineEnd };
      }
    });

    expect(handled).toBe(true);
    expect(prevented).toBe(true);
    expect(stopped).toBe(true);
    expect(opened).toEqual({
      path: '/Users/leon/Documents/coding/clankers/backend/src/routes.rs',
      lineStart: 753,
      lineEnd: 774
    });
  });
});

describe('markdown file (.md/.markdown/.mdx) links', () => {
  test('relative markdown links become clickable file links with custom labels', () => {
    const html = renderMarkdown('Read [Spec Audit](docs/spec-audit.md) now.');
    expect(html).toContain('class="md-file-link"');
    expect(html).toContain('data-md-file="true"');
    expect(html).toContain('data-file-path="docs/spec-audit.md"');
    expect(html).not.toContain('data-line-start=');
    expect(html).toContain('>Spec Audit</a>');
  });

  test('relative links parse #L12-L24, #L5 and parent-directory paths', () => {
    const range = renderMarkdown('[SPEC](./SPEC.md#L12-L24)');
    expect(range).toContain('data-file-path="./SPEC.md"');
    expect(range).toContain('data-line-start="12"');
    expect(range).toContain('data-line-end="24"');
    expect(range).toContain('>SPEC</a>');

    const single = renderMarkdown('[notes](../specs/audit.md#L5)');
    expect(single).toContain('data-file-path="../specs/audit.md"');
    expect(single).toContain('data-line-start="5"');
    expect(single).not.toContain('data-line-end=');

    expect(renderMarkdown('[x](a.mdx)')).toContain('data-file-path="a.mdx"');
    expect(renderMarkdown('[x](a.markdown)')).toContain('data-file-path="a.markdown"');
  });

  test('relative links with a heading fragment keep the path and drop the fragment', () => {
    const html = renderMarkdown('[Goals](docs/spec.md#goals)');
    expect(html).toContain('data-file-path="docs/spec.md"');
    expect(html).not.toContain('data-line-start=');
  });

  test('absolute-path labels on relative links shorten to the basename', () => {
    const html = renderMarkdown('[/Users/foo/specs/audit.md](/Users/foo/specs/audit.md)');
    expect(html).toContain('data-file-path="/Users/foo/specs/audit.md"');
    expect(html).toContain('>audit.md</a>');
  });

  test('http(s), mailto, anchor, ftp and non-path relative links are not file links', () => {
    const html = renderMarkdown(
      '[a](https://github.com/a/b/README.md) [b](mailto:x@y.md) [c](#intro) [d](ftp://h/a.md) [e](just-a-word) [f](docs/)'
    );
    expect(html).not.toContain('data-md-file="true"');
    expect(html).toContain('data-md-link="true"');
    expect(html).toContain('data-md-anchor="true"');
  });

  test('relative markdown links for all file types become clickable file links', () => {
    const html = renderMarkdown(
      '[App](src/App.svelte#L12-L30) [Routes](backend/src/routes.rs:42) [Shot](assets/shot.png) [PDF](docs/report.pdf) [CSV](data/metrics.csv) [Docker](Dockerfile) [Clip](media/demo.mp4)'
    );
    expect(html).toContain('data-file-path="src/App.svelte"');
    expect(html).toContain('data-line-start="12"');
    expect(html).toContain('data-line-end="30"');
    expect(html).toContain('data-file-path="backend/src/routes.rs"');
    expect(html).toContain('data-line-start="42"');
    expect(html).toContain('data-file-path="assets/shot.png"');
    expect(html).toContain('data-file-path="docs/report.pdf"');
    expect(html).toContain('data-file-path="data/metrics.csv"');
    expect(html).toContain('data-file-path="Dockerfile"');
    expect(html).toContain('data-file-path="media/demo.mp4"');
  });

  test('parseRelativeFileHref handles extensions, line ranges, and rejects dangerous schemes', () => {
    expect(parseRelativeFileHref('README.md:10-20')).toMatchObject({
      filePath: 'README.md',
      lineStart: 10,
      lineEnd: 20
    });
    expect(parseRelativeFileHref('./src/main.rs#L5')).toMatchObject({
      filePath: './src/main.rs',
      lineStart: 5
    });
    expect(parseRelativeFileHref('Makefile')).toMatchObject({ filePath: 'Makefile' });
    expect(parseRelativeFileHref('javascript:alert(1)')).toBeNull();
    expect(parseRelativeFileHref('javascript:123')).toBeNull();
    expect(parseRelativeFileHref('data:image/png;base64,abc')).toBeNull();
    expect(parseRelativeFileHref('//evil.com/app.ts')).toBeNull();
    expect(parseRelativeFileHref('docs/')).toBeNull();
    expect(parseRelativeFileHref('plainword')).toBeNull();
  });

  test('bare .md paths in prose are clickable, including line suffixes', () => {
    const html = renderMarkdown(
      'Created docs/spec-audit.md and ./SPEC.md#L10-L20 plus /Users/foo/specs/audit.md.'
    );
    expect(html).toContain('data-file-path="docs/spec-audit.md"');
    expect(html).toContain('data-file-path="./SPEC.md"');
    expect(html).toContain('data-line-start="10"');
    expect(html).toContain('data-line-end="20"');
    expect(html).toContain('data-file-path="/Users/foo/specs/audit.md"');
    expect(html).toContain('>./SPEC.md#L10-L20</a>');
    expect(html).toContain('audit.md</a>.');
  });

  test('bare filenames and colon line ranges are clickable inside bold text', () => {
    const html = renderMarkdown('**SPEC_AUDIT.md:12-20** is ready');
    expect(html).toContain('data-file-path="SPEC_AUDIT.md"');
    expect(html).toContain('data-line-start="12"');
    expect(html).toContain('data-line-end="20"');
    expect(html).toContain('<strong>');
  });

  test('bare paths inside URLs and longer extensions are untouched', () => {
    const html = renderMarkdown(
      'See https://github.com/a/b/README.md and notes.md.bak and foo_bar.mdx2'
    );
    expect(html).toContain('data-md-link="true"');
    expect(html).not.toContain('data-md-file="true"');
  });

  test('inline-code .md paths are wrapped in a code link variant', () => {
    const html = renderMarkdown('Open `docs/spec-audit.md`, `SPEC_AUDIT.md` or `/Users/foo/audit.md#L12`.');
    expect(html).toContain(
      '<a href="docs/spec-audit.md" class="md-file-link md-file-link--code" data-md-file="true" data-file-path="docs/spec-audit.md" title="docs/spec-audit.md"><code>docs/spec-audit.md</code></a>'
    );
    expect(html).toContain('data-file-path="SPEC_AUDIT.md"');
    expect(html).toContain('data-file-path="/Users/foo/audit.md"');
    expect(html).toContain('data-line-start="12"');
    expect(html).toContain('<code>/Users/foo/audit.md#L12</code></a>');
  });

  test('inline code that is not strictly a markdown path stays plain code', () => {
    const html = renderMarkdown(
      '`use docs/spec.md here` `file:///repo/a.md` `https://x.com/a.md` `src/a.ts` `a.md --flag`'
    );
    expect(html).not.toContain('data-md-file="true"');
    expect(html).toContain('<code>file:///repo/a.md</code>');
  });

  test('fenced code blocks never produce markdown file links', () => {
    const html = renderMarkdown('```md\nSee docs/spec.md and [x](docs/a.md)\n```');
    expect(html).not.toContain('data-md-file="true"');
  });

  test('inline-code label inside a markdown link does not nest anchors', () => {
    const html = renderMarkdown('[`docs/spec.md`](docs/spec.md)');
    expect(html.match(/<a /g)?.length).toBe(1);
    expect(html).toContain('<code>docs/spec.md</code>');
  });

  test('thread markdown with mentions still links md paths', () => {
    const html = renderThreadMarkdown('@bot wrote docs/spec.md', ['bot']);
    expect(html).toContain('data-file-path="docs/spec.md"');
    expect(html).toContain('mention-pill');
  });

  test('parseMarkdownFileHref and parseMarkdownPathRef parse line ranges and reject non-markdown', () => {
    expect(parseMarkdownFileHref('./SPEC.md#L12-L24')).toMatchObject({
      filePath: './SPEC.md',
      lineStart: 12,
      lineEnd: 24
    });
    expect(parseMarkdownPathRef('docs/a.md:3')).toMatchObject({ filePath: 'docs/a.md', lineStart: 3 });
    expect(parseMarkdownPathRef('docs/a.ts')).toBeNull();
  });
});

describe('markdown file link hardening', () => {
  test('javascript:, data: and control-character-prefixed schemes never become file links', () => {
    const hrefs = [
      'javascript:alert(1)//a.md',
      'JaVaScRiPt:alert(1)//a.md',
      'data:text/html,<script>alert(1)</script>.md',
      '\u0001javascript:alert(1)//a.md',
      '\tjavascript:alert(1)//a.md',
      'java\nscript:alert(1)//a.md',
      '\u007fjavascript:alert(1)//a.md'
    ];
    for (const href of hrefs) {
      expect(parseMarkdownFileHref(href)).toBeNull();
      const html = renderMarkdown(`[x](${href})`);
      expect(html).not.toContain('data-md-file="true"');
      expect(html).not.toMatch(/href="[^"]*javascript:/i);
    }
  });

  test('percent-encoded schemes are rejected after decoding', () => {
    expect(parseMarkdownFileHref('%6Aavascript:alert(1)//a.md')).toBeNull();
  });

  test('quotes and angle brackets in .md link targets stay escaped inside attributes', () => {
    const html = renderMarkdown('[x](docs/a"onmouseover="x.md)');
    expect(html).toContain('data-md-file="true"');
    const anchor = html.match(/<a [^>]*>/)?.[0] ?? '';
    expect(anchor).not.toMatch(/\sonmouseover=/);
    expect(anchor).toContain('&quot;');

    const lt = renderMarkdown('[x](docs/<img src=x onerror=1>.md)');
    expect(lt).not.toContain('<img');
  });
});

