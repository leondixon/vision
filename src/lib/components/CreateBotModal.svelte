<script lang="ts">
  import { X, Lock, Users, RefreshCw } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { BOT_SHAPES, BOT_SWATCHES } from '../colors';
  import {
    PROVIDER_OPTIONS,
    PERSONA_PRESETS,
    formatModelBadge,
    getDefaultEngineModelLabel,
    getEngineModels,
    groupModelsForProvider,
    type PersonaPreset,
    type PersonaPresetId
  } from '../models';
  import { store, type CreateBotExtras } from '../stores/app.svelte';

  const MODAL_PRESETS = PERSONA_PRESETS.filter((p) =>
    ['custom', 'tech_lead', 'builder', 'qa_reviewer', 'researcher'].includes(p.id)
  );

  let name = $state('');
  let shape = $state('pentagon');
  let color = $state('#fc2c3e');
  let preset = $state<PersonaPresetId>('custom');
  let role = $state<'specialist' | 'chief_of_staff'>('specialist');
  let description = $state('');
  let systemPrompt = $state('');
  let isPrivate = $state(true);
  let provider = $state('');
  let model = $state('');
  let customModelMode = $state(false);
  let workingDir = $state('');
  let creating = $state(false);
  let errorMsg = $state<string | null>(null);

  const row1Shapes = BOT_SHAPES.slice(0, 5);
  const row2Shapes = BOT_SHAPES.slice(5, 10);
  const row3Shapes = BOT_SHAPES.slice(10, 13);

  const row1Swatches = BOT_SWATCHES.slice(0, 6);
  const row2Swatches = BOT_SWATCHES.slice(6, 11);

  const canCreate = $derived(name.trim().length > 0 && !creating);
  const isLocalRuntime = $derived(
    store.isAntigravity ||
      store.isPi ||
      provider === 'claude_code' ||
      provider === 'antigravity' ||
      provider === 'pi'
  );
  const providerGroup = $derived(
    getEngineModels(
      store.agentEngine,
      store.providerModels,
      provider || store.settings.provider
    )
  );
  const availableModels = $derived.by(() => {
    const list = providerGroup?.models ?? [];
    if (list.length > 0) return list;
    if (store.isAntigravity || store.isPi) return [];
    return [
      { id: 'opus', name: 'Claude Opus (Latest)', provider: 'claude_code', is_default: false },
      { id: 'sonnet', name: 'Claude Sonnet (Latest)', provider: 'claude_code', is_default: true },
      { id: 'haiku', name: 'Claude Haiku (Latest)', provider: 'claude_code', is_default: false }
    ];
  });
  const groupedModels = $derived(
    groupModelsForProvider(
      store.isAntigravity
        ? 'antigravity'
        : store.isPi
          ? 'pi'
          : provider || store.settings.provider,
      availableModels,
      store.settings.provider
    )
  );
  const modelInList = $derived(
    model.trim().length > 0 && availableModels.some((m) => m.id === model.trim())
  );
  const showCustomModelInput = $derived(
    customModelMode || (model.trim().length > 0 && !modelInList)
  );
  const modelSelectValue = $derived(
    showCustomModelInput ? '__custom__' : modelInList ? model.trim() : ''
  );
  const assignedBadge = $derived(
    formatModelBadge(
      {
        provider: provider || null,
        model: store.agentEngine === 'claude' ? model.trim() || null : null,
        claude_model: store.agentEngine === 'claude' ? model.trim() || null : null,
        antigravity_model: store.isAntigravity ? model.trim() || null : null,
        pi_model: store.isPi ? model.trim() || null : null
      },
      store.settings,
      store.providerModels
    )
  );
  const defaultModelHint = $derived(
    getDefaultEngineModelLabel(store.agentEngine, store.settings, store.providerModels)
  );
  const modelPlaceholder = $derived(
    store.isAntigravity
      ? 'Enter Antigravity ACP model ID'
      : store.isPi
        ? 'Enter Pi model ID (e.g. openai-codex/gpt-5.4)'
        : 'Enter Claude model ID (e.g. opus, sonnet)'
  );

  function closeModal() {
    if (creating) return;
    store.createBotOpen = false;
  }

  function selectPreset(next: PersonaPreset) {
    preset = next.id;
    shape = next.shape;
    color = next.color;
    role = next.role;
    if (next.id === 'custom') {
      name = '';
      description = '';
      systemPrompt = '';
      model = '';
      customModelMode = false;
    } else {
      name = next.name;
      description = next.description;
      systemPrompt = next.system_prompt;
      model = next.suggestedModel ?? '';
      customModelMode = false;
    }
  }

  function handleProviderChange(nextProvider: string) {
    provider = nextProvider;
    const nextGroup = getEngineModels(
      store.agentEngine,
      store.providerModels,
      nextProvider || store.settings.provider
    );
    const nextModels = nextGroup?.models ?? [];
    if (model.trim() && !nextModels.some((m) => m.id === model.trim())) {
      model = '';
      customModelMode = false;
    }
  }

  function handleModelSelectChange(val: string) {
    if (val === '__custom__') {
      customModelMode = true;
    } else {
      customModelMode = false;
      model = val;
    }
  }

  async function handleCreate() {
    if (!canCreate) return;
    creating = true;
    errorMsg = null;
    try {
      const trimmedModel = model.trim() || null;
      const extras: CreateBotExtras & { is_private?: boolean } = {
        role,
        description: description.trim() || undefined,
        system_prompt: systemPrompt.trim() || undefined,
        provider: provider || null,
        model: store.agentEngine === 'claude' ? trimmedModel : null,
        claude_model: store.agentEngine === 'claude' ? trimmedModel : null,
        antigravity_model: store.isAntigravity ? trimmedModel : null,
        pi_model: store.isPi ? trimmedModel : null,
        working_dir: workingDir.trim() || null,
        is_private: isPrivate
      };
      await store.createBot(name.trim(), shape, color, extras);
    } catch (e: any) {
      const msg = e?.message || 'Failed to create Bot. Please try again.';
      errorMsg = msg;
      store.showToast(msg);
    } finally {
      creating = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      closeModal();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={closeModal}>
  <div
    class="modal"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <form
      class="modal-form"
      onsubmit={(e) => {
        e.preventDefault();
        handleCreate();
      }}
    >
    <div class="modal-header">
      <h2>Create new Bot</h2>
      <button
        type="button"
        class="close-btn"
        disabled={creating}
        onclick={closeModal}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </div>

    <div class="modal-body">
      <div class="preset-row">
        {#each MODAL_PRESETS as p (p.id)}
          <button
            type="button"
            class="preset-pill"
            class:active={preset === p.id}
            onclick={() => selectPreset(p)}
          >
            {#if p.id !== 'custom'}
              <span class="p-dot" style:background={p.color}></span>
            {/if}
            {p.label}
          </button>
        {/each}
      </div>

      <div class="preview-wrap">
        <BotAvatar {shape} {color} size={84} animate="idle" />
      </div>

      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="name-input selectable"
        autofocus
        placeholder="Name your Persona Bot"
        bind:value={name}
      />

      <!-- 13 shapes arranged 5 + 5 + 3 -->
      <div class="shapes-grid">
        <div class="shape-row">
          {#each row1Shapes as s}
            <button
              type="button"
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={36} />
            </button>
          {/each}
        </div>
        <div class="shape-row">
          {#each row2Shapes as s}
            <button
              type="button"
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={36} />
            </button>
          {/each}
        </div>
        <div class="shape-row">
          {#each row3Shapes as s}
            <button
              type="button"
              class="shape-btn"
              class:selected={shape === s}
              onclick={() => (shape = s)}
              title={s}
            >
              <BotAvatar shape={s} {color} size={36} />
            </button>
          {/each}
        </div>
      </div>

      <!-- 11 swatches arranged 6 + 5 -->
      <div class="swatches-grid">
        <div class="swatch-row">
          {#each row1Swatches as sw}
            <button
              type="button"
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
              type="button"
              class="swatch-btn"
              class:selected={color === sw.hex}
              style:background={sw.hex}
              onclick={() => (color = sw.hex)}
              aria-label={sw.id}
            ></button>
          {/each}
        </div>
      </div>

      <!-- Profile & Visibility -->
      <div class="engine-section">
        <div class="two-col">
          <label class="engine-field">
            <span class="engine-lbl">Role</span>
            <select class="engine-sel" bind:value={role}>
              <option value="specialist">Specialist</option>
              <option value="chief_of_staff">Chief of Staff</option>
            </select>
          </label>

          <div class="engine-field">
            <span class="engine-lbl">Visibility</span>
            <button
              type="button"
              class="visibility-btn"
              onclick={() => (isPrivate = !isPrivate)}
            >
              {#if isPrivate}
                <Lock size={13} />
                <span>Private (Only you)</span>
              {:else}
                <Users size={13} />
                <span>Shared workspace</span>
              {/if}
            </button>
          </div>
        </div>

        <label class="engine-field">
          <span class="engine-lbl">Description</span>
          <input
            class="engine-in selectable"
            bind:value={description}
            placeholder="Short summary of what this Bot handles (optional)"
          />
        </label>

        <label class="engine-field">
          <span class="engine-lbl">System prompt</span>
          <textarea
            class="engine-textarea selectable"
            rows="2"
            bind:value={systemPrompt}
            placeholder="Instructions, tone, or domain expertise (optional)"
          ></textarea>
        </label>
      </div>

      <!-- Assigned Model -->
      <div class="engine-section">
        <div class="section-head-row">
          <span class="section-title">Assigned Model</span>
          <div style="display:flex;align-items:center;gap:6px;">
            {#if assignedBadge}
              <span class="model-badge kind-{assignedBadge.kind}">{assignedBadge.label}</span>
            {/if}
            <button
              type="button"
              class="close-btn"
              title="Refresh live models"
              aria-label="Refresh live models"
              disabled={store.loadingProviderModels}
              onclick={() => store.loadProviderModels(true)}
            >
              <RefreshCw size={13} />
            </button>
          </div>
        </div>

        <div class="two-col">
          <label class="engine-field">
            <span class="engine-lbl">Provider</span>
            <select
              class="engine-sel"
              value={provider}
              onchange={(e) => handleProviderChange(e.currentTarget.value)}
            >
              {#each PROVIDER_OPTIONS as opt (opt.id)}
                <option value={opt.id}>{opt.label}</option>
              {/each}
            </select>
          </label>

          <label class="engine-field">
            <span class="engine-lbl">Model</span>
            <select
              class="engine-sel"
              value={modelSelectValue}
              onchange={(e) => handleModelSelectChange(e.currentTarget.value)}
            >
              <option value="">
                {defaultModelHint ? `Default (${defaultModelHint})` : 'Provider default'}
              </option>
              {#if groupedModels}
                {#each groupedModels as grp (grp.label)}
                  <optgroup label={grp.label}>
                    {#each grp.models as m (m.id)}
                      <option value={m.id}>{m.name}</option>
                    {/each}
                  </optgroup>
                {/each}
              {:else}
                {#each availableModels as m (m.id)}
                  <option value={m.id}>{m.name}</option>
                {/each}
              {/if}
              <option value="__custom__">Custom model ID...</option>
            </select>
          </label>
        </div>

        {#if showCustomModelInput}
          <label class="engine-field">
            <span class="engine-lbl">Custom model ID</span>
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

      {#if errorMsg}
        <div class="error-msg" role="alert">{errorMsg}</div>
      {/if}
    </div>

    <div class="modal-footer">
      <button type="button" class="cancel-btn" disabled={creating} onclick={closeModal}>
        Cancel
      </button>
      <button type="submit" class="create-btn" class:ready={canCreate} disabled={!canCreate}>
        {creating ? 'Creating...' : 'Create'}
      </button>
    </div>
    </form>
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
    width: 460px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .modal-form {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }

  .modal-header {
    height: 52px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .modal-header h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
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

  .close-btn:hover:not(:disabled) {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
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
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .preset-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .preset-pill.active {
    background: var(--text-strong);
    color: var(--bg-chat);
    border-color: transparent;
  }

  .p-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .preview-wrap {
    height: 90px;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 10px;
  }

  .name-input {
    width: 100%;
    height: 38px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    text-align: center;
    font-size: 14px;
    color: var(--text-strong);
    outline: none;
    margin-bottom: 20px;
    transition: border-color 0.14s ease;
  }

  .name-input::placeholder {
    color: var(--text-secondary);
  }

  .name-input:focus {
    border-color: var(--accent-color);
  }

  .shapes-grid {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    margin-bottom: 20px;
  }

  .shape-row {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }

  .shape-btn {
    width: 44px;
    height: 44px;
    border-radius: 12px;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1.5px solid transparent;
    transition: background 0.12s ease, transform 0.12s ease;
  }

  .shape-btn:hover {
    background: var(--bg-surface-hover);
    transform: scale(1.06);
  }

  .shape-btn.selected {
    border-color: var(--border-medium);
    background: var(--bg-surface);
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
    box-shadow: 0 0 0 3px var(--bg-chat), 0 0 0 4.5px var(--text-secondary);
  }

  .engine-section {
    width: 100%;
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .section-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .section-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: 0.01em;
  }

  .model-badge {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .model-badge.kind-anthropic,
  .model-badge.kind-claude {
    background: rgba(249, 103, 14, 0.14);
    color: #fb923c;
  }

  .model-badge.kind-openai {
    background: rgba(20, 195, 112, 0.14);
    color: #3be08d;
  }

  .model-badge.kind-xai {
    background: rgba(144, 90, 251, 0.16);
    color: #b794f4;
  }

  .model-badge.kind-ollama {
    background: rgba(19, 184, 163, 0.16);
    color: #2dd4bf;
  }

  .model-badge.kind-agy {
    background: rgba(24, 132, 252, 0.16);
    color: #60a5fa;
  }

  .model-badge.kind-pi {
    background: rgba(16, 185, 129, 0.16);
    color: #34d399;
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    width: 100%;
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
  .engine-in,
  .engine-textarea {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 9px;
    font-size: 13px;
    color: var(--text-strong);
    outline: none;
    transition: border-color 0.14s ease;
  }

  .engine-sel,
  .engine-in {
    height: 34px;
    padding: 0 11px;
  }

  .engine-textarea {
    padding: 8px 11px;
    resize: vertical;
    min-height: 54px;
    font-family: inherit;
  }

  .engine-sel:focus,
  .engine-in:focus,
  .engine-textarea:focus {
    border-color: var(--accent-color);
  }

  .engine-in::placeholder,
  .engine-textarea::placeholder {
    color: var(--text-secondary);
  }

  .visibility-btn {
    height: 34px;
    padding: 0 11px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12.5px;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    justify-content: flex-start;
  }

  .visibility-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .error-msg {
    width: 100%;
    margin-top: 14px;
    padding: 8px 10px;
    border-radius: 10px;
    background: rgba(229, 57, 69, 0.12);
    border: 1px solid rgba(229, 57, 69, 0.35);
    color: var(--danger);
    font-size: 12.5px;
    line-height: 1.4;
  }

  .modal-footer {
    padding: 12px 18px;
    border-top: 1px solid var(--border-subtle);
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
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 500;
  }

  .cancel-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .create-btn {
    height: 34px;
    padding: 0 18px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-muted);
    font-size: 13.5px;
    font-weight: 500;
    cursor: not-allowed;
    transition: background 0.14s ease, color 0.14s ease, opacity 0.14s ease;
  }

  .create-btn.ready {
    background: var(--text-strong);
    color: var(--bg-chat);
    cursor: pointer;
  }

  .create-btn.ready:hover {
    opacity: 0.9;
  }
</style>
