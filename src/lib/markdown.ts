import { detectLanguageFromPath, highlightDiffLine } from './highlight';

interface ContextRef {
  kind: string;
  id: string;
  label: string;
  subtitle?: string;
}

export interface MarkdownHeading {
  id: string;
  level: number;
  text: string;
}

export interface RenderMarkdownOptions {
  enableMentions?: boolean;
  botNames?: string[];
  imageBaseUrl?: string;
  /** Optional resolver for local/relative/file:// image paths (e.g. chat file raw URLs). */
  resolveImageUrl?: (src: string) => string | null;
  contextRefs?: ContextRef[];
  matchedRefIndices?: Set<number>;
  /** Render bare external URLs and citation-style source links as compact grey domain chips. */
  domainChips?: boolean;
}

export interface MarkdownClickHandlers {
  /** Resolve `false` or throw to signal a failed copy; the button shows the outcome either way. */
  onCopyCode?: (code: string) => void | boolean | Promise<void | boolean>;
  onRunCode?: (code: string, buttonEl: HTMLButtonElement) => void;
  onOpenUrl?: (url: string, external: boolean) => void;
  onOpenFile?: (path: string, lineStart?: number, lineEnd?: number) => void;
  onOpenImage?: (imgEl: HTMLImageElement) => void;
  onAnchor?: (id: string) => void;
  onOpenContextRef?: (index: number) => void;
  /** `[label](<clankers-action:<action>:<arg>>)` links, e.g. an MCP notice's Reconnect. */
  onAction?: (action: string, arg: string) => void;
}

const ACTION_HREF_RE = /^clankers-action:([a-z-]+):(.+)$/;

export function parseTicketRefLabel(ref: Pick<ContextRef, 'label' | 'subtitle'>): {
  code: string;
  title: string;
} {
  const rawLabel = (ref.label || '').trim();
  const rawSubtitle = (ref.subtitle || '').trim();
  if (rawSubtitle) {
    const idMatch = rawLabel.match(/^([A-Z][A-Z0-9]*-\d+)\b/i);
    return {
      code: idMatch ? idMatch[1].toUpperCase() : rawLabel,
      title: rawSubtitle
    };
  }
  const combined = rawLabel.match(/^([A-Z][A-Z0-9]*-\d+)\s*[-:·—]?\s*(.+)$/i);
  if (combined) {
    return { code: combined[1].toUpperCase(), title: combined[2].trim() };
  }
  return { code: rawLabel, title: '' };
}

export interface ParsedFileLink {
  href: string;
  filePath: string;
  lineStart?: number;
  lineEnd?: number;
  basename: string;
  title: string;
}

export function parseFileLinkHref(rawHref: string): ParsedFileLink | null {
  const cleanHref = unescapeBasicEntities(rawHref).trim();
  if (!/^file:\/\//i.test(cleanHref)) return null;
  if (CONTROL_CHARS_RE.test(cleanHref) || /[<>]/.test(cleanHref)) return null;

  const hashIdx = cleanHref.indexOf('#');
  const beforeHash = hashIdx >= 0 ? cleanHref.slice(0, hashIdx) : cleanHref;
  const fragment = hashIdx >= 0 ? cleanHref.slice(hashIdx + 1) : '';

  const queryIdx = beforeHash.indexOf('?');
  const withoutQuery = queryIdx >= 0 ? beforeHash.slice(0, queryIdx) : beforeHash;

  let pathPart = withoutQuery.replace(/^file:\/\//i, '');
  if (/^localhost\//i.test(pathPart)) {
    pathPart = pathPart.slice('localhost'.length);
  }
  if (!pathPart || !pathPart.startsWith('/')) return null;

  let colonRange: { lineStart?: number; lineEnd?: number } = {};
  const colonMatch = pathPart.match(/^(.+\.[a-z0-9_+-]{1,16}):(\d+(?:-\d+)?)$/i);
  if (colonMatch) {
    pathPart = colonMatch[1];
    colonRange = parseLineRange(colonMatch[2]);
  }

  let decodedPath = pathPart;
  try {
    decodedPath = decodeURIComponent(pathPart);
  } catch {
    decodedPath = pathPart;
  }
  if (!decodedPath || CONTROL_CHARS_RE.test(decodedPath) || /[<>]/.test(decodedPath)) return null;

  const fragmentRange = parseLineRange(fragment);
  const { lineStart, lineEnd } =
    fragmentRange.lineStart !== undefined ? fragmentRange : colonRange;

  const segments = decodedPath.split(/[\\/]/).filter(Boolean);
  const basename = segments[segments.length - 1] || decodedPath;
  const title =
    lineStart !== undefined && lineEnd !== undefined
      ? `${decodedPath}:${lineStart}-${lineEnd}`
      : lineStart !== undefined
        ? `${decodedPath}:${lineStart}`
        : decodedPath;

  return {
    href: cleanHref,
    filePath: decodedPath,
    lineStart,
    lineEnd,
    basename,
    title
  };
}

const MD_EXT_PATTERN = '(?:md|markdown|mdx)';
const MD_PATH_PATTERN = `(?:~/|\\.{1,2}/|/)?(?:[\\p{L}\\p{N}_.@+-]+/)*[\\p{L}\\p{N}_.@+-]+\\.${MD_EXT_PATTERN}`;
const MD_LINE_SUFFIX_PATTERN = '(?:#L?\\d+(?:-L?\\d+)?|:\\d+(?:-\\d+)?)';
const MD_PATH_REF_RE = new RegExp(
  `^(${MD_PATH_PATTERN})(?:#(L?\\d+(?:-L?\\d+)?)|:(\\d+(?:-\\d+)?))?$`,
  'iu'
);
const BARE_MD_PATH_RE = new RegExp(
  `(^|[\\s(\\[*'])(${MD_PATH_PATTERN})(${MD_LINE_SUFFIX_PATTERN})?(?![\\p{L}\\p{N}_/-])(?!\\.[\\p{L}\\p{N}])`,
  'giu'
);
const MD_FILE_EXT_RE = /\.(?:md|markdown|mdx)$/i;
const CONTROL_CHARS_RE = /[\u0000-\u001f\u007f]/;
const HAS_URL_SCHEME_RE = /^[a-z][a-z0-9+.-]*:/i;

export function isMarkdownFilePath(path: string): boolean {
  return MD_FILE_EXT_RE.test(path.trim());
}

function parseLineRange(spec: string): { lineStart?: number; lineEnd?: number } {
  const match = spec.match(/^L?(\d+)(?:-L?(\d+))?$/i);
  if (!match) return {};
  const start = Number.parseInt(match[1], 10);
  if (!(start > 0)) return {};
  const end = match[2] ? Number.parseInt(match[2], 10) : undefined;
  if (end !== undefined && end > 0) {
    return { lineStart: Math.min(start, end), lineEnd: Math.max(start, end) };
  }
  return { lineStart: start };
}

function buildMarkdownFileRef(
  href: string,
  filePath: string,
  range: { lineStart?: number; lineEnd?: number }
): ParsedFileLink {
  const { lineStart, lineEnd } = range;
  const segments = filePath.split(/[\\/]/).filter(Boolean);
  const basename = segments[segments.length - 1] || filePath;
  const title =
    lineStart !== undefined && lineEnd !== undefined
      ? `${filePath}:${lineStart}-${lineEnd}`
      : lineStart !== undefined
        ? `${filePath}:${lineStart}`
        : filePath;
  return { href, filePath, lineStart, lineEnd, basename, title };
}

/**
 * Strict parse of a bare path token (prose or inline code): a `.md`/`.markdown`/`.mdx`
 * path with an optional `#L10-L20` or `:10-20` suffix and nothing else.
 */
export function parseMarkdownPathRef(raw: string): ParsedFileLink | null {
  const clean = unescapeBasicEntities(raw).trim();
  const match = clean.match(MD_PATH_REF_RE);
  if (!match) return null;
  const range = parseLineRange(match[2] ?? match[3] ?? '');
  return buildMarkdownFileRef(clean, match[1], range);
}

const KNOWN_EXTENSIONLESS_FILES = new Set([
  'dockerfile',
  'makefile',
  'gnumakefile',
  'justfile',
  'procfile',
  'gemfile',
  'rakefile',
  'brewfile',
  'vagrantfile',
  'license',
  'licence',
  'readme',
  'changelog',
  'authors',
  'notice',
  'codeowners'
]);

function looksLikeFilePath(path: string): boolean {
  const trimmed = path.trim();
  if (!trimmed || trimmed.endsWith('/') || trimmed.endsWith('\\')) return false;
  if (trimmed === '.' || trimmed === '..') return false;
  const segments = trimmed.split(/[\\/]/).filter(Boolean);
  const base = segments[segments.length - 1] ?? '';
  if (!base || base === '.' || base === '..') return false;
  const lowerBase = base.toLowerCase();
  if (KNOWN_EXTENSIONLESS_FILES.has(lowerBase) || lowerBase.startsWith('dockerfile.')) {
    return true;
  }
  // Has a file extension like `app.ts`, `shot.png`, `data.json` or known dotfile like `.gitignore`
  const dotIdx = base.lastIndexOf('.');
  if (dotIdx > 0 && dotIdx < base.length - 1) {
    const ext = base.slice(dotIdx + 1);
    if (/^[a-z0-9_+-]{1,16}$/i.test(ext) && /[a-z]/i.test(ext)) return true;
  }
  if (base.startsWith('.') && base.length > 1 && !base.startsWith('..')) {
    return true;
  }
  // Explicit path prefix (`./...`, `../...`, `/...`, `~/...`) with a filename segment
  if (
    trimmed.startsWith('./') ||
    trimmed.startsWith('../') ||
    trimmed.startsWith('/') ||
    trimmed.startsWith('~/')
  ) {
    return segments.length >= 1;
  }
  return false;
}

/**
 * Parses a markdown link target for ANY local/relative/absolute file path
 * (`src/App.svelte`, `./routes.rs#L10-L25`, `../assets/shot.png`, `docs/report.pdf`,
 * `README.md:12-20`, `/Users/foo/Dockerfile`).
 * Rejects URL schemes (`http:`, `https:`, `mailto:`, `ftp:`, `javascript:`, `data:`, etc.),
 * protocol-relative URLs (`//...`), control characters, and non-path strings.
 */
export function parseRelativeFileHref(rawHref: string): ParsedFileLink | null {
  const clean = unescapeBasicEntities(rawHref).trim();
  if (!clean || CONTROL_CHARS_RE.test(clean) || /[<>]/.test(clean)) return null;
  if (clean.startsWith('#') || clean.startsWith('//') || clean.startsWith('?')) return null;

  const hashIdx = clean.indexOf('#');
  const beforeHash = hashIdx >= 0 ? clean.slice(0, hashIdx) : clean;
  const fragment = hashIdx >= 0 ? clean.slice(hashIdx + 1) : '';

  // Handle optional `:10` or `:10-20` suffix when there is no `#` line fragment.
  let rawPathPart = beforeHash;
  let colonRange: { lineStart?: number; lineEnd?: number } = {};
  const colonMatch = rawPathPart.match(/^(.+\.[a-z0-9_+-]{1,16}):(\d+(?:-\d+)?)$/i);
  if (colonMatch) {
    rawPathPart = colonMatch[1];
    colonRange = parseLineRange(colonMatch[2]);
  }

  if (HAS_URL_SCHEME_RE.test(rawPathPart) || rawPathPart.startsWith('//')) return null;

  let decodedPath = rawPathPart;
  try {
    decodedPath = decodeURIComponent(rawPathPart);
  } catch {
    decodedPath = rawPathPart;
  }

  if (
    !decodedPath ||
    CONTROL_CHARS_RE.test(decodedPath) ||
    /[<>]/.test(decodedPath) ||
    HAS_URL_SCHEME_RE.test(decodedPath)
  ) {
    return null;
  }
  if (decodedPath.startsWith('//')) return null;
  if (!looksLikeFilePath(decodedPath)) return null;

  const fragmentRange = parseLineRange(fragment);
  const range = fragmentRange.lineStart !== undefined ? fragmentRange : colonRange;
  return buildMarkdownFileRef(clean, decodedPath, range);
}

/**
 * Lenient parse of a markdown link target (`docs/a.md`, `./A.md#L3-L9`, `../x.md#heading`).
 * Rejects anything with a URL scheme; non-line fragments are dropped.
 */
export function parseMarkdownFileHref(rawHref: string): ParsedFileLink | null {
  const parsed = parseRelativeFileHref(rawHref);
  if (!parsed || !isMarkdownFilePath(parsed.filePath)) return null;
  return parsed;
}

function formatFileLinkLabel(
  rawLabel: string,
  parsed: ParsedFileLink,
  inlineCodeRaw?: string[]
): string {
  const inlineOnlyMatch = rawLabel.trim().match(/^@@INLINECODE_(\d+)@@$/);
  const plainCandidate = inlineOnlyMatch
    ? (inlineCodeRaw?.[Number(inlineOnlyMatch[1])] ?? '').trim()
    : unescapeBasicEntities(rawLabel).trim();

  if (
    !plainCandidate ||
    /^file:\/\//i.test(plainCandidate) ||
    plainCandidate.startsWith('/') ||
    plainCandidate.startsWith('~/') ||
    /^[A-Za-z]:[\\/]/.test(plainCandidate)
  ) {
    return escapeHtml(parsed.basename);
  }
  return rawLabel;
}

const FILE_LINK_ICON_SVG =
  '<svg class="md-file-link-ico" viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/></svg>';

function buildFileLinkHtml(
  parsed: ParsedFileLink,
  displayHtml: string,
  extraClass = ''
): string {
  const lineStartAttr =
    parsed.lineStart !== undefined ? ` data-line-start="${parsed.lineStart}"` : '';
  const lineEndAttr =
    parsed.lineEnd !== undefined ? ` data-line-end="${parsed.lineEnd}"` : '';
  return `<a href="${escapeAttr(parsed.href)}" class="md-file-link${extraClass}" data-md-file="true" data-file-path="${escapeAttr(parsed.filePath)}"${lineStartAttr}${lineEndAttr} title="${escapeAttr(parsed.title)}">${FILE_LINK_ICON_SVG}<span class="md-file-link-label">${displayHtml}</span></a>`;
}

const MD_CACHE_MAX = 512;
const markdownCache = new Map<string, string>();
let cachedBotNamesKey = '';
let cachedBotNamesRe: RegExp | null = null;

function getBotNamesRegex(botNames: string[]): RegExp | null {
  if (!botNames.length) return null;
  const key = botNames.join('\0');
  if (key === cachedBotNamesKey) return cachedBotNamesRe;
  const dynamicNames = Array.from(
    new Set(botNames.map((n) => escapeHtml(n.trim())).filter((n) => n.length > 0))
  ).sort((a, b) => b.length - a.length);
  cachedBotNamesKey = key;
  cachedBotNamesRe =
    dynamicNames.length > 0
      ? new RegExp(
          `(^|[\\s([{"'])(@(${dynamicNames.map(escapeRegExp).join('|')}))(?=$|[\\s.,!?:;)\\]}"'])`,
          'gi'
        )
      : null;
  return cachedBotNamesRe;
}

const clockTimeFormatter = new Intl.DateTimeFormat('en-US', {
  hour: 'numeric',
  minute: '2-digit',
  hour12: true
});

const shortDateFormatter = new Intl.DateTimeFormat('en-US', {
  weekday: 'short',
  month: 'short',
  day: 'numeric'
});

function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function escapeAttr(str: string): string {
  return escapeHtml(str).replace(/'/g, '&#39;').replace(/\n/g, '&#10;');
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function unescapeBasicEntities(str: string): string {
  return str
    .replace(/&quot;/g, '"')
    .replace(/&gt;/g, '>')
    .replace(/&lt;/g, '<')
    .replace(/&amp;/g, '&');
}

function stripInlineSyntaxForPlainText(raw: string): string {
  return raw
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\*\*([^*\n]+?)\*\*/g, '$1')
    .replace(/~~([^~\n]+?)~~/g, '$1')
    .replace(/(?<![\\*\w])\*([^*\n]+?)\*(?![*\w])/g, '$1')
    .trim();
}

function slugifyHeading(plainText: string, usedIds: Map<string, number>): string {
  const base =
    plainText
      .toLowerCase()
      .replace(/[^a-z0-9\s-]/g, '')
      .replace(/\s+/g, '-')
      .replace(/-+/g, '-')
      .replace(/^-|-$/g, '') || 'section';
  const count = usedIds.get(base) ?? 0;
  usedIds.set(base, count + 1);
  return count === 0 ? base : `${base}-${count + 1}`;
}

function extractImageDestination(raw: string): string {
  let dest = unescapeBasicEntities(raw).trim();
  if (dest.startsWith('<') && dest.endsWith('>') && dest.length >= 2) {
    return dest.slice(1, -1).trim();
  }
  const dqIdx = dest.indexOf(' "');
  if (dqIdx > 0 && dest.endsWith('"')) {
    return dest.slice(0, dqIdx).trim();
  }
  const sqIdx = dest.indexOf(" '");
  if (sqIdx > 0 && dest.endsWith("'")) {
    return dest.slice(0, sqIdx).trim();
  }
  return dest;
}

function sanitizeImageSrc(
  raw: string,
  imageBaseUrl?: string,
  resolveImageUrl?: (src: string) => string | null
): string | null {
  const trimmed = extractImageDestination(raw);
  if (!trimmed || CONTROL_CHARS_RE.test(trimmed) || /["'<>]/.test(trimmed)) return null;

  if (/^https?:\/\//i.test(trimmed)) {
    return /\s/.test(trimmed) ? null : trimmed;
  }

  if (
    /^data:image\/(png|jpe?g|gif|webp|avif|bmp|ico);base64,[A-Za-z0-9+/=]+$/i.test(trimmed)
  ) {
    return trimmed;
  }

  if (trimmed.startsWith('/preview/') && !trimmed.includes('..') && !/\s/.test(trimmed)) {
    if (imageBaseUrl && /^https?:\/\//i.test(imageBaseUrl)) {
      const origin = imageBaseUrl.replace(/^(https?:\/\/[^/]+).*$/i, '$1');
      return `${origin}${trimmed}`;
    }
    return trimmed;
  }

  if (resolveImageUrl) {
    if (/^file:\/\//i.test(trimmed)) {
      const parsed = parseFileLinkHref(trimmed);
      if (!parsed) return null;
      const resolved = resolveImageUrl(parsed.filePath);
      return resolved && !CONTROL_CHARS_RE.test(resolved) && !/["'<>]/.test(resolved)
        ? resolved
        : null;
    }
    if (!HAS_URL_SCHEME_RE.test(trimmed) && !trimmed.startsWith('//')) {
      let decoded = trimmed;
      try {
        decoded = decodeURIComponent(trimmed);
      } catch {
        decoded = trimmed;
      }
      if (!CONTROL_CHARS_RE.test(decoded) && !/["'<>]/.test(decoded)) {
        const resolved = resolveImageUrl(decoded);
        if (resolved && !CONTROL_CHARS_RE.test(resolved) && !/["'<>]/.test(resolved)) {
          return resolved;
        }
      }
    }
  }

  // Safe relative path (no scheme, no protocol-relative //, no root-absolute /, no traversal)
  if (
    !/\s/.test(trimmed) &&
    !/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) &&
    !trimmed.startsWith('//') &&
    !trimmed.startsWith('/') &&
    !trimmed.split('/').includes('..')
  ) {
    if (imageBaseUrl) {
      const base = imageBaseUrl.endsWith('/') ? imageBaseUrl : `${imageBaseUrl}/`;
      return `${base}${trimmed.replace(/^\.\//, '')}`;
    }
    return trimmed;
  }

  return null;
}

// Set for the duration of one synchronous renderCore pass; avoids threading a flag through every block renderer.
let renderDomainChips = false;

function externalDomain(href: string): string | null {
  try {
    const url = new URL(href);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
    return url.hostname.replace(/^www\./i, '') || null;
  } catch {
    return null;
  }
}

/** Labels that only point at a source (`[1]`, `[source]`, the URL or its domain) carry no prose of their own. */
function isCitationLabel(label: string, href: string, domain: string): boolean {
  const plain = unescapeBasicEntities(label).trim().replace(/^\[|\]$/g, '');
  if (/^\^?\d{1,3}$/.test(plain)) return true;
  if (/^(?:source|link|ref|citation)s?$/i.test(plain)) return true;
  if (plain === href || plain.replace(/\/$/, '') === href.replace(/\/$/, '')) return true;
  return plain.replace(/^www\./i, '').toLowerCase() === domain.toLowerCase();
}

function buildDomainChipHtml(href: string, domain: string): string {
  return `<a href="${escapeAttr(href)}" target="_blank" rel="noopener noreferrer" data-md-link="true" class="md-domain-chip" title="${escapeAttr(href)}">${escapeHtml(domain)}</a>`;
}

const BARE_FILE_EXT_END_RE =
  /\.[a-z][a-z0-9_+-]{0,15}(?:#L?\d+(?:-L?\d+)?|:\d+(?:-\d+)?)?$/i;
const BARE_FILE_START_RE = /(^|[\s(>])(file:\/\/\/)/gi;
const BARE_FILE_DELIM_RE = /[\s<>"'()]/;
const BARE_FILE_TRAILING_PUNCT_RE = /[.,;:!?]+$/;

function replaceBareFileUrls(
  text: string,
  onMatch: (rawUrl: string) => string | null
): string {
  if (!text.toLowerCase().includes('file:///')) return text;

  let out = '';
  let cursor = 0;
  BARE_FILE_START_RE.lastIndex = 0;

  let match: RegExpExecArray | null;
  while ((match = BARE_FILE_START_RE.exec(text)) !== null) {
    const prefix = match[1];
    const urlStart = match.index + prefix.length;
    if (urlStart < cursor) continue;

    // Read initial non-delimiter chunk after `file:///`
    let end = urlStart + match[2].length;
    while (end < text.length && !BARE_FILE_DELIM_RE.test(text[end])) {
      end += 1;
    }

    // Continue across single spaces when the path so far hasn't ended in a file extension
    // and the next token clearly continues a file path (contains `/` or ends in a file extension),
    // e.g. macOS `.../Library/Application Support/Clankers/worktrees/.../file.ts`.
    while (end < text.length && text[end] === ' ') {
      const currentTrimmed = text.slice(urlStart, end).replace(BARE_FILE_TRAILING_PUNCT_RE, '');
      if (BARE_FILE_EXT_END_RE.test(currentTrimmed)) break;

      let nextEnd = end + 1;
      while (nextEnd < text.length && !BARE_FILE_DELIM_RE.test(text[nextEnd])) {
        nextEnd += 1;
      }
      const nextChunkRaw = text.slice(end + 1, nextEnd);
      const nextChunk = nextChunkRaw.replace(BARE_FILE_TRAILING_PUNCT_RE, '');
      if (!nextChunk || HAS_URL_SCHEME_RE.test(nextChunk)) break;
      if (!nextChunk.includes('/') && !BARE_FILE_EXT_END_RE.test(nextChunk)) break;

      end = nextEnd;
      if (nextChunkRaw !== nextChunk) break;
    }

    let rawUrl = text.slice(urlStart, end);
    const trimmedUrl = rawUrl.replace(BARE_FILE_TRAILING_PUNCT_RE, '');
    end -= rawUrl.length - trimmedUrl.length;
    rawUrl = trimmedUrl;

    const replacement = rawUrl.length > 'file:///'.length ? onMatch(rawUrl) : null;
    if (replacement !== null) {
      out += text.slice(cursor, urlStart) + replacement;
      cursor = end;
      BARE_FILE_START_RE.lastIndex = end;
    }
  }

  return cursor === 0 ? text : out + text.slice(cursor);
}

const MARKDOWN_IMAGE_RE =
  /!\[([^\]]*)\]\((?:&lt;((?:(?!&lt;|&gt;)[^\n])+)&gt;|((?:[^()\n]|\([^()\n]*\))+))\)/g;

const MARKDOWN_LINK_RE =
  /\[([^\]]+)\]\((?:&lt;((?:(?!&lt;|&gt;)[^\n])+)&gt;|((?:file:\/\/|(?:\/(?!\/)|~\/|\.\.?\/))(?:[^()\n]|\([^()\n]*\))+|https?:\/\/(?:[^()\s]|\([^()\s]*\))+|mailto:[^\s)]+|#[A-Za-z0-9_-]+|(?![a-z][a-z0-9+.-]*:(?!\d)|\/\/)(?:[^()\n]|\([^()\n]*\))+))\)/gi;

function formatInline(
  text: string,
  imageBaseUrl?: string,
  inlineCodeRaw?: string[],
  resolveImageUrl?: (src: string) => string | null
): string {
  let out = text;
  const linkPlaceholders: string[] = [];

  // Images: ![alt](src) — processed before links
  out = out.replace(
    MARKDOWN_IMAGE_RE,
    (full, alt: string, bracketSrc: string | undefined, rawSrc: string | undefined) => {
      const src = bracketSrc ?? rawSrc ?? '';
      const safeSrc = sanitizeImageSrc(src, imageBaseUrl, resolveImageUrl);
      if (!safeSrc) return full;
      const idx = linkPlaceholders.length;
      const cleanAlt = unescapeBasicEntities(alt);
      linkPlaceholders.push(
        `<img class="md-img" src="${escapeAttr(safeSrc)}" alt="${escapeAttr(cleanAlt)}" data-md-img="true" loading="lazy">`
      );
      return `@@MDLINK_${idx}@@`;
    }
  );

  // Markdown links: file://, http(s)://, mailto:, same-doc #anchor, or any relative/local file path
  // Supports angle-bracketed destinations (`<...>`) as well as spaces and balanced parens in file paths.
  out = out.replace(
    MARKDOWN_LINK_RE,
    (full, label: string, bracketHref: string | undefined, rawHref: string | undefined) => {
      const href = (bracketHref ?? rawHref ?? '').trim();
      if (!href) return full;
      if (href.startsWith('#')) {
        const idx = linkPlaceholders.length;
        linkPlaceholders.push(`<a href="${escapeAttr(href)}" data-md-anchor="true">${label}</a>`);
        return `@@MDLINK_${idx}@@`;
      }
      const actionMatch = ACTION_HREF_RE.exec(unescapeBasicEntities(href));
      if (actionMatch) {
        const idx = linkPlaceholders.length;
        linkPlaceholders.push(
          `<button type="button" class="md-action-btn" data-md-action="${escapeAttr(actionMatch[1])}" data-md-action-arg="${escapeAttr(actionMatch[2])}">${label}</button>`
        );
        return `@@MDLINK_${idx}@@`;
      }
      if (/^file:\/\//i.test(href)) {
        const parsed = parseFileLinkHref(href);
        if (!parsed) return full;
        const idx = linkPlaceholders.length;
        const displayHtml = formatFileLinkLabel(label, parsed, inlineCodeRaw);
        linkPlaceholders.push(buildFileLinkHtml(parsed, displayHtml));
        return `@@MDLINK_${idx}@@`;
      }
      if (!/^(?:https?:|mailto:)/i.test(href)) {
        const parsed = parseRelativeFileHref(href);
        if (!parsed) return full;
        const idx = linkPlaceholders.length;
        linkPlaceholders.push(
          buildFileLinkHtml(parsed, formatFileLinkLabel(label, parsed, inlineCodeRaw))
        );
        return `@@MDLINK_${idx}@@`;
      }
      const idx = linkPlaceholders.length;
      const cleanHref = unescapeBasicEntities(href);
      const chipDomain = renderDomainChips ? externalDomain(cleanHref) : null;
      linkPlaceholders.push(
        chipDomain && isCitationLabel(label, cleanHref, chipDomain)
          ? buildDomainChipHtml(cleanHref, chipDomain)
          : `<a href="${escapeAttr(cleanHref)}" target="_blank" rel="noopener noreferrer" data-md-link="true">${label}</a>`
      );
      return `@@MDLINK_${idx}@@`;
    }
  );

  // Bare file:/// URLs outside existing links
  out = replaceBareFileUrls(out, (rawUrl) => {
    const parsed = parseFileLinkHref(rawUrl);
    if (!parsed) return null;
    const idx = linkPlaceholders.length;
    linkPlaceholders.push(buildFileLinkHtml(parsed, escapeHtml(parsed.basename)));
    return `@@MDLINK_${idx}@@`;
  });

  // Bare http(s) URLs outside existing links
  out = out.replace(
    /(^|[\s(>])((?:https?:\/\/)[^\s<>"'()]+[^\s<>"'().,;:!?])/g,
    (_m, prefix: string, rawUrl: string) => {
      const idx = linkPlaceholders.length;
      const cleanHref = unescapeBasicEntities(rawUrl);
      const chipDomain = renderDomainChips ? externalDomain(cleanHref) : null;
      linkPlaceholders.push(
        chipDomain
          ? buildDomainChipHtml(cleanHref, chipDomain)
          : `<a href="${escapeAttr(cleanHref)}" target="_blank" rel="noopener noreferrer" data-md-link="true">${rawUrl}</a>`
      );
      return `${prefix}@@MDLINK_${idx}@@`;
    }
  );

  // Bare .md/.markdown/.mdx paths in prose (URLs are already placeholders by now)
  out = out.replace(
    BARE_MD_PATH_RE,
    (_m, prefix: string, path: string, suffix: string | undefined) => {
      const parsed = parseMarkdownPathRef(`${path}${suffix ?? ''}`);
      if (!parsed) return _m;
      const idx = linkPlaceholders.length;
      linkPlaceholders.push(buildFileLinkHtml(parsed, escapeHtml(`${path}${suffix ?? ''}`)));
      return `${prefix}@@MDLINK_${idx}@@`;
    }
  );

  // Inline-code .md paths (`docs/spec.md`, `SPEC.md#L12`) become links wrapping the <code>
  if (inlineCodeRaw) {
    out = out.replace(/@@INLINECODE_(\d+)@@/g, (full, idxStr: string) => {
      const parsed = parseMarkdownPathRef(inlineCodeRaw[Number(idxStr)] ?? '');
      if (!parsed) return full;
      const idx = linkPlaceholders.length;
      linkPlaceholders.push(buildFileLinkHtml(parsed, full, ' md-file-link--code'));
      return `@@MDLINK_${idx}@@`;
    });
  }

  // Bold
  out = out.replace(/\*\*([^*\n]+?)\*\*/g, '<strong>$1</strong>');

  // Strikethrough
  out = out.replace(/~~([^~\n]+?)~~/g, '<del>$1</del>');

  // Italic (avoid corrupting intraword asterisks like a*b*c or snake_case / __dunder__)
  out = out.replace(/(?<![\\*\w])\*([^*\n]+?)\*(?![*\w])/g, '<em>$1</em>');
  out = out.replace(/(?<![\\_\w])_([^_\s\n](?:[^_\n]*?[^_\s\n])?)_(?![_\w])/g, '<em>$1</em>');

  // Restore links/images
  linkPlaceholders.forEach((snippet, idx) => {
    out = out.replace(`@@MDLINK_${idx}@@`, () => snippet);
  });

  return out;
}

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes('-')) return false;
  return /^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)*\|?$/.test(trimmed);
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  return trimmed.split('|').map((cell) => cell.trim());
}

function parseTableAlignments(sepLine: string): Array<'left' | 'center' | 'right'> {
  return splitTableRow(sepLine).map((cell) => {
    const starts = cell.startsWith(':');
    const ends = cell.endsWith(':');
    if (starts && ends) return 'center';
    if (ends) return 'right';
    return 'left';
  });
}

const CODEBLOCK_LINE_RE = /^@@CODEBLOCK_(\d+)@@$/;
const HEADING_RE = /^(#{1,6})\s+(.+?)\s*#*$/;
const HR_RE = /^\s*(?:---+|___+|\*\*\*+)\s*$/;
const LIST_ITEM_RE = /^([ \t]*)([-*+]|\d+\.)\s+(.*)$/;
const TASK_ITEM_RE = /^\[( |x|X)\]\s+(.*)$/;
const BLOCKQUOTE_RE = /^\s*&gt;\s?(.*)$/;

function getIndentWidth(ws: string): number {
  let width = 0;
  for (const ch of ws) {
    width += ch === '\t' ? 2 : 1;
  }
  return width;
}

function renderListBlock(
  lines: string[],
  startIndex: number,
  imageBaseUrl?: string,
  inlineCodeRaw?: string[],
  resolveImageUrl?: (src: string) => string | null
): { html: string; nextIndex: number } {
  interface ListFrame {
    indent: number;
    tag: 'ul' | 'ol';
    liOpen: boolean;
  }

  const stack: ListFrame[] = [];
  const parts: string[] = [];
  let i = startIndex;

  const openListTag = (tag: 'ul' | 'ol', isTask: boolean, startNum: number | null): string => {
    const attrs: string[] = [];
    if (isTask) attrs.push('class="task-list"');
    if (tag === 'ol' && startNum !== null && Number.isFinite(startNum) && startNum !== 1) {
      attrs.push(`start="${startNum}"`);
    }
    return attrs.length > 0 ? `<${tag} ${attrs.join(' ')}>` : `<${tag}>`;
  };

  while (i < lines.length) {
    if (lines[i].trim() === '') {
      // Allow loose lists (blank lines between list items) without splitting into separate <ol>/<ul> blocks
      let nextNonBlank = i + 1;
      while (nextNonBlank < lines.length && lines[nextNonBlank].trim() === '') {
        nextNonBlank += 1;
      }
      if (nextNonBlank < lines.length && LIST_ITEM_RE.test(lines[nextNonBlank])) {
        i = nextNonBlank;
        continue;
      }
      break;
    }

    const match = lines[i].match(LIST_ITEM_RE);
    if (!match) break;

    const indent = getIndentWidth(match[1]);
    const marker = match[2];
    const body = match[3];
    const tag: 'ul' | 'ol' = marker.endsWith('.') ? 'ol' : 'ul';
    const startNum = tag === 'ol' ? Number.parseInt(marker, 10) : null;

    const taskMatch = tag === 'ul' ? body.match(TASK_ITEM_RE) : null;
    const liHtml = taskMatch
      ? (() => {
          const checked = taskMatch[1].toLowerCase() === 'x';
          return `<li class="task-list-item"><input type="checkbox" class="task-checkbox" disabled${checked ? ' checked' : ''}><span>${formatInline(taskMatch[2], imageBaseUrl, inlineCodeRaw, resolveImageUrl)}</span>`;
        })()
      : `<li>${formatInline(body, imageBaseUrl, inlineCodeRaw, resolveImageUrl)}`;

    if (stack.length === 0) {
      parts.push(openListTag(tag, Boolean(taskMatch), startNum));
      stack.push({ indent, tag, liOpen: false });
    } else {
      let top = stack[stack.length - 1];
      if (indent > top.indent) {
        // Nest inside the currently open <li>
        parts.push(openListTag(tag, Boolean(taskMatch), startNum));
        stack.push({ indent, tag, liOpen: false });
      } else {
        // Close deeper levels
        while (stack.length > 1 && indent < stack[stack.length - 1].indent) {
          const popped = stack.pop()!;
          if (popped.liOpen) parts.push('</li>');
          parts.push(`</${popped.tag}>`);
        }
        top = stack[stack.length - 1];
        if (top.liOpen) {
          parts.push('</li>');
          top.liOpen = false;
        }
        if (top.tag !== tag) {
          parts.push(`</${top.tag}>`);
          stack.pop();
          parts.push(openListTag(tag, Boolean(taskMatch), startNum));
          stack.push({ indent, tag, liOpen: false });
        }
      }
    }

    const current = stack[stack.length - 1];
    parts.push(liHtml);
    current.liOpen = true;
    i += 1;
  }

  while (stack.length > 0) {
    const popped = stack.pop()!;
    if (popped.liOpen) parts.push('</li>');
    parts.push(`</${popped.tag}>`);
  }

  return { html: parts.join(''), nextIndex: i };
}

const GFM_ALERT_HEADER_RE = /^\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]$/i;

const GFM_ALERT_META: Record<string, { label: string; icon: string }> = {
  note: {
    label: 'Note',
    icon: '<svg class="md-alert-ico" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>'
  },
  tip: {
    label: 'Tip',
    icon: '<svg class="md-alert-ico" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5"/><path d="M9 18h6"/><path d="M10 22h4"/></svg>'
  },
  important: {
    label: 'Important',
    icon: '<svg class="md-alert-ico" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/><path d="M12 7v4"/><path d="M12 15h.01"/></svg>'
  },
  warning: {
    label: 'Warning',
    icon: '<svg class="md-alert-ico" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>'
  },
  caution: {
    label: 'Caution',
    icon: '<svg class="md-alert-ico" viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polygon points="7.86 2 16.14 2 22 7.86 22 16.14 16.14 22 7.86 22 2 16.14 2 7.86 7.86 2"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/></svg>'
  }
};

function renderBlocks(
  text: string,
  inlineCodeRaw: string[],
  imageBaseUrl?: string,
  resolveImageUrl?: (src: string) => string | null
): string {
  const lines = text.split('\n');
  const htmlParts: string[] = [];
  const usedHeadingIds = new Map<string, number>();
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Standalone fenced code block placeholder
    if (CODEBLOCK_LINE_RE.test(trimmed)) {
      htmlParts.push(trimmed);
      i += 1;
      continue;
    }

    // Horizontal rule
    if (HR_RE.test(trimmed)) {
      htmlParts.push('<hr>');
      i += 1;
      continue;
    }

    // Headings h1-h6 with deterministic anchor IDs
    const headingMatch = trimmed.match(HEADING_RE);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const rawContent = headingMatch[2].trim();
      const restoredForSlug = rawContent.replace(
        /@@INLINECODE_(\d+)@@/g,
        (_m, idxStr: string) => inlineCodeRaw[Number(idxStr)] ?? ''
      );
      const plainHeading = stripInlineSyntaxForPlainText(
        unescapeBasicEntities(restoredForSlug)
      );
      const id = slugifyHeading(plainHeading, usedHeadingIds);
      htmlParts.push(
        `<h${level} id="${escapeAttr(id)}">${formatInline(rawContent, imageBaseUrl, inlineCodeRaw, resolveImageUrl)}</h${level}>`
      );
      i += 1;
      continue;
    }

    // GFM Table
    if (trimmed.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const headers = splitTableRow(trimmed);
      const alignments = parseTableAlignments(lines[i + 1]);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length) {
        const rowLine = lines[i].trim();
        if (!rowLine || !rowLine.includes('|') || CODEBLOCK_LINE_RE.test(rowLine)) break;
        rows.push(splitTableRow(rowLine));
        i += 1;
      }
      const thHtml = headers
        .map((cell, idx) => {
          const align = alignments[idx] || 'left';
          const style = align !== 'left' ? ` style="text-align:${align}"` : '';
          return `<th scope="col"${style}>${formatInline(cell, imageBaseUrl, inlineCodeRaw, resolveImageUrl)}</th>`;
        })
        .join('');
      const tbodyHtml = rows
        .map((row) => {
          const tds = headers
            .map((_, idx) => {
              const align = alignments[idx] || 'left';
              const style = align !== 'left' ? ` style="text-align:${align}"` : '';
              return `<td${style}>${formatInline(row[idx] ?? '', imageBaseUrl, inlineCodeRaw, resolveImageUrl)}</td>`;
            })
            .join('');
          return `<tr>${tds}</tr>`;
        })
        .join('');
      htmlParts.push(
        `<div class="md-table-wrap"><table><thead><tr>${thHtml}</tr></thead><tbody>${tbodyHtml}</tbody></table></div>`
      );
      continue;
    }

    // Blockquote (including GFM alerts: > [!NOTE], > [!TIP], > [!IMPORTANT], > [!WARNING], > [!CAUTION])
    if (BLOCKQUOTE_RE.test(line)) {
      const rawQuoteLines: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(BLOCKQUOTE_RE);
        if (!m) break;
        rawQuoteLines.push(m[1]);
        i += 1;
      }
      const alertMatch = rawQuoteLines[0]?.trim().match(GFM_ALERT_HEADER_RE);
      if (alertMatch && rawQuoteLines.length > 1) {
        const alertKey = alertMatch[1].toLowerCase();
        const meta = GFM_ALERT_META[alertKey] ?? GFM_ALERT_META.note;
        const bodyLines = rawQuoteLines
          .slice(1)
          .map((q) => formatInline(q, imageBaseUrl, inlineCodeRaw, resolveImageUrl));
        htmlParts.push(
          `<div class="md-alert md-alert-${alertKey}" role="note">` +
            `<div class="md-alert-title">${meta.icon}<span>${meta.label}</span></div>` +
            `<div class="md-alert-body">${bodyLines.join('<br>')}</div>` +
            `</div>`
        );
      } else {
        const quoteLines = rawQuoteLines.map((q) =>
          formatInline(q, imageBaseUrl, inlineCodeRaw, resolveImageUrl)
        );
        htmlParts.push(`<blockquote>${quoteLines.join('<br>')}</blockquote>`);
      }
      continue;
    }

    // Lists (nested ul/ol + task lists)
    if (LIST_ITEM_RE.test(line)) {
      const { html, nextIndex } = renderListBlock(
        lines,
        i,
        imageBaseUrl,
        inlineCodeRaw,
        resolveImageUrl
      );
      htmlParts.push(html);
      i = nextIndex;
      continue;
    }

    // Paragraph (accumulate until blank line or next block construct)
    const paraLines: string[] = [];
    while (i < lines.length) {
      const cur = lines[i];
      const curTrim = cur.trim();
      if (
        !curTrim ||
        CODEBLOCK_LINE_RE.test(curTrim) ||
        HR_RE.test(curTrim) ||
        HEADING_RE.test(curTrim) ||
        BLOCKQUOTE_RE.test(cur) ||
        LIST_ITEM_RE.test(cur) ||
        (curTrim.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
      ) {
        break;
      }
      paraLines.push(formatInline(cur, imageBaseUrl, inlineCodeRaw, resolveImageUrl));
      i += 1;
    }
    if (paraLines.length > 0) {
      htmlParts.push(`<p>${paraLines.join('<br>')}</p>`);
    }
  }

  return htmlParts.join('');
}

const FENCE_OPEN_FULL_RE = /^[ \t]*(`{3,})([^`]*)$/;

function parseFenceOpenLine(line: string): { len: number; lang: string } | null {
  const m = line.match(FENCE_OPEN_FULL_RE);
  if (!m) return null;
  const lang = m[2].trim().split(/\s+/)[0] ?? '';
  return { len: m[1].length, lang };
}

function isFenceCloseLine(line: string, fenceLen: number): boolean {
  const run = line.match(/^[ \t]*(`+)[ \t]*$/)?.[1].length ?? 0;
  return run >= fenceLen;
}

export function closeOpenFence(text: string): string {
  const lines = text.split('\n');
  let activeFenceLen = 0;
  for (const line of lines) {
    if (activeFenceLen > 0) {
      if (isFenceCloseLine(line, activeFenceLen)) {
        activeFenceLen = 0;
      }
    } else {
      const opened = parseFenceOpenLine(line);
      if (opened) {
        activeFenceLen = opened.len;
      }
    }
  }
  if (activeFenceLen === 0) return text;
  const fence = '`'.repeat(activeFenceLen);
  return text.endsWith('\n') ? text + fence : `${text}\n${fence}`;
}

export interface StreamingMarkdownBlocks {
  completed: string[];
  tail: string;
}

/**
 * Splits a streaming markdown string into finalized top-level blocks (`completed`)
 * and the still-growing trailing block (`tail`).
 *
 * - Never splits inside an open fenced code block (blank lines inside fences stay
 *   part of the fence, and an unclosed fence stays in `tail` so `closeOpenFence`
 *   renders it stably).
 * - Seals a closed fenced code block as soon as its closing fence line is followed
 *   by a newline/subsequent line.
 * - Keeps loose lists (list items separated by blank lines) together in a single
 *   block so ordered list numbering is preserved.
 */
export function splitStreamingMarkdownBlocks(input: string): StreamingMarkdownBlocks {
  if (!input) return { completed: [], tail: '' };
  const normalized = input.replace(/\r\n/g, '\n');
  const lines = normalized.split('\n');

  const completed: string[] = [];
  let currentLines: string[] = [];
  let fenceLen = 0;
  let currentIsList = false;

  const flushCurrent = () => {
    const joined = currentLines.join('\n').replace(/\n+$/, '');
    if (joined.trim().length > 0) {
      completed.push(joined);
    }
    currentLines = [];
    currentIsList = false;
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const isLastElement = i === lines.length - 1;

    if (fenceLen > 0) {
      currentLines.push(line);
      if (isFenceCloseLine(line, fenceLen)) {
        fenceLen = 0;
        if (!isLastElement) {
          flushCurrent();
        }
      }
      continue;
    }

    const opened = parseFenceOpenLine(line);
    if (opened) {
      if (currentLines.length > 0) {
        flushCurrent();
      }
      fenceLen = opened.len;
      currentLines = [line];
      continue;
    }

    if (line.trim() === '') {
      if (isLastElement) {
        if (currentLines.length > 0) {
          currentLines.push(line);
        }
        continue;
      }

      if (currentLines.length === 0) {
        continue;
      }

      if (currentIsList) {
        let nextNonBlank = i + 1;
        while (nextNonBlank < lines.length && lines[nextNonBlank].trim() === '') {
          nextNonBlank += 1;
        }
        if (nextNonBlank >= lines.length) {
          // Stream currently ends with a blank line after a list; keep in tail in case another item follows.
          currentLines.push(line);
          continue;
        }
        if (LIST_ITEM_RE.test(lines[nextNonBlank])) {
          // Loose list continues: preserve one blank line and keep in the same block.
          currentLines.push('');
          i = nextNonBlank - 1;
          continue;
        }
      }

      flushCurrent();
      continue;
    }

    if (currentLines.length === 0) {
      currentIsList = LIST_ITEM_RE.test(line);
    }
    currentLines.push(line);
  }

  const tail = currentLines.join('\n');
  return {
    completed,
    tail: tail.trim().length > 0 ? tail : ''
  };
}

const FENCE_LANG_ALIASES: Record<string, string> = {
  rust: 'rust',
  typescript: 'typescript',
  javascript: 'javascript',
  html: 'xml',
  xml: 'xml',
  svelte: 'svelte',
  css: 'css',
  scss: 'scss',
  json: 'json',
  python: 'python',
  go: 'go',
  golang: 'go',
  swift: 'swift',
  kotlin: 'kotlin',
  java: 'java',
  ruby: 'ruby',
  sql: 'sql',
  shell: 'bash',
  console: 'bash',
  bash: 'bash',
  sh: 'bash',
  zsh: 'bash',
  yaml: 'yaml',
  toml: 'ini',
  ini: 'ini',
  markdown: 'markdown',
  c: 'c',
  cpp: 'cpp',
  'c++': 'cpp',
  csharp: 'csharp',
  'c#': 'csharp',
  php: 'php',
  dockerfile: 'dockerfile',
  docker: 'dockerfile',
  graphql: 'graphql'
};

function resolveFenceLanguage(lang: string): string | null {
  const lower = lang.toLowerCase();
  if (!lower) return null;
  return FENCE_LANG_ALIASES[lower] ?? detectLanguageFromPath(`file.${lower}`);
}

function renderCodeLines(lang: string, rawCode: string): string {
  const lower = lang.toLowerCase();
  if (lower === 'diff' || lower === 'patch') {
    return rawCode
      .split('\n')
      .map((line) => {
        const escaped = escapeHtml(line);
        if (line.startsWith('+') && !line.startsWith('+++')) {
          return `<span class="md-diff-add">${escaped}</span>`;
        }
        if (line.startsWith('-') && !line.startsWith('---')) {
          return `<span class="md-diff-del">${escaped}</span>`;
        }
        if (line.startsWith('@@')) return `<span class="md-diff-hunk">${escaped}</span>`;
        return escaped;
      })
      .join('\n');
  }
  const hlLang = resolveFenceLanguage(lang);
  if (!hlLang) return escapeHtml(rawCode);
  // highlight.ts works line-by-line (shared with the diff viewer); multi-line
  // strings/comments lose some colour but stay correctly escaped.
  return rawCode
    .split('\n')
    .map((line) => highlightDiffLine(line, hlLang))
    .join('\n');
}

function renderMermaidBlock(rawCode: string, closed: boolean): string {
  if (!closed) {
    return (
      `<div class="md-mermaid is-streaming" data-md-mermaid="streaming">` +
      `<div class="md-mermaid-header"><span class="code-lang">mermaid</span>` +
      `<div class="code-header-actions"><span class="md-mermaid-status">Streaming…</span>` +
      `<button type="button" class="code-copy-btn" data-code="${escapeAttr(rawCode)}" aria-label="Copy mermaid source">Copy</button></div></div>` +
      `<pre class="md-mermaid-source" data-mermaid-code="true" tabindex="0" aria-label="mermaid source code"><code class="hljs">${escapeHtml(rawCode)}</code></pre>` +
      `</div>`
    );
  }
  return (
    `<div class="md-mermaid" data-md-mermaid="true" data-mermaid-source="${escapeAttr(rawCode)}">` +
    `<div class="md-mermaid-header"><span class="code-lang">mermaid</span>` +
    `<div class="code-header-actions">` +
    `<button type="button" class="md-mermaid-toggle-btn" data-mermaid-toggle="true" aria-pressed="false" aria-label="Show mermaid source">Code</button>` +
    `<button type="button" class="code-copy-btn" data-code="${escapeAttr(rawCode)}" aria-label="Copy mermaid source">Copy</button>` +
    `</div></div>` +
    `<div class="md-mermaid-stage" data-mermaid-stage="true"><div class="md-mermaid-loading">Rendering diagram…</div></div>` +
    `<div class="md-mermaid-error" data-mermaid-error="true" role="alert" hidden></div>` +
    `<pre class="md-mermaid-source" data-mermaid-code="true" hidden tabindex="0" aria-label="mermaid source code"><code class="hljs">${escapeHtml(rawCode)}</code></pre>` +
    `</div>`
  );
}

const SHELL_CODE_LANGS = new Set(['bash', 'sh', 'zsh', 'shell', 'console', 'terminal']);

function renderCodeBlock(lang: string, rawCode: string): string {
  const langLabel = lang ? escapeHtml(lang) : 'code';
  const langLower = lang.toLowerCase();
  const langClass = lang ? ` language-${escapeAttr(langLower)}` : '';
  const runBtnHtml = SHELL_CODE_LANGS.has(langLower)
    ? `<button type="button" class="code-run-btn" data-code="${escapeAttr(rawCode)}" aria-label="Run ${langLabel} command in terminal">Run</button>`
    : '';
  return (
    `<div class="code-block">` +
    `<div class="code-header"><span class="code-lang">${langLabel}</span>` +
    `<div class="code-header-actions">${runBtnHtml}<button type="button" class="code-copy-btn" data-code="${escapeAttr(rawCode)}" aria-label="Copy ${langLabel} code">Copy</button></div></div>` +
    `<pre tabindex="0" aria-label="${langLabel} code block"><code class="hljs${langClass}">${renderCodeLines(lang, rawCode)}</code></pre>` +
    `</div>`
  );
}

const COPY_FEEDBACK_MS = 1500;

async function runCopyWithFeedback(
  btn: HTMLButtonElement,
  copy: NonNullable<MarkdownClickHandlers['onCopyCode']>,
  code: string
) {
  let ok: boolean;
  try {
    ok = (await copy(code)) !== false;
  } catch {
    ok = false;
  }
  if (!btn.isConnected) return;
  const label = btn.getAttribute('aria-label') ?? 'Copy code';
  if (!btn.dataset.idleLabel) btn.dataset.idleLabel = label;
  btn.textContent = ok ? 'Copied ✓' : 'Copy failed';
  btn.classList.toggle('copied', ok);
  btn.classList.toggle('copy-failed', !ok);
  btn.setAttribute('aria-label', ok ? 'Code copied' : 'Copy failed');
  const prevTimer = Number(btn.dataset.feedbackTimer);
  if (prevTimer) window.clearTimeout(prevTimer);
  btn.dataset.feedbackTimer = String(
    window.setTimeout(() => {
      btn.textContent = 'Copy';
      btn.classList.remove('copied', 'copy-failed');
      btn.setAttribute('aria-label', btn.dataset.idleLabel ?? 'Copy code');
      delete btn.dataset.feedbackTimer;
    }, COPY_FEEDBACK_MS)
  );
}

const CAROUSEL_SLIDE_SEP_RE = /^\s*<!--\s*slide\s*-->\s*$/i;
const STANDALONE_IMAGE_RE =
  /^!\[([^\]]*)\]\((?:<([^>\n]+)>|((?:[^()\n]|\([^()\n]*\))+))\)$/;

export interface MarkdownCarouselSlide {
  raw: string;
  html: string;
  image?: {
    src: string;
    rawSrc: string;
    alt: string;
  };
}

export function splitCarouselSlides(rawBody: string): string[] {
  const lines = rawBody.replace(/\r\n/g, '\n').split('\n');
  const slides: string[] = [];
  let current: string[] = [];
  let nestedFenceLen = 0;

  for (const line of lines) {
    if (nestedFenceLen > 0) {
      current.push(line);
      if (isFenceCloseLine(line, nestedFenceLen)) {
        nestedFenceLen = 0;
      }
      continue;
    }
    const opened = parseFenceOpenLine(line);
    if (opened) {
      nestedFenceLen = opened.len;
      current.push(line);
      continue;
    }
    if (CAROUSEL_SLIDE_SEP_RE.test(line)) {
      const joined = current.join('\n').trim();
      if (joined) slides.push(joined);
      current = [];
      continue;
    }
    current.push(line);
  }

  const tail = current.join('\n').trim();
  if (tail) slides.push(tail);
  return slides;
}

export function parseCarouselSlides(
  rawBody: string,
  options?: Pick<RenderMarkdownOptions, 'imageBaseUrl' | 'resolveImageUrl' | 'domainChips'>
): MarkdownCarouselSlide[] {
  return splitCarouselSlides(rawBody).map((slideRaw) => {
    const trimmed = slideRaw.trim();
    const imgMatch = !trimmed.includes('\n') ? trimmed.match(STANDALONE_IMAGE_RE) : null;
    if (imgMatch) {
      const alt = imgMatch[1] ?? '';
      const rawDest = imgMatch[2] ?? imgMatch[3] ?? '';
      const safeSrc = sanitizeImageSrc(rawDest, options?.imageBaseUrl, options?.resolveImageUrl);
      if (safeSrc) {
        const cleanDest = extractImageDestination(rawDest);
        const captionHtml = alt.trim()
          ? `<figcaption class="md-figure-caption">${escapeHtml(alt.trim())}</figcaption>`
          : '';
        return {
          raw: slideRaw,
          html: `<figure class="md-figure"><img class="md-img" src="${escapeAttr(safeSrc)}" alt="${escapeAttr(alt)}" data-md-img="true" loading="lazy">${captionHtml}</figure>`,
          image: {
            src: safeSrc,
            rawSrc: cleanDest,
            alt
          }
        };
      }
    }
    return {
      raw: slideRaw,
      html: renderCore(slideRaw, options)
    };
  });
}

function renderCarouselBlock(rawBody: string, options?: RenderMarkdownOptions): string {
  const slides = parseCarouselSlides(rawBody, {
    imageBaseUrl: options?.imageBaseUrl,
    resolveImageUrl: options?.resolveImageUrl,
    domainChips: options?.domainChips
  });
  if (slides.length === 0) return '';

  const slidesHtml = slides
    .map(
      (slide, idx) =>
        `<div class="md-carousel-slide${idx === 0 ? ' is-active' : ''}" data-slide-index="${idx}"${idx === 0 ? '' : ' hidden'}>${slide.html}</div>`
    )
    .join('');

  if (slides.length === 1) {
    return `<div class="md-carousel is-single" data-md-carousel="true" data-active-slide="0">${slidesHtml}</div>`;
  }

  const dotsHtml = slides
    .map(
      (_, idx) =>
        `<button type="button" class="md-carousel-dot${idx === 0 ? ' is-active' : ''}" data-carousel-goto="${idx}" aria-label="Go to slide ${idx + 1}" aria-pressed="${idx === 0 ? 'true' : 'false'}"></button>`
    )
    .join('');

  return (
    `<div class="md-carousel" data-md-carousel="true" data-active-slide="0" data-slide-count="${slides.length}">` +
    `<div class="md-carousel-track">${slidesHtml}</div>` +
    `<div class="md-carousel-controls">` +
    `<button type="button" class="md-carousel-nav" data-carousel-step="-1" aria-label="Previous slide">‹ Prev</button>` +
    `<div class="md-carousel-dots">${dotsHtml}</div>` +
    `<span class="md-carousel-counter">1 / ${slides.length}</span>` +
    `<button type="button" class="md-carousel-nav" data-carousel-step="1" aria-label="Next slide">Next ›</button>` +
    `</div>` +
    `</div>`
  );
}

function extractFencedBlocks(
  text: string,
  onBlock: (lang: string, body: string, closed: boolean) => string
): string {
  const lines = text.split('\n');
  const out: string[] = [];
  let i = 0;

  while (i < lines.length) {
    const opened = parseFenceOpenLine(lines[i]);
    if (!opened) {
      out.push(lines[i]);
      i += 1;
      continue;
    }
    const bodyLines: string[] = [];
    i += 1;
    while (i < lines.length && !isFenceCloseLine(lines[i], opened.len)) {
      bodyLines.push(lines[i]);
      i += 1;
    }
    const closed = i < lines.length;
    if (closed) {
      i += 1; // consume closing fence
    } else if (bodyLines.length > 0 && bodyLines[bodyLines.length - 1] === '') {
      // Match closeOpenFence() behavior when an unclosed fence ends with a trailing newline.
      bodyLines.pop();
    }
    out.push('');
    out.push(onBlock(opened.lang, bodyLines.join('\n'), closed));
    out.push('');
  }

  return out.join('\n');
}

function renderCore(input: string, options?: RenderMarkdownOptions): string {
  if (!input) return '';
  const prevDomainChips = renderDomainChips;
  renderDomainChips = options?.domainChips === true;
  try {
    return renderCoreInner(input, options);
  } finally {
    renderDomainChips = prevDomainChips;
  }
}

function renderCoreInner(input: string, options?: RenderMarkdownOptions): string {

  // Normalize CRLF -> LF
  let text = input.replace(/\r\n/g, '\n');

  // 1. Protect fenced code blocks, carousel blocks & mermaid blocks FIRST so inner content is
  // untouched by outer formatting. Unclosed fences are still extracted (mirroring closeOpenFence)
  // while preserving `closed` so streaming mermaid fences stay visible source instead of erroring.
  const codeBlocks: string[] = [];
  text = extractFencedBlocks(text, (lang, code, closed) => {
    const idx = codeBlocks.length;
    const lower = lang.toLowerCase();
    if (lower === 'carousel') {
      codeBlocks.push(renderCarouselBlock(code, options));
    } else if (lower === 'mermaid') {
      codeBlocks.push(renderMermaidBlock(code, closed));
    } else {
      codeBlocks.push(renderCodeBlock(lang, code));
    }
    return `@@CODEBLOCK_${idx}@@`;
  });

  // 2. Protect inline code BEFORE escaping and before bold/italic/strikethrough/mentions
  const inlineCodes: string[] = [];
  const inlineCodeRaw: string[] = [];
  text = text.replace(/`([^`\n]+)`/g, (_m, code: string) => {
    const idx = inlineCodes.length;
    inlineCodeRaw.push(code);
    inlineCodes.push(`<code>${escapeHtml(code)}</code>`);
    return `@@INLINECODE_${idx}@@`;
  });

  // 3. Escape remaining HTML
  text = escapeHtml(text);

  // 3.5 Inline @context reference pills (ticket, project, chat, person) BEFORE generic @mentions
  const ctxRefPlaceholders: string[] = [];
  if (options?.contextRefs && options.contextRefs.length > 0) {
    interface RefMatcher {
      refIndex: number;
      pattern: string;
      ref: ContextRef;
    }
    const matchers: RefMatcher[] = [];
    const seenPatterns = new Set<string>();
    const addMatcher = (refIndex: number, rawPattern: string, ref: ContextRef) => {
      const trimmed = rawPattern.trim();
      if (!trimmed) return;
      const escaped = escapeHtml(trimmed);
      const key = escaped.toLowerCase();
      if (seenPatterns.has(key)) return;
      seenPatterns.add(key);
      matchers.push({ refIndex, pattern: escaped, ref });
    };

    options.contextRefs.forEach((ref, refIndex) => {
      const label = (ref.label || '').trim();
      if (!label) return;
      if (ref.kind === 'ticket') {
        const { code } = parseTicketRefLabel(ref);
        addMatcher(refIndex, `@${label}`, ref);
        if (code && code.toLowerCase() !== label.toLowerCase()) {
          addMatcher(refIndex, `@${code}`, ref);
        }
        if (/^[A-Z][A-Z0-9]*-\d+$/i.test(code)) {
          addMatcher(refIndex, code, ref);
        }
      } else if (ref.kind === 'chat') {
        addMatcher(refIndex, `@${label}`, ref);
        addMatcher(refIndex, `#${label}`, ref);
      } else {
        addMatcher(refIndex, `@${label}`, ref);
      }
    });

    // Match longest patterns first so multi-word names and @-prefixed tokens win
    matchers.sort((a, b) => b.pattern.length - a.pattern.length);

    const buildInlineRefHtml = (ref: ContextRef, refIndex: number): string => {
      if (ref.kind === 'ticket') {
        const { code, title } = parseTicketRefLabel(ref);
        const tooltip = title ? `${code} — ${title}` : code;
        const aria = `Preview Linear ticket ${tooltip}`;
        const icon =
          '<svg class="icr-ico" viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 9a3 3 0 0 1 0 6v2a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-2a3 3 0 0 1 0-6V7a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2Z"/><path d="M13 5v2"/><path d="M13 17v2"/><path d="M13 11v2"/></svg>';
        const titleHtml = title
          ? `<span class="icr-sep" aria-hidden="true">·</span><span class="icr-title">${escapeHtml(title)}</span>`
          : '';
        return `<button type="button" class="inline-ctx-ref is-ticket" data-ctx-ref-idx="${refIndex}" title="${escapeAttr(tooltip)}" aria-label="${escapeAttr(aria)}">${icon}<span class="icr-id">${escapeHtml(code)}</span>${titleHtml}</button>`;
      }
      if (ref.kind === 'project') {
        const tooltip = ref.subtitle ? `${ref.label} — ${ref.subtitle}` : ref.label;
        const aria = `Preview project ${ref.label}`;
        const icon =
          '<svg class="icr-ico" viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>';
        return `<button type="button" class="inline-ctx-ref is-project" data-ctx-ref-idx="${refIndex}" title="${escapeAttr(tooltip)}" aria-label="${escapeAttr(aria)}">${icon}<span class="icr-name">${escapeHtml(ref.label)}</span></button>`;
      }
      if (ref.kind === 'chat') {
        const displayTitle = (ref.subtitle || '').trim() || ref.label;
        const tooltip = ref.subtitle ? `#${ref.label} — ${ref.subtitle}` : `#${ref.label}`;
        const aria = `Preview chat ${tooltip}`;
        return `<button type="button" class="inline-ctx-ref is-chat" data-ctx-ref-idx="${refIndex}" title="${escapeAttr(tooltip)}" aria-label="${escapeAttr(aria)}"><span class="icr-glyph" aria-hidden="true">#</span><span class="icr-name">${escapeHtml(displayTitle)}</span></button>`;
      }
      const tooltip = ref.subtitle ? `${ref.label} (${ref.subtitle})` : ref.label;
      const aria = `Preview teammate ${ref.label}`;
      return `<button type="button" class="inline-ctx-ref is-person" data-ctx-ref-idx="${refIndex}" title="${escapeAttr(tooltip)}" aria-label="${escapeAttr(aria)}"><span class="icr-glyph" aria-hidden="true">@</span><span class="icr-name">${escapeHtml(ref.label)}</span></button>`;
    };

    for (const m of matchers) {
      const re = new RegExp(
        `(^|[\\s([{'"]|&quot;|&lt;)(${escapeRegExp(m.pattern)})(?=$|[\\s.,!?:;)\\}'"]|&quot;|&gt;|\\](?!\\())`,
        'gi'
      );
      text = text.replace(re, (_full, prefix: string) => {
        const placeholderIdx = ctxRefPlaceholders.length;
        ctxRefPlaceholders.push(buildInlineRefHtml(m.ref, m.refIndex));
        options.matchedRefIndices?.add(m.refIndex);
        return `${prefix}\uE000CTXREF_${placeholderIdx}\uE001`;
      });
    }
  }

  // 4. Optional @mention highlighting for threads (using dynamic botNames)
  const mentionPlaceholders: string[] = [];
  if (options?.enableMentions) {
    const nameRe = options.botNames?.length ? getBotNamesRegex(options.botNames) : null;
    if (nameRe) {
      nameRe.lastIndex = 0;
      text = text.replace(nameRe, (_m, prefix: string, mention: string) => {
        const idx = mentionPlaceholders.length;
        mentionPlaceholders.push(`<span class="mention-pill">${mention}</span>`);
        return `${prefix}@@MENTION_${idx}@@`;
      });
    }

    // Single-word @mentions (e.g. @all, @everyone, @channel, @bot_handle)
    text = text.replace(
      /(^|[\s([{"'])(@[A-Za-z0-9][A-Za-z0-9_-]{0,31})(?=$|[\s.,!?:;)\]}"'])/g,
      (_m, prefix: string, mention: string) => {
        const idx = mentionPlaceholders.length;
        const isAll = /^@(all|everyone|channel)$/i.test(mention);
        mentionPlaceholders.push(
          `<span class="mention-pill${isAll ? ' mention-all' : ''}">${mention}</span>`
        );
        return `${prefix}@@MENTION_${idx}@@`;
      }
    );
  }

  // 5. Render blocks and inline formatting
  let html = renderBlocks(text, inlineCodeRaw, options?.imageBaseUrl, options?.resolveImageUrl);

  // 6. Restore placeholders (use callback to avoid $-replacement issues)
  ctxRefPlaceholders.forEach((pill, idx) => {
    html = html.replace(`\uE000CTXREF_${idx}\uE001`, () => pill);
  });
  mentionPlaceholders.forEach((pill, idx) => {
    html = html.replace(`@@MENTION_${idx}@@`, () => pill);
  });
  inlineCodes.forEach((code, idx) => {
    html = html.replace(`@@INLINECODE_${idx}@@`, () => code);
  });
  codeBlocks.forEach((block, idx) => {
    html = html.replace(`@@CODEBLOCK_${idx}@@`, () => block);
  });

  return html;
}

export function extractMarkdownHeadings(input: string): MarkdownHeading[] {
  if (!input) return [];
  const normalized = input.replace(/\r\n/g, '\n');
  // Strip fenced blocks (including 4+ backtick fences) so `#` lines inside them are never headings
  const lines = normalized.split('\n');
  const usedIds = new Map<string, number>();
  const headings: MarkdownHeading[] = [];
  let activeFenceLen = 0;

  for (const line of lines) {
    if (activeFenceLen > 0) {
      if (isFenceCloseLine(line, activeFenceLen)) {
        activeFenceLen = 0;
      }
      continue;
    }
    const opened = parseFenceOpenLine(line);
    if (opened) {
      activeFenceLen = opened.len;
      continue;
    }
    const trimmed = line.trim();
    const match = trimmed.match(HEADING_RE);
    if (!match) continue;
    const level = match[1].length;
    const plain = stripInlineSyntaxForPlainText(match[2].trim());
    if (!plain) continue;
    const id = slugifyHeading(plain, usedIds);
    headings.push({ id, level, text: plain });
  }

  return headings;
}

export type MarkdownDocBlockKind =
  | 'heading'
  | 'paragraph'
  | 'list'
  | 'code'
  | 'carousel'
  | 'blockquote'
  | 'table'
  | 'hr';

export interface MarkdownDocBlock {
  blockIndex: number;
  kind: MarkdownDocBlockKind;
  /** 1-based, inclusive */
  lineStart: number;
  lineEnd: number;
  /** Nearest heading text at or above this block (the block's own text for headings). */
  heading: string | null;
  /** Slug of `heading`, identical to `extractMarkdownHeadings` ids. */
  headingId: string | null;
  raw: string;
  html: string;
  /** Parsed slides when `kind === 'carousel'`. */
  slides?: MarkdownCarouselSlide[];
}

const BLOCK_QUOTE_RE = /^\s*>/;

export interface SplitMarkdownOptions {
  imageBaseUrl?: string;
  resolveImageUrl?: (src: string) => string | null;
}

/**
 * Splits a document into top-level blocks mirroring how `renderMarkdown` groups lines,
 * with exact 1-based line ranges so inline comments can anchor deterministically.
 */
export function splitMarkdownIntoBlocks(
  content: string,
  options?: SplitMarkdownOptions
): MarkdownDocBlock[] {
  if (!content) return [];
  const lines = content.replace(/\r\n/g, '\n').split('\n');
  const blocks: MarkdownDocBlock[] = [];
  const usedHeadingIds = new Map<string, number>();
  let currentHeading: string | null = null;
  let currentHeadingId: string | null = null;
  let i = 0;

  const renderOpts =
    options?.imageBaseUrl || options?.resolveImageUrl
      ? { imageBaseUrl: options.imageBaseUrl, resolveImageUrl: options.resolveImageUrl }
      : undefined;

  const pushBlock = (
    kind: MarkdownDocBlockKind,
    start: number,
    end: number,
    slides?: MarkdownCarouselSlide[]
  ) => {
    const raw = lines.slice(start, end + 1).join('\n');
    let html = kind === 'carousel' ? '' : renderMarkdown(raw, renderOpts);
    if (kind === 'heading') {
      const match = raw.trim().match(HEADING_RE);
      const plain = match ? stripInlineSyntaxForPlainText(match[2].trim()) : '';
      if (plain) {
        currentHeading = plain;
        currentHeadingId = slugifyHeading(plain, usedHeadingIds);
        html = html.replace(/^<h([1-6]) id="[^"]*"/, `<h$1 id="${escapeAttr(currentHeadingId)}"`);
      }
    }
    blocks.push({
      blockIndex: blocks.length,
      kind,
      lineStart: start + 1,
      lineEnd: end + 1,
      heading: currentHeading,
      headingId: currentHeadingId,
      raw,
      html,
      ...(slides ? { slides } : {})
    });
  };

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed) {
      i += 1;
      continue;
    }

    const openedFence = parseFenceOpenLine(line);
    if (openedFence) {
      const start = i;
      i += 1;
      while (i < lines.length && !isFenceCloseLine(lines[i], openedFence.len)) i += 1;
      const closed = i < lines.length;
      const end = Math.min(i, lines.length - 1);
      i = end + 1;
      if (openedFence.lang.toLowerCase() === 'carousel') {
        const bodyEnd = closed ? end : end + 1;
        const body = lines.slice(start + 1, bodyEnd).join('\n');
        const slides = parseCarouselSlides(body, renderOpts);
        pushBlock('carousel', start, end, slides);
      } else {
        pushBlock('code', start, end);
      }
      continue;
    }

    if (HR_RE.test(trimmed)) {
      pushBlock('hr', i, i);
      i += 1;
      continue;
    }

    if (HEADING_RE.test(trimmed)) {
      pushBlock('heading', i, i);
      i += 1;
      continue;
    }

    if (trimmed.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1])) {
      const start = i;
      i += 2;
      while (i < lines.length) {
        const row = lines[i].trim();
        if (!row || !row.includes('|') || parseFenceOpenLine(lines[i]) !== null) break;
        i += 1;
      }
      pushBlock('table', start, i - 1);
      continue;
    }

    if (BLOCK_QUOTE_RE.test(line)) {
      const start = i;
      while (i < lines.length && BLOCK_QUOTE_RE.test(lines[i])) i += 1;
      pushBlock('blockquote', start, i - 1);
      continue;
    }

    if (LIST_ITEM_RE.test(line)) {
      const start = i;
      let end = i;
      while (i < lines.length) {
        if (LIST_ITEM_RE.test(lines[i])) {
          end = i;
          i += 1;
          continue;
        }
        if (lines[i].trim() === '') {
          let next = i + 1;
          while (next < lines.length && lines[next].trim() === '') next += 1;
          if (next < lines.length && LIST_ITEM_RE.test(lines[next])) {
            i = next;
            continue;
          }
        }
        break;
      }
      pushBlock('list', start, end);
      continue;
    }

    const start = i;
    while (i < lines.length) {
      const cur = lines[i];
      const curTrim = cur.trim();
      if (
        !curTrim ||
        parseFenceOpenLine(cur) !== null ||
        HR_RE.test(curTrim) ||
        HEADING_RE.test(curTrim) ||
        BLOCK_QUOTE_RE.test(cur) ||
        LIST_ITEM_RE.test(cur) ||
        (curTrim.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
      ) {
        break;
      }
      i += 1;
    }
    pushBlock('paragraph', start, i - 1);
  }

  return blocks;
}

export function stripMarkdownForPlainText(raw: string): string {
  return stripInlineSyntaxForPlainText(raw);
}

function setDomCarouselSlide(carousel: HTMLElement, nextIndex: number) {
  const slides = Array.from(carousel.querySelectorAll<HTMLElement>(':scope > .md-carousel-track > .md-carousel-slide'));
  if (slides.length === 0) return;
  const clamped = ((nextIndex % slides.length) + slides.length) % slides.length;
  carousel.dataset.activeSlide = String(clamped);
  slides.forEach((slide, idx) => {
    const active = idx === clamped;
    slide.classList.toggle('is-active', active);
    slide.hidden = !active;
  });
  const dots = carousel.querySelectorAll<HTMLButtonElement>(':scope > .md-carousel-controls .md-carousel-dot');
  dots.forEach((dot, idx) => {
    const active = idx === clamped;
    dot.classList.toggle('is-active', active);
    dot.setAttribute('aria-pressed', active ? 'true' : 'false');
  });
  const counter = carousel.querySelector<HTMLElement>(':scope > .md-carousel-controls .md-carousel-counter');
  if (counter) counter.textContent = `${clamped + 1} / ${slides.length}`;
}

export function handleMarkdownClickEvent(
  e: MouseEvent,
  handlers: MarkdownClickHandlers
): boolean {
  const target = e.target as HTMLElement | null;
  if (!target) return false;

  const carouselNav = target.closest<HTMLButtonElement>('button[data-carousel-step]');
  if (carouselNav) {
    const carousel = carouselNav.closest<HTMLElement>('[data-md-carousel="true"]');
    if (carousel) {
      e.preventDefault();
      e.stopPropagation();
      const current = Number.parseInt(carousel.dataset.activeSlide ?? '0', 10) || 0;
      const step = Number.parseInt(carouselNav.dataset.carouselStep ?? '0', 10) || 0;
      setDomCarouselSlide(carousel, current + step);
      return true;
    }
  }

  const carouselDot = target.closest<HTMLButtonElement>('button[data-carousel-goto]');
  if (carouselDot) {
    const carousel = carouselDot.closest<HTMLElement>('[data-md-carousel="true"]');
    if (carousel) {
      e.preventDefault();
      e.stopPropagation();
      const idx = Number.parseInt(carouselDot.dataset.carouselGoto ?? '0', 10) || 0;
      setDomCarouselSlide(carousel, idx);
      return true;
    }
  }

  const imgEl = target.closest<HTMLImageElement>('img[data-md-img="true"]');
  if (imgEl && handlers.onOpenImage) {
    e.preventDefault();
    e.stopPropagation();
    handlers.onOpenImage(imgEl);
    return true;
  }

  const ctxRefBtn = target.closest<HTMLButtonElement>('button.inline-ctx-ref[data-ctx-ref-idx]');
  if (ctxRefBtn) {
    e.preventDefault();
    e.stopPropagation();
    const parsedIdx = Number.parseInt(ctxRefBtn.dataset.ctxRefIdx ?? '', 10);
    if (Number.isFinite(parsedIdx) && parsedIdx >= 0) {
      handlers.onOpenContextRef?.(parsedIdx);
    }
    return true;
  }

  const actionBtn = target.closest<HTMLButtonElement>('button[data-md-action]');
  if (actionBtn) {
    e.preventDefault();
    e.stopPropagation();
    handlers.onAction?.(actionBtn.dataset.mdAction ?? '', actionBtn.dataset.mdActionArg ?? '');
    return true;
  }

  const mermaidToggle = target.closest<HTMLButtonElement>('button[data-mermaid-toggle="true"]');
  if (mermaidToggle) {
    const container = mermaidToggle.closest<HTMLElement>('.md-mermaid');
    if (container) {
      e.preventDefault();
      e.stopPropagation();
      const stageEl = container.querySelector<HTMLElement>('[data-mermaid-stage="true"]');
      const codeEl = container.querySelector<HTMLElement>('[data-mermaid-code="true"]');
      const showSource = container.classList.toggle('is-source');
      if (stageEl) stageEl.hidden = showSource;
      if (codeEl) codeEl.hidden = !showSource;
      mermaidToggle.setAttribute('aria-pressed', showSource ? 'true' : 'false');
      mermaidToggle.setAttribute(
        'aria-label',
        showSource ? 'Show mermaid diagram' : 'Show mermaid source'
      );
      mermaidToggle.textContent = showSource ? 'Diagram' : 'Code';
      return true;
    }
  }

  const runBtn = target.closest<HTMLButtonElement>('.code-run-btn');
  if (runBtn) {
    e.stopPropagation();
    handlers.onRunCode?.(runBtn.dataset.code ?? '', runBtn);
    return true;
  }

  const copyBtn = target.closest<HTMLButtonElement>('.code-copy-btn');
  if (copyBtn) {
    e.stopPropagation();
    if (handlers.onCopyCode) {
      void runCopyWithFeedback(copyBtn, handlers.onCopyCode, copyBtn.dataset.code ?? '');
    }
    return true;
  }

  const fileLink = target.closest<HTMLAnchorElement>('a[data-md-file="true"]');
  if (fileLink) {
    e.preventDefault();
    e.stopPropagation();
    const filePath = fileLink.dataset.filePath || '';
    const rawStart = fileLink.dataset.lineStart;
    const rawEnd = fileLink.dataset.lineEnd;
    const parsedStart = rawStart ? Number.parseInt(rawStart, 10) : NaN;
    const parsedEnd = rawEnd ? Number.parseInt(rawEnd, 10) : NaN;
    const lineStart = Number.isFinite(parsedStart) && parsedStart > 0 ? parsedStart : undefined;
    const lineEnd = Number.isFinite(parsedEnd) && parsedEnd > 0 ? parsedEnd : undefined;
    if (filePath) {
      handlers.onOpenFile?.(filePath, lineStart, lineEnd);
    }
    return true;
  }

  const link = target.closest<HTMLAnchorElement>('a[href]');
  if (link) {
    const href = link.getAttribute('href') || '';
    if (href.startsWith('#')) {
      e.preventDefault();
      e.stopPropagation();
      handlers.onAnchor?.(href.slice(1));
      return true;
    }
    if (/^(?:https?:\/\/|mailto:)/i.test(href)) {
      e.preventDefault();
      e.stopPropagation();
      const openExternal = Boolean(e.metaKey || e.ctrlKey);
      handlers.onOpenUrl?.(href, openExternal);
      return true;
    }
  }

  return false;
}

export function stripAcpActivityMarkers(raw: string): string {
  if (!raw) return '';
  let out = raw
    // Complete _[Thinking...]_ or __[Thinking...]__ markers
    .replace(/_{1,2}\[\s*thinking(?:\.\.\.|…)?\s*\]_{1,2}/gi, '')
    // Complete _[Using tool: ...]_ or __[Using tool: ...]__ markers (including multiline tool titles)
    .replace(/_{1,2}\[\s*using tool:[\s\S]*?\]_{1,2}/gi, '')
    // Complete single-line [Using tool: ...] without trailing underscores
    .replace(/_{1,2}\[\s*using tool:[^\n\]]*\]/gi, '')
    // Truncated / unclosed trailing _[Thinking... or _[Using tool:... markers
    .replace(/_{1,2}\[\s*(?:thinking|using tool:)[^\n]*/gi, '');

  const lines = out.split(/\r?\n/);
  const kept: string[] = [];
  let blankRun = 0;
  for (const line of lines) {
    const trimmed = line.trim();
    const lower = trimmed.toLowerCase();
    if (
      lower === '[thinking...]' ||
      lower === '[thinking…]' ||
      lower.startsWith('[thinking...') ||
      (lower.startsWith('[using tool:') && lower.endsWith(']'))
    ) {
      continue;
    }
    if (!trimmed) {
      blankRun += 1;
      if (blankRun <= 1 && kept.length > 0) kept.push('');
    } else {
      blankRun = 0;
      kept.push(line.replace(/\s+$/, ''));
    }
  }
  return kept.join('\n').trim();
}

export function isTrivialStatusText(raw: string): boolean {
  const cleaned = stripAcpActivityMarkers(raw)
    .trim()
    .replace(/[.!…:\s]+$/g, '')
    .trim()
    .toLowerCase();
  if (!cleaned) return true;
  return (
    cleaned === 'done' ||
    cleaned === 'working on it' ||
    cleaned === 'working' ||
    cleaned === 'completed' ||
    cleaned === 'complete' ||
    cleaned === 'finished' ||
    cleaned === 'ok' ||
    cleaned === 'okay' ||
    cleaned === 'sure' ||
    cleaned === 'got it' ||
    cleaned === 'understood' ||
    cleaned === 'on it' ||
    cleaned === 'acknowledged'
  );
}

function cachedRender(cacheKey: string, compute: () => string): string {
  const hit = markdownCache.get(cacheKey);
  if (hit !== undefined) return hit;
  const html = compute();
  if (markdownCache.size >= MD_CACHE_MAX) {
    const oldest = markdownCache.keys().next().value;
    if (oldest !== undefined) markdownCache.delete(oldest);
  }
  markdownCache.set(cacheKey, html);
  return html;
}

export function clearMarkdownCache(): void {
  markdownCache.clear();
}

export function getMarkdownCacheSize(): number {
  return markdownCache.size;
}

export function renderMarkdown(
  input: string,
  options?: {
    imageBaseUrl?: string;
    resolveImageUrl?: (src: string) => string | null;
    cache?: boolean;
    domainChips?: boolean;
  }
): string {
  if (!input) return '';
  const coreOptions = {
    imageBaseUrl: options?.imageBaseUrl,
    resolveImageUrl: options?.resolveImageUrl,
    domainChips: options?.domainChips
  };
  if (options?.cache === false || options?.resolveImageUrl) {
    return renderCore(stripAcpActivityMarkers(input), coreOptions);
  }
  const base = options?.imageBaseUrl ?? '';
  const prefix = options?.domainChips ? 'mc' : 'm';
  return cachedRender(`${prefix}\0${base}\0${input}`, () =>
    renderCore(stripAcpActivityMarkers(input), coreOptions)
  );
}

export function renderThreadMarkdown(raw: string, botNames?: string[]): string {
  if (!raw) return '';
  const namesKey = botNames?.length ? botNames.join('\x01') : '';
  return cachedRender(`t\0${namesKey}\0${raw}`, () =>
    renderCore(stripAcpActivityMarkers(raw), { enableMentions: true, botNames })
  );
}

export function renderThreadMarkdownWithContextRefs(
  raw: string,
  botNames?: string[],
  contextRefs?: ContextRef[]
): { html: string; matchedIndices: Set<number> } {
  const matchedIndices = new Set<number>();
  if (!raw) return { html: '', matchedIndices };
  if (!contextRefs || contextRefs.length === 0) {
    return { html: renderThreadMarkdown(raw, botNames), matchedIndices };
  }
  const html = renderCore(stripAcpActivityMarkers(raw), {
    enableMentions: true,
    botNames,
    contextRefs,
    matchedRefIndices: matchedIndices
  });
  return { html, matchedIndices };
}

export function formatClockTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return clockTimeFormatter.format(d);
}

export function formatMessageTimestamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  const now = new Date();
  const timeStr = clockTimeFormatter.format(d);

  const sameDay = (a: Date, b: Date) =>
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate();

  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);

  if (sameDay(d, now)) return `Today ${timeStr}`;
  if (sameDay(d, yesterday)) return `Yesterday ${timeStr}`;

  return `${shortDateFormatter.format(d)} ${timeStr}`;
}
