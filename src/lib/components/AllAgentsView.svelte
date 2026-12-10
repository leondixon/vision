<script lang="ts">
  import {
    AlertTriangle,
    ArrowRight,
    Bot as BotIcon,
    CheckCircle2,
    Circle,
    Database,
    FileCode2,
    Plus,
    Repeat,
    Settings,
    Webhook
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import { store } from '../stores/app.svelte';
  import { formatModelBadge } from '../models';
  import { stripAcpActivityMarkers } from '../markdown';
  import type { AgentTaskItem } from '../types';

  let expandedTaskIds = $state<Record<string, boolean>>({});

  $effect(() => {
    if (store.bots.length > 0) {
      void store.loadAllBotTriggers();
    }
  });

  function shortenCodeDir(p?: string | null): string {
    if (!p) return '';
    return p.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
  }

  function getTriggerSummary(botId: string) {
    const all = store.botTriggersByBot[botId] ?? [];
    const active = all.filter((t) => t.enabled);
    return {
      total: all.length,
      activeCount: active.length,
      loops: active.filter((t) => t.kind === 'loop').length,
      webhooks: active.filter((t) => t.kind === 'webhook').length,
      queries: active.filter((t) => t.kind === 'query').length
    };
  }

  const visibleBots = $derived.by(() => {
    const filterId = store.allAgentsFilterBotId;
    if (filterId) {
      return store.bots.filter((b) => b.id === filterId);
    }
    return store.bots;
  });

  function isBotWorkingHere(botId: string): boolean {
    return store.isBotWorking(botId);
  }

  const threadById = $derived(new Map(store.threads.map((t) => [t.id, t])));

  const botCardData = $derived.by(() => {
    const tFilter = store.allAgentsThreadFilter;
    const order: Record<string, number> = {
      in_progress: 0,
      needs_input: 1,
      failed: 2,
      done: 3
    };
    const nowIso = new Date().toISOString();
    const persistedByBot = new Map<string, AgentTaskItem[]>();
    for (const t of store.globalAgentTasks) {
      if (tFilter !== 'all' && t.thread_id !== tFilter) continue;
      let list = persistedByBot.get(t.bot_id);
      if (!list) {
        list = [];
        persistedByBot.set(t.bot_id, list);
      }
      list.push(t);
    }

    const liveByBot = new Map<string, AgentTaskItem[]>();
    for (const [threadId, wbs] of Object.entries(store.threadWorkingBots)) {
      if (tFilter !== 'all' && threadId !== tFilter) continue;
      if (!wbs?.length) continue;
      const th = threadById.get(threadId);
      for (const match of wbs) {
        if (!match.bot_id) continue;
        let list = liveByBot.get(match.bot_id);
        if (!list) {
          list = [];
          liveByBot.set(match.bot_id, list);
        }
        list.push({
          id: `live-thr:${threadId}:${match.bot_id}`,
          bot_id: match.bot_id,
          thread_id: threadId,
          thread_slug: th?.slug ?? 'thread',
          thread_title: th?.title ?? 'Thread',
          status: 'in_progress',
          title: match.activity || 'Working in thread',
          summary: match.activity || 'Actively processing thread task…',
          detail: match.activity || 'Actively running in this thread.',
          decision_id: null,
          message_id: null,
          created_at: nowIso
        });
      }
    }

    const out = new Map<
      string,
      { tasks: AgentTaskItem[]; status: 'working' | 'needs_input' | 'failed' | 'done' | 'idle' }
    >();
    for (const bot of visibleBots) {
      const liveEntries: AgentTaskItem[] = [];
      if (store.streamingBotIds[bot.id] && tFilter === 'all') {
        liveEntries.push({
          id: `live-dm:${bot.id}`,
          bot_id: bot.id,
          thread_id: '',
          thread_slug: 'dm',
          thread_title: 'Direct message',
          status: 'in_progress',
          title: 'Replying in direct chat',
          summary: 'Generating response…',
          detail: 'Actively running a 1-on-1 direct message turn.',
          decision_id: null,
          message_id: null,
          created_at: nowIso
        });
      }
      const thrLive = liveByBot.get(bot.id);
      if (thrLive) liveEntries.push(...thrLive);
      const persisted = persistedByBot.get(bot.id) ?? [];
      const combined = [...liveEntries, ...persisted];
      combined.sort((a, b) => (order[a.status] ?? 4) - (order[b.status] ?? 4));
      const tasks = combined.slice(0, 8);
      let status: 'working' | 'needs_input' | 'failed' | 'done' | 'idle' = 'idle';
      if (isBotWorkingHere(bot.id)) status = 'working';
      else if (tasks.some((t) => t.status === 'needs_input')) status = 'needs_input';
      else if (tasks.some((t) => t.status === 'failed')) status = 'failed';
      else if (tasks.some((t) => t.status === 'done')) status = 'done';
      out.set(bot.id, { tasks, status });
    }
    return out;
  });

  function toggleTaskExpand(id: string) {
    expandedTaskIds = { ...expandedTaskIds, [id]: !expandedTaskIds[id] };
  }
</script>

<section class="all-agents-shell">
  <header class="aa-hdr">
    <div class="aa-hdr-left">
      <span class="hash-badge"><BotIcon size={14} /></span>
      <h1 class="hdr-title">Autonomous Bots</h1>
      <span class="hdr-sub">Job loops, webhooks, queries &amp; persistent code workspaces</span>
    </div>

    <div class="aa-hdr-right">
      <button
        type="button"
        class="new-agent-btn"
        onclick={() => (store.createBotOpen = true)}
      >
        <Plus size={13} />
        <span>New Bot</span>
      </button>
    </div>
  </header>

  <div class="global-filter-bar">
    <button
      type="button"
      class="ap-filter-pill"
      class:active={store.allAgentsFilterBotId === null}
      onclick={() => (store.allAgentsFilterBotId = null)}
    >
      All agents ({store.bots.length})
    </button>
    {#each store.bots as bot (bot.id)}
      {@const working = isBotWorkingHere(bot.id)}
      <button
        type="button"
        class="ap-filter-pill"
        class:active={store.allAgentsFilterBotId === bot.id}
        onclick={() => (store.allAgentsFilterBotId = bot.id)}
      >
        <BotAvatar shape={bot.shape} color={bot.color} size={14} />
        <span>{bot.name}</span>
        {#if working}
          <TypingDots size={3} color="#f59e0b" />
        {/if}
      </button>
    {/each}
  </div>

  <div class="aa-scroll">
    {#if visibleBots.length === 0}
      <div class="aa-empty-state">
        <BotIcon size={26} />
        <h3>No agents yet</h3>
        <p>Create your first AI agent to see live status and tasks across threads.</p>
        <button
          type="button"
          class="new-agent-btn"
          onclick={() => (store.createBotOpen = true)}
        >
          <Plus size={13} />
          <span>New Agent</span>
        </button>
      </div>
    {:else}
    <div class="global-agents-grid" class:single={visibleBots.length === 1}>
      {#each visibleBots as bot (bot.id)}
        {@const cardData = botCardData.get(bot.id)}
        {@const botTasks = cardData?.tasks ?? []}
        {@const statusKind = cardData?.status ?? 'idle'}
        {@const badge = formatModelBadge(bot, store.settings, store.providerModels)}
        {@const trigSummary = getTriggerSummary(bot.id)}
        <div class="agent-global-card">
          <div class="agc-head">
            <button
              type="button"
              class="agc-actor-btn"
              onclick={() => store.openBotSettingsFrom(bot.id, 'all_agents')}
              title="Edit {bot.name} settings"
            >
              <BotAvatar
                shape={bot.shape}
                color={bot.color}
                size={28}
                animate={statusKind === 'working' ? 'think' : 'none'}
              />
              <div class="agc-actor-copy">
                <div class="agc-name">
                  <span>{bot.name}</span>
                  <span class="agc-edit-cue">
                    <Settings size={11} />
                    <span>Edit</span>
                  </span>
                </div>
                <div class="agc-role">
                  Specialist{#if badge}{' · '}{badge.label}{/if}
                </div>
                {#if bot.code_dir}
                  <div class="agc-code-hint" title={bot.code_dir}>
                    {shortenCodeDir(bot.code_dir)}
                  </div>
                {/if}
              </div>
            </button>

            {#if statusKind === 'working'}
              <span class="ahc-badge work">
                <TypingDots size={3.5} color="#f59e0b" />
                <span>Working</span>
              </span>
            {:else if statusKind === 'needs_input'}
              <span class="ahc-badge warn">
                <AlertTriangle size={12} />
                <span>Needs input</span>
              </span>
            {:else if statusKind === 'failed'}
              <span class="ahc-badge err">
                <AlertTriangle size={12} />
                <span>Failed</span>
              </span>
            {:else if statusKind === 'done'}
              <span class="ahc-badge done">
                <CheckCircle2 size={12} />
                <span>Done</span>
              </span>
            {:else}
              <span class="ahc-badge idle">
                <Circle size={10} />
                <span>Ready</span>
              </span>
            {/if}
          </div>

          <div class="agc-tasks">
            {#each botTasks as task (task.id)}
              {@const expanded = !!expandedTaskIds[task.id]}
              <div class="agc-task-item" class:expanded>
                <button
                  type="button"
                  class="agc-task-btn"
                  onclick={() => toggleTaskExpand(task.id)}
                >
                  <div class="agc-task-top">
                    <span class="agc-task-state">
                      {#if task.status === 'in_progress'}
                        <TypingDots size={3.5} color="#f59e0b" />
                      {:else if task.status === 'needs_input'}
                        <AlertTriangle size={12} color="#f59e0b" />
                      {:else if task.status === 'failed'}
                        <AlertTriangle size={12} color="#ef4444" />
                      {:else if task.status === 'done'}
                        <CheckCircle2 size={12} color="#22c55e" />
                      {:else}
                        <Circle size={11} color="var(--text-muted)" />
                      {/if}
                    </span>
                    <span class="agc-task-title">{stripAcpActivityMarkers(task.title)}</span>
                    {#if task.thread_slug}
                      <span class="card-thread-chip">#{task.thread_slug}</span>
                    {/if}
                  </div>
                  <div class="agc-task-summary">{stripAcpActivityMarkers(task.summary)}</div>
                </button>

                {#if expanded}
                  <div class="agc-task-detail">
                    <p>{stripAcpActivityMarkers(task.detail)}</p>
                    {#if task.thread_id}
                      <div class="agc-task-links">
                        <button
                          type="button"
                          class="td-link"
                          onclick={() => store.selectThread(task.thread_id)}
                        >
                          <span>Open #{task.thread_slug}</span>
                          <ArrowRight size={11} />
                        </button>
                      </div>
                    {/if}
                  </div>
                {/if}
              </div>
            {/each}

            {#if botTasks.length === 0}
              <div class="tp-empty">No recent tasks in this filter.</div>
            {/if}
          </div>

          <div class="agc-jobs-bar">
            <div class="agc-jobs-pills">
              {#if trigSummary.activeCount > 0}
                {#if trigSummary.loops > 0}
                  <span class="job-pill is-loop" title="Active recurring loops">
                    <Repeat size={10.5} />
                    <span>{trigSummary.loops} {trigSummary.loops === 1 ? 'Loop' : 'Loops'}</span>
                  </span>
                {/if}
                {#if trigSummary.webhooks > 0}
                  <span class="job-pill is-webhook" title="Active inbound webhooks">
                    <Webhook size={10.5} />
                    <span>{trigSummary.webhooks} {trigSummary.webhooks === 1 ? 'Webhook' : 'Webhooks'}</span>
                  </span>
                {/if}
                {#if trigSummary.queries > 0}
                  <span class="job-pill is-query" title="Active live queries">
                    <Database size={10.5} />
                    <span>{trigSummary.queries} {trigSummary.queries === 1 ? 'Query' : 'Queries'}</span>
                  </span>
                {/if}
              {:else}
                <span class="agc-jobs-muted">
                  {trigSummary.total > 0 ? `${trigSummary.total} paused` : 'No active jobs'}
                </span>
              {/if}
            </div>
            <div class="agc-jobs-actions">
              <button
                type="button"
                class="configure-jobs-btn"
                onclick={() => store.openBotSettingsFrom(bot.id, 'all_agents', 'code')}
                title="Open persistent bot code workspace"
              >
                <FileCode2 size={11} />
                <span>Code</span>
              </button>
              <button
                type="button"
                class="configure-jobs-btn"
                onclick={() => store.openBotSettingsFrom(bot.id, 'all_agents', 'triggers')}
              >
                <Repeat size={11} />
                <span>Configure Jobs</span>
              </button>
            </div>
          </div>
        </div>
      {/each}
    </div>
    {/if}
  </div>
</section>

<style>
  .all-agents-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  .aa-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px 8px;
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .aa-hdr-left,
  .aa-hdr-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .hash-badge {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .hdr-title {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .hdr-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .aa-empty-state {
    max-width: 440px;
    margin: 56px auto 0;
    padding: 32px 24px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
    color: var(--text-secondary);
  }

  .aa-empty-state h3 {
    margin: 4px 0 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .aa-empty-state p {
    margin: 0 0 8px;
    font-size: 13px;
    line-height: 1.48;
  }

  .global-filter-bar {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 22px 12px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .ap-filter-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .ap-filter-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .ap-filter-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .new-agent-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 13px;
    font-weight: 600;
    transition: filter 0.14s ease;
  }

  .new-agent-btn:hover {
    filter: brightness(1.08);
  }

  .aa-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 24px 36px;
  }

  .global-agents-grid {
    max-width: 1060px;
    margin: 0 auto;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));
    gap: 14px;
  }

  .global-agents-grid.single {
    max-width: 780px;
    grid-template-columns: 1fr;
  }

  .agent-global-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 18px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    transition: border-color 0.14s ease;
  }

  .agent-global-card:hover {
    border-color: var(--border-medium);
  }

  .agc-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }

  .agc-actor-btn {
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    min-width: 0;
    flex: 1;
    padding: 3px 4px;
    border-radius: 12px;
    transition: background 0.12s ease;
  }

  .agc-actor-btn:hover {
    background: var(--bg-surface-hover);
  }

  .agc-actor-btn:hover .agc-edit-cue {
    opacity: 1;
  }

  .agc-actor-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .agc-name {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .agc-edit-cue {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-color);
    opacity: 0.72;
  }

  .agc-role {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ahc-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .ahc-badge.work,
  .ahc-badge.warn {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
  }

  .ahc-badge.err {
    color: #ef4444;
    background: rgba(239, 68, 68, 0.14);
    border: 1px solid rgba(239, 68, 68, 0.3);
  }

  .ahc-badge.done {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.13);
    border: 1px solid rgba(34, 197, 94, 0.28);
  }

  .ahc-badge.idle {
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .agc-tasks {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .agc-task-item {
    border-radius: 14px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    transition: border-color 0.12s ease;
  }

  .agc-task-item:hover {
    border-color: var(--border-medium);
  }

  .agc-task-btn {
    width: 100%;
    text-align: left;
    padding: 9px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .agc-task-top {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .agc-task-state {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .agc-task-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-thread-chip {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    padding: 2px 8px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .agc-task-summary {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.42;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .agc-task-detail {
    padding: 9px 12px 11px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .agc-task-detail p {
    margin: 0;
    line-height: 1.48;
  }

  .agc-task-links {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .td-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .tp-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 6px 2px;
  }

  .agc-jobs-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 9px;
    margin-top: auto;
    border-top: 1px solid var(--border-subtle);
  }

  .agc-jobs-pills {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    min-width: 0;
  }

  .job-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 19px;
    padding: 0 6px;
    border-radius: 5px;
    font-size: 10.5px;
    font-weight: 550;
  }

  .job-pill.is-loop {
    background: rgba(94, 106, 210, 0.14);
    color: #a5aeff;
  }

  .job-pill.is-webhook {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .job-pill.is-query {
    background: rgba(245, 158, 11, 0.14);
    color: #fbbf24;
  }

  .agc-jobs-muted {
    font-size: 11px;
    color: var(--text-muted);
  }

  .agc-code-hint {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-top: 1px;
  }

  .agc-jobs-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .configure-jobs-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
  }

  .configure-jobs-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  :global(:root[data-theme="light"]) .hash-badge,
  :global(:root[data-theme="light"]) .ap-filter-pill {
    background: rgba(244, 244, 245, 0.92);
    border-color: rgba(0, 0, 0, 0.09);
  }

  :global(:root[data-theme="light"]) .ap-filter-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }
</style>
