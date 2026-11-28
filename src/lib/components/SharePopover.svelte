<script lang="ts">
  import { Lock, X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { Bot } from '../types';

  interface Props {
    bot: Bot;
    onclose: () => void;
  }

  let { bot, onclose }: Props = $props();
  let inviteInput = $state('');
  let showPromo = $state(true);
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

  <input
    class="share-input selectable"
    placeholder="Add people or groups"
    bind:value={inviteInput}
    onkeydown={(e) => {
      if (e.key === 'Enter' && inviteInput.trim()) {
        store.showToast(`Invited ${inviteInput.trim()}`);
        inviteInput = '';
      }
    }}
  />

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

  <div class="member-row">
    <div class="m-left">
      <span class="u-sm">{store.settings.user_initials}</span>
      <span>{store.settings.user_name} <span class="muted">(you)</span></span>
    </div>
    <span class="muted">Owner</span>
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

  .share-input {
    width: 100%;
    height: 36px;
    background: #171718;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 10px;
    padding: 0 12px;
    font-size: 13.5px;
    color: #ffffff;
    outline: none;
    margin-bottom: 14px;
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
