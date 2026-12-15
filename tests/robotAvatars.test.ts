import { describe, expect, test } from 'bun:test';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  ROBOT_AVATARS,
  getRobotAvatar,
  isRobotAvatarId,
  resolvePersonaAvatar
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
