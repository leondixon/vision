<script lang="ts">
  import { MessageSquare, Paperclip, RefreshCw, Settings } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { Banner, Button, EmptyState, IconButton, Spinner } from '../ui';
  import IntegrationSetupCard from './IntegrationSetupCard.svelte';
  import { slackAuthor, type SlackTabState } from './integrationState.svelte';

  interface Props {
    slack: SlackTabState;
  }

  let { slack }: Props = $props();

  async function saveToken(token: string) {
    await store.patchSettings({ slack_bot_token: token });
    store.showToast('Slack Bot token saved', { variant: 'success' });
  }
</script>

<div class="slack-bar">
  <label for="drawer-slack-channel" class="sr-only">Slack channel</label>
  <select
    id="drawer-slack-channel"
    value={slack.selectedChannel}
    onchange={(e) => void slack.loadHistory(e.currentTarget.value)}
  >
    {#each slack.channels as ch (ch.id)}
      <option value={ch.id}>#{ch.name}</option>
    {/each}
  </select>

  <Button
    size="xs"
    disabled={!slack.selectedChannel || slack.messages.length === 0}
    onclick={() => slack.attachChannel()}
    title="Attach channel messages to chat"
  >
    <Paperclip size={12} aria-hidden="true" />
    <span>Attach channel</span>
  </Button>

  <IconButton
    ariaLabel="Refresh Slack channels"
    title="Refresh"
    size="xs"
    onclick={() => void slack.loadChannels()}
    disabled={slack.loading}
  >
    <RefreshCw size={13} aria-hidden="true" />
  </IconButton>
</div>

{#if slack.needsSetup}
  <IntegrationSetupCard
    ariaLabel="Configure Slack integration"
    title="Slack Bot token not configured"
    inputId="drawer-slack-token"
    inputLabel="Slack Bot Token"
    placeholder="xoxb-..."
    submitLabel="Save & Load Channels"
    onSave={saveToken}
  >
    {#snippet description()}
      Add your Slack Bot User OAuth token (<code>xoxb-...</code>) to browse channels and attach messages.
    {/snippet}
  </IntegrationSetupCard>
{:else if slack.error}
  <Banner tone="error" title="Couldn't load Slack messages">
    <p class="selectable">{slack.error}</p>
    {#snippet actions()}
      <Button variant="primary" size="sm" onclick={() => void slack.loadChannels()} disabled={slack.loading}>
        Retry
      </Button>
      <Button size="sm" onclick={() => store.openSettings('integrations')}>
        <Settings size={12} aria-hidden="true" />
        <span>Check Bot Token</span>
      </Button>
    {/snippet}
  </Banner>
{:else if slack.loading && slack.messages.length === 0}
  <p class="panel-loading" role="status"><Spinner size={12} /> Loading Slack messages…</p>
{:else if slack.channels.length === 0}
  <EmptyState compact title="No Slack channels found." />
{:else if slack.messages.length === 0}
  <EmptyState compact title="No messages in this channel." />
{:else}
  <ul class="item-list" role="list">
    {#each slack.messages as msg (msg.ts)}
      {@const ts = msg.thread_ts || msg.ts}
      {@const isThreadOpen = slack.selectedThreadTs === ts}
      <li class="list-card" class:expanded={isThreadOpen}>
        <div class="slack-msg-head">
          <span class="slack-author">{slackAuthor(msg)}</span>
          <div class="slack-msg-actions">
            {#if (msg.reply_count ?? 0) > 0}
              <Button
                size="xs"
                variant="ghost"
                active={isThreadOpen}
                aria-expanded={isThreadOpen}
                aria-label={`Open thread (${msg.reply_count} ${msg.reply_count === 1 ? 'reply' : 'replies'})`}
                onclick={() => void slack.toggleThread(msg)}
              >
                <MessageSquare size={11} aria-hidden="true" />
                <span aria-hidden="true">{msg.reply_count}</span>
              </Button>
            {/if}
            <Button
              size="xs"
              onclick={() => slack.attachMessage(msg, isThreadOpen ? slack.threadMessages : undefined)}
              aria-label="Attach Slack message"
            >
              <Paperclip size={11} aria-hidden="true" />
              <span>Attach</span>
            </Button>
          </div>
        </div>
        <p class="slack-text selectable">{msg.text}</p>

        {#if isThreadOpen}
          <div class="thread-replies">
            {#if slack.loadingThread}
              <p class="detail-muted"><Spinner size={10} /> Loading thread…</p>
            {:else}
              {#each slack.threadMessages as reply (reply.ts)}
                <div class="comment-item">
                  <span class="comment-author">{slackAuthor(reply)}</span>
                  <p class="comment-body selectable">{reply.text}</p>
                </div>
              {/each}
            {/if}
          </div>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .slack-bar {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .slack-bar select {
    flex: 1;
    min-width: 0;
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

  .slack-msg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .slack-msg-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .slack-author,
  .comment-author {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .slack-text,
  .comment-body {
    margin: 0;
    font-size: 12px;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    line-height: 1.4;
  }

  .thread-replies {
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .comment-item {
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 2px;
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
