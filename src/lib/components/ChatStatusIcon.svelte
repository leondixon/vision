<script lang="ts">
  import {
    getAnimationDelayOffset,
    getChatSessionStatusMeta,
    type ChatSessionStatus
  } from '../chatStatus';

  interface Props {
    status: ChatSessionStatus;
    size?: number;
    /** Stable seed (e.g. chat id) used to de-sync animations between icons. */
    seed?: string;
    /** When true the icon is hidden from assistive tech (parent already conveys status). */
    decorative?: boolean;
    /** Freeze running/needs-input motion when another busy indicator on the same surface is animating. */
    still?: boolean;
    class?: string;
  }

  let {
    status,
    size = 15,
    seed,
    decorative = false,
    still = false,
    class: className = ''
  }: Props = $props();

  // "Ready" rests static (dozens of sidebar rows looping forever drains battery); glance once on arrival.
  const GREET_MS = 2000;
  let greeting = $state(false);
  let prevStatus: ChatSessionStatus | null = null;
  $effect(() => {
    const next = status;
    const changedToReady = prevStatus !== null && prevStatus !== next && next === 'ready';
    prevStatus = next;
    if (!changedToReady) return;
    greeting = true;
    const handle = setTimeout(() => (greeting = false), GREET_MS);
    return () => {
      clearTimeout(handle);
      greeting = false;
    };
  });

  const uid = $props.id();
  const meta = $derived(getChatSessionStatusMeta(status));
  const delay = $derived(getAnimationDelayOffset(seed));

  // 8-tooth gear centred on (8,8) in a 16×16 viewBox, with a 2.1-radius axle hole.
  const GEAR =
    'M6.72 2.65 L7.01 0.67 L8.99 0.67 L9.28 2.65 A5.5 5.5 0 0 1 10.87 3.31 L12.49 2.12 L13.88 3.51 L12.69 5.13 A5.5 5.5 0 0 1 13.35 6.72 L15.33 7.01 L15.33 8.99 L13.35 9.28 A5.5 5.5 0 0 1 12.69 10.87 L13.88 12.49 L12.49 13.88 L10.87 12.69 A5.5 5.5 0 0 1 9.28 13.35 L8.99 15.33 L7.01 15.33 L6.72 13.35 A5.5 5.5 0 0 1 5.13 12.69 L3.51 13.88 L2.12 12.49 L3.31 10.87 A5.5 5.5 0 0 1 2.65 9.28 L0.67 8.99 L0.67 7.01 L2.65 6.72 A5.5 5.5 0 0 1 3.31 5.13 L2.12 3.51 L3.51 2.12 L5.13 3.31 A5.5 5.5 0 0 1 6.72 2.65Z M10.1 8 A2.1 2.1 0 1 0 5.9 8 A2.1 2.1 0 1 0 10.1 8Z';

  // Jagged wedge around the upper-right tooth: the piece that has snapped off.
  const CHIP = '8.82 5.96 9.7 4.6 9.25 3.7 10.3 1.6 11.2 -1 17 -1 17 4.6 14.4 5.7 12.3 6.95 11.5 6.4 10.04 7.18';

  const SPARK = 'M0 -1.6 L0.42 -0.42 L1.6 0 L0.42 0.42 L0 1.6 L-0.42 0.42 L-1.6 0 L-0.42 -0.42Z';
</script>

<span
  class="chat-status-icon {status} {className}"
  class:still
  class:greeting
  data-status={status}
  style:--cs-size={`${size}px`}
  style:--cs-delay={delay}
  role={decorative ? undefined : 'img'}
  aria-label={decorative ? undefined : meta.ariaLabel}
  aria-hidden={decorative ? 'true' : undefined}
  title={decorative ? undefined : meta.label}
>
  {#if status === 'running'}
    <svg viewBox="0 0 16 16" width={size} height={size} aria-hidden="true" focusable="false">
      <g class="cs-spin">
        <path d={GEAR} fill="currentColor" fill-rule="evenodd" />
      </g>
    </svg>
  {:else if status === 'needs_input'}
    <svg viewBox="0 0 16 16" width={size} height={size} aria-hidden="true" focusable="false">
      <defs>
        <mask id="{uid}-body" maskUnits="userSpaceOnUse" x="-2" y="-2" width="20" height="20">
          <rect x="-2" y="-2" width="20" height="20" fill="white" />
          <polygon
            points={CHIP}
            fill="black"
            stroke="black"
            stroke-width="0.75"
            stroke-linejoin="round"
          />
        </mask>
        <clipPath id="{uid}-chip">
          <polygon points={CHIP} />
        </clipPath>
      </defs>
      <g class="cs-stutter">
        <path d={GEAR} fill="currentColor" fill-rule="evenodd" mask="url(#{uid}-body)" />
        <g transform="translate(0.85 -0.8) rotate(15 11.5 4.5)">
          <g class="cs-chip">
            <path
              d={GEAR}
              fill="currentColor"
              fill-rule="evenodd"
              clip-path="url(#{uid}-chip)"
            />
          </g>
        </g>
      </g>
      <path class="cs-spark" d={SPARK} transform="translate(13.9 7.3)" />
    </svg>
  {:else}
    <svg viewBox="0 0 16 16" width={size} height={size} aria-hidden="true" focusable="false">
      <!-- antenna -->
      <line
        x1="8"
        y1="4.6"
        x2="8"
        y2="2.6"
        stroke="currentColor"
        stroke-width="1.3"
        stroke-linecap="round"
      />
      <circle class="cs-antenna" cx="8" cy="2" r="1.2" fill="currentColor" />
      <!-- ears -->
      <rect x="0.7" y="8" width="1.4" height="3" rx="0.7" fill="currentColor" />
      <rect x="13.9" y="8" width="1.4" height="3" rx="0.7" fill="currentColor" />
      <!-- head -->
      <rect
        class="cs-head"
        x="2.65"
        y="4.65"
        width="10.7"
        height="9.7"
        rx="3"
        stroke="currentColor"
        stroke-width="1.3"
      />
      <!-- eyes -->
      <g class="cs-eyes">
        <rect class="cs-eye" x="5" y="8" width="1.9" height="2.6" rx="0.95" fill="currentColor" />
        <rect class="cs-eye" x="9.1" y="8" width="1.9" height="2.6" rx="0.95" fill="currentColor" />
      </g>
    </svg>
  {/if}
</span>

<style>
  .chat-status-icon {
    --cs-running: var(--success);
    --cs-needs-input: var(--warning);
    --cs-spark: #fde68a;
    --cs-ready: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: var(--cs-size);
    height: var(--cs-size);
    line-height: 0;
    color: var(--cs-ready);
    transition: color var(--motion-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  :global(:root[data-theme='light']) .chat-status-icon {
    --cs-spark: var(--warning);
  }

  .chat-status-icon svg {
    display: block;
    overflow: visible;
  }

  .chat-status-icon.running {
    color: var(--cs-running);
  }

  .chat-status-icon.needs_input {
    color: var(--cs-needs-input);
  }

  /* Rotation groups pivot on the gear centre (8,8) of the viewBox. */
  .cs-spin,
  .cs-stutter {
    transform-box: view-box;
    transform-origin: 8px 8px;
  }

  /* ── Running: steady spinning cog ─────────────────────────────── */
  .cs-spin {
    animation: cs-spin 2.4s linear infinite;
    animation-delay: var(--cs-delay, 0s);
  }

  @keyframes cs-spin {
    to {
      transform: rotate(360deg);
    }
  }

  /* ── Needs input: broken cog that tries to turn, jams, and sparks ─ */
  .cs-stutter {
    animation: cs-stutter 2.8s ease-in-out infinite;
    animation-delay: var(--cs-delay, 0s);
  }

  @keyframes cs-stutter {
    0%,
    62%,
    100% {
      transform: rotate(0deg);
    }
    68% {
      transform: rotate(22deg);
    }
    71% {
      transform: rotate(14deg);
    }
    74% {
      transform: rotate(19deg);
    }
    86% {
      transform: rotate(19deg);
    }
    94% {
      transform: rotate(0deg);
    }
  }

  /* fill-box would use the unclipped full-gear bbox, so pivot explicitly on the
     inner fracture hinge (near the hub) in viewBox units. */
  .cs-chip {
    transform-box: view-box;
    transform-origin: 10px 6px;
    animation: cs-chip 2.8s ease-in-out infinite;
    animation-delay: var(--cs-delay, 0s);
  }

  @keyframes cs-chip {
    0%,
    67%,
    100% {
      transform: rotate(0deg);
    }
    70% {
      transform: rotate(-14deg);
    }
    73% {
      transform: rotate(8deg);
    }
    76% {
      transform: rotate(-4deg);
    }
    80% {
      transform: rotate(0deg);
    }
  }

  .cs-spark {
    fill: var(--cs-spark);
    opacity: 0;
    transform-box: fill-box;
    transform-origin: center;
    animation: cs-spark 2.8s ease-out infinite;
    animation-delay: var(--cs-delay, 0s);
  }

  @keyframes cs-spark {
    0%,
    67%,
    100% {
      opacity: 0;
      scale: 0.4;
    }
    70% {
      opacity: 1;
      scale: 1.15;
    }
    78% {
      opacity: 0;
      scale: 0.6;
    }
  }

  /* ── Ready: mini robot, static at rest; glances + blinks once on hover or arrival ── */
  .cs-head {
    fill: color-mix(in srgb, currentColor 16%, transparent);
  }

  .cs-eye {
    transform-box: fill-box;
    transform-origin: center;
  }

  .cs-antenna {
    opacity: 0.75;
  }

  @media (prefers-reduced-motion: no-preference) {
    .chat-status-icon.ready:hover .cs-eyes,
    :global(:hover) > .chat-status-icon.ready .cs-eyes,
    .chat-status-icon.ready.greeting .cs-eyes {
      animation: cs-glance 1.8s ease-in-out 1;
    }

    .chat-status-icon.ready:hover .cs-eye,
    :global(:hover) > .chat-status-icon.ready .cs-eye,
    .chat-status-icon.ready.greeting .cs-eye {
      animation: cs-blink 1.8s ease-in-out 1;
    }

    .chat-status-icon.ready:hover .cs-antenna,
    :global(:hover) > .chat-status-icon.ready .cs-antenna,
    .chat-status-icon.ready.greeting .cs-antenna {
      animation: cs-antenna 1.8s ease-in-out 1;
    }
  }

  @keyframes cs-glance {
    0%,
    100% {
      transform: translateX(0);
    }
    12%,
    32% {
      transform: translateX(-1.3px);
    }
    42%,
    62% {
      transform: translateX(1.3px);
    }
    74% {
      transform: translateX(0);
    }
  }

  @keyframes cs-blink {
    0%,
    78%,
    90%,
    100% {
      transform: scaleY(1);
    }
    84% {
      transform: scaleY(0.12);
    }
  }

  @keyframes cs-antenna {
    0%,
    100% {
      opacity: 0.75;
    }
    20%,
    70% {
      opacity: 1;
    }
  }

  .chat-status-icon.still .cs-spin,
  .chat-status-icon.still .cs-stutter,
  .chat-status-icon.still .cs-chip {
    animation: none;
  }

  .chat-status-icon.still .cs-spark {
    animation: none;
    opacity: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .cs-spin,
    .cs-stutter,
    .cs-chip,
    .cs-eyes,
    .cs-eye,
    .cs-antenna {
      animation: none;
      transform: none;
    }

    .cs-antenna {
      opacity: 1;
    }

    .cs-spark {
      animation: none;
      opacity: 0;
    }
  }
</style>
