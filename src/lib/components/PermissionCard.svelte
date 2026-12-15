<script lang="ts">
  import { ShieldAlert, Check, X, Repeat } from 'lucide-svelte';
  import GitDiffView from './GitDiffView.svelte';
  import { isUnifiedDiff } from '../diff';
  import { store } from '../stores/app.svelte';
  import type { PermissionOption, PermissionRequestEvent } from '../types';

  interface Props {
    permission: PermissionRequestEvent;
  }

  const PREVIEW_MAX_LINES = 6;

  let { permission }: Props = $props();
  let busy = $state(false);
  let showAllPreview = $state(false);

  const previewId = $derived(`perm-preview-${permission.id}`);
  const titleId = $derived(`perm-title-${permission.id}`);

  const toolCall = $derived(
    permission.tool_call_id
      ? store.streamingToolCalls.find((tc) => tc.id === permission.tool_call_id) ?? null
      : null
  );

  function stringifyInput(val: unknown): string {
    if (val === undefined || val === null) return '';
    if (typeof val === 'string') return val;
    if (typeof val === 'object') {
      const o = val as Record<string, unknown>;
      const cmd = o.command ?? o.cmd;
      if (typeof cmd === 'string') return cmd;
      if (Array.isArray(cmd)) return cmd.map(String).join(' ');
      const path = o.file_path ?? o.path ?? o.abs_path ?? o.filePath;
      if (typeof path === 'string') return path;
    }
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }

  const previewText = $derived(toolCall ? stringifyInput(toolCall.input) : '');
  const previewDiff = $derived(
    toolCall?.diff && isUnifiedDiff(toolCall.diff) ? toolCall.diff : null
  );
  const previewLines = $derived(previewText ? previewText.split('\n') : []);
  const previewTruncated = $derived(previewLines.length > PREVIEW_MAX_LINES);
  const visiblePreview = $derived(
    previewTruncated && !showAllPreview
      ? previewLines.slice(0, PREVIEW_MAX_LINES).join('\n')
      : previewText
  );
  const hasPreview = $derived(Boolean(previewDiff || previewText));

  function optionVariant(opt: PermissionOption): 'allow' | 'always' | 'deny' {
    const k = opt.kind.toLowerCase();
    if (k.includes('reject') || k.includes('deny')) return 'deny';
    if (k.includes('always')) return 'always';
    return 'allow';
  }

  const primaryAllow = $derived(
    permission.options.find((o) => optionVariant(o) === 'allow') ?? null
  );
  const primaryDeny = $derived(
    permission.options.find((o) => optionVariant(o) === 'deny') ?? null
  );

  async function selectOption(opt: PermissionOption) {
    if (busy) return;
    busy = true;
    try {
      await store.respondPermission(permission.id, 'selected', opt.option_id);
    } finally {
      busy = false;
    }
  }

  async function cancelPermission() {
    if (busy) return;
    busy = true;
    try {
      await store.respondPermission(permission.id, 'cancelled');
    } finally {
      busy = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing) return;
    const target = e.target as HTMLElement | null;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (primaryDeny) void selectOption(primaryDeny);
      else void cancelPermission();
      return;
    }
    // Buttons already activate on Enter natively; only map Enter on non-interactive focus.
    if (e.key === 'Enter' && primaryAllow && !target?.closest('button, a, input, textarea, select')) {
      e.preventDefault();
      void selectOption(primaryAllow);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="perm-card"
  data-pending-card={permission.id}
  aria-labelledby={titleId}
  aria-describedby={hasPreview ? previewId : undefined}
  onkeydown={handleKeydown}
>
  <div class="perm-header">
    <div class="perm-title-wrap">
      <span class="pending-dot" aria-hidden="true"></span>
      <ShieldAlert size={15} class="perm-icon" aria-hidden="true" />
      <span class="perm-heading">Permission required</span>
      {#if permission.kind}
        <span class="perm-badge">{permission.kind}</span>
      {/if}
      {#if permission.agent_id}
        <span class="perm-agent">{permission.agent_id}</span>
      {/if}
    </div>
  </div>

  <p id={titleId} class="perm-title selectable">
    <span class="sr-only">Permission request: </span>{permission.title}
  </p>

  {#if hasPreview}
    <div id={previewId} class="perm-preview">
      {#if previewText}
        <pre class="perm-preview-code selectable" role="group" aria-label="Requested action">{visiblePreview}</pre>
        {#if previewTruncated}
          <button
            type="button"
            class="perm-preview-toggle"
            aria-expanded={showAllPreview}
            aria-controls={previewId}
            onclick={() => (showAllPreview = !showAllPreview)}
          >
            {showAllPreview ? 'Show less' : `Show all ${previewLines.length} lines`}
          </button>
        {/if}
      {/if}
      {#if previewDiff}
        <GitDiffView rawDiff={previewDiff} compact maxHeight="200px" />
      {/if}
    </div>
  {/if}

  <div
    class="perm-actions"
    role="group"
    aria-label="Permission choices"
    aria-describedby={hasPreview ? previewId : titleId}
  >
    {#each permission.options as opt (opt.option_id)}
      {@const variant = optionVariant(opt)}
      {@const isPrimary = opt.option_id === primaryAllow?.option_id}
      {@const isPrimaryDeny = opt.option_id === primaryDeny?.option_id}
      <button
        type="button"
        class="btn perm-btn"
        class:btn-primary={variant === 'allow' && isPrimary}
        class:btn-secondary={variant === 'always' || (variant === 'allow' && !isPrimary)}
        class:btn-ghost={variant === 'deny'}
        class:deny={variant === 'deny'}
        data-pending-primary={isPrimary ? '' : undefined}
        aria-keyshortcuts={isPrimary ? 'Enter' : isPrimaryDeny ? 'Escape' : undefined}
        disabled={busy}
        onclick={() => void selectOption(opt)}
      >
        {#if variant === 'deny'}
          <X size={13} aria-hidden="true" />
        {:else if variant === 'always'}
          <Repeat size={12} aria-hidden="true" />
        {:else}
          <Check size={13} aria-hidden="true" />
        {/if}
        <span>{opt.name}</span>
        {#if variant === 'always'}
          <span class="perm-always-badge" aria-hidden="true">⟳ always</span>
        {/if}
        {#if isPrimary}
          <kbd class="perm-kbd" aria-hidden="true">⏎</kbd>
        {:else if isPrimaryDeny}
          <kbd class="perm-kbd" aria-hidden="true">⎋</kbd>
        {/if}
      </button>
    {/each}

    {#if permission.options.length === 0}
      <button
        type="button"
        class="btn btn-ghost perm-btn deny"
        data-pending-primary
        aria-keyshortcuts="Escape"
        disabled={busy}
        onclick={() => void cancelPermission()}
      >
        <X size={13} aria-hidden="true" />
        <span>Cancel</span>
        <kbd class="perm-kbd" aria-hidden="true">⎋</kbd>
      </button>
    {/if}
  </div>
</section>

<style>
  .perm-card {
    margin: 8px 0;
    padding: 12px 14px 12px 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--warning-border);
    border-left: 3px solid var(--warning);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .perm-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .perm-title-wrap {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .perm-title-wrap :global(.perm-icon) {
    color: var(--warning);
    flex-shrink: 0;
  }

  /* Ring pulse runs on a composited ::after (transform + opacity) instead of repainting box-shadow. */
  .pending-dot {
    position: relative;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
    flex-shrink: 0;
  }

  .pending-dot::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: var(--warning);
    opacity: 0;
    will-change: transform, opacity;
    animation: perm-ring 1.6s var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)) infinite;
  }

  @keyframes perm-ring {
    0% {
      transform: scale(1);
      opacity: 0.55;
    }
    100% {
      transform: scale(2.3);
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pending-dot::after {
      animation: none;
    }
  }

  .perm-heading {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .perm-badge,
  .perm-agent {
    font-size: 10.5px;
    font-family: var(--font-mono);
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .perm-title {
    margin: 0;
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.45;
    word-break: break-word;
  }

  .perm-preview {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    min-width: 0;
  }

  .perm-preview-code {
    margin: 0;
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    overflow-x: auto;
  }

  .perm-preview-toggle {
    border: none;
    background: transparent;
    padding: 2px 0;
    font: inherit;
    font-size: 11.5px;
    color: var(--accent-text);
    cursor: pointer;
  }

  .perm-preview-toggle:hover {
    text-decoration: underline;
  }

  .perm-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }

  .perm-btn.deny {
    border-color: var(--danger-border);
    color: var(--danger);
  }

  .perm-btn.deny:hover:not(:disabled) {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .perm-always-badge {
    font-size: 10px;
    padding: 0 5px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .perm-kbd {
    font-family: inherit;
    font-size: 11px;
    opacity: 0.7;
  }
</style>
