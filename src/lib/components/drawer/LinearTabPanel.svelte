<script lang="ts">
  import { ExternalLink, Paperclip, RefreshCw, Settings } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { Badge, Banner, Button, EmptyState, IconButton, SearchInput, Spinner } from '../ui';
  import IntegrationSetupCard from './IntegrationSetupCard.svelte';
  import { issueCode, issueStateText, type LinearTabState } from './integrationState.svelte';

  interface Props {
    linear: LinearTabState;
  }

  let { linear }: Props = $props();

  async function saveKey(key: string) {
    await store.patchSettings({ linear_api_key: key });
    store.showToast('Linear API key saved', { variant: 'success' });
  }
</script>

<form
  class="search-bar"
  onsubmit={(e) => {
    e.preventDefault();
    void linear.load();
  }}
>
  <SearchInput
    class="search-field"
    size="sm"
    placeholder="Search Linear issues…"
    ariaLabel="Search Linear issues"
    bind:value={linear.query}
  />
  <select
    aria-label="Filter by Linear status"
    bind:value={linear.status}
    onchange={() => void linear.load()}
  >
    <option value="">All</option>
    <option value="Todo">Todo</option>
    <option value="In Progress">In Progress</option>
    <option value="In Review">In Review</option>
    <option value="Done">Done</option>
  </select>
  <IconButton
    ariaLabel="Refresh Linear issues"
    title="Refresh"
    size="xs"
    onclick={() => void linear.load()}
    disabled={linear.loading}
  >
    <RefreshCw size={13} aria-hidden="true" />
  </IconButton>
</form>

{#if linear.needsSetup}
  <IntegrationSetupCard
    ariaLabel="Configure Linear integration"
    title="Linear API key not configured"
    inputId="drawer-linear-key"
    inputLabel="Linear API Key"
    placeholder="lin_api_..."
    submitLabel="Save & Load Issues"
    onSave={saveKey}
  >
    {#snippet description()}
      Add your Linear personal API key to load and attach live issues.
    {/snippet}
  </IntegrationSetupCard>
{:else if linear.error}
  <Banner tone="error" title="Couldn't load Linear issues">
    <p class="selectable">{linear.error}</p>
    {#snippet actions()}
      <Button variant="primary" size="sm" onclick={() => void linear.load()} disabled={linear.loading}>
        Retry
      </Button>
      <Button size="sm" onclick={() => store.openSettings('integrations')}>
        <Settings size={12} aria-hidden="true" />
        <span>Check API Key</span>
      </Button>
    {/snippet}
  </Banner>
{:else if linear.loading && linear.issues.length === 0}
  <p class="panel-loading" role="status"><Spinner size={12} /> Loading issues…</p>
{:else if linear.issues.length === 0}
  <EmptyState compact title="No Linear issues found." />
{:else}
  <ul class="item-list" role="list">
    {#each linear.issues as issue (issue.id)}
      {@const code = issueCode(issue)}
      {@const state = issueStateText(issue)}
      {@const selected = linear.selectedIssue}
      {@const expanded = selected !== null && issueCode(selected) === code}
      <li class="list-card" class:expanded>
        <div class="card-top">
          <button
            type="button"
            class="card-main-btn"
            aria-expanded={expanded}
            onclick={() => void linear.toggleIssue(issue)}
          >
            <span class="card-meta">
              <Badge size="xs" variant="outline" tone="accent" mono>{code}</Badge>
              {#if state}
                <Badge size="xs" pill>{state}</Badge>
              {/if}
            </span>
            <span class="card-title">{issue.title}</span>
          </button>
          <Button
            size="xs"
            onclick={() => linear.attach(expanded && selected ? selected : issue)}
            aria-label={`Attach ${code} to chat`}
            title="Attach to next message"
          >
            <Paperclip size={12} aria-hidden="true" />
            <span>Attach</span>
          </Button>
        </div>

        {#if expanded && selected}
          <div class="card-detail">
            {#if selected.description}
              <p class="detail-desc selectable">{selected.description}</p>
            {/if}
            {#if selected.url}
              <a class="ext-link" href={selected.url} target="_blank" rel="noopener noreferrer">
                <ExternalLink size={11} aria-hidden="true" />
                <span>Open in Linear</span>
              </a>
            {/if}
            {#if linear.loadingDetail}
              <p class="detail-muted"><Spinner size={10} /> Loading comments…</p>
            {:else if selected.comments && selected.comments.length > 0}
              <div class="comments-box">
                <div class="comments-title">Comments ({selected.comments.length})</div>
                {#each selected.comments as c (c.id)}
                  <div class="comment-item">
                    <span class="comment-author">{c.author || c.user || 'User'}</span>
                    <p class="comment-body selectable">{c.body}</p>
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .search-bar {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .search-bar :global(.search-field) {
    flex: 1;
    min-width: 0;
  }

  .search-bar select {
    height: 28px;
    padding: 0 8px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
  }

  .panel-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin: 12px 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .item-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .list-card {
    padding: 9px 10px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .list-card.expanded {
    border-color: var(--accent-border);
  }

  .card-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .card-main-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
    text-align: left;
    background: transparent;
    border: none;
    color: var(--text-primary);
    cursor: pointer;
  }

  .card-main-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .card-meta {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .card-title {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-strong);
    line-height: 1.35;
  }

  .card-detail {
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .detail-desc {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: pre-wrap;
    line-height: 1.45;
  }

  .ext-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--accent-text);
    text-decoration: none;
  }

  .ext-link:hover {
    text-decoration: underline;
  }

  .comments-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .comments-title {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .comment-item {
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .comment-author {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .comment-body {
    margin: 0;
    font-size: 12px;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    line-height: 1.4;
  }

  .detail-muted {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }
</style>
