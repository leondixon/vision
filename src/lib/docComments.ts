import {
  isMarkdownFilePath,
  parseFileLinkHref,
  parseMarkdownFileHref,
  parseMarkdownPathRef,
  splitMarkdownIntoBlocks,
  stripMarkdownForPlainText,
  type MarkdownCarouselSlide,
  type MarkdownDocBlock,
  type SplitMarkdownOptions
} from './markdown';
import type { AttachedContextItem, ChatMessage, DocComment } from './types';

export { splitMarkdownIntoBlocks };
export type { MarkdownCarouselSlide, MarkdownDocBlock, SplitMarkdownOptions };

export function isMarkdownPath(path: string): boolean {
  return isMarkdownFilePath(path);
}

function normalizeText(text: string): string {
  return text.replace(/\s+/g, ' ').trim().toLowerCase();
}

function blockContainsText(block: MarkdownDocBlock, needle: string): boolean {
  if (normalizeText(block.raw).includes(needle)) return true;
  return normalizeText(stripMarkdownForPlainText(block.raw)).includes(needle);
}

function anchorDistance(comment: DocComment, block: MarkdownDocBlock): number {
  if (comment.block_index !== null) return Math.abs(block.blockIndex - comment.block_index);
  if (comment.line_start !== null) return Math.abs(block.lineStart - comment.line_start);
  return 0;
}

function closestBlockIndex(comment: DocComment, candidates: MarkdownDocBlock[]): number | null {
  let best: MarkdownDocBlock | null = null;
  let bestDistance = Infinity;
  for (const block of candidates) {
    const distance = anchorDistance(comment, block);
    if (distance < bestDistance) {
      best = block;
      bestDistance = distance;
    }
  }
  return best ? best.blockIndex : null;
}

/**
 * Finds the block a comment belongs to in the current document: quote text first (survives
 * edits above), then line overlap, then block index when the heading still matches.
 * `null` means the comment is orphaned.
 */
export function matchCommentToBlock(
  comment: DocComment,
  blocks: MarkdownDocBlock[]
): number | null {
  if (blocks.length === 0) return null;

  const quote = normalizeText(comment.quote ?? '');
  if (quote) {
    const exact = blocks.filter((block) => blockContainsText(block, quote));
    if (exact.length > 0) return closestBlockIndex(comment, exact);

    // Selections spanning several blocks never fit in one; anchor on their first line.
    const firstLine = normalizeText((comment.quote ?? '').split('\n').find((l) => l.trim()) ?? '');
    if (firstLine && firstLine !== quote) {
      const partial = blocks.filter((block) => blockContainsText(block, firstLine));
      if (partial.length > 0) return closestBlockIndex(comment, partial);
    }
  }

  if (comment.line_start !== null) {
    const start = comment.line_start;
    const end = Math.max(comment.line_end ?? start, start);
    const overlapping = blocks.find((block) => block.lineStart <= end && block.lineEnd >= start);
    if (overlapping) return overlapping.blockIndex;
  }

  if (comment.block_index !== null) {
    const block = blocks[comment.block_index];
    if (block && (comment.heading?.trim() ?? null) === (block.heading?.trim() ?? null)) {
      return block.blockIndex;
    }
  }

  return null;
}

export function groupCommentsByBlock(
  comments: DocComment[],
  blocks: MarkdownDocBlock[]
): { byBlock: Map<number, DocComment[]>; unanchored: DocComment[] } {
  const byBlock = new Map<number, DocComment[]>();
  const unanchored: DocComment[] = [];
  for (const comment of comments) {
    const blockIndex = matchCommentToBlock(comment, blocks);
    if (blockIndex === null) {
      unanchored.push(comment);
      continue;
    }
    const bucket = byBlock.get(blockIndex);
    if (bucket) bucket.push(comment);
    else byBlock.set(blockIndex, [comment]);
  }
  return { byBlock, unanchored };
}

function basename(path: string): string {
  const segments = path.split(/[\\/]/).filter(Boolean);
  return segments[segments.length - 1] || path;
}

function pluralizeComments(count: number): string {
  return count === 1 ? '1 comment' : `${count} comments`;
}

function formatCommentLocation(comment: DocComment): string {
  if (comment.line_start !== null && comment.line_end !== null && comment.line_end !== comment.line_start) {
    return `lines ${comment.line_start}-${comment.line_end}`;
  }
  if (comment.line_start !== null) return `line ${comment.line_start}`;
  return '';
}

function describeComment(comment: DocComment, ordinal: number): string {
  const location = formatCommentLocation(comment);
  const where = [comment.heading ? `under "${comment.heading}"` : '', location]
    .filter(Boolean)
    .join(', ');
  const lines = [`${ordinal}. ${where ? `${where}` : 'general comment'}`];
  const quote = comment.quote.trim();
  if (quote) {
    lines.push(
      quote
        .split('\n')
        .map((line) => `   > ${line}`)
        .join('\n')
    );
  }
  lines.push(`   ${comment.body.trim().split('\n').join('\n   ')}`);
  return lines.join('\n');
}

export function buildDocCommentsContextItem(
  filePath: string,
  displayPath: string,
  comments: DocComment[]
): AttachedContextItem {
  const name = basename(displayPath || filePath);
  return {
    id: `doc_comments:${filePath}`,
    kind: 'doc_comments',
    ref_id: filePath,
    title: `${name} (${pluralizeComments(comments.length)})`,
    subtitle: displayPath,
    snippet: comments.map((comment, i) => describeComment(comment, i + 1)).join('\n\n'),
    metadata: {
      file_path: filePath,
      display_path: displayPath,
      comments: comments.map((comment) => ({
        id: comment.id,
        quote: comment.quote,
        heading: comment.heading,
        block_index: comment.block_index,
        line_start: comment.line_start,
        line_end: comment.line_end,
        body: comment.body
      }))
    }
  };
}

export function buildDocRefinementPrompt(displayPath: string, comments: DocComment[]): string {
  const count = comments.length;
  const noun = count === 1 ? '1 inline comment' : `${count} inline comments`;
  return `Please refine \`${displayPath}\` to address the ${noun} attached.`;
}

function refinementPromptPattern(displayPath: string): RegExp {
  const escaped = displayPath.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`Please refine \`${escaped}\` to address the \\d+ inline comments? attached\\.`);
}

/** Swaps a previously generated refinement prompt for `displayPath` in a draft, else appends it. */
export function upsertDocRefinementPrompt(draft: string, displayPath: string, prompt: string): string {
  const pattern = refinementPromptPattern(displayPath);
  if (pattern.test(draft)) return draft.replace(pattern, () => prompt);
  return draft.trim() ? `${draft.replace(/\s+$/, '')}\n\n${prompt}` : prompt;
}

/** Comment ids carried by `doc_comments` context items (read from their metadata). */
export function extractDocCommentIds(items: AttachedContextItem[]): string[] {
  const ids: string[] = [];
  for (const item of items) {
    if (item.kind !== 'doc_comments') continue;
    const comments = (item.metadata as { comments?: unknown } | null | undefined)?.comments;
    if (!Array.isArray(comments)) continue;
    for (const entry of comments) {
      const id = (entry as { id?: unknown } | null)?.id;
      if (typeof id === 'string' && !ids.includes(id)) ids.push(id);
    }
  }
  return ids;
}

const TOOL_PATH_KEYS = ['file_path', 'path', 'filePath', 'abs_path', 'target_file', 'notebook_path'];
const MUTATING_MARKDOWN_TOOL_KINDS = new Set(['edit', 'write', 'create', 'multiedit', 'move']);
const MARKDOWN_TOOL_KINDS = new Set([...MUTATING_MARKDOWN_TOOL_KINDS, 'read']);
const TOKEN_SPLIT_RE = /[\s()[\]<>"'`,;|]+/;

const INTERNAL_AGENT_DOC_BASENAMES = new Set([
  'skill.md',
  'skills.md',
  'agent.md',
  'agents.md',
  'claude.md',
  'claude.local.md',
  'gemini.md',
  'cursor.md',
  'copilot.md',
  'copilot-instructions.md',
  'instructions.md'
]);

const INTERNAL_AGENT_CONFIG_DIRS = new Set([
  '.agents',
  '.claude',
  '.codex',
  '.cursor',
  '.gemini',
  '.opencode',
  '.windsurf',
  '.clankers'
]);

const GITHUB_AGENT_SUBDIRS = new Set(['instructions', 'skills', 'agents', 'prompts']);

/**
 * Returns true for internal agent/skill instruction markdown files (e.g. `SKILL.md`, `AGENTS.md`,
 * `AGENT.md`, `CLAUDE.md`, or files under `.agents/`, `.claude/`, `.gemini/`, etc.) that should
 * not be auto-attached as clickable doc chips when merely read or referenced.
 */
export function isInternalAgentMarkdownPath(path: string): boolean {
  const normalized = path.trim().replace(/\\/g, '/').toLowerCase();
  if (!normalized) return false;
  const segments = normalized.split('/').filter(Boolean);
  if (segments.length === 0) return false;

  const base = segments[segments.length - 1];
  if (INTERNAL_AGENT_DOC_BASENAMES.has(base)) return true;

  for (let i = 0; i < segments.length - 1; i++) {
    const seg = segments[i];
    if (INTERNAL_AGENT_CONFIG_DIRS.has(seg)) return true;
    if (seg === '.github' && i + 1 < segments.length - 1 && GITHUB_AGENT_SUBDIRS.has(segments[i + 1])) {
      return true;
    }
  }
  return false;
}

function cleanToken(token: string): string {
  return token.replace(/^[*~_]+/, '').replace(/[*~_.:!?]+$/, '');
}

function markdownPathFromToken(rawToken: string): string | null {
  const token = cleanToken(rawToken);
  if (!token || /^https?:\/\//i.test(token)) return null;
  const parsed = /^file:\/\//i.test(token) ? parseFileLinkHref(token) : parseMarkdownPathRef(token);
  if (!parsed || !isMarkdownFilePath(parsed.filePath)) return null;
  return parsed.filePath;
}

const MD_LINK_TARGET_RE = /\[[^\]]+\]\((?:<([^>\n]+)>|((?:[^()\n]|\([^()\n]*\))+))\)/g;

function addMarkdownPath(path: string | null, into: Set<string>, skipInternal: boolean): void {
  if (!path) return;
  if (skipInternal && isInternalAgentMarkdownPath(path)) return;
  into.add(path);
}

function collectMarkdownPaths(text: string, into: Set<string>, skipInternal: boolean): void {
  let cursor = 0;
  MD_LINK_TARGET_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = MD_LINK_TARGET_RE.exec(text)) !== null) {
    if (match.index > cursor) {
      for (const token of text.slice(cursor, match.index).split(TOKEN_SPLIT_RE)) {
        addMarkdownPath(markdownPathFromToken(token), into, skipInternal);
      }
    }
    const target = (match[1] ?? match[2] ?? '').trim();
    if (target && !/^https?:\/\//i.test(target)) {
      const parsed = /^file:\/\//i.test(target)
        ? parseFileLinkHref(target)
        : parseMarkdownFileHref(target);
      if (parsed && isMarkdownFilePath(parsed.filePath)) {
        addMarkdownPath(parsed.filePath, into, skipInternal);
      }
    }
    cursor = match.index + match[0].length;
  }
  if (cursor < text.length) {
    for (const token of text.slice(cursor).split(TOKEN_SPLIT_RE)) {
      addMarkdownPath(markdownPathFromToken(token), into, skipInternal);
    }
  }
}

/** Markdown files a message touched through tool calls or mentioned in its text, de-duplicated. */
export function extractMessageMarkdownPaths(message: ChatMessage): string[] {
  const found = new Set<string>();

  for (const call of message.tool_calls ?? []) {
    const kind = (call.kind || '').toLowerCase().trim();
    if (!MARKDOWN_TOOL_KINDS.has(kind)) continue;
    const skipInternal = !MUTATING_MARKDOWN_TOOL_KINDS.has(kind);
    if (call.input && typeof call.input === 'object') {
      const input = call.input as Record<string, unknown>;
      for (const key of TOOL_PATH_KEYS) {
        const value = input[key];
        if (typeof value === 'string' && isMarkdownFilePath(value)) {
          const trimmed = value.trim();
          if (!skipInternal || !isInternalAgentMarkdownPath(trimmed)) {
            found.add(trimmed);
          }
        }
      }
    }
    if (call.title) collectMarkdownPaths(call.title, found, skipInternal);
  }

  if (message.content) collectMarkdownPaths(message.content, found, true);

  return [...found];
}
