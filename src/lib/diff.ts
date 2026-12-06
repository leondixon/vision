export type DiffLineKind = 'add' | 'del' | 'ctx';

export interface DiffLine {
  kind: DiffLineKind;
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

export interface DiffHunk {
  header: string;
  context: string;
  lines: DiffLine[];
}

export interface SplitDiffRow {
  left: DiffLine | null;
  right: DiffLine | null;
}

const HUNK_HEADER_RE = /^@@\s+-(\d+)(?:,(\d+))?\s+\+(\d+)(?:,(\d+))?\s+@@(.*)$/;
const PARSED_DIFF_CACHE_MAX = 200;
const parsedDiffCache = new Map<string, DiffHunk[]>();
const splitRowsCache = new WeakMap<DiffHunk, SplitDiffRow[]>();

function isPreambleLine(line: string): boolean {
  return (
    line.startsWith('diff --git ') ||
    line.startsWith('index ') ||
    line.startsWith('--- ') ||
    line.startsWith('+++ ') ||
    line.startsWith('new file mode ') ||
    line.startsWith('deleted file mode ') ||
    line.startsWith('old mode ') ||
    line.startsWith('new mode ') ||
    line.startsWith('similarity index ') ||
    line.startsWith('rename from ') ||
    line.startsWith('rename to ') ||
    line.startsWith('copy from ') ||
    line.startsWith('copy to ')
  );
}

export function parseUnifiedDiff(raw: string): DiffHunk[] {
  if (!raw || !raw.trim()) return [];
  const cached = parsedDiffCache.get(raw);
  if (cached) return cached;
  const normalized = raw.replace(/\r\n/g, '\n');
  const rawLines = normalized.split('\n');
  // Drop a single trailing empty element produced by a final newline
  if (rawLines.length > 0 && rawLines[rawLines.length - 1] === '') {
    rawLines.pop();
  }

  const hunks: DiffHunk[] = [];
  let current: DiffHunk | null = null;
  let oldNum = 0;
  let newNum = 0;

  for (const line of rawLines) {
    if (line.startsWith('\\ No newline at end of file')) {
      continue;
    }

    const hunkMatch = line.match(HUNK_HEADER_RE);
    if (hunkMatch) {
      oldNum = Number(hunkMatch[1]);
      newNum = Number(hunkMatch[3]);
      const context = (hunkMatch[5] || '').trim();
      const headerEnd = line.indexOf('@@', 2);
      const header = headerEnd >= 0 ? line.slice(0, headerEnd + 2).trim() : line.trim();
      current = {
        header,
        context,
        lines: []
      };
      hunks.push(current);
      continue;
    }

    if (!current) {
      if (isPreambleLine(line)) continue;
      // Fallback for diffs without a standard @@ header (e.g. raw + lines)
      if (line.startsWith('+') || line.startsWith('-') || line.startsWith(' ')) {
        oldNum = 1;
        newNum = 1;
        current = {
          header: '@@ -1 +1 @@',
          context: '',
          lines: []
        };
        hunks.push(current);
      } else {
        continue;
      }
    }

    if (line.startsWith('+')) {
      current.lines.push({
        kind: 'add',
        oldLine: null,
        newLine: newNum++,
        text: line.slice(1)
      });
    } else if (line.startsWith('-')) {
      current.lines.push({
        kind: 'del',
        oldLine: oldNum++,
        newLine: null,
        text: line.slice(1)
      });
    } else if (line.startsWith(' ')) {
      current.lines.push({
        kind: 'ctx',
        oldLine: oldNum++,
        newLine: newNum++,
        text: line.slice(1)
      });
    } else {
      // Treat unprefixed interior lines as context
      current.lines.push({
        kind: 'ctx',
        oldLine: oldNum++,
        newLine: newNum++,
        text: line
      });
    }
  }

  if (parsedDiffCache.size >= PARSED_DIFF_CACHE_MAX) {
    const oldest = parsedDiffCache.keys().next().value;
    if (oldest !== undefined) parsedDiffCache.delete(oldest);
  }
  parsedDiffCache.set(raw, hunks);
  return hunks;
}

export function toSplitRows(hunk: DiffHunk): SplitDiffRow[] {
  const cached = splitRowsCache.get(hunk);
  if (cached) return cached;
  const rows: SplitDiffRow[] = [];
  const lines = hunk.lines;
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (line.kind === 'ctx') {
      rows.push({ left: line, right: line });
      i++;
      continue;
    }

    const dels: DiffLine[] = [];
    const adds: DiffLine[] = [];

    while (i < lines.length && lines[i].kind === 'del') {
      dels.push(lines[i]);
      i++;
    }
    while (i < lines.length && lines[i].kind === 'add') {
      adds.push(lines[i]);
      i++;
    }

    const count = Math.max(dels.length, adds.length);
    for (let j = 0; j < count; j++) {
      rows.push({
        left: dels[j] ?? null,
        right: adds[j] ?? null
      });
    }
  }

  splitRowsCache.set(hunk, rows);
  return rows;
}
