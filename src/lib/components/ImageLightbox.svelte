<script lang="ts">
  import { X } from 'lucide-svelte';
  import { resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
</script>

{#if store.lightboxAttachment}
  {@const att = store.lightboxAttachment}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="lb-backdrop" onclick={() => (store.lightboxAttachment = null)}>
    <button class="lb-close" onclick={() => (store.lightboxAttachment = null)}>
      <X size={18} />
    </button>
    <div class="lb-content" onclick={(e) => e.stopPropagation()}>
      <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} />
      <div class="lb-caption">{att.original_name}</div>
    </div>
  </div>
{/if}

<style>
  .lb-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.84);
    backdrop-filter: blur(10px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 400;
  }

  .lb-close {
    position: absolute;
    top: 18px;
    right: 18px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #252528;
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .lb-content {
    max-width: 86vw;
    max-height: 86vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .lb-content img {
    max-width: 100%;
    max-height: 78vh;
    border-radius: 14px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.6);
  }

  .lb-caption {
    font-size: 13px;
    color: var(--text-secondary);
  }
</style>
