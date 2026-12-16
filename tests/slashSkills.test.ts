import { describe, expect, test } from 'bun:test';
import {
  applySlashSkillSelection,
  filterSlashSkills,
  hasClankSkillSegment,
  isClankSkillName,
  matchSlashTrigger,
  tokenizeSlashSkills
} from '../src/lib/slashSkills';
import type { SkillInfo } from '../src/lib/types';

const SAMPLE_SKILLS: SkillInfo[] = [
  {
    name: 'browser',
    description: 'Capture browser page screenshots',
    source: 'project',
    path: '/repo/.agents/skills/browser/SKILL.md'
  },
  {
    name: 'code-review',
    description: 'Review changes along Standards and Spec axes',
    source: 'user',
    path: '/home/.agents/skills/code-review/SKILL.md'
  },
  {
    name: 'spec',
    description: 'Define how a change should be built before writing code',
    argument_hint: '<issue>',
    source: 'user',
    path: '/home/.agents/skills/spec/SKILL.md'
  },
  {
    name: 'tdd',
    description: 'Test-driven development workflow',
    source: 'user',
    path: '/home/.agents/skills/tdd/SKILL.md'
  }
];

describe('matchSlashTrigger', () => {
  test('matches bare slash at start of draft', () => {
    expect(matchSlashTrigger('/', 1)).toEqual({ query: '', start: 0, end: 1 });
  });

  test('matches partial skill query at start or after whitespace', () => {
    expect(matchSlashTrigger('/sp', 3)).toEqual({ query: 'sp', start: 0, end: 3 });
    expect(matchSlashTrigger('please run /cod', 15)).toEqual({
      query: 'cod',
      start: 11,
      end: 15
    });
    expect(matchSlashTrigger('line 1\n/td', 10)).toEqual({
      query: 'td',
      start: 7,
      end: 10
    });
  });

  test('does not match after space, in URLs, or in file paths', () => {
    expect(matchSlashTrigger('/spec ', 6)).toBeNull();
    expect(matchSlashTrigger('https://example.com', 19)).toBeNull();
    expect(matchSlashTrigger('/Users/leon', 11)).toBeNull();
    expect(matchSlashTrigger('foo/bar', 7)).toBeNull();
  });
});

describe('filterSlashSkills', () => {
  test('returns all skills when query is empty', () => {
    expect(filterSlashSkills(SAMPLE_SKILLS, '').map((s) => s.name)).toEqual([
      'browser',
      'code-review',
      'spec',
      'tdd'
    ]);
  });

  test('ranks exact and prefix name matches before substring and description matches', () => {
    expect(filterSlashSkills(SAMPLE_SKILLS, 'spec').map((s) => s.name)).toEqual([
      'spec',
      'code-review'
    ]);
    expect(filterSlashSkills(SAMPLE_SKILLS, 'review').map((s) => s.name)).toEqual(['code-review']);
    expect(filterSlashSkills(SAMPLE_SKILLS, 'screenshot').map((s) => s.name)).toEqual(['browser']);
  });
});

describe('applySlashSkillSelection', () => {
  test('inserts selected skill with trailing space and updates cursor', () => {
    const match = matchSlashTrigger('/sp', 3)!;
    expect(applySlashSkillSelection('/sp', match, 'spec')).toEqual({
      text: '/spec ',
      cursorPos: 6
    });
  });

  test('preserves surrounding text and avoids double space', () => {
    const draft = 'run /sp now';
    const match = matchSlashTrigger(draft, 7)!;
    expect(applySlashSkillSelection(draft, match, 'spec')).toEqual({
      text: 'run /spec now',
      cursorPos: 9
    });
  });
});

describe('tokenizeSlashSkills', () => {
  test('highlights known skills at start, mid-sentence, and with punctuation', () => {
    const segments = tokenizeSlashSkills('/spec build login, then /code-review.', SAMPLE_SKILLS);
    expect(segments).toEqual([
      { text: '/spec', skill: SAMPLE_SKILLS[2] },
      { text: ' build login, then ' },
      { text: '/code-review', skill: SAMPLE_SKILLS[1] },
      { text: '.' }
    ]);
  });

  test('matches skill names case-insensitively', () => {
    const segments = tokenizeSlashSkills('Use /TDD now', SAMPLE_SKILLS);
    expect(segments).toEqual([
      { text: 'Use ' },
      { text: '/TDD', skill: SAMPLE_SKILLS[3] },
      { text: ' now' }
    ]);
  });

  test('ignores unknown slash tokens, file paths, and URLs', () => {
    expect(
      tokenizeSlashSkills('check /unknown /spec/foo https://example.com/spec', SAMPLE_SKILLS)
    ).toEqual([{ text: 'check /unknown /spec/foo https://example.com/spec' }]);
  });

  test('returns plain text when no skills are loaded', () => {
    expect(tokenizeSlashSkills('/spec hello', [])).toEqual([{ text: '/spec hello' }]);
    expect(tokenizeSlashSkills('', SAMPLE_SKILLS)).toEqual([]);
  });
});

describe('clank skill detection', () => {
  const WITH_CLANK: SkillInfo[] = [
    ...SAMPLE_SKILLS,
    {
      name: 'clank',
      description: 'Launch a multi-provider Clank',
      source: 'builtin',
      path: '/repo/.agents/skills/clank/SKILL.md'
    }
  ];

  test('isClankSkillName matches case-insensitively and ignores other skills', () => {
    expect(isClankSkillName('clank')).toBe(true);
    expect(isClankSkillName('CLANK')).toBe(true);
    expect(isClankSkillName(' clank ')).toBe(true);
    expect(isClankSkillName('spec')).toBe(false);
    expect(isClankSkillName('clankers')).toBe(false);
    expect(isClankSkillName(undefined)).toBe(false);
  });

  test('hasClankSkillSegment detects /clank tokens regardless of position or casing', () => {
    expect(hasClankSkillSegment(tokenizeSlashSkills('/clank ship the feature', WITH_CLANK))).toBe(true);
    expect(hasClankSkillSegment(tokenizeSlashSkills('please /CLANK this', WITH_CLANK))).toBe(true);
    expect(hasClankSkillSegment(tokenizeSlashSkills('/spec then /clank.', WITH_CLANK))).toBe(true);
    expect(hasClankSkillSegment(tokenizeSlashSkills('/spec build login', WITH_CLANK))).toBe(false);
    expect(hasClankSkillSegment(tokenizeSlashSkills('see /Users/clank/file', WITH_CLANK))).toBe(false);
    expect(hasClankSkillSegment(tokenizeSlashSkills('https://example.com/clank', WITH_CLANK))).toBe(false);
  });
});
