<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 15 }: Props = $props();

  // Roger's 8-tooth gear, same geometry as ChatStatusIcon so the working indicator and sidebar status match.
  const GEAR =
    'M6.72 2.65 L7.01 0.67 L8.99 0.67 L9.28 2.65 A5.5 5.5 0 0 1 10.87 3.31 L12.49 2.12 L13.88 3.51 L12.69 5.13 A5.5 5.5 0 0 1 13.35 6.72 L15.33 7.01 L15.33 8.99 L13.35 9.28 A5.5 5.5 0 0 1 12.69 10.87 L13.88 12.49 L12.49 13.88 L10.87 12.69 A5.5 5.5 0 0 1 9.28 13.35 L8.99 15.33 L7.01 15.33 L6.72 13.35 A5.5 5.5 0 0 1 5.13 12.69 L3.51 13.88 L2.12 12.49 L3.31 10.87 A5.5 5.5 0 0 1 2.65 9.28 L0.67 8.99 L0.67 7.01 L2.65 6.72 A5.5 5.5 0 0 1 3.31 5.13 L2.12 3.51 L3.51 2.12 L5.13 3.31 A5.5 5.5 0 0 1 6.72 2.65Z M10.1 8 A2.1 2.1 0 1 0 5.9 8 A2.1 2.1 0 1 0 10.1 8Z';
</script>

<svg
  class="working-spark"
  width={size}
  height={size}
  viewBox="0 0 16 16"
  aria-hidden="true"
  focusable="false"
>
  <path d={GEAR} fill="currentColor" fill-rule="evenodd" />
  <circle class="core" cx="8" cy="8" r="1.05" fill="currentColor" />
</svg>

<style>
  .working-spark {
    flex-shrink: 0;
    display: block;
    color: var(--spark, #d99b52);
    transform-origin: 50% 50%;
    animation: spark-rotate 5s linear infinite;
  }

  .core {
    opacity: 0.55;
  }

  @keyframes spark-rotate {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .working-spark {
      animation: none;
    }
  }
</style>
