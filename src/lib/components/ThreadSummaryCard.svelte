<script lang="ts">
  import { Sparkles, Copy, MessageSquare, ArrowRight } from 'lucide-svelte';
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
      <span class="summary-badge">
        <Sparkles size={12} />
        <span>Thread Summary</span>
      </span>
    </div>

    <div class="summary-head-right">
      {#if timestamp}
        <span class="summary-time">{timestamp}</span>
      {/if}
      {#if onCopy}
        <button
          type="button"
          class="copy-summary-btn"
          onclick={() => onCopy?.()}
          title="Copy summary"
          aria-label="Copy summary"
        >
          <Copy size={11} />
          <span>Copy</span>
        </button>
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
          <MessageSquare size={12} />
          <span>
            {replyCount > 0
              ? `${replyCount} ${replyCount === 1 ? 'reply' : 'replies'}`
              : 'Discuss summary'}
          </span>
        </span>
        <span class="srb-action">
          <span>Open card</span>
          <ArrowRight size={12} />
        </span>
      </button>
    </div>
  {/if}
</div>

<style>
  .summary-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: 100%;
    padding: 15px 18px;
    border-radius: 18px;
    background: linear-gradient(180deg, rgba(16, 185, 129, 0.05), var(--bg-surface) 40%);
    border: 1px solid rgba(16, 185, 129, 0.28);
    color: var(--text-primary);
  }

  .summary-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .summary-head-left,
  .summary-head-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .summary-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: #10b981;
    background: rgba(16, 185, 129, 0.14);
    border: 1px solid rgba(16, 185, 129, 0.3);
  }

  .summary-time {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .copy-summary-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .copy-summary-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .summary-body {
    font-size: 13px;
    line-height: 1.54;
    color: var(--text-primary);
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
  }

  .summary-body :global(ul),
  .summary-body :global(ol) {
    margin: 4px 0 8px;
    padding-left: 18px;
  }

  .summary-body :global(li) {
    margin: 2px 0;
  }

  .summary-body :global(:last-child) {
    margin-bottom: 0;
  }

  .summary-footer {
    padding-top: 8px;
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
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: color 0.14s ease;
  }

  .summary-reply-bar:hover {
    color: var(--text-primary);
  }

  .srb-left,
  .srb-action {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .srb-action {
    color: #10b981;
    font-weight: 600;
  }
</style>
