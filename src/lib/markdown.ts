function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

export function renderMarkdown(input: string): string {
  if (!input) return '';

  // Extract fenced code blocks first
  const codeBlocks: string[] = [];
  let text = input.replace(/```(\w*)\n([\s\S]*?)```/g, (_m, _lang, code) => {
    const idx = codeBlocks.length;
    codeBlocks.push(`<pre><code>${escapeHtml(code.trimEnd())}</code></pre>`);
    return `@@CODEBLOCK_${idx}@@`;
  });

  // Escape remaining HTML
  text = escapeHtml(text);

  // Inline code
  text = text.replace(/`([^`\n]+)`/g, '<code>$1</code>');

  // Bold & italic
  text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  text = text.replace(/\*([^*]+)\*/g, '<em>$1</em>');

  // Markdown links
  text = text.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'
  );

  // Paragraphs & line breaks
  const paragraphs = text.split(/\n{2,}/).map((block) => {
    const trimmed = block.trim();
    if (trimmed.startsWith('@@CODEBLOCK_') && trimmed.endsWith('@@')) {
      return trimmed;
    }
    const lines = trimmed.split('\n');
    if (lines.every((l) => /^[-*]\s+/.test(l.trim()))) {
      const items = lines
        .map((l) => `<li>${l.trim().replace(/^[-*]\s+/, '')}</li>`)
        .join('');
      return `<ul>${items}</ul>`;
    }
    return `<p>${lines.join('<br>')}</p>`;
  });

  let html = paragraphs.join('');
  codeBlocks.forEach((block, i) => {
    html = html.replace(`@@CODEBLOCK_${i}@@`, block);
  });
  return html;
}

function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function renderThreadMarkdown(input: string, knownNames: string[] = []): string {
  if (!input) return '';

  // Extract fenced code blocks first
  const codeBlocks: string[] = [];
  let text = input.replace(/```(\w*)\n([\s\S]*?)```/g, (_m, _lang, code) => {
    const idx = codeBlocks.length;
    codeBlocks.push(`<pre><code>${escapeHtml(code.trimEnd())}</code></pre>`);
    return `@@CODEBLOCK_${idx}@@`;
  });

  // Extract inline code before escaping/mention highlighting
  const inlineCodes: string[] = [];
  text = text.replace(/`([^`\n]+)`/g, (_m, code) => {
    const idx = inlineCodes.length;
    inlineCodes.push(`<code>${escapeHtml(code)}</code>`);
    return `@@INLINECODE_${idx}@@`;
  });

  // Escape remaining HTML
  text = escapeHtml(text);

  // Highlight @mentions (multi-word known bot names first, then single-token @handles)
  const mentionPlaceholders: string[] = [];
  const defaultMultiWord = [
    'Chief of Staff',
    'Claude Code',
    'QA Monitor',
    'Linear Triage',
    'Slack Digest',
    'Research Scout',
    'Competitor Scout'
  ];
  const allMultiNames = Array.from(
    new Set([...knownNames, ...defaultMultiWord].map((n) => n.trim()).filter((n) => n.includes(' ')))
  ).sort((a, b) => b.length - a.length);

  if (allMultiNames.length > 0) {
    const multiPattern = allMultiNames.map(escapeRegExp).join('|');
    const multiRe = new RegExp(`(^|[\\s([{"'])(@(${multiPattern}))(?=$|[\\s.,!?:;)\\]}"'])`, 'gi');
    text = text.replace(multiRe, (_m, prefix, mention) => {
      const idx = mentionPlaceholders.length;
      mentionPlaceholders.push(`<span class="mention-pill">${mention}</span>`);
      return `${prefix}@@MENTION_${idx}@@`;
    });
  }

  // Single-word @mentions (e.g. @all, @Antigravity, @claude, @chief)
  text = text.replace(
    /(^|[\s([{"'])(@[A-Za-z0-9][A-Za-z0-9_-]{0,31})(?=$|[\s.,!?:;)\]}"'])/g,
    (_m, prefix, mention) => {
      const idx = mentionPlaceholders.length;
      const isAll = /^@(all|everyone|channel)$/i.test(mention);
      mentionPlaceholders.push(
        `<span class="mention-pill${isAll ? ' mention-all' : ''}">${mention}</span>`
      );
      return `${prefix}@@MENTION_${idx}@@`;
    }
  );

  // Bold & italic
  text = text.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
  text = text.replace(/\*([^*]+)\*/g, '<em>$1</em>');

  // Markdown links
  text = text.replace(
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
    '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'
  );

  // Paragraphs & line breaks
  const paragraphs = text.split(/\n{2,}/).map((block) => {
    const trimmed = block.trim();
    if (trimmed.startsWith('@@CODEBLOCK_') && trimmed.endsWith('@@')) {
      return trimmed;
    }
    const lines = trimmed.split('\n');
    if (lines.every((l) => /^[-*]\s+/.test(l.trim()))) {
      const items = lines
        .map((l) => `<li>${l.trim().replace(/^[-*]\s+/, '')}</li>`)
        .join('');
      return `<ul>${items}</ul>`;
    }
    return `<p>${lines.join('<br>')}</p>`;
  });

  let html = paragraphs.join('');
  mentionPlaceholders.forEach((pill, i) => {
    html = html.replace(`@@MENTION_${i}@@`, pill);
  });
  inlineCodes.forEach((code, i) => {
    html = html.replace(`@@INLINECODE_${i}@@`, code);
  });
  codeBlocks.forEach((block, i) => {
    html = html.replace(`@@CODEBLOCK_${i}@@`, block);
  });
  return html;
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
