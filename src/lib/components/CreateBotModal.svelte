<script lang="ts">
  import { X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { BOT_SHAPES, BOT_SWATCHES } from '../colors';
  import { store } from '../stores/app.svelte';

  let name = $state('');
  let shape = $state('pentagon');
  let color = $state('#fc2c3e');
  let preset = $state<'custom' | 'claude_code' | 'antigravity'>('custom');
  let provider = $state('');
  let model = $state('');
  let workingDir = $state('');
  let creating = $state(false);

  const row1Shapes = BOT_SHAPES.slice(0, 5);
  const row2Shapes = BOT_SHAPES.slice(5, 10);
  const row3Shapes = BOT_SHAPES.slice(10, 13);

  const row1Swatches = BOT_SWATCHES.slice(0, 6);
  const row2Swatches = BOT_SWATCHES.slice(6, 11);

  const canCreate = $derived(name.trim().length > 0 && !creating);
  const isLocalRuntime = $derived(provider === 'claude_code' || provider === 'antigravity');
  const namePlaceholder = $derived(
    preset === 'claude_code'
      ? 'Claude Engineer'
      : preset === 'antigravity'
        ? 'Antigravity Agent'
        : 'Name your Bot'
  );
  const modelPlaceholder = $derived(
    provider === 'claude_code'
      ? 'e.g. claude-sonnet-4-6 (optional)'
      : provider === 'antigravity'
        ? 'e.g. flash, pro, flash_lite (optional)'
        : 'Default model (optional)'
  );

  function selectPreset(next: 'custom' | 'claude_code' | 'antigravity') {
    const prev = preset;
    preset = next;
    if (next === 'claude_code') {
      shape = 'hexagon';
      color = '#f9670e';
      provider = 'claude_code';
      if (!name.trim() || (prev === 'antigravity' && name.trim() === 'Antigravity Agent')) {
        name = 'Claude Engineer';
      }
    } else if (next === 'antigravity') {
      shape = 'flower';
      color = '#1884fc';
      provider = 'antigravity';
      if (!name.trim() || (prev === 'claude_code' && name.trim() === 'Claude Engineer')) {
        name = 'Antigravity Agent';
      }
    } else {
      provider = '';
      if (
        (prev === 'claude_code' && name.trim() === 'Claude Engineer') ||
        (prev === 'antigravity' && name.trim() === 'Antigravity Agent')
      ) {
        name = '';
      }
    }
  }

  async function handleCreate() {
    if (!canCreate) return;
    creating = true;
    try {
      await store.createBot(name.trim(), shape, color, {
        provider: provider || null,
        model: model.trim() || null,
        working_dir: workingDir.trim() || null
      });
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
      <div class="preset-row">
        <button
          type="button"
          class="preset-pill"
          class:active={preset === 'custom'}
          onclick={() => selectPreset('custom')}
        >
          Custom
        </button>
        <button
          type="button"
          class="preset-pill"
          class:active={preset === 'claude_code'}
          onclick={() => selectPreset('claude_code')}
        >
          <span class="p-dot" style:background="#f9670e"></span>
          Claude Code Bot
        </button>
        <button
          type="button"
          class="preset-pill"
          class:active={preset === 'antigravity'}
          onclick={() => selectPreset('antigravity')}
        >
          <span class="p-dot" style:background="#1884fc"></span>
          Antigravity Bot
        </button>
      </div>

      <div class="preview-wrap">
        <BotAvatar {shape} {color} size={88} animate="idle" />
      </div>

      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="name-input selectable"
        autofocus
        placeholder={namePlaceholder}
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

      <!-- Integration Engine -->
      <div class="engine-section">
        <label class="engine-field">
          <span class="engine-lbl">Integration Engine</span>
          <select
            class="engine-sel"
            bind:value={provider}
            onchange={() => {
              if (provider === 'claude_code') preset = 'claude_code';
              else if (provider === 'antigravity') preset = 'antigravity';
              else preset = 'custom';
            }}
          >
            <option value="">Inherit global default</option>
            <option value="claude_code">Claude Code (Local CLI)</option>
            <option value="antigravity">Antigravity (Local Agent)</option>
            <option value="anthropic">Anthropic (Claude API)</option>
            <option value="xai">xAI (Grok API)</option>
            <option value="openai">OpenAI Compatible</option>
            <option value="ollama">Ollama (Local)</option>
            <option value="local_smart">Local Smart (No API key)</option>
          </select>
        </label>

        {#if provider}
          <label class="engine-field">
            <span class="engine-lbl">Model</span>
            <input
              class="engine-in selectable"
              bind:value={model}
              placeholder={modelPlaceholder}
            />
          </label>
        {/if}

        {#if isLocalRuntime}
          <label class="engine-field">
            <span class="engine-lbl">Working directory</span>
            <input
              class="engine-in selectable"
              bind:value={workingDir}
              placeholder="/path/to/repo (optional)"
            />
          </label>
        {/if}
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
    max-height: calc(100vh - 48px);
    background: #1f1f1f;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .modal-header {
    height: 52px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    flex-shrink: 0;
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
    padding: 16px 24px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    overflow-y: auto;
  }

  .preset-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin-bottom: 12px;
    flex-wrap: wrap;
  }

  .preset-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border-radius: 999px;
    background: #262629;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #c8c8ce;
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .preset-pill:hover {
    background: #303034;
    color: #ffffff;
  }

  .preset-pill.active {
    background: #f2f2f2;
    color: #111111;
    border-color: transparent;
  }

  .p-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .preview-wrap {
    height: 94px;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 12px;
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

  .engine-section {
    width: 100%;
    margin-top: 20px;
    padding-top: 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .engine-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
  }

  .engine-lbl {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .engine-sel,
  .engine-in {
    width: 100%;
    height: 34px;
    background: #171718;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 9px;
    padding: 0 11px;
    font-size: 13px;
    color: #f0f0f0;
    outline: none;
    transition: border-color 0.14s ease;
  }

  .engine-sel:focus,
  .engine-in:focus {
    border-color: rgba(255, 255, 255, 0.28);
  }

  .engine-in::placeholder {
    color: var(--text-secondary);
  }

  .modal-footer {
    padding: 12px 18px;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    flex-shrink: 0;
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
