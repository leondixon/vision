<script lang="ts">
  import { handleMarkdownClickEvent, renderMarkdown } from '../../markdown';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { personaHealth } from '../../teamDisplay';
  import type { TeamMessage } from '../../teamTypes';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { Badge } from '../ui';
  import TeamActionCard from './TeamActionCard.svelte';
  import { errorMessage } from './teamPanelFormat';

  interface Props {
    msg: TeamMessage;
    /** In a single-persona view the author name is plain text instead of a filter link. */
    filtered: boolean;
  }

  let { msg, filtered }: Props = $props();

  const persona = $derived(msg.authorKind === 'user' ? undefined : teamStore.getPersona(msg.personaId));
  const authorName = $derived(persona?.name ?? 'Team');

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onOpenFile: (filePath, lineStart, lineEnd) => void store.openDocFile(filePath, lineStart, lineEnd),
      onCopyCode: async (code) => {
        try {
          if (window.clankers?.copyText) await window.clankers.copyText(code);
          else await navigator.clipboard.writeText(code);
          store.showToast('Code copied', { variant: 'success' });
          return true;
        } catch (err) {
          store.showToast(errorMessage(err, 'Copy failed'), { variant: 'error' });
          return false;
        }
      },
      onOpenUrl: (url) => {
        store.openExternalUrl(url);
      }
    });
  }
</script>

{#if msg.authorKind === 'user'}
  <div class="feed-row user-row">
    <div class="user-bubble">
      <div class="msg-meta user-meta">
        <span class="msg-author">You</span>
        <span class="msg-time">{msg.timestamp}</span>
      </div>
      <p class="msg-text">{msg.text}</p>
    </div>
  </div>
{:else}
  <article class="feed-row" aria-label={`Message from ${authorName}${persona ? `, ${persona.role}` : ''}`}>
    <div class="avatar-wrap" aria-hidden="true">
      {#if persona}
        <RobotAvatar
          avatar={persona.avatar}
          personaId={persona.id}
          name={persona.name}
          initials={persona.initials}
          accent={persona.accent}
          size={26}
          rounded="rounded"
        />
        <span class="status-dot" data-health={personaHealth(persona, teamStore.isPersonaRunning(persona.id))}
        ></span>
      {:else}
        <span class="avatar">··</span>
      {/if}
    </div>

    <div class="msg-body">
      <div class="msg-meta">
        {#if persona && !filtered}
          <button
            type="button"
            class="msg-author author-link"
            onclick={() => store.openTeam(persona.id)}
            aria-label={`Show only ${persona.name}'s messages`}
          >
            {authorName}
          </button>
        {:else}
          <span class="msg-author">{authorName}</span>
        {/if}
        {#if persona}
          <Badge size="xs">{persona.role}</Badge>
        {/if}
        <span class="msg-time">{msg.timestamp}</span>
      </div>

      {#if msg.text}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="msg-text md-content selectable" onclick={handleMarkdownClick}>
          {@html renderMarkdown(msg.text)}
        </div>
      {/if}

      {#if msg.actionCard}
        <TeamActionCard card={msg.actionCard} />
      {/if}
    </div>
  </article>
{/if}

<style>
  .feed-row {
    display: flex;
    gap: 9px;
    align-items: flex-start;
  }

  .user-row {
    justify-content: flex-end;
  }

  .user-bubble {
    max-width: 88%;
    padding: 8px 11px;
    border-radius: 10px;
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
  }

  .user-meta {
    justify-content: flex-end;
  }

  .avatar-wrap {
    position: relative;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .avatar {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    background: var(--bg-surface-active);
    color: #ffffff;
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .status-dot {
    --health: var(--success);
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--health);
    border: 2px solid var(--bg-chat);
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

  .msg-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .msg-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    line-height: 1.2;
  }

  .msg-author {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .author-link {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    border-radius: 3px;
  }

  .author-link:hover {
    text-decoration: underline;
  }

  .author-link:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .msg-time {
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .msg-text {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .msg-text.md-content {
    white-space: normal;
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
