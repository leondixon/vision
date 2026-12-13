<script lang="ts">
  import { ChevronDown, ChevronRight, Copy, Check, FileCode2 } from 'lucide-svelte';
  import { computeDiffStatBlocks, parseUnifiedDiff, type ParsedDiffFile } from '../diff';
  import type { GitDiffFile } from '../types';

  interface Props {
    rawDiff: string;
    files?: GitDiffFile[];
    compact?: boolean;
    maxHeight?: string;
    reviewable?: boolean;
  }

  let {
    rawDiff,
    files = [],
    compact = false,
    maxHeight = '',
    reviewable = false
  }: Props = $props();

  const parsedFiles = $derived(parseUnifiedDiff(rawDiff, files));

  let collapsedIds = $state<Record<string, boolean>>({});
  let reviewedKeys = $state<Record<string, boolean>>({});
  let copiedPath = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  function fileReviewKey(file: ParsedDiffFile): string {
    return file.newPath || file.displayPath;
  }

  function isReviewed(file: ParsedDiffFile): boolean {
    return Boolean(reviewedKeys[fileReviewKey(file)]);
  }

  function toggleReviewed(file: ParsedDiffFile) {
    const key = fileReviewKey(file);
    const nextReviewed = !reviewedKeys[key];
    reviewedKeys = {
      ...reviewedKeys,
      [key]: nextReviewed
    };
    collapsedIds = {
      ...collapsedIds,
      [file.id]: nextReviewed
    };
  }

  function isCollapsed(fileId: string): boolean {
    return Boolean(collapsedIds[fileId]);
  }

  function toggleFile(fileId: string) {
    collapsedIds = {
      ...collapsedIds,
      [fileId]: !collapsedIds[fileId]
    };
  }

  function splitDirAndName(path: string): { dir: string; name: string } {
    const idx = path.lastIndexOf('/');
    if (idx === -1) return { dir: '', name: path };
    return {
      dir: path.slice(0, idx + 1),
      name: path.slice(idx + 1)
    };
  }

  function statusBadge(file: ParsedDiffFile): { label: string; kind: string } | null {
    if (file.status === '??' || file.status === '?') {
      return { label: 'Untracked', kind: 'add' };
    }
    if (file.isNew || file.status === 'A') {
      return { label: 'Added', kind: 'add' };
    }
    if (file.isDeleted || file.status === 'D') {
      return { label: 'Deleted', kind: 'del' };
    }
    if (file.isRenamed || file.status === 'R') {
      return { label: 'Renamed', kind: 'ren' };
    }
    return null;
  }

  async function copyFilePath(path: string, event: MouseEvent) {
    event.stopPropagation();
    try {
      await navigator.clipboard.writeText(path);
      copiedPath = path;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copiedPath = null;
      }, 1400);
    } catch {
      // Clipboard may be unavailable in restricted contexts
    }
  }
</script>

<div
  class="gh-diff-root"
  class:compact
  style={maxHeight ? `max-height: ${maxHeight}; overflow-y: auto;` : undefined}
>
  {#each parsedFiles as file (file.id)}
    {@const collapsed = isCollapsed(file.id)}
    {@const reviewed = reviewable && isReviewed(file)}
    {@const badge = statusBadge(file)}
    {@const blocks = computeDiffStatBlocks(file.additions, file.deletions)}
    {@const parts = splitDirAndName(file.displayPath)}
    <section
      class="gh-file-card"
      class:reviewed
      class:collapsed
      data-diff-file-id={file.id}
      aria-label={`Diff for ${file.displayPath}`}
    >
      <header class="gh-file-header" class:collapsed>
        <button
          type="button"
          class="gh-file-toggle"
          aria-expanded={!collapsed}
          aria-controls={`${file.id}-body`}
          aria-label={collapsed
            ? `Expand diff for ${file.displayPath}`
            : `Collapse diff for ${file.displayPath}`}
          onclick={() => toggleFile(file.id)}
        >
          <span class="gh-chevron" aria-hidden="true">
            {#if collapsed}
              <ChevronRight size={13} />
            {:else}
              <ChevronDown size={13} />
            {/if}
          </span>
          <span class="gh-file-icon" aria-hidden="true">
            <FileCode2 size={13} />
          </span>
          <span class="gh-file-path selectable" title={file.displayPath}>
            {#if parts.dir}<span class="gh-file-dir">{parts.dir}</span>{/if}<span
              class="gh-file-name">{parts.name}</span
            >
          </span>
          {#if badge}
            <span class={`gh-status-pill ${badge.kind}`}>{badge.label}</span>
          {/if}
        </button>

        <div class="gh-file-meta">
          {#if file.additions > 0 || file.deletions > 0}
            <span
              class="gh-diffstat"
              aria-label={`${file.additions} additions, ${file.deletions} deletions`}
            >
              {#if file.additions > 0}
                <span class="gh-stat-add">+{file.additions}</span>
              {/if}
              {#if file.deletions > 0}
                <span class="gh-stat-del">−{file.deletions}</span>
              {/if}
              <span class="gh-stat-blocks" aria-hidden="true">
                {#each blocks as block}
                  <span class={`gh-stat-block ${block}`}></span>
                {/each}
              </span>
            </span>
          {/if}

          {#if reviewable}
            <label
              class="gh-reviewed-toggle"
              class:checked={reviewed}
              title={reviewed ? 'Marked as reviewed' : 'Mark file as reviewed'}
            >
              <input
                type="checkbox"
                class="gh-reviewed-checkbox"
                checked={reviewed}
                onchange={() => toggleReviewed(file)}
                aria-label={`Mark ${file.displayPath} as reviewed`}
              />
              <span>Reviewed</span>
            </label>
          {/if}

          <button
            type="button"
            class="gh-copy-btn"
            onclick={(e) => void copyFilePath(file.newPath || file.displayPath, e)}
            aria-label={`Copy path ${file.displayPath}`}
            title="Copy file path"
          >
            {#if copiedPath === (file.newPath || file.displayPath)}
              <Check size={12} />
            {:else}
              <Copy size={12} />
            {/if}
          </button>
        </div>
      </header>

      {#if !collapsed}
        <div id={`${file.id}-body`} class="gh-file-body">
          {#if file.hunks.length === 0}
            <div class="gh-empty-notice">
              {file.notice || 'No text changes in this file.'}
            </div>
          {:else}
            <div class="gh-table-scroll">
              <table class="gh-diff-table" aria-label={`Changes in ${file.displayPath}`}>
                <colgroup>
                  <col class="gh-col-ln" />
                  <col class="gh-col-ln" />
                  <col class="gh-col-sign" />
                  <col class="gh-col-code" />
                </colgroup>
                <tbody>
                  {#each file.hunks as hunk}
                    <tr class="gh-row-hunk">
                      <td class="gh-ln gh-hunk-ln" colspan="2" aria-hidden="true">···</td>
                      <td class="gh-sign gh-hunk-sign" aria-hidden="true"></td>
                      <td class="gh-code gh-hunk-code selectable">
                        <span class="gh-hunk-range">
                          @@ -{hunk.oldStart},{hunk.oldCount} +{hunk.newStart},{hunk.newCount} @@
                        </span>
                        {#if hunk.sectionHeading}
                          <span class="gh-hunk-ctx"> {hunk.sectionHeading}</span>
                        {/if}
                      </td>
                    </tr>

                    {#each hunk.lines as line}
                      {#if line.kind === 'meta'}
                        <tr class="gh-row-meta">
                          <td class="gh-ln" aria-hidden="true"></td>
                          <td class="gh-ln" aria-hidden="true"></td>
                          <td class="gh-sign" aria-hidden="true"></td>
                          <td class="gh-code gh-meta-code selectable">{line.text}</td>
                        </tr>
                      {:else}
                        <tr class={`gh-row-${line.kind}`}>
                          <td class="gh-ln gh-ln-old" data-line-number={line.oldLine ?? ''}>
                            {line.oldLine ?? ''}
                          </td>
                          <td class="gh-ln gh-ln-new" data-line-number={line.newLine ?? ''}>
                            {line.newLine ?? ''}
                          </td>
                          <td class="gh-sign" aria-hidden="true">
                            {#if line.kind === 'add'}+{:else if line.kind === 'del'}−{:else}&nbsp;{/if}
                          </td>
                          <td class="gh-code selectable">
                            <span class="gh-code-inner">{@html line.html || '&nbsp;'}</span>
                          </td>
                        </tr>
                      {/if}
                    {/each}
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      {/if}
    </section>
  {/each}
</div>

<style>
  .gh-diff-root {
    --diff-bg: #141519;
    --diff-header-bg: #1a1c22;
    --diff-border: rgba(255, 255, 255, 0.09);
    --diff-ln-color: #636b78;
    --diff-ln-border: rgba(255, 255, 255, 0.05);
    --diff-code-color: #d4d8e0;

    --diff-add-bg: rgba(46, 160, 67, 0.16);
    --diff-add-ln-bg: rgba(46, 160, 67, 0.22);
    --diff-add-ln-color: #68c97a;
    --diff-add-sign: #3fb950;
    --diff-add-word-bg: rgba(63, 185, 80, 0.36);

    --diff-del-bg: rgba(248, 81, 73, 0.16);
    --diff-del-ln-bg: rgba(248, 81, 73, 0.22);
    --diff-del-ln-color: #e67c76;
    --diff-del-sign: #f85149;
    --diff-del-word-bg: rgba(248, 81, 73, 0.38);

    --diff-hunk-bg: rgba(56, 139, 253, 0.11);
    --diff-hunk-ln-bg: rgba(56, 139, 253, 0.18);
    --diff-hunk-color: #79b8ff;

    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .gh-diff-root.compact {
    gap: 6px;
  }

  .gh-file-card {
    border: 1px solid var(--diff-border);
    border-radius: 8px;
    background: var(--diff-bg);
    overflow: hidden;
  }

  .gh-file-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    background: var(--diff-header-bg);
    border-bottom: 1px solid var(--diff-border);
    min-height: 32px;
  }

  .gh-file-header.collapsed {
    border-bottom-color: transparent;
  }

  .gh-file-card.reviewed .gh-file-header {
    opacity: 0.78;
  }

  .gh-file-card.reviewed .gh-file-header:hover {
    opacity: 1;
  }

  .gh-file-toggle {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    flex: 1;
    text-align: left;
    color: var(--text-primary);
    border-radius: 4px;
    padding: 1px 2px;
  }

  .gh-file-toggle:hover {
    color: var(--text-strong);
  }

  .gh-file-toggle:focus-visible,
  .gh-copy-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .gh-chevron,
  .gh-file-icon {
    display: inline-flex;
    align-items: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .gh-file-path {
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .gh-file-dir {
    color: var(--text-secondary);
  }

  .gh-file-name {
    color: var(--text-strong);
    font-weight: 600;
  }

  .gh-status-pill {
    flex-shrink: 0;
    font-size: 10px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 999px;
    line-height: 1.3;
    letter-spacing: 0.01em;
  }

  .gh-status-pill.add {
    background: rgba(46, 160, 67, 0.18);
    color: #56d364;
  }

  .gh-status-pill.del {
    background: rgba(248, 81, 73, 0.18);
    color: #ff7b72;
  }

  .gh-status-pill.ren {
    background: rgba(56, 139, 253, 0.18);
    color: #79c0ff;
  }

  .gh-file-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .gh-diffstat {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
  }

  .gh-stat-add {
    color: #3fb950;
  }

  .gh-stat-del {
    color: #f85149;
  }

  .gh-stat-blocks {
    display: inline-flex;
    align-items: center;
    gap: 1.5px;
    margin-left: 2px;
  }

  .gh-stat-block {
    width: 6px;
    height: 6px;
    border-radius: 1.5px;
  }

  .gh-stat-block.add {
    background: #3fb950;
  }

  .gh-stat-block.del {
    background: #f85149;
  }

  .gh-stat-block.neutral {
    background: rgba(255, 255, 255, 0.14);
  }

  .gh-reviewed-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border-radius: 5px;
    border: 1px solid var(--diff-border);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    line-height: 1.2;
    cursor: pointer;
    user-select: none;
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .gh-reviewed-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .gh-reviewed-toggle.checked {
    background: rgba(46, 160, 67, 0.16);
    border-color: rgba(63, 185, 80, 0.45);
    color: #56d364;
  }

  .gh-reviewed-toggle:has(:focus-visible) {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .gh-reviewed-checkbox {
    margin: 0;
    width: 12px;
    height: 12px;
    accent-color: #3fb950;
    cursor: pointer;
  }

  .gh-copy-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--text-secondary);
    transition: background 120ms ease, color 120ms ease;
  }

  .gh-copy-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .gh-empty-notice {
    padding: 12px 14px;
    font-size: 11.5px;
    color: var(--text-secondary);
    font-style: italic;
  }

  .gh-table-scroll {
    overflow: hidden;
    background: var(--diff-bg);
  }

  .gh-diff-table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.55;
    tab-size: 2;
  }

  .gh-diff-root.compact .gh-diff-table {
    font-size: 11px;
    line-height: 1.48;
  }

  .gh-col-ln {
    width: 38px;
  }

  .gh-col-sign {
    width: 18px;
  }

  .gh-col-code {
    width: auto;
  }

  .gh-ln {
    min-width: 34px;
    padding: 0 7px;
    text-align: right;
    vertical-align: top;
    color: var(--diff-ln-color);
    font-variant-numeric: tabular-nums;
    user-select: none;
    white-space: nowrap;
    border-right: 1px solid var(--diff-ln-border);
  }

  .gh-ln-new {
    border-right-color: transparent;
  }

  .gh-sign {
    width: 18px;
    min-width: 18px;
    padding: 0 4px 0 6px;
    text-align: center;
    vertical-align: top;
    user-select: none;
    white-space: nowrap;
    font-weight: 600;
  }

  .gh-code {
    padding: 0 12px 0 4px;
    vertical-align: top;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
    color: var(--diff-code-color);
  }

  .gh-code-inner {
    display: inline;
  }

  /* Context rows */
  .gh-row-context .gh-sign {
    color: transparent;
  }

  /* Added rows */
  .gh-row-add {
    background: var(--diff-add-bg);
  }

  .gh-row-add .gh-ln {
    background: var(--diff-add-ln-bg);
    color: var(--diff-add-ln-color);
  }

  .gh-row-add .gh-sign {
    color: var(--diff-add-sign);
  }

  /* Deleted rows */
  .gh-row-del {
    background: var(--diff-del-bg);
  }

  .gh-row-del .gh-ln {
    background: var(--diff-del-ln-bg);
    color: var(--diff-del-ln-color);
  }

  .gh-row-del .gh-sign {
    color: var(--diff-del-sign);
  }

  /* Hunk header rows */
  .gh-row-hunk {
    background: var(--diff-hunk-bg);
  }

  .gh-row-hunk .gh-hunk-ln {
    background: var(--diff-hunk-ln-bg);
    color: var(--diff-hunk-color);
    text-align: center;
    letter-spacing: 1px;
    font-size: 11px;
  }

  .gh-row-hunk .gh-hunk-code {
    color: var(--diff-hunk-color);
    padding-top: 2px;
    padding-bottom: 2px;
    font-size: 11px;
  }

  .gh-hunk-ctx {
    opacity: 0.78;
  }

  /* Meta rows (e.g. \ No newline at end of file) */
  .gh-row-meta .gh-meta-code {
    color: var(--text-muted);
    font-style: italic;
    font-size: 11px;
  }

  /* Inline word-level diff highlights */
  .gh-code :global(mark.diff-word-add) {
    background: var(--diff-add-word-bg);
    color: inherit;
    border-radius: 2px;
    padding: 0;
  }

  .gh-code :global(mark.diff-word-del) {
    background: var(--diff-del-word-bg);
    color: inherit;
    border-radius: 2px;
    padding: 0;
  }

  /* Syntax highlighting (Dark+ / GitHub Dark balanced palette) */
  .gh-code :global(.hljs-keyword),
  .gh-code :global(.hljs-selector-tag),
  .gh-code :global(.hljs-literal),
  .gh-code :global(.hljs-section) {
    color: #569cd6;
  }

  .gh-code :global(.hljs-doctag),
  .gh-code :global(.hljs-meta),
  .gh-code :global(.hljs-meta .hljs-keyword) {
    color: #c586c0;
  }

  .gh-code :global(.hljs-title),
  .gh-code :global(.hljs-title.function_),
  .gh-code :global(.hljs-built_in) {
    color: #dcdcaa;
  }

  .gh-code :global(.hljs-title.class_),
  .gh-code :global(.hljs-type),
  .gh-code :global(.hljs-class .hljs-title) {
    color: #4ec9b0;
  }

  .gh-code :global(.hljs-string),
  .gh-code :global(.hljs-regexp),
  .gh-code :global(.hljs-addition) {
    color: #ce9178;
  }

  .gh-code :global(.hljs-number),
  .gh-code :global(.hljs-symbol),
  .gh-code :global(.hljs-bullet) {
    color: #b5cea8;
  }

  .gh-code :global(.hljs-attr),
  .gh-code :global(.hljs-attribute),
  .gh-code :global(.hljs-variable),
  .gh-code :global(.hljs-property),
  .gh-code :global(.hljs-params) {
    color: #9cdcfe;
  }

  .gh-code :global(.hljs-tag),
  .gh-code :global(.hljs-name) {
    color: #569cd6;
  }

  .gh-code :global(.hljs-comment),
  .gh-code :global(.hljs-quote) {
    color: #6a9955;
    font-style: italic;
  }

  .gh-code :global(.hljs-subst),
  .gh-code :global(.hljs-punctuation) {
    color: #d4d8e0;
  }

  /* Light theme overrides */
  :global(:root[data-theme='light']) .gh-diff-root {
    --diff-bg: #ffffff;
    --diff-header-bg: #f6f8fa;
    --diff-border: #d0d7de;
    --diff-ln-color: #656d76;
    --diff-ln-border: rgba(0, 0, 0, 0.06);
    --diff-code-color: #1f2328;

    --diff-add-bg: #e6ffec;
    --diff-add-ln-bg: #ccffd8;
    --diff-add-ln-color: #1a7f37;
    --diff-add-sign: #1a7f37;
    --diff-add-word-bg: #abf2bc;

    --diff-del-bg: #ffebe9;
    --diff-del-ln-bg: #ffd7d5;
    --diff-del-ln-color: #cf222e;
    --diff-del-sign: #cf222e;
    --diff-del-word-bg: #ff818266;

    --diff-hunk-bg: #ddf4ff;
    --diff-hunk-ln-bg: #b6e3ff;
    --diff-hunk-color: #0969da;
  }

  :global(:root[data-theme='light']) .gh-stat-add {
    color: #1a7f37;
  }

  :global(:root[data-theme='light']) .gh-stat-del {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .gh-stat-block.add {
    background: #1a7f37;
  }

  :global(:root[data-theme='light']) .gh-stat-block.del {
    background: #cf222e;
  }

  :global(:root[data-theme='light']) .gh-stat-block.neutral {
    background: rgba(0, 0, 0, 0.12);
  }

  :global(:root[data-theme='light']) .gh-status-pill.add {
    background: #dafbe1;
    color: #116329;
  }

  :global(:root[data-theme='light']) .gh-status-pill.del {
    background: #ffebe9;
    color: #a40e26;
  }

  :global(:root[data-theme='light']) .gh-status-pill.ren {
    background: #ddf4ff;
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .gh-reviewed-toggle.checked {
    background: #dafbe1;
    border-color: rgba(26, 127, 55, 0.35);
    color: #116329;
  }

  :global(:root[data-theme='light']) .gh-reviewed-checkbox {
    accent-color: #1a7f37;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-keyword),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-selector-tag),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-literal) {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-title),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-title.function_),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-built_in) {
    color: #8250df;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-title.class_),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-type) {
    color: #953800;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-string),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-regexp) {
    color: #0a3069;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-number),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-attr),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-attribute),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-variable),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-property) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-comment),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-quote) {
    color: #6e7781;
  }

  :global(:root[data-theme='light']) .gh-code :global(.hljs-subst),
  :global(:root[data-theme='light']) .gh-code :global(.hljs-punctuation) {
    color: #1f2328;
  }
</style>
