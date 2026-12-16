<script lang="ts">
  import RobotAvatar from '../RobotAvatar.svelte';
  import { draftDisplayName } from '../../botDrafts';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { SwarmMeta } from '../../swarmTypes';

  interface Props {
    view: 'chat' | 'team' | 'clank';
    clankMeta: SwarmMeta | null;
  }

  let { view, clankMeta }: Props = $props();

  const chat = $derived(view === 'chat' ? store.activeChat : null);
  const project = $derived(
    chat?.project_id ? (store.projects.find((p) => p.id === chat.project_id) ?? null) : null
  );
  const teamPersona = $derived(
    teamStore.selectedPersona === 'all' ? undefined : teamStore.getPersona(teamStore.selectedPersona)
  );
</script>

{#if view === 'clank'}
  <nav class="titlebar-breadcrumb" aria-label="Current view">
    <span class="crumb-project">Clank</span>
    <span class="crumb-sep" aria-hidden="true">›</span>
    <span class="crumb-chat" aria-current="page" title={clankMeta?.repo_root}>
      {clankMeta?.title || 'Clank'}
    </span>
  </nav>
{:else if view === 'team'}
  <nav class="titlebar-breadcrumb" aria-label="Current view">
    {#if teamStore.builderVisible}
      {@const activeDraft = teamStore.activeDraft}
      <span class="crumb-project">Bots</span>
      <span class="crumb-sep" aria-hidden="true">›</span>
      {#if activeDraft?.currentDraft}
        <RobotAvatar
          avatar={activeDraft.currentDraft.avatar}
          name={activeDraft.currentDraft.name}
          initials={activeDraft.currentDraft.initials ?? undefined}
          accent={activeDraft.currentDraft.accent ?? '#5e6ad2'}
          size={16}
          rounded="rounded"
        />
      {/if}
      <span class="crumb-chat" aria-current="page">
        {activeDraft ? draftDisplayName(activeDraft) : 'New Bot'}
      </span>
      {#if activeDraft && !activeDraft.createdPersona}
        <span class="crumb-draft">Draft</span>
      {/if}
    {:else if teamPersona}
      <span class="crumb-project">Bots</span>
      <span class="crumb-sep" aria-hidden="true">›</span>
      <RobotAvatar
        avatar={teamPersona.avatar}
        personaId={teamPersona.id}
        name={teamPersona.name}
        initials={teamPersona.initials}
        accent={teamPersona.accent}
        size={16}
        rounded="rounded"
      />
      <span class="crumb-chat" aria-current="page">{teamPersona.name}</span>
    {:else}
      <span class="crumb-chat" aria-current="page">Bots</span>
    {/if}
  </nav>
{:else if chat}
  <nav class="titlebar-breadcrumb" aria-label="Current chat">
    {#if project}
      <span class="crumb-project" title={project.path}>
        <span
          class="crumb-project-dot"
          style:background={project.color || 'var(--text-muted)'}
          aria-hidden="true"
        ></span>
        {project.name}
      </span>
      <span class="crumb-sep" aria-hidden="true">›</span>
    {/if}
    <span class="crumb-chat" aria-current="page" title={chat.title}>
      {chat.title || 'New chat'}
    </span>
  </nav>
{/if}

<style>
  .titlebar-breadcrumb {
    flex: 1 1 auto;
    min-width: 0;
    margin: 0 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  /* no-drag so hovering a segment shows its title tooltip; the gaps still drag the window. */
  .crumb-project,
  .crumb-chat {
    -webkit-app-region: no-drag;
  }

  .crumb-project {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 45%;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb-project-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .crumb-sep {
    flex: none;
    color: var(--text-muted);
  }

  .crumb-chat {
    flex: 0 1 auto;
    max-width: 520px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
    color: var(--text-primary);
  }

  .crumb-draft {
    flex: none;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    background: var(--warning-soft);
    color: var(--warning);
  }

  @media (max-width: 680px) {
    .titlebar-breadcrumb {
      margin: 0 8px;
    }
  }
</style>
