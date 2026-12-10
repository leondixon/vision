<script lang="ts">
  interface Props {
    stateType?: string | null;
    stateName?: string | null;
    color?: string | null;
    size?: number;
  }

  let { stateType = 'unstarted', stateName = '', color = null, size = 14 }: Props = $props();

  const normalizedType = $derived((stateType || 'unstarted').toLowerCase());
  const isReview = $derived((stateName || '').toLowerCase().includes('review'));

  const strokeColor = $derived.by(() => {
    if (color) return color;
    switch (normalizedType) {
      case 'triage':
        return '#f59e0b';
      case 'backlog':
        return '#8a8f98';
      case 'unstarted':
        return '#c5c8d1';
      case 'started':
        return isReview ? '#22c55e' : '#f2c94c';
      case 'completed':
        return '#5e6ad2';
      case 'canceled':
        return '#8a8f98';
      default:
        return '#8a8f98';
    }
  });
</script>

<svg
  class="linear-status-icon"
  width={size}
  height={size}
  viewBox="0 0 16 16"
  fill="none"
  aria-hidden="true"
>
  {#if normalizedType === 'triage'}
    <circle
      cx="8"
      cy="8"
      r="6"
      stroke={strokeColor}
      stroke-width="1.5"
      stroke-dasharray="2.4 2"
    />
    <path
      d="M8 4.8v3.6M8 10.6v.8"
      stroke={strokeColor}
      stroke-width="1.5"
      stroke-linecap="round"
    />
  {:else if normalizedType === 'backlog'}
    <circle
      cx="8"
      cy="8"
      r="6"
      stroke={strokeColor}
      stroke-width="1.5"
      stroke-dasharray="2.2 2.2"
    />
  {:else if normalizedType === 'started' && isReview}
    <circle cx="8" cy="8" r="6" stroke={strokeColor} stroke-width="1.5" />
    <path
      d="M8 8V4a4 4 0 1 1-4 4h4Z"
      fill={strokeColor}
    />
  {:else if normalizedType === 'started'}
    <circle cx="8" cy="8" r="6" stroke={strokeColor} stroke-width="1.5" />
    <path
      d="M8 4a4 4 0 0 1 0 8V4Z"
      fill={strokeColor}
    />
  {:else if normalizedType === 'completed'}
    <circle cx="8" cy="8" r="6.5" fill={strokeColor} />
    <path
      d="M5.2 8.2 7.1 10.1 11 6"
      stroke="#ffffff"
      stroke-width="1.6"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  {:else if normalizedType === 'canceled'}
    <circle cx="8" cy="8" r="6" stroke={strokeColor} stroke-width="1.5" />
    <path
      d="M5.7 5.7 10.3 10.3M10.3 5.7 5.7 10.3"
      stroke={strokeColor}
      stroke-width="1.45"
      stroke-linecap="round"
    />
  {:else}
    <!-- unstarted / Todo -->
    <circle cx="8" cy="8" r="6" stroke={strokeColor} stroke-width="1.5" />
  {/if}
</svg>

<style>
  .linear-status-icon {
    display: inline-block;
    flex-shrink: 0;
    vertical-align: middle;
  }
</style>
