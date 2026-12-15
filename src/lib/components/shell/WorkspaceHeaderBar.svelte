<script lang="ts">
  import { ArrowLeft, Minimize2 } from 'lucide-svelte';
  import { Button } from '../ui';

  interface Props {
    title: string;
    /** Hover text for the title, e.g. the clank's repo root. */
    titleHint?: string;
    collapseLabel: string;
    onBack: () => void;
    onCollapse: () => void;
  }

  let { title, titleHint, collapseLabel, onBack, onCollapse }: Props = $props();
</script>

<div class="workspace-header-bar">
  <Button variant="ghost" size="sm" onclick={onBack}>
    <ArrowLeft size={14} aria-hidden="true" />
    Back to chat
  </Button>
  <span class="workspace-header-title" title={titleHint}>{title}</span>
  <Button variant="secondary" size="sm" onclick={onCollapse}>
    <Minimize2 size={13} aria-hidden="true" />
    {collapseLabel}
  </Button>
</div>

<style>
  .workspace-header-bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .workspace-header-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    color: var(--text-strong);
  }
</style>
