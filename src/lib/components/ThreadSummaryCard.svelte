<script lang="ts">
  import { Copy, MessageSquare, ChevronRight } from 'lucide-svelte';
  import { renderThreadMarkdown, handleMarkdownClickEvent } from '../markdown';
  import { store } from '../stores/app.svelte';

  interface Props {
    content: string;
    timestamp?: string;
    replyCount?: number;
    onOpenCard?: () => void;
    onCopy?: () => void;
  }

  let {
    content,
    timestamp = '',
    replyCount = 0,
    onOpenCard,
    onCopy
  }: Props = $props();

  const knownBotNames = $derived(store.bots.map((b) => b.name));

  function handleMdClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenFile: (path, lineStart, lineEnd) => {
        store.openFileInViewer(path, { lineStart, lineEnd });
      },
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }
</script>

<div class="summary-card">
  <div class="summary-head">
    <div class="summary-head-left">
      <span class="summary-dot" aria-hidden="true"></span>
      <span class="summary-title">Thread Summary</span>
    </div>

    <div class="summary-head-right">
      {#if onCopy}
        <button
          type="button"
          class="copy-summary-btn"
          onclick={() => onCopy?.()}
          title="Copy summary"
          aria-label="Copy summary"
        >
          <Copy size={11.5} aria-hidden="true" />
          <span>Copy</span>
        </button>
      {/if}
      {#if timestamp}
        <span class="summary-time">{timestamp}</span>
      {/if}
    </div>
  </div>

  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="summary-body md-content selectable" onclick={handleMdClick}>
    {@html renderThreadMarkdown(content, knownBotNames)}
  </div>

  {#if onOpenCard}
    <div class="summary-footer">
      <button
        type="button"
        class="summary-reply-bar"
        onclick={() => onOpenCard?.()}
      >
        <span class="srb-left">
          <MessageSquare size={12} aria-hidden="true" />
          <span>
            {replyCount > 0
              ? `${replyCount} ${replyCount === 1 ? 'reply' : 'replies'}`
              : 'Discuss summary'}
          </span>
        </span>
        <span class="srb-action">
          <span>Open card</span>
          <ChevronRight size={13} aria-hidden="true" />
        </span>
      </button>
    </div>
  {/if}
</div>

<style>
  .summary-card {
    display: flex;
    flex-direction: column;
    width: 100%;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
  }

  .summary-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .summary-head-left,
  .summary-head-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .summary-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #22c55e;
    flex-shrink: 0;
  }

  .summary-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .summary-time {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .copy-summary-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .copy-summary-btn:hover {
    color: var(--text-strong);
  }

  .copy-summary-btn:focus-visible,
  .summary-reply-bar:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .summary-body {
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.54;
    color: var(--text-primary);
    user-select: text;
  }

  .summary-body :global(h1),
  .summary-body :global(h2),
  .summary-body :global(h3),
  .summary-body :global(h4) {
    margin: 10px 0 5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.32;
  }

  .summary-body :global(h3) {
    font-size: 13px;
    letter-spacing: 0.01em;
  }

  .summary-body :global(h1:first-child),
  .summary-body :global(h2:first-child),
  .summary-body :global(h3:first-child),
  .summary-body :global(h4:first-child) {
    margin-top: 0;
  }

  .summary-body :global(p) {
    margin: 0 0 7px;
    color: var(--text-primary);
  }

  .summary-body :global(ul),
  .summary-body :global(ol) {
    margin: 4px 0 8px;
    padding-left: 18px;
  }

  .summary-body :global(li) {
    margin: 2px 0;
    color: var(--text-primary);
  }

  .summary-body :global(:last-child) {
    margin-bottom: 0;
  }

  .summary-footer {
    padding: 9px 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .summary-reply-bar {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 2px 0;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: color 0.14s ease;
  }

  .summary-reply-bar:hover {
    color: var(--text-strong);
  }

  .srb-left,
  .srb-action {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .srb-action {
    gap: 2px;
    color: var(--text-secondary);
    font-weight: 500;
    transition: color 0.14s ease;
  }

  .summary-reply-bar:hover .srb-action {
    color: var(--text-strong);
  }
</style>
