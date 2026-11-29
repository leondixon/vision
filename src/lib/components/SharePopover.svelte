<script lang="ts">
  import { Lock, Users, X, Trash2 } from 'lucide-svelte';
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
  let validationError = $state<string | null>(null);
  let togglingAccess = $state(false);
  let updatingMemberId = $state<string | null>(null);
  let removingMemberId = $state<string | null>(null);

  const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

  function parseInvite(rawInput: string): { name: string; email: string } | null {
    const raw = rawInput.trim();
    if (!raw) return null;
    if (raw.includes('@')) {
      if (!EMAIL_RE.test(raw)) return null;
      const localPart = raw.split('@')[0]?.trim() || '';
      if (!localPart) return null;
      return { name: localPart, email: raw };
    }
    return { name: raw, email: '' };
  }

  const parsedInvite = $derived(parseInvite(inviteInput));

  async function handleAddMember() {
    if (adding) return;
    const parsed = parseInvite(inviteInput);
    if (!parsed) {
      validationError = inviteInput.trim().includes('@')
        ? 'Enter a valid email address (e.g. alex@company.com)'
        : 'Enter a valid name or email address';
      return;
    }

    validationError = null;
    adding = true;
    try {
      await store.addBotMember(bot.id, parsed.name, parsed.email, inviteRole);
      inviteInput = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to add member');
    } finally {
      adding = false;
    }
  }

  async function handleToggleAccess() {
    if (togglingAccess) return;
    togglingAccess = true;
    try {
      await store.updateBot(bot.id, { is_private: !bot.is_private });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update access');
    } finally {
      togglingAccess = false;
    }
  }

  async function handleRoleChange(memberId: string, nextRole: string) {
    if (updatingMemberId === memberId) return;
    updatingMemberId = memberId;
    try {
      await store.updateBotMemberRole(bot.id, memberId, nextRole);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update member role');
    } finally {
      updatingMemberId = null;
    }
  }

  async function handleRemoveMember(memberId: string) {
    if (removingMemberId === memberId) return;
    removingMemberId = memberId;
    try {
      await store.removeBotMember(bot.id, memberId);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to remove member');
    } finally {
      removingMemberId = null;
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
  <div class="pop-head">
    <div class="pop-title">Share this Bot</div>
    <button class="pop-close" onclick={onclose} aria-label="Close">
      <X size={14} />
    </button>
  </div>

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
      oninput={() => {
        if (validationError) validationError = null;
      }}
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
      disabled={!parsedInvite || adding}
      onclick={handleAddMember}
    >
      {adding ? '...' : 'Add'}
    </button>
  </div>

  {#if validationError}
    <div class="validation-err" role="alert">{validationError}</div>
  {/if}

  <div class="access-lbl">Who has access</div>
  <button
    class="access-row"
    disabled={togglingAccess}
    onclick={handleToggleAccess}
  >
    <span class="acc-ico">
      {#if bot.is_private}
        <Lock size={14} />
      {:else}
        <Users size={14} />
      {/if}
    </span>
    <span>{bot.is_private ? 'Only you ▾' : 'Workspace team ▾'}</span>
  </button>

  <div class="members-list">
    <div class="member-row">
      <div class="m-left">
        <span class="u-sm">{store.settings.user_initials}</span>
        <span class="m-name">{store.settings.user_name} <span class="muted">(you)</span></span>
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
          <select
            class="member-role-select"
            value={member.role === 'manager' ? 'manager' : 'member'}
            disabled={updatingMemberId === member.id || removingMemberId === member.id}
            aria-label="Role for {member.name}"
            onchange={(e) => handleRoleChange(member.id, e.currentTarget.value)}
          >
            <option value="member">Member</option>
            <option value="manager">Manager</option>
          </select>
          <button
            class="remove-btn"
            title="Remove member"
            aria-label="Remove {member.name}"
            disabled={removingMemberId === member.id}
            onclick={() => handleRemoveMember(member.id)}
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
    width: 364px;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    padding: 16px;
    box-shadow: 0 18px 48px rgba(0, 0, 0, 0.45);
    z-index: 120;
    animation: fade-in 0.12s ease-out;
  }

  .pop-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }

  .pop-title {
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .pop-close {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .pop-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .promo-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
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
    background: var(--bg-surface-hover);
    color: var(--text-strong);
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
    color: var(--text-strong);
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
    margin-bottom: 10px;
  }

  .share-input {
    flex: 1;
    min-width: 0;
    height: 36px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    padding: 0 10px;
    font-size: 13px;
    color: var(--text-primary);
    outline: none;
  }

  .role-select {
    height: 36px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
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

  .validation-err {
    margin: -4px 0 10px;
    font-size: 11.5px;
    color: var(--danger);
  }

  .members-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 190px;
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

  .member-role-select {
    height: 26px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 0 6px;
    font-size: 11.5px;
    color: var(--text-primary);
    outline: none;
    cursor: pointer;
  }

  .member-role-select:disabled {
    opacity: 0.55;
    cursor: default;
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

  .remove-btn:hover:not(:disabled) {
    background: rgba(229, 57, 69, 0.14);
    color: var(--danger);
  }

  .remove-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .access-lbl {
    font-size: 12px;
    color: var(--text-secondary);
    margin: 4px 0 6px;
  }

  .access-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 6px;
    border-radius: 10px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
    border-bottom: 1px solid var(--border-subtle);
    margin-bottom: 8px;
  }

  .access-row:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .access-row:disabled {
    opacity: 0.6;
  }

  .acc-ico {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .member-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 4px;
    font-size: 13.5px;
  }

  .m-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .u-sm {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .muted {
    color: var(--text-secondary);
    font-size: 12.5px;
  }
</style>
