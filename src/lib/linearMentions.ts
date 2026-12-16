import { closeOpenFence } from './markdown';
import type { AttachedContextItem, LinearIssue, SkillInfo } from './types';

export interface AtTriggerMatch {
  /** Query text after the leading `@` */
  query: string;
  /** Start index of the `@` character in the draft */
  start: number;
  /** End index (cursor position) of the active `@` token */
  end: number;
}

export interface LinearIssuePreviewData {
  code: string;
  title: string;
  description: string;
  status: string;
  priority: string;
  assignee: string;
  labels: string[];
  url: string | null;
}

export interface TruncatedText {
  text: string;
  truncated: boolean;
}

export function issueCode(issue: LinearIssue): string {
  return issue.identifier || issue.id;
}

export function issueStateText(issue: LinearIssue): string {
  if (typeof issue.status === 'string' && issue.status) return issue.status;
  if (typeof issue.state === 'string' && issue.state) return issue.state;
  if (issue.state && typeof issue.state === 'object' && issue.state.name) return issue.state.name;
  return '';
}

export function issueAssigneeText(issue: LinearIssue): string {
  if (!issue.assignee) return '';
  if (typeof issue.assignee === 'string') return issue.assignee;
  return issue.assignee.name || '';
}

export function issuePriorityText(issue: LinearIssue): string {
  if (typeof issue.priority_label === 'string' && issue.priority_label.trim()) {
    return issue.priority_label.trim();
  }
  if (typeof issue.priority === 'string' && issue.priority.trim()) {
    return issue.priority.trim();
  }
  if (typeof issue.priority === 'number' && issue.priority > 0) {
    const map: Record<number, string> = { 1: 'Urgent', 2: 'High', 3: 'Medium', 4: 'Low' };
    return map[issue.priority] ?? String(issue.priority);
  }
  return '';
}

export function issueToPreviewData(issue: LinearIssue): LinearIssuePreviewData {
  const priority = issuePriorityText(issue);
  return {
    code: issueCode(issue),
    title: issue.title || issueCode(issue),
    description: (issue.description ?? '').trim(),
    status: issueStateText(issue),
    priority: /^(none|no priority)$/i.test(priority) ? '' : priority,
    assignee: issueAssigneeText(issue),
    labels: Array.isArray(issue.labels) ? issue.labels.filter((l): l is string => typeof l === 'string' && l.trim().length > 0) : [],
    url: issue.url ?? null
  };
}

/**
 * Build the AttachedContextItem payload for a Linear issue so backend
 * context injection (`fetch_context_prompt_block`) and UI preview popups both
 * have complete metadata.
 */
export function buildLinearContextItem(issue: LinearIssue): AttachedContextItem {
  const preview = issueToPreviewData(issue);
  const commentsSnippet = (issue.comments ?? [])
    .slice(-3)
    .map((c) => `${c.author || c.user || 'User'}: ${c.body}`)
    .join('\n');
  const snippetParts = [
    `${preview.code}: ${preview.title}`,
    preview.status ? `Status: ${preview.status}` : '',
    preview.description ? preview.description : '',
    commentsSnippet ? `Recent comments:\n${commentsSnippet}` : ''
  ].filter(Boolean);

  return {
    id: `linear:${preview.code}`,
    kind: 'linear',
    ref_id: preview.code,
    title: `${preview.code} ${preview.title}`,
    subtitle: preview.status || 'Linear issue',
    url: preview.url,
    snippet: snippetParts.join('\n\n'),
    metadata: {
      status: preview.status,
      priority: preview.priority,
      assignee: preview.assignee,
      labels: preview.labels,
      title: preview.title,
      description: preview.description
    }
  };
}

/**
 * Extract structured preview data from a Linear AttachedContextItem (works for
 * both freshly attached items with rich metadata and older persisted items).
 */
export function extractLinearPreviewFromContextItem(
  item: AttachedContextItem
): LinearIssuePreviewData {
  const meta =
    item.metadata && typeof item.metadata === 'object'
      ? (item.metadata as Record<string, unknown>)
      : {};
  const code = item.ref_id || item.id.replace(/^linear:/, '');

  let title = typeof meta.title === 'string' && meta.title.trim() ? meta.title.trim() : '';
  if (!title) {
    const rawTitle = (item.title || '').trim();
    if (code && rawTitle.toLowerCase().startsWith(code.toLowerCase())) {
      title = rawTitle.slice(code.length).replace(/^[\s:—–-]+/, '').trim();
    }
    if (!title) title = rawTitle || code;
  }

  let status = typeof meta.status === 'string' ? meta.status.trim() : '';
  if (!status && item.subtitle && item.subtitle !== 'Linear issue') {
    status = item.subtitle.trim();
  }

  const rawPriority =
    typeof meta.priority === 'string'
      ? meta.priority.trim()
      : typeof meta.priority === 'number' && meta.priority > 0
        ? String(meta.priority)
        : '';
  const priority = /^(none|no priority)$/i.test(rawPriority) ? '' : rawPriority;
  const assignee = typeof meta.assignee === 'string' ? meta.assignee.trim() : '';
  const labels = Array.isArray(meta.labels)
    ? meta.labels.filter((l): l is string => typeof l === 'string' && l.trim().length > 0)
    : [];

  let description =
    typeof meta.description === 'string' ? meta.description.trim() : '';

  // Fallback for older persisted Linear context items whose description lives in `snippet`.
  if (!description && typeof meta.description !== 'string' && item.snippet) {
    const paragraphs = item.snippet
      .split(/\n{2,}/)
      .map((p) => p.trim())
      .filter(Boolean);
    const bodyParts = paragraphs.filter((p, idx) => {
      if (idx === 0 && code && p.toLowerCase().startsWith(`${code.toLowerCase()}:`)) return false;
      if (/^Status:\s*/i.test(p)) return false;
      if (/^Recent comments:/i.test(p)) return false;
      return true;
    });
    description = bodyParts.join('\n\n').trim();
  }

  return {
    code,
    title,
    description,
    status,
    priority,
    assignee,
    labels,
    url: item.url ?? null
  };
}

/**
 * Cleanly truncate long issue titles or descriptions for compact preview popups.
 */
export function truncatePreviewText(
  raw: string | null | undefined,
  maxChars = 260
): TruncatedText {
  const normalized = (raw ?? '')
    .replace(/\r\n?/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();

  if (!normalized) return { text: '', truncated: false };
  if (normalized.length <= maxChars) return { text: normalized, truncated: false };

  const slice = normalized.slice(0, maxChars);
  // Prefer breaking on whitespace when a word boundary exists in the last 30% of the budget.
  const minBreak = Math.floor(maxChars * 0.7);
  const lastSpace = Math.max(slice.lastIndexOf(' '), slice.lastIndexOf('\n'));
  const cut = lastSpace >= minBreak ? slice.slice(0, lastSpace) : slice;
  return {
    text: `${cut.replace(/[\s,.;:!?-]+$/, '')}…`,
    truncated: true
  };
}

/**
 * Safely cap long Markdown descriptions for compact preview cards without
 * leaving unclosed fenced code blocks or slicing mid-line when a newline is nearby.
 */
export function truncateMarkdownPreview(
  raw: string | null | undefined,
  maxChars = 2400
): TruncatedText {
  const normalized = (raw ?? '')
    .replace(/\r\n?/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();

  if (!normalized) return { text: '', truncated: false };
  if (normalized.length <= maxChars) return { text: normalized, truncated: false };

  const slice = normalized.slice(0, maxChars);
  const minLineBreak = Math.floor(maxChars * 0.6);
  const lastNewline = slice.lastIndexOf('\n');
  let cut: string;
  if (lastNewline >= minLineBreak) {
    cut = slice.slice(0, lastNewline);
  } else {
    const minWordBreak = Math.floor(maxChars * 0.7);
    const lastSpace = Math.max(slice.lastIndexOf(' '), lastNewline);
    cut = lastSpace >= minWordBreak ? slice.slice(0, lastSpace) : slice;
  }

  cut = cut.replace(/[ \t]+$/, '').replace(/\n+$/, '');
  const fenced = closeOpenFence(cut);
  if (fenced !== cut) {
    return { text: `${fenced}\n\n…`, truncated: true };
  }

  return {
    text: `${cut.replace(/[\s,.;:!?-]+$/, '')}…`,
    truncated: true
  };
}

/**
 * Detect whether the caret is currently inside an `@query` mention token at the
 * start of the input or immediately after whitespace. Does not trigger inside
 * email addresses (`user@example.com`) or after a trailing space.
 */
export function matchAtTrigger(text: string, cursorPos: number): AtTriggerMatch | null {
  const clamped = Math.max(0, Math.min(cursorPos, text.length));
  const before = text.slice(0, clamped);
  const match = before.match(/(?:^|\s)(@[^\s@]*)$/);
  if (!match) return null;
  const token = match[1];
  const start = clamped - token.length;
  return {
    query: token.slice(1),
    start,
    end: clamped
  };
}

/**
 * Filter and rank Linear issues for an `@` mention query.
 * Preserves the server's recency order within equal match ranks.
 */
export function filterLinearIssues(issues: LinearIssue[], query: string): LinearIssue[] {
  const q = query.trim().toLowerCase();
  if (!q) return issues;

  const scored: { issue: LinearIssue; rank: number; index: number }[] = [];
  for (let index = 0; index < issues.length; index++) {
    const issue = issues[index];
    const code = issueCode(issue).toLowerCase();
    const numSuffix = code.includes('-') ? code.slice(code.lastIndexOf('-') + 1) : '';
    const title = (issue.title || '').toLowerCase();
    const desc = (issue.description || '').toLowerCase();
    const status = issueStateText(issue).toLowerCase();
    const assignee = issueAssigneeText(issue).toLowerCase();
    const labels = (issue.labels ?? []).join(' ').toLowerCase();

    let rank = -1;
    if (code === q || (numSuffix && numSuffix === q)) {
      rank = 0;
    } else if (code.startsWith(q) || (numSuffix && numSuffix.startsWith(q))) {
      rank = 1;
    } else if (code.includes(q)) {
      rank = 2;
    } else if (title.startsWith(q)) {
      rank = 3;
    } else if (title.includes(q)) {
      rank = 4;
    } else if (status.includes(q) || labels.includes(q) || assignee.includes(q) || desc.includes(q)) {
      rank = 5;
    }

    if (rank >= 0) {
      scored.push({ issue, rank, index });
    }
  }

  scored.sort((a, b) => (a.rank !== b.rank ? a.rank - b.rank : a.index - b.index));
  return scored.map((entry) => entry.issue);
}

/**
 * Replace the active `@query` token with `@<CODE> ` and return the new draft
 * text and caret position.
 */
export function applyLinearMentionSelection(
  text: string,
  match: AtTriggerMatch,
  code: string
): { text: string; cursorPos: number } {
  const before = text.slice(0, match.start);
  const after = text.slice(match.end);
  const needsSpace = after.length === 0 || !/^\s/.test(after);
  const inserted = `@${code}${needsSpace ? ' ' : ''}`;
  return {
    text: `${before}${inserted}${after}`,
    cursorPos: before.length + inserted.length
  };
}

export interface RichComposerSegment {
  text: string;
  skill?: SkillInfo;
  linear?: LinearIssuePreviewData;
  quote?: string;
}

/**
 * Tokenize message text into plain text, inline `“...”` quotes, matched
 * `/skill` tokens, and matched `@CODE` Linear issue mentions so both the
 * composer backdrop and sent message bubbles can highlight them together
 * without conflict.
 */
export function tokenizeComposerRichText(
  text: string,
  skills: SkillInfo[],
  linearPreviews: Map<string, LinearIssuePreviewData>
): RichComposerSegment[] {
  if (!text) return [];

  const skillMap = new Map<string, SkillInfo>();
  for (const skill of skills) {
    const key = skill.name.toLowerCase();
    if (!skillMap.has(key)) skillMap.set(key, skill);
  }

  const normalizedLinear = new Map<string, LinearIssuePreviewData>();
  for (const [key, preview] of linearPreviews.entries()) {
    const lower = key.toLowerCase();
    if (!normalizedLinear.has(lower)) normalizedLinear.set(lower, preview);
  }

  const pushPlainAndTokens = (slice: string, out: RichComposerSegment[]) => {
    if (!slice) return;
    if (skillMap.size === 0 && normalizedLinear.size === 0) {
      out.push({ text: slice });
      return;
    }

    const tokenRe = /(^|\s)((?:\/[^\s/]+)|(?:@[^\s@]+))/g;
    let lastIndex = 0;
    let m: RegExpExecArray | null;

    while ((m = tokenRe.exec(slice)) !== null) {
      const prefix = m[1];
      const rawToken = m[2];
      const tokenStart = m.index + prefix.length;
      const rawEnd = tokenStart + rawToken.length;

      if (rawToken.startsWith('/')) {
        if (slice[rawEnd] === '/' || skillMap.size === 0) continue;
        const rawName = rawToken.slice(1);
        let matchedSkill = skillMap.get(rawName.toLowerCase());
        let matchedToken = rawToken;

        if (!matchedSkill) {
          const trimmedName = rawName.replace(/[.,!?;:)\]]+$/, '');
          if (trimmedName && trimmedName !== rawName) {
            const candidate = skillMap.get(trimmedName.toLowerCase());
            if (candidate) {
              matchedSkill = candidate;
              matchedToken = `/${trimmedName}`;
            }
          }
        }
        if (!matchedSkill) continue;

        if (tokenStart > lastIndex) {
          out.push({ text: slice.slice(lastIndex, tokenStart) });
        }
        out.push({ text: matchedToken, skill: matchedSkill });
        lastIndex = tokenStart + matchedToken.length;
      } else if (rawToken.startsWith('@')) {
        if (normalizedLinear.size === 0) continue;
        const rawCode = rawToken.slice(1);
        let matchedLinear = normalizedLinear.get(rawCode.toLowerCase());
        let matchedToken = rawToken;

        if (!matchedLinear) {
          const trimmedCode = rawCode.replace(/[.,!?;:)\]]+$/, '');
          if (trimmedCode && trimmedCode !== rawCode) {
            const candidate = normalizedLinear.get(trimmedCode.toLowerCase());
            if (candidate) {
              matchedLinear = candidate;
              matchedToken = `@${trimmedCode}`;
            }
          }
        }
        if (!matchedLinear) continue;

        if (tokenStart > lastIndex) {
          out.push({ text: slice.slice(lastIndex, tokenStart) });
        }
        out.push({ text: matchedToken, linear: matchedLinear });
        lastIndex = tokenStart + matchedToken.length;
      }
    }

    if (lastIndex < slice.length) {
      out.push({ text: slice.slice(lastIndex) });
    }
  };

  const segments: RichComposerSegment[] = [];
  const quoteRe = /“([^”\n]+)”/g;
  let cursor = 0;
  let qm: RegExpExecArray | null;
  while ((qm = quoteRe.exec(text)) !== null) {
    if (qm.index > cursor) {
      pushPlainAndTokens(text.slice(cursor, qm.index), segments);
    }
    segments.push({ text: qm[0], quote: qm[1] });
    cursor = qm.index + qm[0].length;
  }
  if (cursor < text.length) {
    pushPlainAndTokens(text.slice(cursor), segments);
  }

  return segments.length > 0 ? segments : [{ text }];
}
