<script lang="ts">
  import { store } from '../../stores/app.svelte';
  import { IconButton } from '../ui';
  import { shortcut } from './platform';

  interface Props {
    drawerOpenInChat: boolean;
    onToggleRightPanel: () => void;
  }

  let { drawerOpenInChat, onToggleRightPanel }: Props = $props();

  const diffFileCount = $derived(store.activeGitDiff?.files?.length ?? 0);
</script>

<IconButton
  class="titlebar-panel-toggle"
  size="md"
  active={drawerOpenInChat}
  aria-pressed={drawerOpenInChat}
  ariaLabel={diffFileCount > 0
    ? `Toggle right panel (${diffFileCount} changed files)`
    : 'Toggle right panel'}
  title={`Toggle right panel (${shortcut('\\')})`}
  onclick={onToggleRightPanel}
>
  <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
    <rect x="2.25" y="3.5" width="15.5" height="13" rx="2.75" stroke="currentColor" stroke-width="1.5" />
    <rect x="12.5" y="6" width="2.5" height="8" rx="1" fill="currentColor" />
  </svg>
</IconButton>
