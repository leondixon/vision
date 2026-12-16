import { stripAcpActivityMarkers } from './markdown';
import type { AttachedContextItem, ChatMessage } from './types';

export interface SelectionRectLike {
  top: number;
  left: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface PopoverSize {
  width: number;
  height: number;
}

export interface PopoverPosition {
  top: number;
  left: number;
  placement: 'above' | 'below';
}

export interface QuestionSideChatTarget {
  parentChatId: string;
  messageId: string;
  questionId: string;
  questionText: string;
}

export interface QuestionSideChatContext {
  question: string;
  options: string[];
  selectedOption?: string | null;
}

export interface SideChatDraft {
  parentChatId: string;
  quotedText: string;
  sourceMessageId: string | null;
  questionTarget?: QuestionSideChatTarget | null;
}

let quoteSeq = 0;

function nextQuoteSeq(): number {
  quoteSeq += 1;
  return quoteSeq;
}

export const INLINE_QUOTE_MAX_CHARS = 60;

/** Key for unsent side-chat drafts/attachments so they never collide with the main composer. */
export function getSideChatDraftKey(parentChatId: string | null | undefined): string {
  const id = typeof parentChatId === 'string' ? parentChatId.trim() : '';
  return id ? `sidechat:${id}` : 'sidechat:__pending__';
}

/** Collapse whitespace and truncate text cleanly for pill/card headers. */
export function formatQuotePreview(text: string, maxLen = 72): string {
  const normalized = text.replace(/\s+/g, ' ').trim();
  if (!normalized) return '';
  if (normalized.length <= maxLen) return normalized;
  return `${normalized.slice(0, Math.max(1, maxLen - 1)).trimEnd()}…`;
}

/**
 * Format highlighted text as a compact inline quote (`“...”`) truncated on a
 * word boundary so the user can write replies directly next to it.
 */
export function formatInlineQuote(text: string, maxLen = INLINE_QUOTE_MAX_CHARS): string {
  const normalized = text.replace(/[“”]/g, '"').replace(/\s+/g, ' ').trim();
  if (!normalized) return '';
  if (normalized.length <= maxLen) return `“${normalized}”`;

  const budget = Math.max(1, maxLen - 1);
  let cut = normalized.slice(0, budget);
  const lastSpace = cut.lastIndexOf(' ');
  if (lastSpace >= Math.floor(budget * 0.5)) {
    cut = cut.slice(0, lastSpace);
  }
  cut = cut.replace(/[\s,;:\-—–(]+$/, '').trimEnd();
  if (!cut) cut = normalized.slice(0, budget).trimEnd();
  return `“${cut}…”`;
}

export interface InlineQuoteInsertion {
  text: string;
  cursorPos: number;
  inserted: boolean;
}

/**
 * Insert a formatted inline quote into a composer draft at the given selection
 * (or end of draft when omitted), leaving the caret right after a trailing
 * space so the user can immediately type next to the quote.
 */
export function insertInlineQuote(
  draft: string,
  quotedText: string,
  selectionStart?: number | null,
  selectionEnd?: number | null,
  maxLen = INLINE_QUOTE_MAX_CHARS
): InlineQuoteInsertion {
  const fallbackPos = draft.length;
  const rawStart = typeof selectionStart === 'number' ? selectionStart : fallbackPos;
  const rawEnd = typeof selectionEnd === 'number' ? selectionEnd : rawStart;
  const start = Math.max(0, Math.min(draft.length, Math.min(rawStart, rawEnd)));
  const end = Math.max(0, Math.min(draft.length, Math.max(rawStart, rawEnd)));

  const token = formatInlineQuote(quotedText, maxLen);
  if (!token) {
    return { text: draft, cursorPos: end, inserted: false };
  }

  const before = draft.slice(0, start);
  const after = draft.slice(end);
  const leading = before.length > 0 && !/[\s(]$/.test(before) ? ' ' : '';

  if (after.length === 0 || !/^[ \t]/.test(after)) {
    const trailing = ' ';
    const insertedText = `${leading}${token}${trailing}`;
    return {
      text: `${before}${insertedText}${after}`,
      cursorPos: before.length + insertedText.length,
      inserted: true
    };
  }

  const insertedText = `${leading}${token}`;
  return {
    text: `${before}${insertedText}${after}`,
    cursorPos: before.length + insertedText.length + 1,
    inserted: true
  };
}

/** Build a short title for a side chat from the highlighted passage. */
export function buildSideChatTitle(quotedText: string): string {
  const preview = formatQuotePreview(quotedText, 48);
  return preview ? `Side chat: ${preview}` : 'Side chat';
}

/** Build structured quote text when starting a side chat from a question options card. */
export function buildQuestionSideChatQuote(ctx: QuestionSideChatContext): string {
  const lines: string[] = [`Question: ${ctx.question.trim()}`];
  const selected = ctx.selectedOption?.trim();
  if (selected) {
    lines.push(`Selected option: ${selected}`);
  }
  const cleanOptions = ctx.options.map((o) => o.trim()).filter(Boolean);
  if (cleanOptions.length > 0) {
    lines.push('Options:');
    cleanOptions.forEach((opt, idx) => {
      lines.push(`${idx + 1}. ${opt}`);
    });
  }
  return lines.join('\n');
}

/** Build an AttachedContextItem for a direct highlighted quote. */
export function buildQuoteContextItem(
  quotedText: string,
  opts?: { sourceMessageId?: string | null; id?: string }
): AttachedContextItem {
  const trimmed = quotedText.trim();
  const preview = formatQuotePreview(trimmed, 64);
  const id = opts?.id ?? `quote:${Date.now()}-${nextQuoteSeq()}`;
  return {
    id,
    kind: 'quote',
    ref_id: opts?.sourceMessageId || id,
    title: preview ? `"${preview}"` : 'Quoted text',
    subtitle: 'Quote',
    url: null,
    snippet: trimmed,
    metadata: {
      quoted_text: trimmed,
      source_message_id: opts?.sourceMessageId ?? null
    }
  };
}

/** Build an AttachedContextItem carrying a side chat's original quote and outcome into the main chat. */
export function buildSideChatOutcomeContextItem(
  quotedText: string,
  outcomeText: string,
  opts?: { sideChatId?: string | null; id?: string }
): AttachedContextItem {
  const trimmedQuote = quotedText.trim();
  const trimmedOutcome = outcomeText.trim();
  const quotePreview = formatQuotePreview(trimmedQuote, 54);
  const outcomePreview = formatQuotePreview(trimmedOutcome, 72);
  const id = opts?.id ?? `side_chat:${opts?.sideChatId ?? `${Date.now()}-${nextQuoteSeq()}`}`;

  const snippetLines: string[] = [];
  if (trimmedQuote) {
    snippetLines.push('Quoted passage:');
    snippetLines.push(
      trimmedQuote
        .split('\n')
        .map((line) => `> ${line}`)
        .join('\n')
    );
  }
  if (trimmedOutcome) {
    if (snippetLines.length > 0) snippetLines.push('');
    snippetLines.push('Side chat outcome:');
    snippetLines.push(trimmedOutcome);
  }

  return {
    id,
    kind: 'side_chat',
    ref_id: opts?.sideChatId || id,
    title: quotePreview ? `Outcome: "${quotePreview}"` : 'Side chat outcome',
    subtitle: outcomePreview || 'Side chat outcome',
    url: null,
    snippet: snippetLines.join('\n'),
    metadata: {
      side_chat_id: opts?.sideChatId ?? null,
      quoted_text: trimmedQuote,
      outcome: trimmedOutcome
    }
  };
}

/**
 * Build the initial context item attached to the first message of a side chat so the
 * assistant knows the highlighted excerpt and recent context from the parent conversation.
 */
export function buildSideChatSeedContextItem(
  quotedText: string,
  parentChatTitle: string | null | undefined,
  recentMessages: Pick<ChatMessage, 'role' | 'content'>[] = [],
  opts?: { isQuestionRefinement?: boolean }
): AttachedContextItem {
  const trimmedQuote = quotedText.trim();
  const lines: string[] = opts?.isQuestionRefinement
    ? [
        'This is a focused side chat branched from a main conversation to refine an answer to a question.',
        'Help the user explore trade-offs and craft a clear, concise answer they can send back to the main chat.'
      ]
    : [
        'This is a focused side chat branched from a main conversation to discuss a specific highlighted passage.',
        'Help the user explore, clarify, or reach a concise conclusion/outcome they can bring back to the main chat.'
      ];
  if (parentChatTitle && parentChatTitle.trim()) {
    lines.push(`\nMain chat: ${parentChatTitle.trim()}`);
  }
  if (trimmedQuote) {
    lines.push('\nHighlighted passage:');
    lines.push(
      trimmedQuote
        .split('\n')
        .map((line) => `> ${line}`)
        .join('\n')
    );
  }
  const tail = recentMessages.slice(-4);
  if (tail.length > 0) {
    lines.push('\nRecent context from main chat:');
    for (const msg of tail) {
      const cleaned =
        msg.role === 'assistant' ? stripAcpActivityMarkers(msg.content) : msg.content;
      const condensed = formatQuotePreview(cleaned, 360);
      if (!condensed) continue;
      lines.push(`- ${msg.role === 'user' ? 'User' : 'Assistant'}: ${condensed}`);
    }
  }

  return {
    id: `side_chat_seed:${Date.now()}-${nextQuoteSeq()}`,
    kind: 'custom',
    ref_id: 'side_chat_seed',
    title: 'Side chat context',
    subtitle: formatQuotePreview(trimmedQuote, 48),
    url: null,
    snippet: lines.join('\n'),
    metadata: {
      quoted_text: trimmedQuote,
      is_side_chat_seed: true
    }
  };
}

/** Extract the latest non-empty assistant response as the default side-chat outcome. */
export function extractDefaultOutcome(messages: Pick<ChatMessage, 'role' | 'content'>[]): string {
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i];
    if (msg.role !== 'assistant') continue;
    const cleaned = stripAcpActivityMarkers(msg.content).trim();
    if (cleaned) return cleaned;
  }
  return '';
}

/**
 * Compute clamped coordinates (relative to the container element) for a floating selection
 * toolbar. Prefers placing the toolbar above the selection and flips below if there is not
 * enough headroom.
 */
export function computeSelectionPopoverPosition(
  selectionRect: SelectionRectLike,
  containerRect: SelectionRectLike,
  popoverSize: PopoverSize,
  gap = 8,
  padding = 8
): PopoverPosition {
  const centerX = selectionRect.left + selectionRect.width / 2 - containerRect.left;
  const maxLeft = Math.max(padding, containerRect.width - popoverSize.width - padding);
  const left = Math.min(maxLeft, Math.max(padding, centerX - popoverSize.width / 2));

  const spaceAbove = selectionRect.top - containerRect.top;
  const neededAbove = popoverSize.height + gap + padding;
  if (spaceAbove >= neededAbove) {
    return {
      top: selectionRect.top - containerRect.top - popoverSize.height - gap,
      left,
      placement: 'above'
    };
  }

  const belowTop = selectionRect.bottom - containerRect.top + gap;
  const maxTop = Math.max(padding, containerRect.height - popoverSize.height - padding);
  return {
    top: Math.min(maxTop, Math.max(padding, belowTop)),
    left,
    placement: 'below'
  };
}
