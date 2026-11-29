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

function formatInline(text: string): string {
  let out = text;

  // Markdown links
  out = out.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'
  );

  // Bold
  out = out.replace(/\*\*([^*\n]+?)\*\*/g, '<strong>$1</strong>');

  // Strikethrough
  out = out.replace(/~~([^~\n]+?)~~/g, '<del>$1</del>');

  // Italic (avoid corrupting intraword asterisks like a*b*c)
  out = out.replace(/(?<![\\*\w])\*([^*\n]+?)\*(?![*\w])/g, '<em>$1</em>');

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
const HEADING_RE = /^(#{1,4})\s+(.+)$/;
const HR_RE = /^\s*(?:---+|___+|\*\*\*+)\s*$/;
const UL_RE = /^\s*[-*+]\s+(.+)$/;
const OL_RE = /^\s*\d+\.\s+(.+)$/;
const BLOCKQUOTE_RE = /^\s*&gt;\s?(.*)$/;

function renderBlocks(text: string): string {
  const lines = text.split('\n');
  const htmlParts: string[] = [];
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

    // Headings h1-h4
    const headingMatch = trimmed.match(HEADING_RE);
    if (headingMatch) {
      const level = headingMatch[1].length;
      htmlParts.push(`<h${level}>${formatInline(headingMatch[2].trim())}</h${level}>`);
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
          return `<th${style}>${formatInline(cell)}</th>`;
        })
        .join('');
      const tbodyHtml = rows
        .map((row) => {
          const tds = headers
            .map((_, idx) => {
              const align = alignments[idx] || 'left';
              const style = align !== 'left' ? ` style="text-align:${align}"` : '';
              return `<td${style}>${formatInline(row[idx] ?? '')}</td>`;
            })
            .join('');
          return `<tr>${tds}</tr>`;
        })
        .join('');
      htmlParts.push(`<table><thead><tr>${thHtml}</tr></thead><tbody>${tbodyHtml}</tbody></table>`);
      continue;
    }

    // Blockquote
    if (BLOCKQUOTE_RE.test(line)) {
      const quoteLines: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(BLOCKQUOTE_RE);
        if (!m) break;
        quoteLines.push(formatInline(m[1]));
        i += 1;
      }
      htmlParts.push(`<blockquote>${quoteLines.join('<br>')}</blockquote>`);
      continue;
    }

    // Unordered list
    if (UL_RE.test(line)) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(UL_RE);
        if (!m) break;
        items.push(`<li>${formatInline(m[1])}</li>`);
        i += 1;
      }
      htmlParts.push(`<ul>${items.join('')}</ul>`);
      continue;
    }

    // Ordered list
    if (OL_RE.test(line)) {
      const items: string[] = [];
      while (i < lines.length) {
        const m = lines[i].match(OL_RE);
        if (!m) break;
        items.push(`<li>${formatInline(m[1])}</li>`);
        i += 1;
      }
      htmlParts.push(`<ol>${items.join('')}</ol>`);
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
        UL_RE.test(cur) ||
        OL_RE.test(cur) ||
        (curTrim.includes('|') && i + 1 < lines.length && isTableSeparator(lines[i + 1]))
      ) {
        break;
      }
      paraLines.push(formatInline(cur));
      i += 1;
    }
    if (paraLines.length > 0) {
      htmlParts.push(`<p>${paraLines.join('<br>')}</p>`);
    }
  }

  return htmlParts.join('');
}

function renderCore(input: string, options?: { enableMentions?: boolean; botNames?: string[] }): string {
  if (!input) return '';

  // Normalize CRLF -> LF
  let text = input.replace(/\r\n/g, '\n');

  // 1. Protect fenced code blocks FIRST so inner content is untouched by inline/block formatting
  const codeBlocks: string[] = [];
  text = text.replace(/```([\w.+-]*)[ \t]*\n([\s\S]*?)```/g, (_m, lang: string, code: string) => {
    const idx = codeBlocks.length;
    const rawCode = code.replace(/\n$/, '');
    const langLabel = lang ? escapeHtml(lang) : 'code';
    codeBlocks.push(
      `<div class="code-block"><div class="code-header"><span class="code-lang">${langLabel}</span><button type="button" class="code-copy-btn" data-code="${escapeAttr(rawCode)}">Copy</button></div><pre><code>${escapeHtml(rawCode)}</code></pre></div>`
    );
    return `\n\n@@CODEBLOCK_${idx}@@\n\n`;
  });

  // 2. Protect inline code BEFORE escaping and before bold/italic/strikethrough/mentions
  const inlineCodes: string[] = [];
  text = text.replace(/`([^`\n]+)`/g, (_m, code: string) => {
    const idx = inlineCodes.length;
    inlineCodes.push(`<code>${escapeHtml(code)}</code>`);
    return `@@INLINECODE_${idx}@@`;
  });

  // 3. Escape remaining HTML
  text = escapeHtml(text);

  // 4. Optional @mention highlighting for threads (using dynamic botNames)
  const mentionPlaceholders: string[] = [];
  if (options?.enableMentions) {
    const dynamicNames = Array.from(
      new Set(
        (options.botNames ?? [])
          .map((n) => escapeHtml(n.trim()))
          .filter((n) => n.length > 0)
      )
    ).sort((a, b) => b.length - a.length);

    if (dynamicNames.length > 0) {
      const namePattern = dynamicNames.map(escapeRegExp).join('|');
      const nameRe = new RegExp(
        `(^|[\\s([{"'])(@(${namePattern}))(?=$|[\\s.,!?:;)\\]}"'])`,
        'gi'
      );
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
  let html = renderBlocks(text);

  // 6. Restore placeholders (use callback to avoid $-replacement issues)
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

export function renderMarkdown(input: string): string {
  return renderCore(input);
}

export function renderThreadMarkdown(raw: string, botNames?: string[]): string {
  return renderCore(raw, { enableMentions: true, botNames });
}

export function formatClockTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleTimeString('en-US', {
    hour: 'numeric',
    minute: '2-digit',
    hour12: true
  });
}

export function formatMessageTimestamp(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  const now = new Date();
  const timeStr = d.toLocaleTimeString('en-US', {
    hour: 'numeric',
    minute: '2-digit',
    hour12: true
  });

  const sameDay = (a: Date, b: Date) =>
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate();

  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);

  if (sameDay(d, now)) return `Today ${timeStr}`;
  if (sameDay(d, yesterday)) return `Yesterday ${timeStr}`;

  const datePart = d.toLocaleDateString('en-US', {
    weekday: 'short',
    month: 'short',
    day: 'numeric'
  });
  return `${datePart} ${timeStr}`;
}
