export const ROBOT_AVATAR_IDS = [
  'roger',
  'envoy',
  'vanguard',
  'sentinel',
  'astro',
  'spectre',
  'forge',
  'nova'
] as const;

export type RobotAvatarId = (typeof ROBOT_AVATAR_IDS)[number];

export interface RobotAvatarDef {
  readonly id: RobotAvatarId;
  readonly name: string;
  readonly archetype: string;
  readonly tagline: string;
  readonly src: string;
  readonly defaultAccent: string;
}

// Relative paths because vite.config.ts uses `base: './'` (Electron loads from file://).
export const ROBOT_AVATARS: readonly RobotAvatarDef[] = [
  { id: 'roger', name: 'Roger', archetype: 'Infantry', tagline: 'Tactical battle-droid silhouette', src: './avatars/roger.png', defaultAccent: '#d99b52' },
  { id: 'envoy', name: 'Envoy', archetype: 'Protocol', tagline: 'Strategy & comms specialist', src: './avatars/envoy.png', defaultAccent: '#5e6ad2' },
  { id: 'vanguard', name: 'Vanguard', archetype: 'Tactical', tagline: 'Armored engineering lead', src: './avatars/vanguard.png', defaultAccent: '#3fb950' },
  { id: 'sentinel', name: 'Sentinel', archetype: 'Inspector', tagline: 'Precision QA recon unit', src: './avatars/sentinel.png', defaultAccent: '#f59e0b' },
  { id: 'astro', name: 'Astro', archetype: 'Utility', tagline: 'Astrogation & systems dome', src: './avatars/astro.png', defaultAccent: '#3b82f6' },
  { id: 'spectre', name: 'Spectre', archetype: 'Slicer', tagline: 'Stealth cyber-ops chassis', src: './avatars/spectre.png', defaultAccent: '#ef4444' },
  { id: 'forge', name: 'Forge', archetype: 'Engineer', tagline: 'Heavy industrial builder', src: './avatars/forge.png', defaultAccent: '#84a98c' },
  { id: 'nova', name: 'Nova', archetype: 'Support', tagline: 'Diagnostic & support frame', src: './avatars/nova.png', defaultAccent: '#06b6d4' }
];

const BUILTIN_DEFAULTS: Readonly<Record<string, RobotAvatarId>> = {
  pm: 'envoy',
  eng: 'vanguard',
  qa: 'sentinel'
};

export function isRobotAvatarId(id: unknown): id is RobotAvatarId {
  return typeof id === 'string' && (ROBOT_AVATAR_IDS as readonly string[]).includes(id);
}

export function getRobotAvatar(id: string | null | undefined): RobotAvatarDef | undefined {
  return ROBOT_AVATARS.find((a) => a.id === id);
}

function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

export function resolvePersonaAvatar(persona: {
  id?: string;
  name?: string;
  avatar?: string | null;
}): RobotAvatarId {
  if (isRobotAvatarId(persona.avatar)) return persona.avatar;
  if (persona.id && BUILTIN_DEFAULTS[persona.id]) return BUILTIN_DEFAULTS[persona.id];
  const seed = persona.id || persona.name || 'roger';
  return ROBOT_AVATARS[hashString(seed) % ROBOT_AVATARS.length].id;
}
