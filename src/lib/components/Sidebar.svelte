<script lang="ts">
  import {
    Search,
    Plus,
    LayoutGrid,
    Building2,
    Pin,
    FolderPlus,
    Bell,
    AppWindow,
    Pencil,
    Copy,
    EyeOff,
    Trash2,
    Gauge,
    Users,
    Smartphone,
    LifeBuoy,
    Settings,
    UserPlus,
    LogOut,
    ChevronRight
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { Bot } from '../types';

  let plusMenuOpen = $state(false);
  let userMenuOpen = $state(false);
  let contextMenu = $state<{ bot: Bot; x: number; y: number } | null>(null);
  let renamingBotId = $state<string | null>(null);
  let renameValue = $state('');

  const pinnedBots = $derived(store.bots.filter((b) => b.pinned));
  const regularBots = $derived(store.bots.filter((b) => !b.pinned));

  function openContext(e: MouseEvent, bot: Bot) {
    e.preventDefault();
    plusMenuOpen = false;
    userMenuOpen = false;
    const x = Math.min(e.clientX, window.innerWidth - 230);
    const y = Math.min(e.clientY, window.innerHeight - 310);
    contextMenu = { bot, x, y };
  }

  function closeMenus() {
    plusMenuOpen = false;
    userMenuOpen = false;
    contextMenu = null;
  }

  function startRename(bot: Bot) {
    contextMenu = null;
    renamingBotId = bot.id;
    renameValue = bot.name;
  }

  async function commitRename(bot: Bot) {
    const trimmed = renameValue.trim();
    renamingBotId = null;
    if (trimmed && trimmed !== bot.name) {
      await store.updateBot(bot.id, { name: trimmed });
    }
  }

  async function moveToSection(bot: Bot) {
    contextMenu = null;
    const name = window.prompt('Section name (leave empty to clear):', bot.section || '');
    if (name === null) return;
    await store.updateBot(bot.id, { section: name.trim() || null });
  }
</script>

<svelte:window onclick={closeMenus} />

<aside class="sidebar">
  <!-- Top drag header with native macOS traffic light inset -->
  <div class="sidebar-header">
    <div class="header-actions">
      <button
        class="icon-circle"
        title="Search (⌘K)"
        onclick={(e) => {
          e.stopPropagation();
          closeMenus();
          store.searchOpen = true;
        }}
      >
        <Search size={16} strokeWidth={1.9} />
      </button>

      <div class="plus-wrap">
        <button
          class="icon-circle"
          title="New Bot (⌘N)"
          onclick={(e) => {
            e.stopPropagation();
            userMenuOpen = false;
            contextMenu = null;
            plusMenuOpen = !plusMenuOpen;
          }}
        >
          <Plus size={17} strokeWidth={1.9} />
        </button>

        {#if plusMenuOpen}
          <div class="dropdown-menu plus-dropdown" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === 'Escape' && closeMenus()}>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.createBotOpen = true;
              }}
            >
              <Plus size={15} />
              <span>Create a Bot</span>
            </button>
            <button
              class="menu-item"
              onclick={() => {
                plusMenuOpen = false;
                store.connectAppsOpen = true;
              }}
            >
              <Building2 size={15} />
              <span>Browse Team Bots</span>
            </button>
          </div>
        {/if}
      </div>
    </div>
  </div>

  <!-- Bot List -->
  <div class="bot-list">
    {#if pinnedBots.length > 0}
      <div class="section-label">Pinned</div>
      {#each pinnedBots as bot (bot.id)}
        {@render botRow(bot)}
      {/each}
    {/if}

    {#each regularBots as bot (bot.id)}
      {#if bot.section}
        <div class="section-label">{bot.section}</div>
      {/if}
      {@render botRow(bot)}
    {/each}
  </div>

  <!-- Bottom User & Apps Bar -->
  <div class="sidebar-footer">
    <div class="user-wrap">
      <button
        class="user-btn"
        onclick={(e) => {
          e.stopPropagation();
          plusMenuOpen = false;
          contextMenu = null;
          userMenuOpen = !userMenuOpen;
        }}
      >
        <span class="user-avatar">{store.settings.user_initials}</span>
        <span class="user-name">{store.settings.user_name}</span>
      </button>

      {#if userMenuOpen}
        <div class="dropdown-menu user-popover" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === 'Escape' && closeMenus()}>
          <button
            class="menu-item between"
            onclick={() => {
              userMenuOpen = false;
              store.settingsTab = 'usage';
              store.settingsOpen = true;
            }}
          >
            <span class="item-left"><Gauge size={15} /> Weekly usage</span>
            <span class="item-meta">{store.settings.weekly_usage_pct}% used</span>
          </button>
          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.showToast('Invite link copied to clipboard');
              store.copyText('https://clankers.local/invite', 'Invite link copied');
            }}
          >
            <Users size={15} />
            <span>Invite teammates</span>
          </button>

          <div class="menu-divider"></div>

          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.showToast('Desktop local edition — mobile companion coming soon');
            }}
          >
            <Smartphone size={15} />
            <span>Get Grok Bot for mobile</span>
          </button>
          <button
            class="menu-item between"
            onclick={() => {
              userMenuOpen = false;
              store.shortcutsOpen = true;
            }}
          >
            <span class="item-left"><LifeBuoy size={15} /> Support</span>
            <ChevronRight size={14} class="muted-ico" />
          </button>
          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.settingsTab = 'general';
              store.settingsOpen = true;
            }}
          >
            <Settings size={15} />
            <span>Settings</span>
          </button>

          <div class="menu-divider"></div>

          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.settingsTab = 'general';
              store.settingsOpen = true;
            }}
          >
            <UserPlus size={15} />
            <span>Add account</span>
          </button>
          <button
            class="menu-item"
            onclick={() => {
              userMenuOpen = false;
              store.showToast('Signed in locally as ' + store.settings.user_name);
            }}
          >
            <LogOut size={15} />
            <span>Log out</span>
          </button>
        </div>
      {/if}
    </div>

    <button
      class="icon-circle"
      title="Connect apps"
      onclick={(e) => {
        e.stopPropagation();
        closeMenus();
        store.connectAppsOpen = true;
      }}
    >
      <LayoutGrid size={16} strokeWidth={1.85} />
    </button>
  </div>
</aside>

<!-- Right-click Bot Context Menu -->
{#if contextMenu}
  {@const bot = contextMenu.bot}
  <div
    class="dropdown-menu ctx-menu"
    role="menu"
    tabindex="-1"
    style:left="{contextMenu.x}px"
    style:top="{contextMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === 'Escape' && closeMenus()}
  >
    <button
      class="menu-item"
      onclick={() => {
        contextMenu = null;
        store.updateBot(bot.id, { pinned: !bot.pinned });
      }}
    >
      <Pin size={15} />
      <span>{bot.pinned ? 'Unpin' : 'Pin'}</span>
    </button>
    <button class="menu-item" onclick={() => moveToSection(bot)}>
      <FolderPlus size={15} />
      <span>Move to new section</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        contextMenu = null;
        store.updateBot(bot.id, { unread_count: bot.unread_count > 0 ? 0 : 1 });
      }}
    >
      <Bell size={15} />
      <span>{bot.unread_count > 0 ? 'Mark as read' : 'Mark as unread'}</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        contextMenu = null;
        if (window.clankers?.openNewWindow) {
          window.clankers.openNewWindow(bot.id);
        } else {
          window.open(`?botId=${encodeURIComponent(bot.id)}`, '_blank');
        }
      }}
    >
      <AppWindow size={15} />
      <span>New window</span>
    </button>

    <div class="menu-divider"></div>

    <button class="menu-item" onclick={() => startRename(bot)}>
      <Pencil size={15} />
      <span>Rename Bot</span>
    </button>
    <button
      class="menu-item"
      onclick={() => {
        contextMenu = null;
        store.copyText(bot.id, 'Conversation ID copied');
      }}
    >
      <Copy size={15} />
      <span>Copy conversation ID</span>
    </button>

    <div class="menu-divider"></div>

    <button
      class="menu-item"
      onclick={() => {
        contextMenu = null;
        store.updateBot(bot.id, { hidden: true });
      }}
    >
      <EyeOff size={15} />
      <span>Hide from sidebar</span>
    </button>
    <button
      class="menu-item danger"
      onclick={() => {
        contextMenu = null;
        store.deleteTarget = bot;
      }}
    >
      <Trash2 size={15} />
      <span>Delete</span>
    </button>
  </div>
{/if}

{#snippet botRow(bot: Bot)}
  <div
    class="bot-row"
    class:selected={store.activeBot?.id === bot.id}
    role="button"
    tabindex="0"
    onclick={() => store.selectBot(bot.id)}
    oncontextmenu={(e) => openContext(e, bot)}
    onkeydown={(e) => e.key === 'Enter' && store.selectBot(bot.id)}
  >
    <div class="avatar-col">
      <BotAvatar
        shape={bot.shape}
        color={bot.color}
        size={38}
        pulsing={store.onboardingBotId === bot.id}
        expression={store.happyBotId === bot.id ? 'happy' : 'neutral'}
      />
    </div>

    <div class="bot-meta">
      {#if renamingBotId === bot.id}
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="rename-input"
          autofocus
          bind:value={renameValue}
          onclick={(e) => e.stopPropagation()}
          onblur={() => commitRename(bot)}
          onkeydown={(e) => {
            if (e.key === 'Enter') commitRename(bot);
            if (e.key === 'Escape') renamingBotId = null;
          }}
        />
      {:else}
        <div class="bot-name">{bot.name}</div>
      {/if}
      {#if bot.last_message_preview}
        <div class="bot-preview">{bot.last_message_preview}</div>
      {/if}
    </div>

    {#if bot.unread_count > 0 && store.activeBot?.id !== bot.id}
      <span class="unread-dot"></span>
    {/if}
  </div>
{/snippet}

<style>
  .sidebar {
    width: 279px;
    min-width: 279px;
    height: 100%;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-sidebar);
    display: flex;
    flex-direction: column;
    position: relative;
    z-index: 20;
  }

  .sidebar-header {
    height: 54px;
    padding: 0 12px 0 78px;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    -webkit-app-region: drag;
    flex-shrink: 0;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    -webkit-app-region: no-drag;
  }

  .icon-circle {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #1a1a1a;
    border: 1px solid rgba(255, 255, 255, 0.06);
    color: #d4d4d8;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .icon-circle:hover {
    background: #262626;
    color: #ffffff;
  }

  .plus-wrap,
  .user-wrap {
    position: relative;
  }

  .bot-list {
    flex: 1;
    overflow-y: auto;
    padding: 6px 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .section-label {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
    padding: 8px 10px 4px;
    letter-spacing: 0.01em;
  }

  .bot-row {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 9px 10px;
    border-radius: 12px;
    cursor: pointer;
    transition: background 0.12s ease;
    position: relative;
  }

  .bot-row:hover {
    background: rgba(255, 255, 255, 0.045);
  }

  .bot-row.selected {
    background: var(--bg-selected);
  }

  .avatar-col {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .bot-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .bot-name {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.3;
  }

  .bot-preview {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.35;
  }

  .rename-input {
    width: 100%;
    background: #141414;
    border: 1px solid rgba(255, 255, 255, 0.2);
    border-radius: 6px;
    padding: 2px 6px;
    font-size: 13.5px;
    color: #ffffff;
    outline: none;
  }

  .unread-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--unread-dot);
    flex-shrink: 0;
    margin-left: 4px;
  }

  .sidebar-footer {
    height: 58px;
    padding: 0 12px 6px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .user-btn {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 8px 4px 4px;
    border-radius: 999px;
    transition: background 0.12s ease;
  }

  .user-btn:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .user-avatar {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #d4d4d8;
    font-size: 12px;
    font-weight: 500;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .user-name {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .dropdown-menu {
    position: absolute;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.55);
    z-index: 100;
    animation: fade-in 0.12s ease-out;
  }

  .plus-dropdown {
    top: 44px;
    left: 0;
    width: 204px;
  }

  .user-popover {
    bottom: 48px;
    left: 0;
    width: 234px;
  }

  .ctx-menu {
    position: fixed;
    width: 214px;
    z-index: 200;
  }

  .menu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 9px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
    transition: background 0.1s ease;
  }

  .menu-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .menu-item.between {
    justify-content: space-between;
  }

  .item-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .item-meta {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .menu-item.danger {
    color: #f04d58;
  }

  .menu-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .menu-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 5px 4px;
  }
</style>
