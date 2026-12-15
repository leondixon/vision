<script lang="ts">
  import { flip } from 'svelte/animate';
  import { ArrowUp, Clock, Pencil, X } from 'lucide-svelte';
  import { Button, IconButton } from '../ui';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { summarizeQueuedMessage, type QueuedMessage } from '../../messageQueue';
  import { tokenizeSlashSkills } from '../../slashSkills';
  import { prefersReducedMotion } from '../../stickToBottom';
  import { store } from '../../stores/app.svelte';

  interface Props {
    chatId: string;
    messages: QueuedMessage[];
    isStreaming: boolean;
    onEdit: (item: QueuedMessage) => void;
  }

  let { chatId, messages, isStreaming, onEdit }: Props = $props();

  const reduceMotion = prefersReducedMotion();
</script>

<div class="queue-tray" role="region" aria-label="Queued messages">
  <div class="queue-header">
    <span class="queue-title">
      <Clock size={12} aria-hidden="true" />
      <span>Queued ({messages.length})</span>
    </span>
    <div class="queue-header-actions">
      {#if !isStreaming}
        <Button
          variant="ghost"
          size="xs"
          class="queue-send-next"
          onclick={() => store.sendQueuedMessageNow(chatId)}
          aria-label="Send next queued message"
        >
          Send next
        </Button>
      {/if}
      {#if messages.length > 1}
        <Button
          variant="ghost"
          size="xs"
          onclick={() => store.clearQueueWithUndo(chatId)}
          aria-label="Clear queued messages"
        >
          Clear
        </Button>
      {/if}
    </div>
  </div>
  <div class="queue-list" role="list">
    {#each messages as item (item.id)}
      {@const preview = summarizeQueuedMessage(item)}
      {@const previewSegments = tokenizeSlashSkills(preview, store.skills)}
      {@const hasText = item.content.trim().length > 0}
      <div class="queue-item" role="listitem" animate:flip={{ duration: reduceMotion ? 0 : 180 }}>
        <div class="queue-item-body">
          <span class="queue-item-text" title={item.content || preview}>
            {#each previewSegments as seg}
              {#if seg.skill && seg.skill.name.toLowerCase() === 'clank'}
                <span class="skill-token clank-skill-pill"><RobotAvatar avatar="roger" accent="#e5a928" size={14} rounded="rounded" /><span>{seg.text}</span></span>
              {:else if seg.skill}
                <span class="skill-token">{seg.text}</span>
              {:else}
                {seg.text}
              {/if}
            {/each}
          </span>
          {#if hasText && (item.attachments.length > 0 || item.contextItems.length > 0)}
            <span class="queue-item-meta">
              {#if item.attachments.length > 0}
                <span>
                  {item.attachments.length === 1 ? '1 file' : `${item.attachments.length} files`}
                </span>
              {/if}
              {#if item.contextItems.length > 0}
                <span>{item.contextItems.length} ctx</span>
              {/if}
            </span>
          {/if}
        </div>
        <div class="queue-item-actions">
          {#if !isStreaming}
            <IconButton
              size="xs"
              ariaLabel={`Send queued message: ${preview}`}
              title="Send now"
              onclick={() => store.sendQueuedMessageNow(item.chatId, item.id)}
            >
              <ArrowUp size={12} />
            </IconButton>
          {/if}
          <IconButton
            size="xs"
            ariaLabel={`Edit queued message: ${preview}`}
            title="Edit queued message"
            onclick={() => onEdit(item)}
          >
            <Pencil size={12} />
          </IconButton>
          <IconButton
            size="xs"
            ariaLabel={`Remove queued message: ${preview}`}
            title="Remove queued message"
            onclick={() => store.removeQueuedMessage(item.chatId, item.id)}
          >
            <X size={12} />
          </IconButton>
        </div>
      </div>
    {/each}
  </div>
</div>

<style>
  .queue-tray {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .queue-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 2px;
  }

  .queue-title {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .queue-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .queue-header-actions :global(.queue-send-next) {
    color: var(--accent-text);
  }

  .queue-header-actions :global(.queue-send-next:hover) {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .queue-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 150px;
    overflow-y: auto;
  }

  .queue-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 8px;
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .queue-item-body {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .queue-item-text {
    font-size: 13px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .skill-token {
    color: var(--skill-blue);
    font-weight: 500;
  }

  .clank-skill-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px 0 3px;
    margin: 0 1px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--skill-blue) 28%, var(--border-subtle));
    background: color-mix(in srgb, var(--bg-elevated) 85%, transparent);
    vertical-align: -2px;
  }

  .queue-item-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    font-size: 11px;
    color: var(--text-muted);
  }

  .queue-item-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }
</style>
