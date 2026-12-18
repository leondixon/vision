<script lang="ts">
  import { Bot, Check, Inbox, Play, RefreshCw, Sparkles, X } from 'lucide-svelte';
  import { Badge, Button, EmptyState, IconButton } from '../ui';
  import { resolveInboxBot } from '../../botInbox';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { apiScanLinearForTeam, resolveTeamTarget } from '../../teamApi';
  import type { Chat } from '../../types';

  interface Props {
    /** DOM id of this tab panel; Tabs links its tab to it via aria-controls. */
    id: string;
    labelledBy: string;
  }

  let { id, labelledBy }: Props = $props();

  let scanningLinear = $state(false);
  let now = $state(Date.now());

  $effect(() => {
    const timer = window.setInterval(() => {
      now = Date.now();
    }, 60_000);
    return () => window.clearInterval(timer);
  });

  function chatTime(chat: Chat): number {
    const t = Date.parse(chat.last_message_at || chat.updated_at || chat.created_at);
    return Number.isNaN(t) ? 0 : t;
  }

  function relativeTime(chat: Chat): string {
    const ts = chatTime(chat);
    if (!ts) return '';
    const diff = Math.max(0, Math.floor((now - ts) / 1000));
    if (diff < 60) return 'now';
    if (diff < 3600) return `${Math.floor(diff / 60)}m`;
    if (diff < 86400) return `${Math.floor(diff / 3600)}h`;
    if (diff < 604800) return `${Math.floor(diff / 86400)}d`;
    return `${Math.floor(diff / 604800)}w`;
  }

  const inboxChats = $derived(
    [...store.inboxChats].sort((a, b) => chatTime(b) - chatTime(a))
  );

  const listeningBots = $derived(
    teamStore.personas
      .filter(
        (p) =>
          p.enabled &&
          (p.eventSubscriptions.includes('linear.issue') ||
            p.eventSubscriptions.includes('grok_bot.reply'))
      )
      .map((p) => {
        const channels: string[] = [];
        if (p.eventSubscriptions.includes('linear.issue')) channels.push('Linear');
        if (p.eventSubscriptions.includes('grok_bot.reply')) channels.push('GrokBot');
        return { persona: p, channels };
      })
  );

  const hasLinearListener = $derived(
    teamStore.personas.some(
      (p) => p.enabled && p.eventSubscriptions.includes('linear.issue')
    )
  );

  function linearRefsFor(chat: Chat): string[] {
    const items = chat.inbox_context_items ?? [];
    return items
      .filter((item) => item.kind === 'linear' && item.ref_id?.trim())
      .map((item) => item.ref_id.trim())
      .slice(0, 2);
  }

  function summaryFor(chat: Chat): string {
    return (
      chat.inbox_summary?.trim() ||
      chat.inbox_draft_prompt?.trim() ||
      chat.last_message_preview?.trim() ||
      ''
    ).replace(/\s+/g, ' ');
  }

  function openDraft(chat: Chat) {
    void store.selectChat(chat.id, { keepSidebarTab: true });
  }

  async function scanLinearNow() {
    if (scanningLinear) return;
    scanningLinear = true;
    try {
      const target = resolveTeamTarget(teamStore.brainConfig);
      const res = await apiScanLinearForTeam(target);
      if (res.dispatched > 0) {
        store.showToast(
          `Scanned Linear · woke bots for ${res.dispatched} assigned ${res.dispatched === 1 ? 'ticket' : 'tickets'}`,
          { variant: 'success' }
        );
      } else {
        store.showToast('Scanned Linear · no new assigned tickets to surface', {
          variant: 'info'
        });
      }
    } catch (e: any) {
      store.showErrorToast(e?.message || 'Failed to scan Linear');
    } finally {
      scanningLinear = false;
    }
  }
</script>

<div {id} class="sb-panel sb-inbox-panel" role="tabpanel" aria-labelledby={labelledBy}>
  <div class="inbox-hdr">
    <div class="inbox-hdr-title">
      <Inbox size={14} aria-hidden="true" />
      <span>Inbox</span>
      {#if inboxChats.length > 0}
        <Badge tone="accent" size="xs" pill>{inboxChats.length}</Badge>
      {/if}
    </div>
    <IconButton
      size="sm"
      ariaLabel="Scan Linear for assigned tickets"
      title={hasLinearListener
        ? 'Scan Linear for your assigned tickets now'
        : 'Subscribe a bot (e.g. Scout) to Linear issues first'}
      disabled={scanningLinear || !hasLinearListener}
      onclick={() => void scanLinearNow()}
    >
      <RefreshCw size={13} class={scanningLinear ? 'inbox-spin' : ''} aria-hidden="true" />
    </IconButton>
  </div>

  {#if listeningBots.length > 0}
    <div class="inbox-listeners" aria-label="Listening bots">
      {#each listeningBots as entry (entry.persona.id)}
        <button
          type="button"
          class="listener-chip"
          title={`Open ${entry.persona.name} (${entry.channels.join(', ')})`}
          onclick={() => {
            store.openTeam(entry.persona.id);
          }}
        >
          <span class="listener-dot" aria-hidden="true"></span>
          <span class="listener-name">{entry.persona.name}</span>
          <span class="listener-channels">{entry.channels.join(' · ')}</span>
        </button>
      {/each}
    </div>
  {:else}
    <div class="inbox-setup-strip">
      <span>No bots listening to Linear or GrokBot yet.</span>
      <button
        type="button"
        class="inbox-setup-link"
        onclick={() => store.showTeamWorkspace()}
      >
        Configure Bots
      </button>
    </div>
  {/if}

  <nav class="inbox-scroll" aria-label="Bot Inbox drafts">
    {#if inboxChats.length === 0}
      <EmptyState
        compact
        title="Inbox is clear"
        description="Bots like Scout will stage draft work items here as Linear tickets or GrokBot updates arrive."
      >
        {#snippet actions()}
          {#if hasLinearListener}
            <Button
              size="sm"
              disabled={scanningLinear}
              onclick={() => void scanLinearNow()}
            >
              <RefreshCw size={13} class={scanningLinear ? 'inbox-spin' : ''} aria-hidden="true" />
              <span>{scanningLinear ? 'Scanning…' : 'Scan Linear now'}</span>
            </Button>
          {:else}
            <Button size="sm" onclick={() => store.showTeamWorkspace()}>
              <Sparkles size={13} aria-hidden="true" />
              <span>Set up Scout</span>
            </Button>
          {/if}
        {/snippet}
      </EmptyState>
    {:else}
      <ul class="inbox-list" role="list">
        {#each inboxChats as chat (chat.id)}
          {@const active = store.workspaceView === 'chat' && store.activeChatId === chat.id}
          {@const bot = resolveInboxBot(chat.created_by, teamStore.personas)}
          {@const summary = summaryFor(chat)}
          {@const linearRefs = linearRefsFor(chat)}
          {@const hasDraftPrompt = Boolean(chat.inbox_draft_prompt?.trim())}
          <li class="inbox-card" class:active>
            <button
              type="button"
              class="inbox-card-main"
              aria-current={active ? 'page' : undefined}
              onclick={() => openDraft(chat)}
            >
              <div class="inbox-card-top">
                <div class="inbox-card-badges">
                  <Badge tone="muted" size="xs" pill>
                    <Bot size={10} aria-hidden="true" />
                    {bot?.name ?? 'Bot'}
                  </Badge>
                  {#if chat.inbox_badge?.trim()}
                    <Badge tone="accent" size="xs" pill>{chat.inbox_badge.trim()}</Badge>
                  {/if}
                  {#each linearRefs as refCode (refCode)}
                    <Badge tone="neutral" size="xs" pill>{refCode}</Badge>
                  {/each}
                </div>
                <span class="inbox-card-time">{relativeTime(chat)}</span>
              </div>
              <div class="inbox-card-title">{chat.title}</div>
              {#if summary}
                <div class="inbox-card-summary">{summary}</div>
              {/if}
            </button>
            <div class="inbox-card-actions">
              <Button
                size="xs"
                variant="primary"
                title={hasDraftPrompt
                  ? 'Accept and send draft prompt now'
                  : 'Pick up into Chats'}
                onclick={() => void store.startInboxChat(chat.id)}
              >
                {#if hasDraftPrompt}
                  <Play size={11} aria-hidden="true" />
                  <span>Start</span>
                {:else}
                  <Check size={11} aria-hidden="true" />
                  <span>Pick up</span>
                {/if}
              </Button>
              <Button
                size="xs"
                variant="ghost"
                title="Dismiss from Inbox"
                onclick={() => void store.dismissInboxChat(chat.id)}
              >
                <X size={11} aria-hidden="true" />
                <span>Dismiss</span>
              </Button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </nav>
</div>

<style>
  .sb-inbox-panel {
    display: flex;
    flex-direction: column;
    flex: 1 1 auto;
    min-height: 0;
  }

  .inbox-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px 6px 12px;
    flex-shrink: 0;
  }

  .inbox-hdr-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .inbox-listeners {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    padding: 0 10px 8px;
    flex-shrink: 0;
  }

  .listener-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
    max-width: 100%;
    transition: background var(--dur-fast) var(--ease-out), border-color var(--dur-fast) var(--ease-out);
  }

  .listener-chip:hover {
    background: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .listener-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--success);
    flex-shrink: 0;
  }

  .listener-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .listener-channels {
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .inbox-setup-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    margin: 0 10px 8px;
    padding: 6px 8px;
    border-radius: 8px;
    border: 1px dashed var(--border);
    background: var(--bg-elevated);
    font-size: 11px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .inbox-setup-link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .inbox-setup-link:hover {
    text-decoration: underline;
  }

  .inbox-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 8px 10px;
  }

  .inbox-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .inbox-card {
    display: flex;
    flex-direction: column;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    overflow: hidden;
    transition: border-color var(--dur-fast) var(--ease-out), background var(--dur-fast) var(--ease-out);
  }

  .inbox-card:hover {
    border-color: var(--border-strong);
  }

  .inbox-card.active {
    border-color: var(--accent);
    background: var(--bg-selected);
  }

  .inbox-card-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 100%;
    padding: 8px 9px 6px;
    border: none;
    background: transparent;
    text-align: left;
    cursor: pointer;
    color: inherit;
  }

  .inbox-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .inbox-card-badges {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
  }

  .inbox-card-time {
    font-size: 10px;
    color: var(--text-tertiary);
    flex-shrink: 0;
  }

  .inbox-card-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .inbox-card-summary {
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .inbox-card-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 8px 7px;
  }

  :global(.inbox-spin) {
    animation: inbox-spin 1s linear infinite;
  }

  @keyframes inbox-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
