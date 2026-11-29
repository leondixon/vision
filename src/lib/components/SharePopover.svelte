<script lang="ts">
  import { Lock, X, Trash2 } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { Bot } from '../types';

  interface Props {
    bot: Bot;
    onclose: () => void;
  }

  let { bot, onclose }: Props = $props();
  let inviteInput = $state('');
  let inviteRole = $state<'member' | 'manager'>('member');
  let showPromo = $state(true);
  let adding = $state(false);

  async function handleAddMember() {
    const raw = inviteInput.trim();
    if (!raw || adding) return;
    adding = true;
    try {
      const isEmail = raw.includes('@');
      const name = isEmail ? raw.split('@')[0] : raw;
      const email = isEmail ? raw : '';
      await store.addBotMember(bot.id, name, email, inviteRole);
      inviteInput = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to add member');
    } finally {
      adding = false;
    }
  }

  function initialsFor(name: string): string {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    if (parts.length === 0) return '?';
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="share-pop" onclick={(e) => e.stopPropagation()}>
  <div class="pop-title">Share this Bot</div>

  {#if showPromo}
    <div class="promo-card">
      <button class="promo-x" onclick={() => (showPromo = false)} aria-label="Dismiss">
        <X size={14} />
      </button>
      <div class="promo-avatars">
        <span class="u-circle">{store.settings.user_initials}</span>
        <span class="b-overlap">
          <BotAvatar shape={bot.shape} color={bot.color} size={32} />
        </span>
      </div>
      <div class="promo-heading">Bring your team in</div>
      <div class="promo-sub">
        Team Bots work alongside your team. Invite teammates to use it, or Managers to help run it
      </div>
    </div>
  {/if}

  <div class="invite-bar">
    <input
      class="share-input selectable"
      placeholder="Name or email"
      bind:value={inviteInput}
      onkeydown={(e) => {
        if (e.key === 'Enter') handleAddMember();
      }}
    />
    <select class="role-select" bind:value={inviteRole} aria-label="Role">
      <option value="member">Member</option>
      <option value="manager">Manager</option>
    </select>
    <button
      class="add-member-btn"
      disabled={!inviteInput.trim() || adding}
      onclick={handleAddMember}
    >
      Add
    </button>
  </div>

  <div class="access-lbl">Who has access</div>
  <button
    class="access-row"
    onclick={async () => {
      await store.updateBot(bot.id, { is_private: !bot.is_private });
      onclose();
    }}
  >
    <span class="acc-ico"><Lock size={14} /></span>
    <span>{bot.is_private ? 'Only you ▾' : 'Workspace team ▾'}</span>
  </button>

  <div class="members-list">
    <div class="member-row">
      <div class="m-left">
        <span class="u-sm">{store.settings.user_initials}</span>
        <span>{store.settings.user_name} <span class="muted">(you)</span></span>
      </div>
      <span class="muted">Owner</span>
    </div>

    {#each store.botMembers as member (member.id)}
      <div class="member-row">
        <div class="m-left">
          <span class="u-sm">{initialsFor(member.name)}</span>
          <div class="m-info">
            <span class="m-name">{member.name}</span>
            {#if member.email}
              <span class="m-email">{member.email}</span>
            {/if}
          </div>
        </div>
        <div class="m-right">
          <span class="role-badge" class:manager={member.role === 'manager'}>
            {member.role === 'manager' ? 'Manager' : 'Member'}
          </span>
          <button
            class="remove-btn"
            title="Remove member"
            aria-label="Remove {member.name}"
            onclick={() => store.removeBotMember(bot.id, member.id)}
          >
            <Trash2 size={13} />
          </button>
        </div>
      </div>
    {/each}
  </div>
</div>

<style>
  .share-pop {
    position: absolute;
    top: 44px;
    right: 0;
    width: 356px;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 16px;
    padding: 16px;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.6);
    z-index: 120;
    animation: fade-in 0.12s ease-out;
  }

  .pop-title {
    font-size: 14.5px;
    font-weight: 600;
    color: #f3f3f3;
    margin-bottom: 12px;
  }

  .promo-card {
    background: #252527;
    border-radius: 12px;
    padding: 18px 16px;
    text-align: center;
    position: relative;
    margin-bottom: 12px;
  }

  .promo-x {
    position: absolute;
    top: 10px;
    right: 10px;
    color: var(--text-secondary);
    padding: 3px;
  }

  .promo-avatars {
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 10px;
  }

  .u-circle {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: #353538;
    color: #e4e4e7;
    font-size: 12px;
    font-weight: 500;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .b-overlap {
    margin-left: -8px;
  }

  .promo-heading {
    font-size: 14px;
    font-weight: 600;
    color: #f5f5f5;
    margin-bottom: 5px;
  }

  .promo-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .invite-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 14px;
  }

  .share-input {
    flex: 1;
    min-width: 0;
    height: 36px;
    background: #171718;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 10px;
    padding: 0 10px;
    font-size: 13px;
    color: var(--text-primary);
    outline: none;
  }

  .role-select {
    height: 36px;
    background: #171718;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 10px;
    padding: 0 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    outline: none;
    cursor: pointer;
  }

  .add-member-btn {
    height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    background: #1884fc;
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    transition: opacity 0.12s ease;
  }

  .add-member-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .members-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 180px;
    overflow-y: auto;
  }

  .m-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .m-name {
    font-size: 13px;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .m-email {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .m-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .role-badge {
    font-size: 11px;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .role-badge.manager {
    background: rgba(24, 132, 252, 0.16);
    color: #7cc0ff;
  }

  .remove-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .remove-btn:hover {
    background: rgba(240, 77, 88, 0.14);
    color: #f04d58;
  }

  .access-lbl {
    font-size: 12px;
    color: var(--text-secondary);
    margin-bottom: 8px;
  }

  .access-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 6px;
    border-radius: 10px;
    font-size: 13.5px;
    color: #f0f0f0;
    text-align: left;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    margin-bottom: 8px;
  }

  .access-row:hover {
    background: rgba(255, 255, 255, 0.05);
  }

  .acc-ico {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: #27272a;
    display: flex;
    align-items: center;
    justify-content: center;
    color: #c8c8ce;
  }

  .member-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 4px;
    font-size: 13.5px;
  }

  .m-left {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .u-sm {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: #27272a;
    color: #d4d4d8;
    font-size: 11px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .muted {
    color: var(--text-secondary);
    font-size: 12.5px;
  }
</style>
