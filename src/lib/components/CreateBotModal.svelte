<script lang="ts">
  import { X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { BOT_SHAPES, BOT_SWATCHES } from '../colors';
  import { store } from '../stores/app.svelte';

  let name = $state('');
  let shape = $state('pentagon');
  let color = $state('#fc2c3e');
  let creating = $state(false);

  const row1Shapes = BOT_SHAPES.slice(0, 5);
  const row2Shapes = BOT_SHAPES.slice(5, 10);
  const row3Shapes = BOT_SHAPES.slice(10, 13);

  const row1Swatches = BOT_SWATCHES.slice(0, 6);
  const row2Swatches = BOT_SWATCHES.slice(6, 11);

  const canCreate = $derived(name.trim().length > 0 && !creating);

  async function handleCreate() {
    if (!canCreate) return;
    creating = true;
    try {
      await store.createBot(name.trim(), shape, color);
    } finally {
      creating = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.createBotOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <div class="modal-header">
      <h2>Create new Bot</h2>
      <button class="close-btn" onclick={() => (store.createBotOpen = false)} aria-label="Close">
        <X size={16} />
      </button>
    </div>

    <div class="modal-body">
      <div class="preview-wrap">
        <BotAvatar {shape} {color} size={96} animate="idle" />
      </div>

      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="name-input selectable"
        autofocus
        placeholder="Name your Bot"
        bind:value={name}
        onkeydown={(e) => {
          if (e.key === 'Enter') handleCreate();
          if (e.key === 'Escape') store.createBotOpen = false;
        }}
      />

      <!-- 13 shapes arranged 5 + 5 + 3 exactly like 11_create_bot.png -->
      <div class="shapes-grid">
        <div class="shape-row">
          {#each row1Shapes as s}
            <button
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={38} />
            </button>
          {/each}
        </div>
        <div class="shape-row">
          {#each row2Shapes as s}
            <button
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={38} />
            </button>
          {/each}
        </div>
        <div class="shape-row">
          {#each row3Shapes as s}
            <button
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={38} />
            </button>
          {/each}
        </div>
      </div>

      <!-- 11 swatches arranged 6 + 5 exactly like 11_create_bot.png -->
      <div class="swatches-grid">
        <div class="swatch-row">
          {#each row1Swatches as sw}
            <button
              class="swatch-btn"
              class:selected={color === sw.hex}
              style:background={sw.hex}
              onclick={() => (color = sw.hex)}
              aria-label={sw.id}
            ></button>
          {/each}
        </div>
        <div class="swatch-row">
          {#each row2Swatches as sw}
            <button
              class="swatch-btn"
              class:selected={color === sw.hex}
              style:background={sw.hex}
              onclick={() => (color = sw.hex)}
              aria-label={sw.id}
            ></button>
          {/each}
        </div>
      </div>
    </div>

    <div class="modal-footer">
      <button class="cancel-btn" onclick={() => (store.createBotOpen = false)}>Cancel</button>
      <button class="create-btn" class:ready={canCreate} disabled={!canCreate} onclick={handleCreate}>
        Create
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 300;
    animation: fade-in 0.12s ease-out;
  }

  .modal {
    width: 440px;
    background: #1f1f1f;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    overflow: hidden;
  }

  .modal-header {
    height: 52px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
  }

  .modal-header h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: #f3f3f3;
  }

  .close-btn {
    color: var(--text-secondary);
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .close-btn:hover {
    color: #ffffff;
    background: rgba(255, 255, 255, 0.08);
  }

  .modal-body {
    padding: 20px 24px 22px;
    display: flex;
    flex-direction: column;
    align-items: center;
  }

  .preview-wrap {
    height: 106px;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 14px;
  }

  .name-input {
    width: 100%;
    height: 38px;
    background: #1b1b1c;
    border: 1px solid rgba(255, 255, 255, 0.13);
    border-radius: 10px;
    text-align: center;
    font-size: 14px;
    color: #ffffff;
    outline: none;
    margin-bottom: 22px;
    transition: border-color 0.14s ease;
  }

  .name-input::placeholder {
    color: var(--text-secondary);
  }

  .name-input:focus {
    border-color: rgba(255, 255, 255, 0.28);
  }

  .shapes-grid {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    margin-bottom: 24px;
  }

  .shape-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }

  .shape-btn {
    width: 46px;
    height: 46px;
    border-radius: 12px;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1.5px solid transparent;
    transition: background 0.12s ease, transform 0.12s ease;
  }

  .shape-btn:hover {
    background: rgba(255, 255, 255, 0.06);
    transform: scale(1.06);
  }

  .shape-btn.selected {
    border-color: rgba(255, 255, 255, 0.28);
    background: rgba(255, 255, 255, 0.06);
  }

  .swatches-grid {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
  }

  .swatch-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 14px;
  }

  .swatch-btn {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    transition: transform 0.12s ease;
  }

  .swatch-btn:hover {
    transform: scale(1.12);
  }

  .swatch-btn.selected {
    box-shadow: 0 0 0 3px #1f1f1f, 0 0 0 4.5px rgba(255, 255, 255, 0.55);
  }

  .modal-footer {
    padding: 12px 18px;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .cancel-btn {
    height: 34px;
    padding: 0 16px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid rgba(255, 255, 255, 0.13);
    color: #e4e4e7;
    font-size: 13.5px;
    font-weight: 500;
  }

  .cancel-btn:hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .create-btn {
    height: 34px;
    padding: 0 18px;
    border-radius: 999px;
    background: #3a3a3d;
    color: #8e8e93;
    font-size: 13.5px;
    font-weight: 500;
    cursor: not-allowed;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .create-btn.ready {
    background: #f3f3f3;
    color: #111111;
    cursor: pointer;
  }

  .create-btn.ready:hover {
    background: #ffffff;
  }
</style>
