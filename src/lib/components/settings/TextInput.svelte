<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';

  interface Props extends Omit<HTMLInputAttributes, 'value'> {
    value?: string;
    /** Fill the container (form grids); otherwise a fixed 240px control-column width. */
    fluid?: boolean;
    el?: HTMLInputElement | null;
  }

  let { value = $bindable(''), fluid = false, el = $bindable(null), class: className, ...rest }: Props = $props();
</script>

<input bind:this={el} bind:value class={['settings-input', { fluid }, className]} {...rest} />

<style>
  .settings-input {
    width: 240px;
    max-width: 100%;
    padding: 6px 10px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .settings-input.fluid {
    width: 100%;
  }
</style>
