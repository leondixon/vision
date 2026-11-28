<script lang="ts">
  import { Mic, MicOff, X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getSwatch } from '../colors';

  let muted = $state(false);
  const bot = $derived(store.activeBot);
  const swatch = $derived(getSwatch(bot?.color || '#fc2c3e'));
</script>

{#if bot}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="voice-backdrop" onclick={() => (store.voiceOverlayOpen = false)}>
    <div class="voice-card" onclick={(e) => e.stopPropagation()}>
      <div class="orb-ring" style:box-shadow="0 0 80px {swatch.hex}44">
        <BotAvatar shape={bot.shape} color={bot.color} size={112} animate="idle" />
      </div>
      <div class="v-name">{bot.name}</div>
      <div class="v-sub">
        {muted ? 'Microphone muted' : `Listening (${bot.voice} ${bot.voice_speed} · ${bot.language})`}
      </div>
      <div class="v-controls">
        <button class="v-btn" class:muted onclick={() => (muted = !muted)}>
          {#if muted}<MicOff size={20} />{:else}<Mic size={20} />{/if}
        </button>
        <button class="v-btn end" onclick={() => (store.voiceOverlayOpen = false)}>
          <X size={20} />
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .voice-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(10, 10, 12, 0.86);
    backdrop-filter: blur(18px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.15s ease-out;
  }

  .voice-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
  }

  .orb-ring {
    width: 164px;
    height: 164px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.09);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .v-name {
    font-size: 20px;
    font-weight: 600;
    color: #f5f5f5;
  }

  .v-sub {
    font-size: 13.5px;
    color: var(--text-secondary);
  }

  .v-controls {
    display: flex;
    gap: 16px;
    margin-top: 18px;
  }

  .v-btn {
    width: 52px;
    height: 52px;
    border-radius: 50%;
    background: #262629;
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .v-btn.muted {
    background: #3a3a3f;
    color: #a1a1aa;
  }

  .v-btn.end {
    background: #e53945;
  }
</style>
