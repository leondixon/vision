<script lang="ts">
  import { FileText } from 'lucide-svelte';
  import Badge from '../ui/Badge.svelte';
  import { extractMessageMarkdownPaths } from '../../docComments';
  import { fileBasename } from '../../toolSteps';
  import { store } from '../../stores/app.svelte';
  import type { ChatMarkdownFile, ChatMessage } from '../../types';

  interface Props {
    message: ChatMessage;
  }

  let { message }: Props = $props();

  function normalizeDocPath(path: string): string {
    return path.trim().replace(/\\/g, '/').replace(/^\.\//, '');
  }

  function findChatMarkdownFile(path: string): ChatMarkdownFile | null {
    const needle = normalizeDocPath(path);
    for (const file of store.chatMarkdownFiles) {
      const keys = [file.path, file.resolved_path, file.display_path].map(normalizeDocPath);
      if (keys.some((key) => key === needle || key.endsWith(`/${needle}`) || needle.endsWith(`/${key}`))) {
        return file;
      }
    }
    return null;
  }

  function sameDocPath(a: string, b: string): boolean {
    return a === b || a.endsWith(`/${b}`) || b.endsWith(`/${a}`);
  }

  // Tool calls often carry absolute paths while prose names the relative one; show one chip per file.
  const chips = $derived.by(() => {
    if (!message.content && !(message.tool_calls?.length ?? 0)) return [];
    const out: { path: string; name: string; openComments: number; generated: boolean }[] = [];
    for (const raw of extractMessageMarkdownPaths(message)) {
      const file = findChatMarkdownFile(raw);
      const path = file?.path ?? normalizeDocPath(raw);
      const existing = out.findIndex((chip) => sameDocPath(chip.path, path));
      if (existing !== -1) {
        if (!file && path.length > out[existing].path.length) out[existing].path = path;
        continue;
      }
      out.push({
        path,
        name: fileBasename(path),
        openComments: file?.open_comment_count ?? 0,
        generated: file?.source === 'generated' || file?.source === 'modified'
      });
    }
    return out;
  });
</script>

{#if chips.length > 0}
  <div class="msg-doc-chips" role="list" aria-label="Markdown documents in this message">
    {#each chips as chip (chip.path)}
      <div role="listitem">
        <button
          type="button"
          class="msg-doc-chip"
          class:generated={chip.generated}
          title={chip.path}
          aria-label={`Open ${chip.name} in document viewer${chip.openComments > 0 ? ` (${chip.openComments} open ${chip.openComments === 1 ? 'comment' : 'comments'})` : ''}`}
          onclick={() => void store.openDocFile(chip.path)}
        >
          <FileText size={12} aria-hidden="true" />
          <span class="msg-doc-chip-name">{chip.name}</span>
          {#if chip.openComments > 0}
            <Badge tone="accent" variant="solid" size="xs" pill aria-hidden="true">{chip.openComments}</Badge>
          {/if}
        </button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .msg-doc-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }

  .msg-doc-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    height: 26px;
    padding: 0 10px 0 8px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .msg-doc-chip.generated {
    color: var(--text-primary);
  }

  .msg-doc-chip > :global(svg) {
    flex-shrink: 0;
    color: var(--accent-text);
  }

  .msg-doc-chip:hover {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .msg-doc-chip:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .msg-doc-chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
