<script lang="ts">
  import { ExternalLink, Tag, Ticket, User } from 'lucide-svelte';
  import { Badge } from './ui';
  import {
    truncatePreviewText,
    type LinearIssuePreviewData
  } from '../linearMentions';
  import { store } from '../stores/app.svelte';

  interface Props {
    preview: LinearIssuePreviewData;
    maxTitleChars?: number;
    maxDescriptionChars?: number;
    showOpenLink?: boolean;
    compact?: boolean;
  }

  let {
    preview,
    maxTitleChars = 140,
    maxDescriptionChars = 260,
    showOpenLink = false,
    compact = false
  }: Props = $props();

  const truncatedTitle = $derived(truncatePreviewText(preview.title, maxTitleChars));
  const truncatedDesc = $derived(truncatePreviewText(preview.description, maxDescriptionChars));
  const visibleLabels = $derived(preview.labels.slice(0, 3));
  const extraLabelCount = $derived(Math.max(0, preview.labels.length - visibleLabels.length));
  const hasFooter = $derived(
    Boolean(preview.assignee) ||
      visibleLabels.length > 0 ||
      Boolean(showOpenLink && preview.url)
  );
</script>

<div class="lip-card" class:compact>
  <div class="lip-meta">
    <span class="lip-code">
      <Ticket size={11} aria-hidden="true" />
      <span>{preview.code}</span>
    </span>
    {#if preview.status}
      <Badge size="xs" pill>{preview.status}</Badge>
    {/if}
    {#if preview.priority}
      <Badge
        size="xs"
        variant="outline"
        tone={/urgent|high/i.test(preview.priority) ? 'warning' : 'neutral'}
      >
        {preview.priority}
      </Badge>
    {/if}
  </div>

  <div class="lip-title" title={preview.title}>{truncatedTitle.text}</div>

  {#if truncatedDesc.text}
    <p class="lip-desc">{truncatedDesc.text}</p>
  {:else}
    <p class="lip-desc lip-empty">No description</p>
  {/if}

  {#if hasFooter}
    <div class="lip-footer">
      {#if preview.assignee}
        <span class="lip-meta-chip" title={`Assignee: ${preview.assignee}`}>
          <User size={10} aria-hidden="true" />
          <span>{preview.assignee}</span>
        </span>
      {/if}
      {#each visibleLabels as label (label)}
        <span class="lip-meta-chip">
          <Tag size={10} aria-hidden="true" />
          <span>{label}</span>
        </span>
      {/each}
      {#if extraLabelCount > 0}
        <span class="lip-meta-chip">+{extraLabelCount}</span>
      {/if}
      {#if showOpenLink && preview.url}
        <button
          type="button"
          class="lip-ext-btn"
          onclick={() => {
            if (preview.url) store.openExternalUrl(preview.url);
          }}
        >
          <ExternalLink size={10} aria-hidden="true" />
          <span>Open</span>
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lip-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .lip-card.compact {
    gap: 4px;
  }

  .lip-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    min-width: 0;
  }

  .lip-code {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-text);
    white-space: nowrap;
  }

  .lip-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-word;
  }

  .lip-card.compact .lip-title {
    font-size: 12.5px;
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }

  .lip-desc {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
    white-space: pre-wrap;
    word-break: break-word;
    display: -webkit-box;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .lip-card.compact .lip-desc {
    -webkit-line-clamp: 3;
    line-clamp: 3;
  }

  .lip-desc.lip-empty {
    color: var(--text-muted);
    font-style: italic;
  }

  .lip-footer {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    padding-top: 4px;
    border-top: 1px solid var(--border-subtle);
  }

  .lip-meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    color: var(--text-muted);
    max-width: 130px;
    min-width: 0;
  }

  .lip-meta-chip span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lip-ext-btn {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 6px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--accent-text);
    font-size: 11px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-out);
  }

  .lip-ext-btn:hover {
    background: var(--bg-surface-hover);
  }

  .lip-ext-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
</style>
