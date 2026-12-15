import { describe, expect, test } from 'bun:test';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  AVATAR_COLOR_THEMES,
  ROBOT_AVATARS,
  avatarImageFilter,
  getRobotAvatar,
  isRobotAvatarId,
  resolvePersonaAvatar,
  resolveSwarmMemberAvatar,
  resolveSwarmMemberAvatars
} from '../src/lib/robotAvatars';

describe('ROBOT_AVATARS', () => {
  test('has 20 unique avatars with relative png paths and existing assets', () => {
    expect(ROBOT_AVATARS).toHaveLength(20);
    expect(ROBOT_AVATARS[0].id).toBe('roger');
    expect(new Set(ROBOT_AVATARS.map((a) => a.id)).size).toBe(20);
    for (const a of ROBOT_AVATARS) {
      expect(a.src).toBe(`./avatars/${a.id}.png`);
      expect(existsSync(resolve(import.meta.dir, '..', 'public', 'avatars', `${a.id}.png`))).toBe(true);
      expect(a.defaultAccent).toMatch(/^#[0-9a-f]{6}$/i);
      expect(a.name.length).toBeGreaterThan(0);
      expect(a.archetype.length).toBeGreaterThan(0);
    }
  });

  test('getRobotAvatar / isRobotAvatarId', () => {
    expect(getRobotAvatar('roger')?.name).toBe('Roger');
    expect(getRobotAvatar('zenith')?.name).toBe('Zenith');
    expect(getRobotAvatar('nope')).toBeUndefined();
    expect(getRobotAvatar(null)).toBeUndefined();
    expect(isRobotAvatarId('nova')).toBe(true);
    expect(isRobotAvatarId('bolt')).toBe(true);
    expect(isRobotAvatarId('Nova')).toBe(false);
    expect(isRobotAvatarId(undefined)).toBe(false);
  });
});

describe('resolvePersonaAvatar', () => {
  test('maps builtins to their defaults', () => {
    expect(resolvePersonaAvatar({ id: 'pm', name: 'Maya' })).toBe('envoy');
    expect(resolvePersonaAvatar({ id: 'eng', name: 'Devon' })).toBe('vanguard');
    expect(resolvePersonaAvatar({ id: 'qa', name: 'Sora' })).toBe('sentinel');
  });

  test('explicit valid avatar overrides builtin default', () => {
    expect(resolvePersonaAvatar({ id: 'pm', avatar: 'spectre' })).toBe('spectre');
    expect(resolvePersonaAvatar({ id: 'custom-1', avatar: 'forge' })).toBe('forge');
  });

  test('hashes custom personas deterministically to a valid avatar', () => {
    const ids = new Set(ROBOT_AVATARS.map((a) => a.id));
    const a = resolvePersonaAvatar({ id: 'persona-abc' });
    expect(resolvePersonaAvatar({ id: 'persona-abc' })).toBe(a);
    expect(ids.has(a)).toBe(true);
    const spread = new Set(
      Array.from({ length: 64 }, (_, i) => resolvePersonaAvatar({ id: `p-${i}` }))
    );
    expect(spread.size).toBeGreaterThan(1);
  });

  test('falls back gracefully on unknown or empty avatar values', () => {
    const ids = new Set(ROBOT_AVATARS.map((a) => a.id));
    expect(resolvePersonaAvatar({ id: 'qa', avatar: 'bogus' })).toBe('sentinel');
    expect(resolvePersonaAvatar({ id: 'eng', avatar: '' })).toBe('vanguard');
    expect(resolvePersonaAvatar({ id: 'x', avatar: null })).toBe(resolvePersonaAvatar({ id: 'x' }));
    expect(resolvePersonaAvatar({ name: 'Zed' })).toBe(resolvePersonaAvatar({ id: 'Zed' }));
    expect(ids.has(resolvePersonaAvatar({}))).toBe(true);
    expect(resolvePersonaAvatar({})).toBe(resolvePersonaAvatar({ name: 'roger' }));
  });
});

describe('AVATAR_COLOR_THEMES & swarm member avatars', () => {
  test('exposes distinct hex color themes and CSS filter helper', () => {
    expect(AVATAR_COLOR_THEMES.length).toBeGreaterThanOrEqual(12);
    expect(new Set(AVATAR_COLOR_THEMES.map((t) => t.id)).size).toBe(AVATAR_COLOR_THEMES.length);
    for (const t of AVATAR_COLOR_THEMES) {
      expect(t.accent).toMatch(/^#[0-9a-f]{6}$/i);
    }
    expect(avatarImageFilter(0, 1)).toBeUndefined();
    expect(avatarImageFilter(145, 1.15)).toBe('hue-rotate(145deg) saturate(1.15)');
  });

  test('assigns distinct avatars and color themes across a clank without reshuffling existing members', () => {
    const initial = ['coordinator', 'schema-extractor', 'part-head', 'ui-author', 'qa-reviewer'];
    const map1 = resolveSwarmMemberAvatars('swarm-alpha', initial);

    expect(Object.keys(map1)).toHaveLength(initial.length);
    // All 5 members get distinct robot silhouettes AND distinct color themes.
    expect(new Set(Object.values(map1).map((v) => v.avatar)).size).toBe(initial.length);
    expect(new Set(Object.values(map1).map((v) => v.theme.id)).size).toBe(initial.length);

    // Appending new agents preserves existing assignments verbatim.
    const expanded = [...initial, 'docs-writer', 'perf-auditor'];
    const map2 = resolveSwarmMemberAvatars('swarm-alpha', expanded);
    for (const name of initial) {
      expect(map2[name]).toEqual(map1[name]);
    }
    expect(new Set(Object.values(map2).map((v) => v.avatar)).size).toBe(expanded.length);
    expect(new Set(Object.values(map2).map((v) => v.theme.id)).size).toBe(expanded.length);
  });

  test('avoids repeating (avatar, theme) pairs even in very large clanks', () => {
    const names = Array.from({ length: 40 }, (_, i) => `worker-${i}`);
    const map = resolveSwarmMemberAvatars('swarm-large', names);
    const pairs = new Set(Object.values(map).map((v) => `${v.avatar}:${v.theme.id}`));
    expect(pairs.size).toBe(40);
  });

  test('single-member lookup is deterministic and matches roster lookup', () => {
    const roster = ['coordinator', 'lane-a', 'lane-b'];
    const map = resolveSwarmMemberAvatars('swarm-1', roster);
    expect(resolveSwarmMemberAvatar('swarm-1', 'lane-b', roster)).toEqual(map['lane-b']);
    const standalone = resolveSwarmMemberAvatar('swarm-1', 'lane-b');
    expect(isRobotAvatarId(standalone.avatar)).toBe(true);
    expect(standalone.accent).toMatch(/^#[0-9a-f]{6}$/i);
  });
});
