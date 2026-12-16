<script lang="ts">
  import { avatarImageFilter, getRobotAvatar, resolvePersonaAvatar } from '../robotAvatars';

  interface Props {
    avatar?: string | null;
    personaId?: string;
    name?: string;
    initials?: string;
    accent?: string;
    /** CSS hue-rotate degrees for themed color variations of the base robot sprites. */
    hueRotate?: number;
    /** CSS saturate multiplier paired with hueRotate. */
    saturate?: number;
    size?: number;
    /** Hide from assistive tech when a visible name sits next to the avatar. */
    decorative?: boolean;
    rounded?: 'circle' | 'rounded';
    class?: string;
  }

  let {
    avatar = null,
    personaId,
    name,
    initials,
    accent,
    hueRotate = 0,
    saturate = 1,
    size = 32,
    decorative = true,
    rounded = 'circle',
    class: className = ''
  }: Props = $props();

  const def = $derived(getRobotAvatar(resolvePersonaAvatar({ id: personaId, name, avatar })));
  const src = $derived(def?.src ?? '');
  const imgFilter = $derived(avatarImageFilter(hueRotate, saturate));
  // Tracks the specific src that failed so switching avatars retries the image.
  let failedSrc = $state<string | null>(null);
  const failed = $derived(!src || failedSrc === src);
  const fallbackText = $derived(
    (initials || (name ?? '').slice(0, 2) || '?').toUpperCase()
  );
  const alt = $derived(
    decorative ? '' : `${name ? `${name}'s` : 'Robot'} avatar${def ? ` (${def.name})` : ''}`
  );
</script>

<span
  class="robot-avatar {className}"
  class:circle={rounded === 'circle'}
  class:compact={size <= 20}
  class:sub-native={size < 16}
  class:failed
  style:--ra-size="{size}px"
  style:--ra-accent={accent || null}
  role={decorative ? undefined : 'img'}
  aria-label={decorative ? undefined : alt}
  aria-hidden={decorative ? 'true' : undefined}
>
  {#if failed}
    <span class="robot-avatar-initials" style:background={accent || 'var(--accent-color)'}>
      {fallbackText}
    </span>
  {:else}
    <img
      {src}
      alt=""
      width={size}
      height={size}
      draggable="false"
      decoding="async"
      style:filter={imgFilter ?? null}
      onerror={() => (failedSrc = src)}
    />
  {/if}
</span>

<style>
  .robot-avatar {
    --ra-ring: color-mix(in srgb, var(--ra-accent, var(--border-medium)) 70%, transparent);
    --ra-ring-width: 1.5px;
    position: relative;
    display: inline-flex;
    flex-shrink: 0;
    width: var(--ra-size);
    height: var(--ra-size);
    border-radius: calc(var(--ra-size) * 0.27);
    overflow: hidden;
    box-sizing: border-box;
    background: #151619;
    user-select: none;
  }

  .robot-avatar.circle {
    border-radius: 50%;
  }

  /* At <=20px a 1.5px ring would cover most of the sprite's 1-cell transparent margin. */
  .robot-avatar.compact {
    --ra-ring: color-mix(in srgb, var(--ra-accent, var(--border-medium)) 50%, transparent);
    --ra-ring-width: 1px;
  }

  .robot-avatar.failed {
    background: transparent;
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    image-rendering: pixelated;
    border-radius: inherit;
  }

  /* Below the 16px native grid, nearest-neighbour would drop whole sprite rows/cols; smooth instead. */
  .robot-avatar.sub-native img {
    image-rendering: auto;
  }

  /* Ring drawn above the image so it stays visible over dark portraits. */
  .robot-avatar:not(.failed)::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 var(--ra-ring-width) var(--ra-ring);
    pointer-events: none;
  }

  .robot-avatar-initials {
    width: 100%;
    height: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
    font-size: calc(var(--ra-size) * 0.4);
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1;
    border-radius: inherit;
  }
</style>
