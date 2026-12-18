<script lang="ts">
  import { Check, Copy, Route } from 'lucide-svelte';
  import { onDestroy } from 'svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { formatRouteLabel, personaHealth, routeTooltip } from '../../teamDisplay';
  import type { TeamMessage } from '../../teamTypes';
  import { filterVisibleToolCalls } from '../../toolSteps';
  import RobotAvatar from '../RobotAvatar.svelte';
  import MessageActivityDisclosure from '../message/MessageActivityDisclosure.svelte';
  import MessageMarkdown from '../message/MessageMarkdown.svelte';
  import UserMessageBubble from '../message/UserMessageBubble.svelte';
  import { writeClipboard } from '../message/clipboard';
  import { Badge } from '../ui';
  import TeamActionCard from './TeamActionCard.svelte';
  import { absoluteTime } from './teamPanelFormat';

  interface Props {
    msg: TeamMessage;
    /** In a single-persona view the author name is plain text instead of a filter link. */
    filtered: boolean;
    /** Last row in the feed: its hover footer stays visible, like main chat. */
    isLast?: boolean;
    /** In-flight reply: renders text block-by-block and hides the footer; tools/thoughts live in the status row. */
    streaming?: boolean;
  }

  let { msg, filtered, isLast = false, streaming = false }: Props = $props();

  const COPIED_RESET_MS = 1600;

  let copied = $state(false);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  const isUser = $derived(msg.authorKind === 'user');
  const persona = $derived(isUser ? undefined : teamStore.getPersona(msg.personaId));
  const authorName = $derived(persona?.name ?? 'Team');
  const fullTime = $derived(absoluteTime(msg.createdAt));
  const toolCalls = $derived(isUser || streaming ? [] : filterVisibleToolCalls(msg.toolCalls));
  const thoughts = $derived(
    isUser || streaming ? [] : msg.thoughts.filter((t) => t.trim().length > 0)
  );

  onDestroy(() => {
    if (copiedTimer) clearTimeout(copiedTimer);
  });

  async function copyMessage() {
    if (!(await writeClipboard(msg.text))) return;
    copied = true;
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      copiedTimer = null;
      copied = false;
    }, COPIED_RESET_MS);
  }
</script>

{#snippet footer()}
  {#if msg.text}
    <button
      type="button"
      class="act-btn"
      onclick={() => void copyMessage()}
      title={copied ? 'Copied' : 'Copy'}
      aria-label={copied ? 'Message copied' : 'Copy message'}
    >
      {#if copied}
        <Check size={13} aria-hidden="true" />
      {:else}
        <Copy size={13} aria-hidden="true" />
      {/if}
    </button>
  {/if}
  {#if msg.timestamp}
    <span class="msg-meta" title={fullTime}>{msg.timestamp}</span>
  {/if}
{/snippet}

{#if isUser}
  <article class="msg-row user" class:last-row={isLast} aria-label="Your message">
    <div class="msg-body">
      <div class="msg-content-col">
        <UserMessageBubble content={msg.text} />
      </div>
      <div class="msg-footer quiet">
        {@render footer()}
      </div>
    </div>
  </article>
{:else}
  <article
    class="msg-row"
    class:last-row={isLast}
    aria-label={streaming
      ? `${authorName} is replying`
      : `Message from ${authorName}${persona ? `, ${persona.role}` : ''}`}
    aria-busy={streaming || undefined}
  >
    <div class="msg-author">
      <span class="avatar-wrap" aria-hidden="true">
        {#if persona}
          <RobotAvatar
            avatar={persona.avatar}
            personaId={persona.id}
            name={persona.name}
            initials={persona.initials}
            accent={persona.accent}
            size={18}
            rounded="rounded"
          />
          <span class="status-dot" data-health={personaHealth(persona, teamStore.isPersonaRunning(persona.id))}
          ></span>
        {:else}
          <span class="avatar-fallback">··</span>
        {/if}
      </span>
      {#if persona && !filtered}
        <button
          type="button"
          class="author-name author-link"
          onclick={() => store.openTeam(persona.id)}
          aria-label={`Show only ${persona.name}'s messages`}
        >
          {authorName}
        </button>
      {:else}
        <span class="author-name">{authorName}</span>
      {/if}
      {#if persona}
        <Badge size="xs">{persona.role}</Badge>
      {/if}
      {#if msg.route}
        <span class="route-pill" data-intent={msg.route.intent} title={routeTooltip(msg.route)}>
          <Route size={10} aria-hidden="true" />
          <span class="sr-only">Routed as</span>
          <span class="route-text">{formatRouteLabel(msg.route)}</span>
        </span>
      {/if}
    </div>

    {#if toolCalls.length > 0 || thoughts.length > 0}
      <MessageActivityDisclosure
        {toolCalls}
        {thoughts}
        planEntries={[]}
        streaming={false}
        createdAt={msg.createdAt}
        turnStartedAt={null}
      />
    {/if}

    {#if msg.text}
      <MessageMarkdown content={msg.text} messageId={msg.id} {streaming} />
    {/if}

    {#if msg.actionCard}
      <div class="action-card-slot">
        <TeamActionCard card={msg.actionCard} />
      </div>
    {/if}

    {#if !streaming}
      <div class="msg-footer quiet">
        {@render footer()}
      </div>
    {/if}
  </article>
{/if}

<style>
  .msg-row {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    padding: 4px 0;
  }

  /* User rows: actions sit beside the bubble, exactly like MessageItem. */
  .msg-row.user {
    align-items: flex-end;
  }

  .msg-row.user .msg-body {
    display: flex;
    flex-direction: row-reverse;
    align-items: flex-end;
    gap: 6px;
    width: 100%;
    min-width: 0;
  }

  .msg-row.user .msg-content-col {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    min-width: 0;
    max-width: min(620px, calc(100% - 96px));
  }

  .msg-row.user .msg-footer {
    min-height: 0;
    flex-shrink: 0;
    flex-direction: row-reverse;
  }

  .msg-author {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    line-height: 1.2;
  }

  .avatar-wrap {
    position: relative;
    flex-shrink: 0;
    display: inline-flex;
  }

  .avatar-fallback {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    font-size: 8.5px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .status-dot {
    --health: var(--success);
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--health);
    border: 1.5px solid var(--bg-chat);
  }

  .status-dot[data-health='idle'] {
    --health: var(--warning);
  }

  .status-dot[data-health='off'] {
    --health: var(--text-muted);
  }

  .status-dot[data-health='error'] {
    --health: var(--danger);
  }

  .status-dot[data-health='running'] {
    --health: var(--accent-color);
    animation: dot-pulse 1.2s ease-in-out infinite;
  }

  .author-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .author-link {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    border-radius: 3px;
    font-family: inherit;
  }

  .author-link:hover {
    color: var(--text-strong);
    text-decoration: underline;
  }

  .author-link:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .route-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 1;
    min-width: 0;
    height: 16px;
    padding: 0 5px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    cursor: help;
  }

  .route-pill[data-intent='deep_reasoning'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .route-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .action-card-slot {
    margin-top: 4px;
  }

  .msg-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }

  .msg-meta {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    font-variant-numeric: tabular-nums;
  }

  .act-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .act-btn:hover,
  .act-btn:focus-visible {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .act-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  /* Hidden but still focusable; :focus-within reveals it for keyboard users. */
  .msg-footer.quiet {
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-row:hover .msg-footer.quiet,
  .msg-row:focus-within .msg-footer.quiet,
  .msg-row.last-row .msg-footer.quiet {
    opacity: 1;
  }

  @media (hover: none) {
    .msg-footer.quiet {
      opacity: 1;
    }
  }

  @keyframes dot-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .status-dot[data-health='running'] {
      animation: none;
    }
  }
</style>
