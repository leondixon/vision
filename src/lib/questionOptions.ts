export interface ExtractedOption {
  label: string;
  recommended: boolean;
}

export interface ExtractedQuestion {
  id: string;
  question: string;
  options: ExtractedOption[];
}

export interface QuestionAnswer {
  kind: 'preset' | 'other';
  optionIndex?: number;
  text: string;
}

const CHOICE_CUE_RE =
  /\b(choose|pick|select|prefer|which\s+(?:one|option|approach|direction|model|path|version)|what\s+would\s+you\s+like|how\s+would\s+you\s+like|would\s+you\s+like|do\s+you\s+want|want\s+me\s+to|should\s+(?:i|we)|next\s+step|proceed|options?|approaches?|directions?|reply\s+with|let\s+me\s+know)\b/i;

const OTHER_OPTION_RE = /^(?:other|something\s+else|custom)(?:\s*\([^)]*\)|\s*[:—-].*)?$/i;
const RECOMMENDED_RE = /\(\s*recommended\s*\)|\[\s*recommended\s*\]|(?:—|--|-|:)\s*recommended\b|\brecommended\b$/i;

const NUMBERED_ITEM_RE = /^([ \t]*)(\d+)[.)]\s+(.+)$/;
const LETTERED_ITEM_RE = /^([ \t]*)(\*\*)?([A-Ha-h])[.)](\*\*)?\s+(.+)$/;
const BULLET_ITEM_RE = /^([ \t]*)[-*+]\s+(.+)$/;
const HEADING_RE = /^#{1,6}\s+(.+?)\s*#*$/;

function getIndentWidth(ws: string): number {
  let w = 0;
  for (const ch of ws) w += ch === '\t' ? 2 : 1;
  return w;
}

function cleanInlineMarkdown(raw: string): string {
  return raw
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/(^|[\s(])\*([^*\n]+)\*(?=$|[\s.,!?:;)])/g, '$1$2')
    .replace(/(^|[\s(])_([^_\n]+)_(?=$|[\s.,!?:;)])/g, '$1$2')
    .replace(/\s+/g, ' ')
    .trim();
}

function stripQuestionPrefix(text: string): string {
  return text
    .replace(/^(?:Q\d+|\d+[.)])\s+/i, '')
    .trim();
}

function isQuestionPromptLine(rawLine: string): boolean {
  const trimmed = rawLine.trim();
  if (!trimmed) return false;
  const headingMatch = trimmed.match(HEADING_RE);
  const plain = cleanInlineMarkdown(headingMatch ? headingMatch[1] : trimmed);
  if (!plain || plain.length < 4 || plain.length > 260) return false;
  if (plain.endsWith('?')) return true;
  if (plain.endsWith(':') && CHOICE_CUE_RE.test(plain)) return true;
  if (CHOICE_CUE_RE.test(plain) && plain.length <= 140) return true;
  return false;
}

function normalizeQuestionTitle(rawLine: string): string {
  const trimmed = rawLine.trim();
  const headingMatch = trimmed.match(HEADING_RE);
  const plain = cleanInlineMarkdown(headingMatch ? headingMatch[1] : trimmed);
  return stripQuestionPrefix(plain).replace(/:$/, '').trim();
}

function parseOptionText(rawBody: string): ExtractedOption | null {
  const cleaned = cleanInlineMarkdown(rawBody);
  if (!cleaned) return null;
  if (OTHER_OPTION_RE.test(cleaned)) return null;
  const recommended = RECOMMENDED_RE.test(cleaned);
  return { label: cleaned, recommended };
}

type ListKind = 'ordered' | 'lettered' | 'bullet';

interface ParsedItem {
  indent: number;
  kind: ListKind;
  body: string;
}

function matchListItem(line: string): ParsedItem | null {
  const num = line.match(NUMBERED_ITEM_RE);
  if (num) {
    return { indent: getIndentWidth(num[1]), kind: 'ordered', body: num[3] };
  }
  const letm = line.match(LETTERED_ITEM_RE);
  if (letm) {
    return { indent: getIndentWidth(letm[1]), kind: 'lettered', body: letm[5] };
  }
  const bul = line.match(BULLET_ITEM_RE);
  if (bul) {
    return { indent: getIndentWidth(bul[1]), kind: 'bullet', body: bul[2] };
  }
  return null;
}

function stripFencedCodeBlocks(input: string): string {
  return input.replace(/```[\w.+-]*[ \t]*\n[\s\S]*?```/g, '\n\n');
}

/**
 * Extracts interactive multiple-choice questions from an assistant markdown message.
 * Designed for high precision: only returns questions when the assistant explicitly asks
 * a question or choice prompt paired with 2–8 selectable options.
 */
export function extractQuestionOptions(markdown: string): ExtractedQuestion[] {
  if (!markdown || !markdown.trim()) return [];

  const normalized = stripFencedCodeBlocks(markdown.replace(/\r\n/g, '\n'));
  const lines = normalized.split('\n');
  const results: ExtractedQuestion[] = [];

  let i = 0;
  let lastNonEmptyLine: string | null = null;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i += 1;
      continue;
    }

    const firstItem = matchListItem(line);

    // Case 1: Numbered/lettered top-level item that is itself a question with indented sub-options:
    //   1. **Which deployment model?**
    //      - Single-user (Recommended)
    //      - Multiplayer
    if (firstItem && (firstItem.kind === 'ordered' || firstItem.kind === 'lettered')) {
      const baseIndent = firstItem.indent;
      const topBodyPlain = cleanInlineMarkdown(firstItem.body);

      if (topBodyPlain.endsWith('?') || (topBodyPlain.endsWith(':') && CHOICE_CUE_RE.test(topBodyPlain))) {
        let j = i + 1;
        const subOptions: ExtractedOption[] = [];
        while (j < lines.length) {
          if (!lines[j].trim()) {
            let k = j + 1;
            while (k < lines.length && !lines[k].trim()) k += 1;
            if (k < lines.length) {
              const nextSub = matchListItem(lines[k]);
              if (nextSub && nextSub.indent > baseIndent) {
                j = k;
                continue;
              }
            }
            break;
          }
          const sub = matchListItem(lines[j]);
          if (!sub || sub.indent <= baseIndent) break;
          const opt = parseOptionText(sub.body);
          if (opt) subOptions.push(opt);
          j += 1;
        }

        if (subOptions.length >= 2 && subOptions.length <= 8) {
          results.push({
            id: `q-${results.length + 1}`,
            question: normalizeQuestionTitle(topBodyPlain),
            options: subOptions
          });
          lastNonEmptyLine = null;
          i = j;
          continue;
        }
      }
    }

    // Case 2: A list block (ordered, lettered, or bullet) preceded or followed by a question prompt
    if (firstItem) {
      const baseIndent = firstItem.indent;
      const listKind = firstItem.kind;
      const rawOptions: string[] = [];
      let j = i;

      while (j < lines.length) {
        if (!lines[j].trim()) {
          let k = j + 1;
          while (k < lines.length && !lines[k].trim()) k += 1;
          if (k < lines.length) {
            const peek = matchListItem(lines[k]);
            if (peek && peek.indent >= baseIndent && (peek.indent > baseIndent || peek.kind === listKind)) {
              j = k;
              continue;
            }
          }
          break;
        }

        const item = matchListItem(lines[j]);
        if (!item) break;
        if (item.indent > baseIndent) {
          // Skip nested sub-bullets belonging to the current option
          j += 1;
          continue;
        }
        if (item.indent < baseIndent || item.kind !== listKind) break;
        rawOptions.push(item.body);
        j += 1;
      }

      const parsedOptions = rawOptions
        .map(parseOptionText)
        .filter((o): o is ExtractedOption => o !== null);

      if (parsedOptions.length >= 2 && parsedOptions.length <= 8) {
        let questionTitle: string | null = null;

        if (lastNonEmptyLine && isQuestionPromptLine(lastNonEmptyLine)) {
          questionTitle = normalizeQuestionTitle(lastNonEmptyLine);
        } else if (listKind !== 'bullet') {
          // Check if a trailing question line immediately follows this ordered/lettered list
          let afterIdx = j;
          while (afterIdx < lines.length && !lines[afterIdx].trim()) afterIdx += 1;
          if (afterIdx < lines.length && !matchListItem(lines[afterIdx]) && isQuestionPromptLine(lines[afterIdx])) {
            // Ensure this is near the end of the message (at most 1 non-empty line after it)
            let trailingNonEmpty = 0;
            for (let t = afterIdx + 1; t < lines.length; t += 1) {
              if (lines[t].trim()) trailingNonEmpty += 1;
            }
            if (trailingNonEmpty <= 1) {
              questionTitle = normalizeQuestionTitle(lines[afterIdx]);
              j = afterIdx + 1;
            }
          }
        }

        if (questionTitle) {
          results.push({
            id: `q-${results.length + 1}`,
            question: questionTitle,
            options: parsedOptions
          });
          lastNonEmptyLine = null;
          i = j;
          continue;
        }
      }

      lastNonEmptyLine = null;
      i = j;
      continue;
    }

    lastNonEmptyLine = trimmed;
    i += 1;
  }

  return results;
}

export function formatQuestionAnswers(
  questions: ExtractedQuestion[],
  answers: Record<string, QuestionAnswer>
): string {
  const answered = questions
    .map((q) => ({ q, a: answers[q.id] }))
    .filter(({ a }) => a && a.text.trim().length > 0);

  if (answered.length === 0) return '';

  if (questions.length === 1) {
    return answered[0].a.text.trim();
  }

  return answered
    .map(({ q, a }, idx) => `${idx + 1}. ${q.question}\n   ${a.text.trim()}`)
    .join('\n\n');
}
