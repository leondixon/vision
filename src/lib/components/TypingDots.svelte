<script lang="ts">
  interface Props {
    size?: number;
    color?: string;
    label?: string;
  }

  let { size = 5, color = 'currentColor', label = 'Working' }: Props = $props();
</script>

<span class="typing-dots" role="status" aria-label={label} style:--dot-size="{size}px" style:--dot-color={color}>
  <span class="dot d1" aria-hidden="true"></span>
  <span class="dot d2" aria-hidden="true"></span>
  <span class="dot d3" aria-hidden="true"></span>
</span>

<style>
  .typing-dots {
    display: inline-flex;
    align-items: center;
    gap: calc(var(--dot-size, 5px) * 0.65);
    vertical-align: middle;
    line-height: 1;
  }

  .dot {
    width: var(--dot-size, 5px);
    height: var(--dot-size, 5px);
    border-radius: 999px;
    background: var(--dot-color, currentColor);
    opacity: 0.35;
    animation: typing-dot-bounce 1.2s ease-in-out infinite;
  }

  .d1 {
    animation-delay: 0s;
  }

  .d2 {
    animation-delay: 0.18s;
  }

  .d3 {
    animation-delay: 0.36s;
  }

  @keyframes typing-dot-bounce {
    0%,
    80%,
    100% {
      transform: translateY(0) scale(0.82);
      opacity: 0.35;
    }
    40% {
      transform: translateY(-2.5px) scale(1.1);
      opacity: 1;
    }
  }
</style>
