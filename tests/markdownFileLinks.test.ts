import { describe, expect, test } from 'bun:test';
import {
  handleMarkdownClickEvent,
  parseFileLinkHref,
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
