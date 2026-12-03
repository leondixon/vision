<script lang="ts">
  import { ArrowLeft, ArrowRight, MessagesSquare } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import { store } from '../stores/app.svelte';
  import { formatClockTime, renderThreadMarkdown, handleMarkdownClickEvent, stripAcpActivityMarkers } from '../markdown';

  const thread = $derived(store.activeThread);
  const participants = $derived(thread?.participants ?? []);
  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const workingBots = $derived(thread ? store.getThreadWorkingBots(thread.id) : []);

  const chatterMessages = $derived.by(() => {
    const filter = store.agentsChatFilterBotId;
    return store.threadMessages.filter((m) => {
      const kind = m.metadata?.kind;
      const isStatusLog =
        kind === 'status_update' &&
        String(m.metadata?.status ?? '').toLowerCase() !== 'blocked' &&
        String(m.metadata?.status ?? '').toLowerCase() !== 'failed';
      if (kind !== 'agent_chatter' && kind !== 'handoff_pickup' && kind !== 'handoff_response' && !isStatusLog) {
        return false;
      }
      const cleanBody = stripAcpActivityMarkers(m.metadata?.summary || m.content || '');
      if (!cleanBody && kind !== 'handoff_pickup') return false;
      if (filter === 'all') return true;
      const fromId = m.metadata?.from_bot_id ?? m.sender_bot_id;
      const toId = m.metadata?.to_bot_id;
      return fromId === filter || toId === filter;
    });
  });

  function resolveBot(botId: string | null | undefined, fallbackName = 'Agent') {
    if (!botId) return null;
    const found = store.bots.find((b) => b.id === botId);
    if (found) return found;
    const part = participants.find((p) => p.bot_id === botId);
    if (part) {
      return {
        id: part.bot_id,
        name: part.name,
        shape: part.shape,
        color: part.color
      };
    }
    return { id: botId, name: fallbackName, shape: 'hexagon', color: '#4d9bff' };
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }
</script>

<div class="agents-chat-shell">
  <header class="ac-hdr">
    <div class="ac-hdr-left">
      <button type="button" class="back-btn" onclick={() => store.exitThreadSubView()}>
        <ArrowLeft size={14} />
        <span>Back to #{thread?.slug ?? 'thread'}</span>
      </button>
      <span class="hdr-title-strong">
        <MessagesSquare size={14} />
        <span>Agents Chat</span>
      </span>
    </div>

    <div class="filter-pills">
      <button
        type="button"
        class="ap-filter-pill"
        class:active={store.agentsChatFilterBotId === 'all'}
        onclick={() => (store.agentsChatFilterBotId = 'all')}
      >
        All
      </button>
      {#each participants as p (p.bot_id)}
        <button
          type="button"
          class="ap-filter-pill"
          class:active={store.agentsChatFilterBotId === p.bot_id}
          onclick={() => (store.agentsChatFilterBotId = p.bot_id)}
        >
          <BotAvatar shape={p.shape} color={p.color} size={14} />
          <span>{p.name}</span>
        </button>
      {/each}
    </div>
  </header>

  <div class="ac-scroll">
    <div class="ac-stream">
      {#if chatterMessages.length === 0 && workingBots.length === 0}
        <div class="ac-empty">
          No behind-the-scenes agent messages recorded in this thread yet.
        </div>
      {/if}

      {#each chatterMessages as msg (msg.id)}
        {@const fromBot = resolveBot(msg.metadata?.from_bot_id ?? msg.sender_bot_id, msg.sender_name)}
        {@const toBot = resolveBot(msg.metadata?.to_bot_id)}
        {@const handoffLabel = stripAcpActivityMarkers(msg.metadata?.handoff_label || (msg.metadata?.kind === 'handoff_pickup' ? 'Picked up task' : msg.metadata?.kind === 'status_update' ? 'Progress log' : ''))}
        <div class="ap-msg">
          <div class="ap-msg-head">
            <div class="ap-trail">
              {#if fromBot}
                <BotAvatar shape={fromBot.shape} color={fromBot.color} size={20} />
                <span class="ap-name">{fromBot.name}</span>
              {:else}
                <span class="ap-name">{msg.sender_name}</span>
              {/if}
              {#if toBot}
                <ArrowRight size={13} color="var(--text-muted)" />
                <BotAvatar shape={toBot.shape} color={toBot.color} size={20} />
                <span class="ap-name">{toBot.name}</span>
              {/if}
            </div>
            <span class="ap-time">{formatClockTime(msg.created_at)}</span>
          </div>
          {#if handoffLabel}
            <span class="ap-tag">{handoffLabel}</span>
          {/if}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="ap-body md-content selectable" onclick={handleMarkdownClick}>
            {@html renderThreadMarkdown(stripAcpActivityMarkers(msg.content || msg.metadata?.summary || ''), knownBotNames)}
          </div>
        </div>
      {/each}

      {#if workingBots.length > 0}
        {@const activeBot = workingBots[0]}
        <div class="ap-live">
          <BotAvatar shape={activeBot.shape} color={activeBot.color} size={20} animate="think" />
          <span>{activeBot.name}</span>
          <TypingDots size={4.5} color="var(--text-secondary)" />
          {#if activeBot.activity}
            <span class="ap-live-act">{activeBot.activity}</span>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .agents-chat-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  .ac-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 22px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .ac-hdr-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-strong);
    font-size: 12.5px;
    font-weight: 600;
  }

  .hdr-title-strong {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 14px;
    font-weight: 650;
    color: var(--text-strong);
  }

  .filter-pills {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .ap-filter-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 600;
  }

  .ap-filter-pill.active {
    background: rgba(24, 132, 252, 0.16);
    border-color: rgba(24, 132, 252, 0.35);
    color: #8cc4ff;
  }

  .ac-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 24px 28px;
  }

  .ac-stream {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .ac-empty {
    text-align: center;
    padding: 40px 20px;
    font-size: 13px;
    color: var(--text-muted);
  }

  .ap-msg {
    padding: 13px 15px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .ap-msg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .ap-trail {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .ap-name {
    font-size: 12.5px;
    font-weight: 650;
    color: var(--text-strong);
  }

  .ap-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .ap-tag {
    align-self: flex-start;
    padding: 2px 8px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
  }

  .ap-body {
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  .ap-live {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid rgba(245, 158, 11, 0.28);
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .ap-live-act {
    font-weight: 400;
    color: var(--text-secondary);
    font-size: 12px;
  }
</style>
