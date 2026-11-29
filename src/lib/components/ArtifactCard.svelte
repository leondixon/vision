<script lang="ts">
  import { Globe, FileText, Code2, Layout, File, ArrowUpRight } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { Artifact } from '../types';

  interface Props {
    artifact: Artifact;
  }

  let { artifact }: Props = $props();

  const kindLabel = $derived.by(() => {
    switch (artifact.kind) {
      case 'website':
        return artifact.source_type === 'directory' ? 'Local Site' : 'Website';
      case 'markdown':
        return 'Spec / Doc';
      case 'html':
        return 'HTML';
      case 'svg':
        return 'SVG';
      case 'json':
        return 'JSON';
      case 'code':
        return artifact.language ? artifact.language.toUpperCase() : 'Code';
      case 'text':
        return 'Text';
      default:
        return 'Artifact';
    }
  });

  const subtitle = $derived.by(() => {
    if (artifact.url) {
      try {
        const u = new URL(artifact.url);
        return u.host + (u.pathname && u.pathname !== '/' ? u.pathname : '');
      } catch {
        return artifact.url;
      }
    }
    if (artifact.file_path) {
      return artifact.file_path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
    }
    if (artifact.source_type === 'inline') {
      return 'Inline artifact';
    }
    return '';
  });
</script>

<button
  type="button"
  class="artifact-card"
  onclick={() => store.openArtifactInViewer(artifact)}
  title="Open {artifact.title} in Viewer"
>
  <span class="art-icon" data-kind={artifact.kind}>
    {#if artifact.kind === 'website'}
      <Globe size={15} />
    {:else if artifact.kind === 'markdown'}
      <FileText size={15} />
    {:else if artifact.kind === 'html' || artifact.kind === 'svg'}
      <Layout size={15} />
    {:else if artifact.kind === 'code' || artifact.kind === 'json'}
      <Code2 size={15} />
    {:else}
      <File size={15} />
    {/if}
  </span>

  <span class="art-meta">
    <span class="art-title-row">
      <span class="art-title">{artifact.title}</span>
      <span class="art-badge">{kindLabel}</span>
    </span>
    {#if subtitle}
      <span class="art-sub">{subtitle}</span>
    {/if}
  </span>

  <span class="art-open">
    <span>{artifact.kind === 'website' || artifact.kind === 'html' || artifact.kind === 'svg' ? 'Preview' : 'Open'}</span>
    <ArrowUpRight size={13} />
  </span>
</button>

<style>
  .artifact-card {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    max-width: 440px;
    padding: 9px 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    text-align: left;
    transition: background-color 0.14s ease, border-color 0.14s ease, transform 0.1s ease;
  }

  .artifact-card:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .art-icon {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .art-icon[data-kind='website'] {
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .art-icon[data-kind='html'],
  .art-icon[data-kind='svg'] {
    background: rgba(245, 158, 11, 0.15);
    color: #f59e0b;
  }

  .art-icon[data-kind='code'],
  .art-icon[data-kind='json'] {
    background: rgba(168, 85, 247, 0.15);
    color: #a855f7;
  }

  .art-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .art-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .art-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .art-badge {
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .art-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
  }

  .art-open {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-color);
    flex-shrink: 0;
  }
</style>
