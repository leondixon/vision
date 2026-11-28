<script lang="ts">
  interface Props {
    shape?: string;
    color?: string;
    size?: number;
    expression?: 'neutral' | 'happy' | 'sleeping';
    outlined?: boolean;
    animate?: 'none' | 'idle' | 'think';
    pulsing?: boolean;
  }

  let {
    shape = 'hexagon',
    color = '#fc2c3e',
    size = 38,
    expression = 'neutral',
    outlined = false,
    animate = 'none',
    pulsing = false
  }: Props = $props();

  const fill = $derived(expression === 'sleeping' ? '#707075' : color);
  const eyeColor = $derived(expression === 'sleeping' ? '#1f1f22' : '#141414');

  // Organic tilt per shape matching Grok Bot's cute mascot aesthetic
  const tilt = $derived.by(() => {
    switch (shape) {
      case 'circle': return -10;
      case 'cloud': return -10;
      case 'square': return -22;
      case 'clover': return -24;
      case 'flower': return -14;
      case 'heart': return -14;
      case 'splat': return -12;
      case 'droplet': return -18;
      case 'bean': return -14;
      case 'triangle': return -14;
      case 'pentagon': return -10;
      case 'star': return -14;
      case 'hexagon': return -24;
      default: return -14;
    }
  });
</script>

{#if pulsing}
  <div class="pulse-wrap" style:width="{size}px" style:height="{size}px">
    <span class="p-dot main" style:background={color}></span>
    <span class="p-dot sm1" style:background={color}></span>
    <span class="p-dot sm2" style:background={color}></span>
  </div>
{:else}
  <svg
    class="bot-avatar"
    class:anim-idle={animate === 'idle'}
    class:anim-think={animate === 'think'}
    width={size}
    height={size}
    viewBox="0 0 64 64"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <g transform="rotate({tilt} 32 32)">
      {#if shape === 'circle'}
        <circle
          cx="32"
          cy="32"
          r="24"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
        />
      {:else if shape === 'cloud'}
        <path
          d="M20 48 C11 48 6 42 7 34 C8 27 13 23 18 22 C20 14 28 10 36 12 C43 13 48 18 49 24 C55 26 58 32 56 39 C54 45 48 48 42 48 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'square'}
        <rect
          x="12"
          y="12"
          width="40"
          height="40"
          rx="11"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
        />
      {:else if shape === 'clover'}
        <path
          d="M32 6 C39 6 41 16 44 20 C48 23 58 25 58 32 C58 39 48 41 44 44 C41 48 39 58 32 58 C25 58 23 48 20 44 C16 41 6 39 6 32 C6 25 16 23 20 20 C23 16 25 6 32 6 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'flower'}
        <path
          d="M23 10 C30 8 34 12 36 13 C42 10 51 14 52 22 C54 27 56 33 52 40 C51 48 43 53 36 51 C31 54 22 53 18 47 C11 45 8 37 11 30 C9 22 14 12 23 10 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'heart'}
        <path
          d="M32 54 C24 51 11 41 10 27 C9 16 18 10 26 13 C29 14 31 17 32 19 C33 17 35 14 38 13 C46 10 55 16 54 27 C53 41 40 51 32 54 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'splat'}
        <path
          d="M32 8 C37 8 40 13 44 13 C49 12 54 17 52 23 C56 27 56 35 51 39 C53 45 48 52 42 50 C38 55 30 56 26 51 C20 53 13 48 15 41 C9 38 9 29 14 25 C12 19 17 12 23 14 C26 10 29 8 32 8 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'droplet'}
        <path
          d="M32 7 C36 7 53 25 53 39 C53 50 44 56 32 56 C20 56 11 50 11 39 C11 25 28 7 32 7 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'bean'}
        <path
          d="M15 22 C19 14 34 12 46 16 C56 19 59 31 53 41 C48 49 34 52 21 48 C10 44 9 32 15 22 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'triangle'}
        <path
          d="M32 9 C37 9 54 38 55 45 C56 51 50 54 44 54 L20 54 C14 54 8 51 9 45 C10 38 27 9 32 9 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'pentagon'}
        <path
          d="M32 8 C35 8 52 20 54 25 C55 29 53 47 51 51 C49 54 44 55 32 55 C20 55 15 54 13 51 C11 47 9 29 10 25 C12 20 29 8 32 8 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else if shape === 'star'}
        <path
          d="M32 7 C36 7 38 17 42 19 C46 21 56 19 57 24 C58 29 49 35 48 39 C47 43 52 53 47 55 C42 57 35 49 32 49 C29 49 22 57 17 55 C12 53 17 43 16 39 C15 35 6 29 7 24 C8 19 18 21 22 19 C26 17 28 7 32 7 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {:else}
        <!-- hexagon -->
        <path
          d="M32 7 C36 7 50 15 53 19 C56 23 56 41 53 45 C50 49 36 57 32 57 C28 57 14 49 11 45 C8 41 8 23 11 19 C14 15 28 7 32 7 Z"
          {fill}
          stroke={outlined ? '#121212' : 'none'}
          stroke-width={outlined ? 4.5 : 0}
          stroke-linejoin="round"
        />
      {/if}

      <!-- Eyes -->
      {#if expression === 'happy'}
        <path
          d="M21 34 Q25 27 29 34"
          stroke={eyeColor}
          stroke-width="3.6"
          stroke-linecap="round"
          fill="none"
        />
        <path
          d="M35 34 Q39 27 43 34"
          stroke={eyeColor}
          stroke-width="3.6"
          stroke-linecap="round"
          fill="none"
        />
      {:else if expression === 'sleeping'}
        <path d="M22 33 L28 33" stroke={eyeColor} stroke-width="3" stroke-linecap="round" />
        <path d="M36 33 L42 33" stroke={eyeColor} stroke-width="3" stroke-linecap="round" />
      {:else}
        <rect x="22.5" y="26.5" width="5.2" height="12.5" rx="2.6" fill={eyeColor} />
        <rect x="35.5" y="26.5" width="5.2" height="12.5" rx="2.6" fill={eyeColor} />
      {/if}
    </g>

    {#if expression === 'sleeping'}
      <text x="45" y="18" fill="#8e8e93" font-size="10" font-weight="700" font-family="system-ui">z</text>
      <text x="52" y="12" fill="#6e6e73" font-size="8" font-weight="700" font-family="system-ui">z</text>
    {/if}
  </svg>
{/if}

<style>
  .bot-avatar {
    display: block;
    flex-shrink: 0;
  }

  .anim-idle {
    animation: mascot-idle 3.6s ease-in-out infinite;
  }

  .anim-think {
    animation: mascot-think 0.9s ease-in-out infinite;
  }

  .pulse-wrap {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .p-dot {
    border-radius: 50%;
    position: absolute;
    animation: pulse-dot 1.2s ease-in-out infinite;
  }

  .p-dot.main {
    width: 9px;
    height: 9px;
  }

  .p-dot.sm1 {
    width: 3.5px;
    height: 3.5px;
    transform: translate(-9px, 5px);
    animation-delay: 0.25s;
    opacity: 0.7;
  }

  .p-dot.sm2 {
    width: 3px;
    height: 3px;
    transform: translate(9px, -4px);
    animation-delay: 0.55s;
    opacity: 0.5;
  }
</style>
