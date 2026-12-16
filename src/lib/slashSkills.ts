import type { SkillInfo } from './types';

export interface SlashTriggerMatch {
  /** Query text after the leading `/` */
  query: string;
  /** Start index of the `/` character in the draft */
  start: number;
  /** End index (cursor position) of the active slash token */
  end: number;
}

/**
 * Detect whether the caret is currently inside a `/skill` token at the start
 * of the input or immediately after whitespace. Paths containing additional `/`
 * characters (e.g. `/Users/foo`) or URLs (`https://...`) do not trigger.
 */
export function matchSlashTrigger(text: string, cursorPos: number): SlashTriggerMatch | null {
  const clamped = Math.max(0, Math.min(cursorPos, text.length));
  const before = text.slice(0, clamped);
  const match = before.match(/(?:^|\s)(\/[^\s/]*)$/);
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
 * Filter and rank loaded skills for a slash query.
 */
export function filterSlashSkills(skills: SkillInfo[], query: string): SkillInfo[] {
  const q = query.trim().toLowerCase();
  if (!q) return skills;

  const scored: { skill: SkillInfo; rank: number }[] = [];
  for (const skill of skills) {
    const name = skill.name.toLowerCase();
    const desc = (skill.description || '').toLowerCase();
    if (name === q) {
      scored.push({ skill, rank: 0 });
    } else if (name.startsWith(q)) {
      scored.push({ skill, rank: 1 });
    } else if (name.includes(q)) {
      scored.push({ skill, rank: 2 });
    } else if (desc.includes(q)) {
      scored.push({ skill, rank: 3 });
    }
  }

  scored.sort((a, b) => {
    if (a.rank !== b.rank) return a.rank - b.rank;
    return a.skill.name.toLowerCase().localeCompare(b.skill.name.toLowerCase());
  });
  return scored.map((entry) => entry.skill);
}

export interface SlashSkillSegment {
  text: string;
  skill?: SkillInfo;
}

/** True when a skill name refers to the built-in/project `/clank` skill. */
export function isClankSkillName(name: string | null | undefined): boolean {
  return (name ?? '').trim().toLowerCase() === 'clank';
}

/** True when tokenized composer segments include an active `/clank` skill token. */
export function hasClankSkillSegment(
  segments: ReadonlyArray<{ skill?: { name: string } }>
): boolean {
  return segments.some((seg) => isClankSkillName(seg.skill?.name));
}

/**
 * Replace the active `/query` token with `/<skill.name> ` and return the new
 * draft text and caret position.
 */
export function applySlashSkillSelection(
  text: string,
  match: SlashTriggerMatch,
  skillName: string
): { text: string; cursorPos: number } {
  const before = text.slice(0, match.start);
  const after = text.slice(match.end);
  const needsSpace = after.length === 0 || !/^\s/.test(after);
  const inserted = `/${skillName}${needsSpace ? ' ' : ''}`;
  return {
    text: `${before}${inserted}${after}`,
    cursorPos: before.length + inserted.length
  };
}

/**
 * Split message text into plain-text segments and matched `/skill` tokens
 * (for highlighting active skills in the composer and chat bubbles).
 * Only matches `/name` at the start of text or after whitespace, never inside
 * URLs or multi-segment file paths like `/Users/foo`.
 */
export function tokenizeSlashSkills(text: string, skills: SkillInfo[]): SlashSkillSegment[] {
  if (!text) return [];
  if (skills.length === 0) return [{ text }];

  const skillMap = new Map<string, SkillInfo>();
  for (const skill of skills) {
    const key = skill.name.toLowerCase();
    if (!skillMap.has(key)) {
      skillMap.set(key, skill);
    }
  }

  const segments: SlashSkillSegment[] = [];
  const tokenRe = /(^|\s)(\/[^\s/]+)/g;
  let lastIndex = 0;
  let m: RegExpExecArray | null;

  while ((m = tokenRe.exec(text)) !== null) {
    const prefix = m[1];
    const rawToken = m[2];
    const tokenStart = m.index + prefix.length;
    const rawEnd = tokenStart + rawToken.length;

    // Skip file paths like `/Users/leon` where another `/` immediately follows.
    if (text[rawEnd] === '/') continue;

    const rawName = rawToken.slice(1);
    let matchedSkill = skillMap.get(rawName.toLowerCase());
    let matchedToken = rawToken;

    // Allow trailing sentence punctuation (e.g. `/plan,`, `/plan.`) when the
    // full token isn't itself a skill name.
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
      segments.push({ text: text.slice(lastIndex, tokenStart) });
    }
    segments.push({ text: matchedToken, skill: matchedSkill });
    lastIndex = tokenStart + matchedToken.length;
  }

  if (lastIndex < text.length) {
    segments.push({ text: text.slice(lastIndex) });
  }

  return segments.length > 0 ? segments : [{ text }];
}
