<script lang="ts">
  import { ArrowDown } from 'lucide-svelte';
  import { fly } from 'svelte/transition';
  import { prefersReducedMotion } from '../stickToBottom';

  interface Props {
    visible: boolean;
    onclick: () => void;
    label?: string;
    ariaLabel?: string;
  }

  let { visible, onclick, label = 'Jump to latest', ariaLabel }: Props = $props();

  const duration = prefersReducedMotion() ? 0 : 140;
</script>

<!-- Mirrors ChatView's .scroll-to-bottom-btn: place inside a `position: relative` dock; it floats 34px above. -->
{#if visible}
  <button
    type="button"
    transition:fly={{ y: 6, duration }}
    class="scroll-to-bottom-btn"
    {onclick}
    aria-label={ariaLabel ?? label}
  >
    <ArrowDown size={14} aria-hidden="true" />
    <span>{label}</span>
  </button>
{/if}

<style>
  .scroll-to-bottom-btn {
    position: absolute;
    top: -34px;
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    min-width: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: none;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.28);
    cursor: pointer;
    z-index: 30;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .scroll-to-bottom-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .scroll-to-bottom-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
