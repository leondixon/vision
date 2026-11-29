<script lang="ts">
  import {
    Search,
    Plus,
    Users,
    Keyboard,
    Store,
    Hash,
    Sparkles,
    Terminal,
    Settings
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { SearchMessageHit, SearchThreadMessageHit, Thread } from '../types';

  type SettingsTabId =
    | 'general'
    | 'bots'
    | 'models'
    | 'computer'
    | 'permissions'
    | 'vault'
    | 'usage'
    | 'updates';

  interface SettingsMatch {
    id: SettingsTabId;
    title: string;
    sub: string;
    keywords: string;
  }

  const settingsTabs: SettingsMatch[] = [
    {
      id: 'general',
      title: 'Settings: General',
      sub: 'Theme, accent color, profile, and composer shortcuts',
      keywords: 'settings general appearance light dark theme profile accent language'
    },
    {
      id: 'bots',
      title: 'Settings: Bots',
      sub: 'Manage active and hidden Bots',
      keywords: 'settings bots hidden restore manage'
    },
    {
      id: 'models',
      title: 'Settings: Models',
      sub: 'Configure AI providers, API keys, Claude Code & Antigravity',
      keywords: 'settings models provider api key anthropic openai xai grok ollama claude antigravity'
    },
    {
      id: 'computer',
      title: 'Settings: Computer',
      sub: 'Sandbox execution mode and local workspace settings',
      keywords: 'settings computer sandbox shell execution'
    },
    {
      id: 'permissions',
      title: 'Settings: Permissions',
      sub: 'macOS apps, texts, and tool permissions',
      keywords: 'settings permissions macos privacy messages access'
    },
    {
      id: 'vault',
      title: 'Settings: Vault',
      sub: 'Saved credentials and secrets for Bots',
      keywords: 'settings vault passwords credentials secrets keys'
    },
    {
      id: 'usage',
      title: 'Settings: Usage',
      sub: 'Weekly usage metrics and message counts',
      keywords: 'settings usage stats quota messages'
    },
    {
      id: 'updates',
      title: 'Settings: Updates',
      sub: 'App version and updates',
      keywords: 'settings updates version changelog'
    }
  ];

  let query = $state('');
  let selectedIdx = $state(0);
  let msgHits = $state<SearchMessageHit[]>([]);
  let threadHits = $state<Thread[]>([]);
  let threadMsgHits = $state<SearchThreadMessageHit[]>([]);
  let searching = $state(false);
  let searchSeq = 0;

  const filteredThreads = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return store.threads.slice(0, 5);
    const local = store.threads.filter(
      (t) =>
        t.slug.toLowerCase().includes(q) ||
        t.title.toLowerCase().includes(q) ||
        t.topic.toLowerCase().includes(q) ||
        t.last_message_preview.toLowerCase().includes(q)
    );
    const seen = new Set(local.map((t) => t.id));
    for (const remote of threadHits) {
      if (!seen.has(remote.id)) {
        local.push(remote);
        seen.add(remote.id);
      }
    }
    return local;
  });

  const filteredBots = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return store.bots;
    return store.bots.filter(
      (b) =>
        b.name.toLowerCase().includes(q) ||
        b.description.toLowerCase().includes(q) ||
        b.last_message_preview.toLowerCase().includes(q)
    );
  });

  const filteredSettings = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [] as SettingsMatch[];
    return settingsTabs.filter(
      (s) =>
        s.title.toLowerCase().includes(q) ||
        s.sub.toLowerCase().includes(q) ||
        s.keywords.includes(q)
    );
  });

  const actions = [
    {
      id: 'new-thread',
      title: 'New group chat',
      sub: 'Start a multi-bot collaboration Thread',
      icon: 'hash',
      run: () => {
        store.searchOpen = false;
        store.createThreadOpen = true;
      }
    },
    {
      id: 'new-bot',
      title: 'New Bot',
      sub: '',
      icon: 'plus',
      run: () => {
        store.searchOpen = false;
        store.createBotOpen = true;
      }
    },
    {
      id: 'team-bots',
      title: 'Team Bots',
      sub: 'Browse pre-built Bot templates',
      icon: 'users',
      run: () => {
        store.searchOpen = false;
        store.teamBotsOpen = true;
      }
    },
    {
      id: 'teach-task',
      title: 'Teach a task',
      sub: 'Teach the active Bot a repeatable skill or routine',
      icon: 'sparkles',
      run: () => {
        if (!store.activeBot) {
          store.showToast('Create or select a Bot first');
          return;
        }
        store.searchOpen = false;
        store.teachTaskOpen = true;
      }
    },
    {
      id: 'bot-computer',
      title: "Bot's computer",
      sub: 'Inspect workspace files, run commands & review approvals',
      icon: 'terminal',
      run: () => {
        if (!store.activeBot) {
          store.showToast('Create or select a Bot first');
          return;
        }
        store.searchOpen = false;
        store.computerModalOpen = true;
      }
    },
    {
      id: 'shortcuts',
      title: 'Keyboard shortcuts',
      sub: 'Help',
      icon: 'keyboard',
      run: () => {
        store.searchOpen = false;
        store.shortcutsOpen = true;
      }
    },
    {
      id: 'connect-apps',
      title: 'Connect apps & integrations',
      sub: 'Claude Code, Antigravity, apps and skills',
      icon: 'store',
      run: () => {
        store.searchOpen = false;
        store.connectAppsOpen = true;
      }
    }
  ];

  const filteredActions = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return actions;
    return actions.filter(
      (a) => a.title.toLowerCase().includes(q) || a.sub.toLowerCase().includes(q)
    );
  });

  const botsOffset = $derived(filteredThreads.length);
  const threadMsgsOffset = $derived(botsOffset + filteredBots.length);
  const msgsOffset = $derived(threadMsgsOffset + threadMsgHits.length);
  const settingsOffset = $derived(msgsOffset + msgHits.length);
  const actionsOffset = $derived(settingsOffset + filteredSettings.length);
  const totalItems = $derived(actionsOffset + filteredActions.length);

  function openSettingsTab(tab: SettingsTabId) {
    store.searchOpen = false;
    store.settingsTab = tab;
    store.settingsOpen = true;
  }

  function jumpToThreadHit(hit: SearchThreadMessageHit) {
    store.searchOpen = false;
    void store.jumpToMessage('thread', hit.thread_id, hit.message_id);
  }

  function jumpToBotHit(hit: SearchMessageHit) {
    store.searchOpen = false;
    void store.jumpToMessage('bot', hit.bot_id, hit.message_id);
  }

  function runSelected(idx: number) {
    if (idx < 0 || idx >= totalItems) return;
    if (idx < botsOffset) {
      const t = filteredThreads[idx];
      if (t) {
        store.searchOpen = false;
        void store.selectThread(t.id);
      }
    } else if (idx < threadMsgsOffset) {
      const b = filteredBots[idx - botsOffset];
      if (b) {
        store.searchOpen = false;
        void store.selectBot(b.id);
      }
    } else if (idx < msgsOffset) {
      const hit = threadMsgHits[idx - threadMsgsOffset];
      if (hit) jumpToThreadHit(hit);
    } else if (idx < settingsOffset) {
      const hit = msgHits[idx - msgsOffset];
      if (hit) jumpToBotHit(hit);
    } else if (idx < actionsOffset) {
      const s = filteredSettings[idx - settingsOffset];
      if (s) openSettingsTab(s.id);
    } else {
      const act = filteredActions[idx - actionsOffset];
      act?.run();
    }
  }

  $effect(() => {
    if (totalItems === 0) {
      selectedIdx = 0;
    } else if (selectedIdx >= totalItems) {
      selectedIdx = totalItems - 1;
    }
  });

  $effect(() => {
    const q = query.trim();
    selectedIdx = 0;
    const seq = ++searchSeq;
    if (!q) {
      msgHits = [];
      threadHits = [];
      threadMsgHits = [];
      searching = false;
      return;
    }
    searching = true;
    const timer = setTimeout(async () => {
      try {
        const res = await api.search(q);
        if (seq !== searchSeq) return;
        msgHits = res.messages ?? [];
        threadHits = res.threads ?? [];
        threadMsgHits = res.thread_messages ?? [];
      } catch {
        if (seq !== searchSeq) return;
        msgHits = [];
        threadHits = [];
        threadMsgHits = [];
      } finally {
        if (seq === searchSeq) {
          searching = false;
        }
      }
    }, 140);
    return () => clearTimeout(timer);
  });

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      store.searchOpen = false;
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (totalItems > 0) selectedIdx = (selectedIdx + 1) % totalItems;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (totalItems > 0) selectedIdx = (selectedIdx - 1 + totalItems) % totalItems;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      runSelected(selectedIdx);
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.searchOpen = false)}>
  <div
    class="palette"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <div class="search-top">
      <Search size={18} class="s-ico" />
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="search-input selectable"
        autofocus
        placeholder="Search Threads, Bots, messages, settings..."
        bind:value={query}
      />
    </div>

    <div class="palette-scroll">
      {#if filteredThreads.length > 0}
        <div class="group-lbl">Threads</div>
        {#each filteredThreads as thread, i (thread.id)}
          <button
            class="row"
            class:active={selectedIdx === i}
            onmouseenter={() => (selectedIdx = i)}
            onclick={() => {
              store.searchOpen = false;
              void store.selectThread(thread.id);
            }}
          >
            <span class="act-circle hash-ico"><Hash size={15} /></span>
            <div class="row-col">
              <span class="row-title">#{thread.slug} <span class="title-dim">{thread.title}</span></span>
              {#if thread.last_message_preview || thread.topic}
                <span class="row-sub">{thread.last_message_preview || thread.topic}</span>
              {/if}
            </div>
            {#if thread.unread_count > 0}
              <span class="unread-dot"></span>
            {/if}
          </button>
        {/each}
      {/if}

      {#if filteredBots.length > 0}
        <div class="group-lbl">Bots</div>
        {#each filteredBots as bot, i (bot.id)}
          {@const idx = botsOffset + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={() => {
              store.searchOpen = false;
              void store.selectBot(bot.id);
            }}
          >
            <BotAvatar shape={bot.shape} color={bot.color} size={32} />
            <span class="row-title">{bot.name}</span>
            {#if bot.unread_count > 0}
              <span class="unread-dot"></span>
            {/if}
          </button>
        {/each}
      {/if}

      {#if threadMsgHits.length > 0}
        <div class="group-lbl">Thread Messages</div>
        {#each threadMsgHits as hit, i (hit.message_id)}
          {@const idx = threadMsgsOffset + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={() => jumpToThreadHit(hit)}
          >
            <span class="act-circle hash-ico"><Hash size={14} /></span>
            <div class="row-col">
              <span class="row-title">#{hit.thread_slug} · {hit.sender_name}</span>
              <span class="row-sub">{hit.snippet}</span>
            </div>
          </button>
        {/each}
      {/if}

      {#if msgHits.length > 0}
        <div class="group-lbl">Messages</div>
        {#each msgHits as hit, i (hit.message_id)}
          {@const idx = msgsOffset + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={() => jumpToBotHit(hit)}
          >
            <BotAvatar shape={hit.bot_shape} color={hit.bot_color} size={28} />
            <div class="row-col">
              <span class="row-title">{hit.bot_name}</span>
              <span class="row-sub">{hit.snippet}</span>
            </div>
          </button>
        {/each}
      {/if}

      {#if filteredSettings.length > 0}
        <div class="group-lbl">Settings</div>
        {#each filteredSettings as item, i (item.id)}
          {@const idx = settingsOffset + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={() => openSettingsTab(item.id)}
          >
            <span class="act-circle"><Settings size={15} /></span>
            <div class="row-col">
              <span class="row-title">{item.title}</span>
              <span class="row-sub">{item.sub}</span>
            </div>
          </button>
        {/each}
      {/if}

      {#if filteredActions.length > 0}
        <div class="group-lbl">Actions</div>
        {#each filteredActions as act, i (act.id)}
          {@const idx = actionsOffset + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={act.run}
          >
            <span class="act-circle">
              {#if act.icon === 'hash'}
                <Hash size={15} />
              {:else if act.icon === 'plus'}
                <Plus size={16} />
              {:else if act.icon === 'users'}
                <Users size={15} />
              {:else if act.icon === 'sparkles'}
                <Sparkles size={15} />
              {:else if act.icon === 'terminal'}
                <Terminal size={15} />
              {:else if act.icon === 'keyboard'}
                <Keyboard size={15} />
              {:else}
                <Store size={15} />
              {/if}
            </span>
            <div class="row-col">
              <span class="row-title">{act.title}</span>
              {#if act.sub}
                <span class="row-sub">{act.sub}</span>
              {/if}
            </div>
          </button>
        {/each}
      {/if}

      {#if totalItems === 0 && query.trim()}
        <div class="empty-state">
          {searching ? 'Searching...' : `No results for “${query.trim()}”`}
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.56);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 24px;
    z-index: 300;
    animation: fade-in 0.1s ease-out;
  }

  .palette {
    width: 612px;
    max-width: calc(100vw - 40px);
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 20px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .search-top {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 18px 20px 14px;
    color: var(--text-secondary);
    border-bottom: 1px solid var(--border-subtle);
  }

  .search-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-size: 18px;
    color: var(--text-strong);
  }

  .search-input::placeholder {
    color: var(--text-muted);
  }

  .palette-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 4px 10px 14px;
  }

  .group-lbl {
    font-size: 12px;
    color: var(--text-secondary);
    padding: 12px 12px 6px;
  }

  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 12px;
    text-align: left;
    transition: background 0.08s ease;
  }

  .row.active,
  .row:hover {
    background: var(--bg-surface-hover);
  }

  .row-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .row-title {
    font-size: 14.5px;
    font-weight: 500;
    color: var(--text-strong);
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-sub {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .act-circle {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .unread-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--unread-dot);
    margin-left: auto;
  }

  .hash-ico {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--accent-color);
  }

  .title-dim {
    color: var(--text-secondary);
    font-weight: 400;
    margin-left: 5px;
  }

  .empty-state {
    padding: 36px 20px;
    text-align: center;
    font-size: 13.5px;
    color: var(--text-muted);
  }
</style>
