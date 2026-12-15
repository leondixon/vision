<script lang="ts">
  import {
    ArrowUpRight,
    Bot,
    Check,
    CheckCircle2,
    Cpu,
    ExternalLink,
    Folder,
    GitBranch,
    GitFork,
    GitPullRequest,
    MessageSquare,
    Pencil,
    Play,
    ShieldCheck,
    Ticket,
    X
  } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { cardActionLabel, urlHost } from '../../teamDisplay';
  import type { TeamActionCard } from '../../teamTypes';
  import { Badge, Button } from '../ui';
  import { errorMessage } from './teamPanelFormat';

  interface Props {
    card: TeamActionCard;
  }

  let { card }: Props = $props();

  const KIND_LABELS: Record<TeamActionCard['kind'], string> = {
    linear: 'Linear',
    pr: 'PR',
    qa: 'QA',
    chat: 'Chat'
  };

  const project = $derived.by((): { name: string; known: boolean } | null => {
    if (!card.projectId) return null;
    const match = store.projects.find((p) => p.id === card.projectId);
    return match ? { name: match.name, known: true } : { name: card.projectId, known: false };
  });
  const agent = $derived(
    card.agentId ? (store.agents.find((a) => a.id === card.agentId)?.name ?? card.agentId) : null
  );
  const host = $derived(card.actionType === 'open_url' ? urlHost(card.url) : null);
  const busy = $derived(teamStore.startingCardId === card.id);
  /** Agent is excluded: it renders as the card's single provider pill in the top row. */
  const hasMeta = $derived(
    Boolean(card.projectId || card.branch || card.useWorktree || card.model || card.url)
  );

  function reportError(err: unknown, fallback: string) {
    store.showToast(errorMessage(err, fallback), { variant: 'error' });
  }

  // Busy state lives in the store: a card action unmounts the panel when it switches to chat.
  async function runCardAction(mode: 'send' | 'edit') {
    if (teamStore.startingCardId) return;
    teamStore.startingCardId = card.id;
    try {
      await store.startChatFromCard(card, mode);
    } catch (err) {
      reportError(err, `Failed to run ${card.refCode}`);
    } finally {
      teamStore.startingCardId = null;
    }
  }

  async function handleDismiss() {
    try {
      await teamStore.dismissCard(card.id);
    } catch (err) {
      reportError(err, `Failed to dismiss ${card.refCode}`);
    }
  }

  async function handleRestore() {
    try {
      await teamStore.restoreCard(card.id);
    } catch (err) {
      reportError(err, `Failed to restore ${card.refCode}`);
    }
  }

  function openStartedChat() {
    const chatId = card.startedChatId ?? card.chatId;
    if (!chatId || !store.chats.some((c) => c.id === chatId)) {
      store.showToast(`The chat for ${card.refCode} isn't on this machine`, { variant: 'error' });
      return;
    }
    void store.selectChat(chatId);
  }
</script>

{#if card.status === 'dismissed'}
  <div class="action-card dismissed" role="group" aria-label={`Dismissed suggestion ${card.refCode}`}>
    <span class="dismissed-label">
      <span class="card-ref muted">{card.refCode}</span>
      <span class="dismissed-title">{card.title}</span>
      <span>· Dismissed</span>
    </span>
    <Button variant="ghost" size="xs" onclick={() => void handleRestore()} aria-label={`Undo dismiss for ${card.refCode}`}>
      Undo
    </Button>
  </div>
{:else}
  <div
    class="action-card"
    class:done={card.status === 'started' || card.status === 'approved'}
    role="group"
    aria-label={`${KIND_LABELS[card.kind]} suggestion ${card.refCode}: ${card.title}`}
  >
    <div class="card-top">
      {#if card.status === 'approved' || card.status === 'started'}
        <Badge size="xs" tone="success">
          <CheckCircle2 size={10} aria-hidden="true" />
          <span>
            {card.status === 'approved'
              ? 'Approved'
              : card.actionType === 'open_url'
                ? 'Opened'
                : 'Chat started'}
          </span>
        </Badge>
      {:else}
        <Badge size="xs" tone="neutral">
          {#if card.kind === 'qa'}
            <ShieldCheck size={10} aria-hidden="true" />
          {:else if card.kind === 'pr'}
            <GitPullRequest size={10} aria-hidden="true" />
          {:else if card.kind === 'chat'}
            <MessageSquare size={10} aria-hidden="true" />
          {:else}
            <Ticket size={10} aria-hidden="true" />
          {/if}
          <span>{KIND_LABELS[card.kind]}</span>
        </Badge>
      {/if}
      <span class="card-ref">{card.refCode}</span>
      {#if agent}
        <span class="provider-chip" title={card.model ? `Agent · ${card.model}` : 'Agent'}>
          <Bot size={11} aria-hidden="true" />
          <span class="sr-only">Agent:</span>
          {agent}
        </span>
      {/if}
    </div>

    <div class="card-title">{card.title}</div>
    {#if card.summary}
      <p class="card-summary">{card.summary}</p>
    {/if}

    {#if hasMeta}
      <ul class="card-meta" aria-label="Chat setup">
        {#if project}
          <li
            class="meta-item"
            class:unknown={!project.known}
            title={project.known ? 'Repo' : 'This repo is not on this machine; your default will be used'}
          >
            <Folder size={11} aria-hidden="true" />
            <span class="sr-only">Repo:</span>
            {project.name}
          </li>
        {/if}
        {#if card.branch}
          <li class="meta-item mono" title="Branch">
            <GitBranch size={11} aria-hidden="true" />
            <span class="sr-only">Branch:</span>
            {card.branch}
          </li>
        {/if}
        {#if card.useWorktree}
          <li class="meta-item" title="Runs in a new git worktree">
            <GitFork size={11} aria-hidden="true" />
            Worktree
          </li>
        {/if}
        {#if card.model}
          <li class="meta-item mono" title="Model">
            <Cpu size={11} aria-hidden="true" />
            <span class="sr-only">Model:</span>
            {card.model}
          </li>
        {/if}
        {#if host}
          <li class="meta-item" title={card.url ?? ''}>
            <ExternalLink size={11} aria-hidden="true" />
            {host}
          </li>
        {/if}
      </ul>
    {/if}

    {#if card.tags.length > 0}
      <ul class="card-tags" aria-label="Tags">
        {#each card.tags as tag, i (`${tag}-${i}`)}
          <li class="card-tag">#{tag}</li>
        {/each}
      </ul>
    {/if}

    {#if card.actionType === 'start_chat' && card.status === 'pending' && card.suggestedPrompt.trim()}
      <details class="card-prompt">
        <summary>Prompt</summary>
        <p>{card.suggestedPrompt}</p>
      </details>
    {/if}

    {#if card.status === 'started' && (card.startedChatId ?? card.chatId)}
      <div class="card-actions">
        <Button size="sm" onclick={openStartedChat} aria-label={`Open chat for ${card.refCode}`}>
          <span>Open Chat</span>
          <ArrowUpRight size={12} aria-hidden="true" />
        </Button>
      </div>
    {:else if card.status !== 'approved' && card.status !== 'started'}
      <div class="card-actions">
        <Button
          variant="primary"
          size="sm"
          loading={busy}
          disabled={teamStore.startingCardId !== null && !busy}
          onclick={() => void runCardAction('send')}
          aria-label={`${cardActionLabel(card)}: ${card.refCode} ${card.title}`}
        >
          {#if busy}
            <span>Working…</span>
          {:else}
            {#if card.actionType === 'open_url'}
              <ExternalLink size={11} aria-hidden="true" />
            {:else if card.actionType === 'confirm'}
              <Check size={12} aria-hidden="true" />
            {:else if card.actionType === 'open_chat'}
              <ArrowUpRight size={12} aria-hidden="true" />
            {:else}
              <Play size={11} aria-hidden="true" />
            {/if}
            <span>{cardActionLabel(card)}</span>
          {/if}
        </Button>

        <div class="card-secondary">
          {#if card.actionType === 'start_chat'}
            <Button
              size="sm"
              disabled={teamStore.startingCardId !== null}
              onclick={() => void runCardAction('edit')}
              aria-label={`Edit prompt before starting ${card.refCode}`}
            >
              <Pencil size={11} aria-hidden="true" />
              <span>Edit prompt</span>
            </Button>
          {/if}

          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onclick={() => void handleDismiss()}
            aria-label={`Dismiss ${card.refCode}`}
          >
            <X size={12} aria-hidden="true" />
            <span>Dismiss</span>
          </Button>
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .action-card {
    margin-top: 2px;
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .action-card.done {
    border-color: var(--success-border);
  }

  .action-card.dismissed {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    padding: 7px 10px;
    border-style: dashed;
    border-color: var(--border-subtle);
    background: transparent;
  }

  .dismissed-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .dismissed-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 360px;
  }

  .card-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .provider-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: auto;
    max-width: 50%;
    height: 21px;
    padding: 0 7px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    box-sizing: border-box;
  }

  .card-ref {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .card-ref.muted {
    color: var(--text-muted);
  }

  .card-title {
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text-strong);
  }

  .card-summary {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .card-meta {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 2px 10px;
    flex-wrap: wrap;
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta-item.mono {
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  .meta-item.unknown {
    font-style: italic;
  }

  .card-tags {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .card-tag {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .card-prompt {
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .card-prompt summary {
    padding: 4px 9px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    cursor: pointer;
    border-radius: 7px;
  }

  .card-prompt summary:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .card-prompt p {
    margin: 0;
    padding: 2px 9px 8px;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 180px;
    overflow-y: auto;
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
  }

  .card-secondary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    opacity: 0;
    transition: opacity 140ms ease;
  }

  /* Secondary actions stay in tab order; focus-within reveals them for keyboard users. */
  .action-card:hover .card-secondary,
  .action-card:focus-within .card-secondary {
    opacity: 1;
  }

  @media (hover: none) {
    .card-secondary {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .card-secondary {
      transition: none;
    }
  }
</style>
