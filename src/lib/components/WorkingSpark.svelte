<script lang="ts">
  interface Props {
    size?: number;
  }

  let { size = 15 }: Props = $props();
</script>

<svg
  class="working-spark"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  aria-hidden="true"
  focusable="false"
>
  <g stroke="currentColor" stroke-width="2.4" stroke-linecap="round">
    <line x1="12" y1="2.5" x2="12" y2="21.5" />
    <line x1="2.5" y1="12" x2="21.5" y2="12" />
    <line x1="5.3" y1="5.3" x2="18.7" y2="18.7" />
    <line x1="18.7" y1="5.3" x2="5.3" y2="18.7" />
  </g>
</svg>

<style>
  .working-spark {
    flex-shrink: 0;
    display: block;
    color: var(--spark, #d97757);
    transform-origin: 50% 50%;
    animation: spark-rotate 6s linear infinite;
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
