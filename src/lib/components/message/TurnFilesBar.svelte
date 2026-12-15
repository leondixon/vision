<script lang="ts">
  import { GitCompare } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import type { EditedFile } from '../../toolSteps';

  interface Props {
    files: EditedFile[];
    chatId: string;
    messageId: string;
  }

  let { files, chatId, messageId }: Props = $props();

  const label = $derived(`${files.length} ${files.length === 1 ? 'file' : 'files'} changed`);
  const totals = $derived.by(() => {
    let added: number | null = null;
    let removed: number | null = null;
    for (const f of files) {
      if (f.added !== null) added = (added ?? 0) + f.added;
      if (f.removed !== null) removed = (removed ?? 0) + f.removed;
    }
    return { added, removed };
  });

  function reviewTurn() {
    void store.openDiffForTurn(
      chatId,
      messageId,
      files.map((f) => f.path),
      label
    );
  }

  function openGuide() {
    void store.openChangeGuide(chatId);
  }
</script>

<section class="turn-files" aria-label={label}>
  <div class="turn-files-head">
    <GitCompare size={13} aria-hidden="true" />
    <span class="turn-files-title">{label}</span>
    {#if totals.added !== null || totals.removed !== null}
      <span class="turn-files-totals">
        {#if totals.added !== null}<span class="stat-add">+{totals.added}</span>{/if}
        {#if totals.removed !== null}<span class="stat-del">−{totals.removed}</span>{/if}
      </span>
    {/if}
    <div class="turn-files-actions">
      <button
        type="button"
        class="turn-files-review"
        aria-label={`Open change guide for ${label}`}
        onclick={openGuide}
      >
        Guide
      </button>
      <button
        type="button"
        class="turn-files-review"
        aria-label={`Review ${label} in this turn`}
        onclick={reviewTurn}
      >
        Review
      </button>
    </div>
  </div>
</section>

<style>
  .turn-files {
    margin-top: 6px;
    max-width: 420px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg, 10px);
    background: var(--bg-surface);
    font-size: 12.5px;
    overflow: hidden;
  }

  .turn-files-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 6px 6px 10px;
    color: var(--text-secondary);
  }

  .turn-files-title {
    color: var(--text-primary);
    font-weight: 500;
  }

  .turn-files-totals {
    display: inline-flex;
    gap: 6px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .stat-add {
    color: var(--success);
  }

  .stat-del {
    color: var(--danger);
  }

  .turn-files-actions {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .turn-files-review {
    min-height: 24px;
    padding: 2px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .turn-files-review:hover {
    background: var(--bg-surface-hover);
  }

  .turn-files-review:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
</style>
