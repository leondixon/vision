<script lang="ts">
  import { Search, Plus, Users, Keyboard, Store, Hash, Sparkles, Terminal } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { SearchMessageHit, SearchThreadMessageHit, Thread } from '../types';

  let query = $state('');
  let selectedIdx = $state(0);
  let msgHits = $state<SearchMessageHit[]>([]);
  let threadHits = $state<Thread[]>([]);
  let threadMsgHits = $state<SearchThreadMessageHit[]>([]);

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
        b.last_message_preview.toLowerCase().includes(q)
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

  $effect(() => {
    const q = query.trim();
    selectedIdx = 0;
    if (!q) {
      msgHits = [];
      threadHits = [];
      threadMsgHits = [];
      return;
    }
    const timer = setTimeout(async () => {
      try {
        const res = await api.search(q);
        msgHits = res.messages ?? [];
        threadHits = res.threads ?? [];
        threadMsgHits = res.thread_messages ?? [];
      } catch {
        msgHits = [];
        threadHits = [];
        threadMsgHits = [];
      }
    }, 140);
    return () => clearTimeout(timer);
  });

  function handleKeydown(e: KeyboardEvent) {
    const total = filteredThreads.length + filteredBots.length + filteredActions.length;
    if (e.key === 'Escape') {
      store.searchOpen = false;
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (total > 0) selectedIdx = (selectedIdx + 1) % total;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (total > 0) selectedIdx = (selectedIdx - 1 + total) % total;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (selectedIdx < filteredThreads.length) {
        const t = filteredThreads[selectedIdx];
        if (t) {
          store.searchOpen = false;
          store.selectThread(t.id);
        }
      } else if (selectedIdx < filteredThreads.length + filteredBots.length) {
        const b = filteredBots[selectedIdx - filteredThreads.length];
        if (b) {
          store.searchOpen = false;
          store.selectBot(b.id);
        }
      } else {
        const act = filteredActions[selectedIdx - filteredThreads.length - filteredBots.length];
        act?.run();
      }
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.searchOpen = false)}>
  <div class="palette" onclick={(e) => e.stopPropagation()} onkeydown={handleKeydown}>
    <div class="search-top">
      <Search size={18} class="s-ico" />
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="search-input selectable"
        autofocus
        placeholder="Search Threads, Bots, messages..."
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
              store.selectThread(thread.id);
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
          {@const idx = filteredThreads.length + i}
          <button
            class="row"
            class:active={selectedIdx === idx}
            onmouseenter={() => (selectedIdx = idx)}
            onclick={() => {
              store.searchOpen = false;
              store.selectBot(bot.id);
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
        {#each threadMsgHits as hit (hit.message_id)}
          <button
            class="row"
            onclick={() => {
              store.searchOpen = false;
              store.selectThread(hit.thread_id);
            }}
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
        {#each msgHits as hit (hit.message_id)}
          <button
            class="row"
            onclick={() => {
              store.searchOpen = false;
              store.selectBot(hit.bot_id);
            }}
          >
            <BotAvatar shape={hit.bot_shape} color={hit.bot_color} size={28} />
            <div class="row-col">
              <span class="row-title">{hit.bot_name}</span>
              <span class="row-sub">{hit.snippet}</span>
            </div>
          </button>
        {/each}
      {/if}

      {#if filteredActions.length > 0}
        <div class="group-lbl">Actions</div>
        {#each filteredActions as act, i (act.id)}
          {@const idx = filteredThreads.length + filteredBots.length + i}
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
    background: #1f1f1f;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 20px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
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
  }

  .search-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-size: 18px;
    color: #f3f3f3;
  }

  .search-input::placeholder {
    color: #6e6e73;
  }

  .palette-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 0 10px 14px;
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
    background: #2e2e30;
  }

  .row-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .row-title {
    font-size: 14.5px;
    font-weight: 500;
    color: #f2f2f2;
    flex: 1;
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
    background: #28282b;
    color: #d4d4d8;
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
    background: rgba(77, 155, 255, 0.14);
    color: #7cc0ff;
  }

  .title-dim {
    color: var(--text-secondary);
    font-weight: 400;
    margin-left: 5px;
  }
</style>
