export interface MessageSummary {
  title: string;
  summary: string;
  bullets: string[];
  wordCount: number;
  lineCount: number;
  kindLabel: string;
}

export function isLargeMessage(content: string): boolean {
  if (!content) return false;
  return content.length > 420 || content.split('\n').length > 8;
}

function stripFencedCodeBlocks(input: string): string {
  let out = input.replace(/```[\s\S]*?```/g, '\n');
  out = out.replace(/~~~[\s\S]*?~~~/g, '\n');
  // Strip any unclosed trailing code fence
  out = out.replace(/```[\s\S]*$/g, '\n');
  out = out.replace(/~~~[\s\S]*$/g, '\n');
  return out;
}

function cleanInlineMarkdown(text: string): string {
  return text
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/(\*\*|__)(.*?)\1/g, '$2')
    .replace(/(\*|_)(.*?)\1/g, '$2')
    .replace(/~~(.*?)~~/g, '$1')
    .replace(/^>\s*/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

function truncateText(text: string, maxLen: number): string {
  const clean = text.trim();
  if (clean.length <= maxLen) return clean;
  const slice = clean.slice(0, Math.max(1, maxLen - 1));
  const lastSpace = slice.lastIndexOf(' ');
  const cut = lastSpace >= Math.floor(maxLen * 0.55) ? slice.slice(0, lastSpace) : slice;
  return `${cut.replace(/[,;:\-–—\s]+$/, '')}…`;
}

function isDecorativeLine(line: string): boolean {
  const t = line.trim();
  if (!t) return true;
  if (/^[-*_]{3,}$/.test(t)) return true;
  if (/^\|?[\s:-]+\|[\s|:-]*$/.test(t)) return true;
  return false;
}

function classifyKind(title: string, strippedText: string): string {
  const sample = `${title}\n${strippedText.slice(0, 700)}`.toLowerCase();

  if (/\b(code review|pr review|review|audit|findings|critique|feedback|issues found|lgtm)\b/.test(sample)) {
    return 'Review';
  }
  if (/\b(spec|specification|rfc|architecture|design doc|requirements|schema|api contract|data model)\b/.test(sample)) {
    return 'Spec';
  }
  if (/\b(plan|roadmap|milestone|implementation plan|rollout|phase \d|action items|next steps|checklist|proposal)\b/.test(sample)) {
    return 'Plan';
  }
  if (/\b(summary|recap|tl;dr|tldr|digest|takeaways|status update|overview|wrap[- ]?up)\b/.test(sample)) {
    return 'Summary';
  }
  return 'Brief';
}

function extractSentences(text: string, maxChars: number): string {
  const normalized = text.replace(/\s+/g, ' ').trim();
  if (!normalized) return '';
  if (normalized.length <= maxChars) return normalized;

  const sentenceMatches = normalized.match(/[^.!?]+[.!?]+(?=\s|$)|[^.!?]+$/g);
  if (!sentenceMatches || sentenceMatches.length === 0) {
    return truncateText(normalized, maxChars);
  }

  const first = sentenceMatches[0].trim();
  if (first.length >= maxChars) {
    return truncateText(first, maxChars);
  }

  if (sentenceMatches.length > 1) {
    const combined = `${first} ${sentenceMatches[1].trim()}`;
    if (combined.length <= maxChars) {
      return combined;
    }
  }

  return first;
}

export function summarizeMessage(content: string): MessageSummary {
  const raw = content ?? '';
  const trimmedRaw = raw.trim();
  const lineCount = trimmedRaw ? trimmedRaw.split(/\r?\n/).length : 0;
  const wordCount = trimmedRaw ? trimmedRaw.split(/\s+/).filter(Boolean).length : 0;

  const stripped = stripFencedCodeBlocks(raw);
  const rawLines = stripped.split(/\r?\n/);

  let title = '';
  let titleLineIndex = -1;

  // 1. Prefer first markdown heading for title
  for (let i = 0; i < rawLines.length; i++) {
    const match = rawLines[i].trim().match(/^#{1,6}\s+(.+)$/);
    if (match) {
      const candidate = cleanInlineMarkdown(match[1].replace(/\s+#+\s*$/, ''));
      if (candidate) {
        title = truncateText(candidate, 76);
        titleLineIndex = i;
        break;
      }
    }
  }

  // 2. Fallback to first meaningful lead line
  if (!title) {
    for (let i = 0; i < rawLines.length; i++) {
      const t = rawLines[i].trim();
      if (isDecorativeLine(t)) continue;
      const withoutList = t.replace(/^(?:[-*+]|\d+[.)])\s+/, '');
      const candidate = cleanInlineMarkdown(withoutList);
      if (candidate) {
        // Use first sentence if lead line is very long
        const firstSentence = candidate.match(/^[^.!?]+[.!?]/)?.[0]?.trim() ?? candidate;
        title = truncateText(firstSentence, 76);
        titleLineIndex = i;
        break;
      }
    }
  }

  if (!title) {
    title = raw.includes('```') ? 'Code & Technical Notes' : 'Message Brief';
  }

  // 3. Extract bullets and prose lines
  const bullets: string[] = [];
  const subheadings: string[] = [];
  const proseLines: string[] = [];
  const seenBullets = new Set<string>();
  const normalizedTitle = title.replace(/…$/, '').toLowerCase();

  for (let i = 0; i < rawLines.length; i++) {
    if (i === titleLineIndex) continue;
    const t = rawLines[i].trim();
    if (isDecorativeLine(t)) continue;

    const headingMatch = t.match(/^#{1,6}\s+(.+)$/);
    if (headingMatch) {
      const cleanH = cleanInlineMarkdown(headingMatch[1].replace(/\s+#+\s*$/, ''));
      if (cleanH && cleanH.toLowerCase() !== normalizedTitle) {
        subheadings.push(truncateText(cleanH, 110));
      }
      continue;
    }

    const bulletMatch = t.match(/^(?:[-*+]|\d+[.)])\s+(.+)$/);
    if (bulletMatch) {
      const cleanB = cleanInlineMarkdown(bulletMatch[1]);
      const key = cleanB.toLowerCase();
      if (cleanB && key !== normalizedTitle && !seenBullets.has(key)) {
        seenBullets.add(key);
        if (bullets.length < 3) {
          bullets.push(truncateText(cleanB, 110));
        }
      }
      continue;
    }

    // Skip raw markdown table rows from executive prose
    if (t.startsWith('|') && t.endsWith('|')) continue;

    const cleanP = cleanInlineMarkdown(t);
    if (cleanP) {
      proseLines.push(cleanP);
    }
  }

  // If no explicit list bullets, fall back to up to 3 subheadings
  if (bullets.length === 0 && subheadings.length > 0) {
    for (const h of subheadings.slice(0, 3)) {
      bullets.push(h);
    }
  }

  // 4. Derive 1-2 sentence executive summary (~220 chars)
  let summary = extractSentences(proseLines.join(' '), 220);
  if (!summary && bullets.length > 0) {
    summary = truncateText(bullets.slice(0, 2).join(' · '), 220);
  }
  if (!summary) {
    summary = raw.includes('```')
      ? 'Contains structured code blocks and technical details. Open the side thread to inspect or discuss.'
      : 'Open the side thread to read the full message and discuss details.';
  }

  const kindLabel = classifyKind(title, stripped);

  return {
    title,
    summary,
    bullets,
    wordCount,
    lineCount,
    kindLabel
  };
}
