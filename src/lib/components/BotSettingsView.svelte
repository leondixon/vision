<script lang="ts">
  import {
    Lock,
    Users,
    X,
    Plug,
    Shield,
    BookOpen,
    Info,
    Trash2,
    Cpu,
    Pencil,
    Check,
    Eye,
    EyeOff,
    Copy,
    FolderOpen,
    Search,
    RotateCcw,
    RefreshCw,
    Eraser,
    FileText,
    Server,
    Sparkles
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import SharePopover from './SharePopover.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import { BOT_SHAPES, BOT_SWATCHES, getEffectiveSwatch } from '../colors';
  import {
    PROVIDER_OPTIONS,
    getDefaultEngineModelLabel,
    getEngineModels,
    groupModelsForProvider,
    isClaudeModelId
  } from '../models';
  import type { Skill, VaultEntry } from '../types';

  let shareOpen = $state(false);
  let editingAvatar = $state(false);
  let editingName = $state(false);
  let nameDraft = $state('');
  let savingName = $state(false);

  let editingAbout = $state(false);
  let descDraft = $state('');
  let promptDraft = $state('');
  let claudeModelDraft = $state('');
  let customClaudeModelMode = $state(false);
  let antigravityModelDraft = $state('');
  let customAntigravityModelMode = $state(false);
  let piModelDraft = $state('');
  let customPiModelMode = $state(false);
  let workingDirDraft = $state('');
  let savingModel = $state(false);
  let savingWorkingDir = $state(false);

  let addingConnector = $state(false);
  let connectorQuery = $state('');

  let addingVault = $state(false);
  let vaultLabel = $state('');
  let vaultUrl = $state('');
  let vaultUser = $state('');
  let vaultPass = $state('');
  let revealedVaultIds = $state<Record<string, boolean>>({});

  let editingVaultId = $state<string | null>(null);
  let editVaultLabel = $state('');
  let editVaultUrl = $state('');
  let editVaultUser = $state('');
  let editVaultPass = $state('');
  let savingVaultEdit = $state(false);

  let addingSkill = $state(false);
  let skillName = $state('');
  let skillDesc = $state('');
  let skillInst = $state('');

  let editingSkillId = $state<string | null>(null);
  let editSkillName = $state('');
  let editSkillDesc = $state('');
  let editSkillInst = $state('');
  let savingSkillEdit = $state(false);

  let confirmingClear = $state(false);
  let clearingHistory = $state(false);
  let duplicating = $state(false);

  const bot = $derived(store.activeBot);
  const swatch = $derived(
    getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent)
  );
  const effectiveClaudeProvider = $derived(
    bot?.provider === 'anthropic' || (!bot?.provider && store.settings.provider === 'anthropic')
      ? 'anthropic'
      : 'claude_code'
  );
  const claudeProviderGroup = $derived(
    getEngineModels('claude', store.providerModels, effectiveClaudeProvider)
  );
  const claudeAvailableModels = $derived.by(() => {
    const list = claudeProviderGroup?.models ?? [];
    if (list.length > 0) return list;
    return [
      { id: 'opus', name: 'Claude Opus (Latest)', provider: 'claude_code', is_default: false },
      { id: 'sonnet', name: 'Claude Sonnet (Latest)', provider: 'claude_code', is_default: true },
      { id: 'haiku', name: 'Claude Haiku (Latest)', provider: 'claude_code', is_default: false }
    ];
  });
  const effectiveBotClaudeModel = $derived.by(() => {
    const explicit = (bot?.claude_model || '').trim();
    if (explicit) return explicit;
    const legacy = (bot?.model || '').trim();
    if (legacy && isClaudeModelId(legacy)) return legacy;
    return '';
  });
  const claudeModelInList = $derived(
    Boolean(effectiveBotClaudeModel && claudeAvailableModels.some((m) => m.id === effectiveBotClaudeModel))
  );
  const showCustomClaudeModelInput = $derived(
    customClaudeModelMode || (Boolean(effectiveBotClaudeModel) && !claudeModelInList)
  );
  const claudeModelSelectValue = $derived(
    showCustomClaudeModelInput ? '__custom__' : claudeModelInList ? effectiveBotClaudeModel : ''
  );
  const claudeDefaultLabel = $derived(
    getDefaultEngineModelLabel('claude', store.settings, store.providerModels)
  );

  const antigravityProviderGroup = $derived(getEngineModels('antigravity', store.providerModels));
  const antigravityAvailableModels = $derived(antigravityProviderGroup?.models ?? []);
  const antigravityGroupedModels = $derived(
    groupModelsForProvider('antigravity', antigravityAvailableModels)
  );
  const effectiveBotAntigravityModel = $derived((bot?.antigravity_model || '').trim());
  const antigravityModelInList = $derived(
    Boolean(
      effectiveBotAntigravityModel &&
        antigravityAvailableModels.some((m) => m.id === effectiveBotAntigravityModel)
    )
  );
  const showCustomAntigravityModelInput = $derived(
    customAntigravityModelMode || (Boolean(effectiveBotAntigravityModel) && !antigravityModelInList)
  );
  const antigravityModelSelectValue = $derived(
    showCustomAntigravityModelInput
      ? '__custom__'
      : antigravityModelInList
        ? effectiveBotAntigravityModel
        : ''
  );
  const antigravityDefaultLabel = $derived(
    getDefaultEngineModelLabel('antigravity', store.settings, store.providerModels)
  );

  const piProviderGroup = $derived(getEngineModels('pi', store.providerModels));
  const piAvailableModels = $derived(piProviderGroup?.models ?? []);
  const piGroupedModels = $derived(groupModelsForProvider('pi', piAvailableModels));
  const effectiveBotPiModel = $derived((bot?.pi_model || '').trim());
  const piModelInList = $derived(
    Boolean(effectiveBotPiModel && piAvailableModels.some((m) => m.id === effectiveBotPiModel))
  );
  const showCustomPiModelInput = $derived(
    customPiModelMode || (Boolean(effectiveBotPiModel) && !piModelInList)
  );
  const piModelSelectValue = $derived(
    showCustomPiModelInput ? '__custom__' : piModelInList ? effectiveBotPiModel : ''
  );
  const piDefaultLabel = $derived(
    getDefaultEngineModelLabel('pi', store.settings, store.providerModels)
  );

  const isLegacyProvider = $derived(
    Boolean(bot?.provider && !PROVIDER_OPTIONS.some((p) => p.id === bot.provider))
  );
  const botRuntimeCheck = $derived.by(() => {
    if (!bot || !store.integrationStatus) return null;
    if (bot.provider === 'claude_code') return store.integrationStatus.claude_code;
    if (bot.provider === 'antigravity') return store.integrationStatus.antigravity;
    if (bot.provider === 'pi') return store.integrationStatus.pi;
    return null;
  });

  const availableConnectors = $derived.by(() => {
    const connectedIds = new Set(store.botConnectors.map((c) => c.app_id));
    const q = connectorQuery.trim().toLowerCase();
    return store.globalConnectors.filter((app) => {
      if (connectedIds.has(app.app_id)) return false;
      if (!q) return true;
      return (
        app.name.toLowerCase().includes(q) ||
        (app.subtitle || '').toLowerCase().includes(q) ||
        (app.category || '').toLowerCase().includes(q)
      );
    });
  });

  const canSaveVault = $derived(
    vaultLabel.trim().length > 0 && vaultUser.trim().length > 0
  );
  const canSaveVaultEdit = $derived(
    editVaultLabel.trim().length > 0 && editVaultUser.trim().length > 0
  );
  const canSaveSkill = $derived(skillName.trim().length > 0);
  const canSaveSkillEdit = $derived(editSkillName.trim().length > 0);
  const canPickDirectory = $derived(
    typeof window !== 'undefined' && !!window.clankers?.pickDirectory
  );

  let lastBotId = '';
  $effect(() => {
    const currentId = bot?.id ?? '';
    claudeModelDraft = effectiveBotClaudeModel;
    antigravityModelDraft = effectiveBotAntigravityModel;
    piModelDraft = effectiveBotPiModel;
    workingDirDraft = bot?.working_dir ?? '';
    if (currentId !== lastBotId) {
      lastBotId = currentId;
      editingName = false;
      confirmingClear = false;
      customClaudeModelMode = false;
      customAntigravityModelMode = false;
      customPiModelMode = false;
    }
  });

  function startEditName() {
    if (!bot) return;
    nameDraft = bot.name;
    editingName = true;
  }

  async function saveName() {
    if (!bot || savingName) return;
    const next = nameDraft.trim();
    if (!next || next === bot.name) {
      editingName = false;
      return;
    }
    savingName = true;
    try {
      await store.updateBot(bot.id, { name: next });
      editingName = false;
      store.showToast('Bot renamed');
    } finally {
      savingName = false;
    }
  }

  async function handleProviderChange(nextProvider: string) {
    if (!bot) return;
    const normalized = nextProvider || null;
    await store.updateBot(bot.id, { provider: normalized });
  }

  async function handleClaudeModelSelectChange(val: string) {
    if (!bot || savingModel) return;
    if (val === '__custom__') {
      customClaudeModelMode = true;
      return;
    }
    customClaudeModelMode = false;
    claudeModelDraft = val;
    const next = val.trim() || null;
    if (next === (effectiveBotClaudeModel || null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { claude_model: next, model: next });
    } finally {
      savingModel = false;
    }
  }

  async function saveClaudeModelOverride() {
    if (!bot || savingModel) return;
    const next = claudeModelDraft.trim() || null;
    if (next === (effectiveBotClaudeModel || null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { claude_model: next, model: next });
    } finally {
      savingModel = false;
    }
  }

  async function handleAntigravityModelSelectChange(val: string) {
    if (!bot || savingModel) return;
    if (val === '__custom__') {
      customAntigravityModelMode = true;
      return;
    }
    customAntigravityModelMode = false;
    antigravityModelDraft = val;
    const next = val.trim() || null;
    if (next === (bot.antigravity_model ?? null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { antigravity_model: next });
    } finally {
      savingModel = false;
    }
  }

  async function saveAntigravityModelOverride() {
    if (!bot || savingModel) return;
    const next = antigravityModelDraft.trim() || null;
    if (next === (bot.antigravity_model ?? null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { antigravity_model: next });
    } finally {
      savingModel = false;
    }
  }

  async function handlePiModelSelectChange(val: string) {
    if (!bot || savingModel) return;
    if (val === '__custom__') {
      customPiModelMode = true;
      return;
    }
    customPiModelMode = false;
    piModelDraft = val;
    const next = val.trim() || null;
    if (next === (bot.pi_model ?? null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { pi_model: next });
    } finally {
      savingModel = false;
    }
  }

  async function savePiModelOverride() {
    if (!bot || savingModel) return;
    const next = piModelDraft.trim() || null;
    if (next === (bot.pi_model ?? null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { pi_model: next });
    } finally {
      savingModel = false;
    }
  }

  async function saveWorkingDir() {
    if (!bot || savingWorkingDir) return;
    const next = workingDirDraft.trim() || null;
    if (next === (bot.working_dir ?? null)) return;
    savingWorkingDir = true;
    try {
      await store.updateBot(bot.id, { working_dir: next });
    } finally {
      savingWorkingDir = false;
    }
  }

  async function pickWorkingDir() {
    if (!bot || !window.clankers?.pickDirectory) return;
    try {
      const dir = await window.clankers.pickDirectory();
      if (dir) {
        workingDirDraft = dir;
        await saveWorkingDir();
      }
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to pick directory');
    }
  }

  function startEditAbout() {
    if (!bot) return;
    descDraft = bot.description;
    promptDraft = bot.system_prompt;
    editingAbout = true;
  }

  async function saveAbout() {
    if (!bot) return;
    await store.updateBot(bot.id, {
      description: descDraft.trim(),
      system_prompt: promptDraft.trim()
    });
    editingAbout = false;
    store.showToast('Bot details saved');
  }

  function toggleRevealVault(id: string) {
    revealedVaultIds = { ...revealedVaultIds, [id]: !revealedVaultIds[id] };
  }

  async function saveVault() {
    if (!bot || !canSaveVault) return;
    await store.addVaultEntry({
      bot_id: bot.id,
      label: vaultLabel.trim(),
      url: vaultUrl.trim(),
      username: vaultUser.trim(),
      password: vaultPass
    });
    vaultLabel = '';
    vaultUrl = '';
    vaultUser = '';
    vaultPass = '';
    addingVault = false;
  }

  function startEditVault(v: VaultEntry) {
    editingVaultId = v.id;
    editVaultLabel = v.label;
    editVaultUrl = v.url || '';
    editVaultUser = v.username;
    editVaultPass = v.password;
  }

  async function saveEditVault() {
    if (!editingVaultId || !canSaveVaultEdit || savingVaultEdit) return;
    savingVaultEdit = true;
    try {
      await store.updateVaultEntry(editingVaultId, {
        label: editVaultLabel.trim(),
        url: editVaultUrl.trim(),
        username: editVaultUser.trim(),
        password: editVaultPass
      });
      editingVaultId = null;
    } finally {
      savingVaultEdit = false;
    }
  }

  async function saveSkill() {
    if (!canSaveSkill) return;
    await store.createSkill(skillName.trim(), skillDesc.trim(), skillInst.trim());
    skillName = '';
    skillDesc = '';
    skillInst = '';
    addingSkill = false;
  }

  function startEditSkill(sk: Skill) {
    editingSkillId = sk.id;
    editSkillName = sk.name;
    editSkillDesc = sk.description;
    editSkillInst = sk.instructions;
  }

  async function saveEditSkill() {
    if (!editingSkillId || !canSaveSkillEdit || savingSkillEdit) return;
    savingSkillEdit = true;
    try {
      const updated = await api.updateSkill(editingSkillId, {
        name: editSkillName.trim(),
        description: editSkillDesc.trim(),
        instructions: editSkillInst.trim()
      });
      store.skills = store.skills.map((x) => (x.id === updated.id ? updated : x));
      editingSkillId = null;
      store.showToast('Skill updated');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update skill');
    } finally {
      savingSkillEdit = false;
    }
  }

  async function handleDuplicate() {
    if (!bot || duplicating) return;
    duplicating = true;
    try {
      await store.duplicateBot(bot);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to duplicate bot');
    } finally {
      duplicating = false;
    }
  }

  async function handleClearHistory() {
    if (!bot || clearingHistory) return;
    if (!confirmingClear) {
      confirmingClear = true;
      return;
    }
    clearingHistory = true;
    try {
      await store.clearMessages(bot.id);
      confirmingClear = false;
    } finally {
      clearingHistory = false;
    }
  }
</script>

<svelte:window onclick={() => (shareOpen = false)} />

{#if bot}
  <section class="settings-view">
    <!-- Blurred pastel gradient banner tinted to bot color -->
    <div class="banner" style:background={swatch.bannerGradient}>
      <div class="banner-controls">
        <div class="private-anchor">
          <button
            class="banner-pill"
            onclick={(e) => {
              e.stopPropagation();
              shareOpen = !shareOpen;
            }}
          >
            {#if bot.is_private}
              <Lock size={14} />
              <span>Private</span>
            {:else}
              <Users size={14} />
              <span>Shared</span>
            {/if}
          </button>
          {#if shareOpen}
            <SharePopover {bot} onclose={() => (shareOpen = false)} />
          {/if}
        </div>
        <button
          class="banner-close"
          title="Back to chat"
          onclick={() => (store.botSettingsOpen = false)}
        >
          <X size={16} />
        </button>
      </div>
    </div>

    <div class="settings-body">
      <div class="avatar-overlap">
        <button
          class="avatar-edit-btn"
          title="Change Bot shape or color"
          onclick={() => (editingAvatar = !editingAvatar)}
        >
          <BotAvatar shape={bot.shape} color={bot.color} size={72} outlined={true} />
        </button>
      </div>

      {#if editingAvatar}
        <div class="avatar-picker-card">
          <div class="picker-shapes">
            {#each BOT_SHAPES as s}
              <button
                class="p-shape"
                class:sel={bot.shape === s}
                onclick={() => store.updateBot(bot.id, { shape: s })}
              >
                <BotAvatar shape={s} color={bot.color} size={28} />
              </button>
            {/each}
          </div>
          <div class="picker-colors">
            {#each BOT_SWATCHES as sw}
              <button
                class="p-swatch"
                class:sel={bot.color.toLowerCase() === sw.hex.toLowerCase()}
                style:background={sw.hex}
                aria-label={sw.id}
                onclick={() => store.updateBot(bot.id, { color: sw.hex })}
              ></button>
            {/each}
          </div>
        </div>
      {/if}

      <div class="bot-title-row">
        {#if editingName}
          <input
            class="bot-title-input selectable"
            bind:value={nameDraft}
            onblur={saveName}
            onkeydown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                saveName();
              } else if (e.key === 'Escape') {
                editingName = false;
              }
            }}
            aria-label="Bot name"
          />
        {:else}
          <button
            class="bot-title-btn"
            onclick={startEditName}
            title="Click to rename bot"
          >
            <h1 class="bot-title">{bot.name}</h1>
            <span class="title-edit-ico"><Pencil size={14} /></span>
          </button>
        {/if}
      </div>

      <div class="bot-privacy">
        {#if bot.is_private}
          <Lock size={13} />
          <span>Private to you</span>
        {:else}
          <Users size={13} />
          <span>Shared with team</span>
        {/if}
      </div>

      <div class="tabs">
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'about'}
          onclick={() => (store.botSettingsTab = 'about')}
        >
          About
        </button>
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'general'}
          onclick={() => (store.botSettingsTab = 'general')}
        >
          General
        </button>
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'knowledge'}
          onclick={() => (store.botSettingsTab = 'knowledge')}
        >
          Knowledge
        </button>
      </div>

      <!-- ABOUT TAB -->
      {#if store.botSettingsTab === 'about'}
        <div class="sec-label">What it's for</div>
        {#if editingAbout}
          <div class="edit-box">
            <label class="field-lbl">
              <span>Description</span>
              <textarea class="field-ta selectable" rows="2" bind:value={descDraft} placeholder="Describe what this Bot does..."></textarea>
            </label>
            <label class="field-lbl">
              <span>System instructions</span>
              <textarea class="field-ta selectable" rows="4" bind:value={promptDraft} placeholder="Custom instructions for this Bot..."></textarea>
            </label>
            <div class="edit-actions">
              <button class="pill-ghost" onclick={() => (editingAbout = false)}>Cancel</button>
              <button class="pill-white" onclick={saveAbout}>Save</button>
            </div>
          </div>
        {:else}
          <div class="section-card">
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Info size={15} /></span>
                <div class="row-text">
                  <div class="row-title">Description</div>
                  <div class="info-text selectable">
                    {bot.description || "The owner hasn't written a description yet"}
                  </div>
                </div>
              </div>
              <button class="pill-btn" onclick={startEditAbout}>Edit</button>
            </div>
            <div class="card-row" class:align-top={Boolean(bot.system_prompt?.trim())}>
              <div class="row-left" class:align-top={Boolean(bot.system_prompt?.trim())}>
                <span class="ico-box"><FileText size={15} /></span>
                <div class="row-text">
                  <div class="row-title">System instructions</div>
                  {#if bot.system_prompt?.trim()}
                    <pre class="prompt-preview selectable">{bot.system_prompt}</pre>
                  {:else}
                    <div class="info-text muted">No custom system instructions set.</div>
                  {/if}
                </div>
              </div>
            </div>
          </div>
        {/if}

      <!-- GENERAL TAB -->
      {:else if store.botSettingsTab === 'general'}
        <div class="sec-label">Persona &amp; Assigned Model</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-left">
              <span class="ico-box"><Cpu size={15} /></span>
              <div class="row-text">
                <div class="row-title">Role</div>
                <div class="row-sub">Controls whether this Bot coordinates work and threads</div>
              </div>
            </div>
            <div class="control-col">
              <select
                class="dark-sel"
                value={bot.role || 'specialist'}
                onchange={(e) => store.updateBot(bot.id, { role: e.currentTarget.value })}
              >
                <option value="specialist">Specialist Bot</option>
                <option value="chief_of_staff">Chief of Staff (Coordinator)</option>
              </select>
            </div>
          </div>

          <div class="card-row">
            <div class="row-left">
              <span class="ico-box"><Server size={15} /></span>
              <div class="row-text">
                <div class="row-title runtime-title-row">
                  <span>Provider</span>
                  {#if bot.provider === 'claude_code' || bot.provider === 'antigravity' || bot.provider === 'pi'}
                    {#if botRuntimeCheck}
                      {#if botRuntimeCheck.available}
                        <span class="rt-pill ok">
                          {botRuntimeCheck.version
                            ? `Detected v${botRuntimeCheck.version.replace(/^v/, '')}`
                            : botRuntimeCheck.active_transport
                              ? `Detected · ${botRuntimeCheck.active_transport}`
                              : 'Detected'}
                        </span>
                      {:else}
                        <span class="rt-pill warn" title={botRuntimeCheck.detail}>Not detected</span>
                      {/if}
                    {:else}
                      <span class="rt-pill muted">Checking...</span>
                    {/if}
                  {/if}
                </div>
                <div class="row-sub">
                  {#if botRuntimeCheck?.detail}
                    {botRuntimeCheck.detail}
                  {:else}
                    Override the global inference provider for this persona
                  {/if}
                </div>
              </div>
            </div>
            <div class="control-col">
              <select
                class="dark-sel"
                value={bot.provider ?? ''}
                onchange={(e) => handleProviderChange(e.currentTarget.value)}
              >
                {#if isLegacyProvider && bot.provider}
                  <option value={bot.provider} disabled={bot.provider === 'antigravity'}>
                    {bot.provider === 'antigravity'
                      ? 'Antigravity (Legacy — switch provider or use ACP Swarm thread)'
                      : `${bot.provider} (legacy)`}
                  </option>
                {/if}
                {#each PROVIDER_OPTIONS as opt (opt.id)}
                  <option value={opt.id}>{opt.label}</option>
                {/each}
              </select>
            </div>
          </div>

          <div class="card-row" class:align-top={showCustomClaudeModelInput}>
            <div class="row-left" class:align-top={showCustomClaudeModelInput}>
              <span class="ico-box"><Sparkles size={15} /></span>
              <div class="row-text">
                <div class="row-title runtime-title-row">
                  <span>Claude model</span>
                  {#if store.agentEngine === 'claude'}
                    <span class="rt-pill ok">Active</span>
                  {/if}
                </div>
                <div class="row-sub">Used when global engine is Claude</div>
              </div>
            </div>
            <div class="control-col">
              <div class="dir-input-group">
                <select
                  class="dark-sel"
                  value={claudeModelSelectValue}
                  disabled={savingModel}
                  onchange={(e) => handleClaudeModelSelectChange(e.currentTarget.value)}
                >
                  <option value="">Default ({claudeDefaultLabel})</option>
                  {#each claudeAvailableModels as m (m.id)}
                    <option value={m.id}>{m.name}</option>
                  {/each}
                  <option value="__custom__">
                    {effectiveBotClaudeModel && !claudeModelInList
                      ? `Custom (${effectiveBotClaudeModel})`
                      : 'Custom model ID...'}
                  </option>
                </select>
                <button
                  class="dir-pick-btn"
                  type="button"
                  title="Refresh live model list"
                  aria-label="Refresh live model list"
                  disabled={store.loadingProviderModels}
                  onclick={() => store.loadProviderModels(true)}
                >
                  <RefreshCw size={14} class={store.loadingProviderModels ? 'spin' : ''} />
                </button>
              </div>
              {#if showCustomClaudeModelInput}
                <input
                  class="dark-in selectable"
                  bind:value={claudeModelDraft}
                  onblur={saveClaudeModelOverride}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') e.currentTarget.blur();
                  }}
                  placeholder="Enter Claude model ID (e.g. opus, sonnet)"
                />
              {/if}
            </div>
          </div>

          <div class="card-row" class:align-top={showCustomAntigravityModelInput}>
            <div class="row-left" class:align-top={showCustomAntigravityModelInput}>
              <span class="ico-box"><Sparkles size={15} /></span>
              <div class="row-text">
                <div class="row-title runtime-title-row">
                  <span>Antigravity model</span>
                  {#if store.isAntigravity}
                    <span class="rt-pill ok">Active</span>
                  {/if}
                </div>
                <div class="row-sub">Used when global engine is Antigravity</div>
              </div>
            </div>
            <div class="control-col">
              <div class="dir-input-group">
                <select
                  class="dark-sel"
                  value={antigravityModelSelectValue}
                  disabled={savingModel}
                  onchange={(e) => handleAntigravityModelSelectChange(e.currentTarget.value)}
                >
                  <option value="">Default ({antigravityDefaultLabel})</option>
                  {#if antigravityGroupedModels}
                    {#each antigravityGroupedModels as grp (grp.label)}
                      <optgroup label={grp.label}>
                        {#each grp.models as m (m.id)}
                          <option value={m.id}>{m.name}</option>
                        {/each}
                      </optgroup>
                    {/each}
                  {:else}
                    {#each antigravityAvailableModels as m (m.id)}
                      <option value={m.id}>{m.name}</option>
                    {/each}
                  {/if}
                  <option value="__custom__">
                    {effectiveBotAntigravityModel && !antigravityModelInList
                      ? `Custom (${effectiveBotAntigravityModel})`
                      : 'Custom model ID...'}
                  </option>
                </select>
                <button
                  class="dir-pick-btn"
                  type="button"
                  title="Refresh live model list"
                  aria-label="Refresh live model list"
                  disabled={store.loadingProviderModels}
                  onclick={() => store.loadProviderModels(true)}
                >
                  <RefreshCw size={14} class={store.loadingProviderModels ? 'spin' : ''} />
                </button>
              </div>
              {#if showCustomAntigravityModelInput}
                <input
                  class="dark-in selectable"
                  bind:value={antigravityModelDraft}
                  onblur={saveAntigravityModelOverride}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') e.currentTarget.blur();
                  }}
                  placeholder="Enter Antigravity ACP model ID"
                />
              {/if}
            </div>
          </div>

          <div class="card-row" class:align-top={showCustomPiModelInput}>
            <div class="row-left" class:align-top={showCustomPiModelInput}>
              <span class="ico-box"><Sparkles size={15} /></span>
              <div class="row-text">
                <div class="row-title runtime-title-row">
                  <span>Pi model</span>
                  {#if store.isPi}
                    <span class="rt-pill ok">Active</span>
                  {/if}
                </div>
                <div class="row-sub">Used when global engine is Pi</div>
              </div>
            </div>
            <div class="control-col">
              <div class="dir-input-group">
                <select
                  class="dark-sel"
                  value={piModelSelectValue}
                  disabled={savingModel}
                  onchange={(e) => handlePiModelSelectChange(e.currentTarget.value)}
                >
                  <option value="">Default ({piDefaultLabel})</option>
                  {#if piGroupedModels}
                    {#each piGroupedModels as grp (grp.label)}
                      <optgroup label={grp.label}>
                        {#each grp.models as m (m.id)}
                          <option value={m.id}>{m.name}</option>
                        {/each}
                      </optgroup>
                    {/each}
                  {:else}
                    {#each piAvailableModels as m (m.id)}
                      <option value={m.id}>{m.name}</option>
                    {/each}
                  {/if}
                  <option value="__custom__">
                    {effectiveBotPiModel && !piModelInList
                      ? `Custom (${effectiveBotPiModel})`
                      : 'Custom model ID...'}
                  </option>
                </select>
                <button
                  class="dir-pick-btn"
                  type="button"
                  title="Refresh live model list"
                  aria-label="Refresh live model list"
                  disabled={store.loadingProviderModels}
                  onclick={() => store.loadProviderModels(true)}
                >
                  <RefreshCw size={14} class={store.loadingProviderModels ? 'spin' : ''} />
                </button>
              </div>
              {#if showCustomPiModelInput}
                <input
                  class="dark-in selectable"
                  bind:value={piModelDraft}
                  onblur={savePiModelOverride}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') e.currentTarget.blur();
                  }}
                  placeholder="Enter Pi model ID (e.g. openai-codex/gpt-5.4)"
                />
              {/if}
            </div>
          </div>

          {#if bot.provider === 'claude_code' || bot.provider === 'antigravity' || bot.provider === 'pi' || store.isPi}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><FolderOpen size={15} /></span>
                <div class="row-text">
                  <div class="row-title">Working directory</div>
                  <div class="row-sub">Default workspace path for local agent tasks</div>
                </div>
              </div>
              <div class="control-col">
                <div class="dir-input-group">
                  <input
                    class="dark-in selectable"
                    bind:value={workingDirDraft}
                    onblur={saveWorkingDir}
                    onkeydown={(e) => {
                      if (e.key === 'Enter') e.currentTarget.blur();
                    }}
                    placeholder="/path/to/repo (optional)"
                  />
                  {#if canPickDirectory}
                    <button
                      class="dir-pick-btn"
                      type="button"
                      title="Choose folder"
                      aria-label="Choose working directory"
                      onclick={pickWorkingDir}
                    >
                      <FolderOpen size={14} />
                    </button>
                  {/if}
                </div>
              </div>
            </div>
          {/if}
        </div>

        <div class="sec-label">Bot's connectors</div>
        <div class="section-card">
          {#if store.botConnectors.length === 0}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Plug size={15} /></span>
                <div>
                  <div class="row-title">This Bot has no connectors yet</div>
                  <div class="row-sub">Connect an app as this Bot</div>
                </div>
              </div>
              <button
                class="pill-btn"
                onclick={() => {
                  addingConnector = !addingConnector;
                  if (!addingConnector) connectorQuery = '';
                }}
              >
                {addingConnector ? 'Done' : 'Add'}
              </button>
            </div>
          {:else}
            {#each store.botConnectors as c (c.id)}
              <div class="card-row">
                <div class="row-left">
                  <span class="ico-box"><Plug size={15} /></span>
                  <div>
                    <div class="row-title">{c.name}</div>
                    <div class="row-sub">{c.subtitle || c.category}</div>
                  </div>
                </div>
                <button class="icon-del" title="Remove connector" onclick={() => store.deleteBotConnector(c.id)}>
                  <Trash2 size={14} />
                </button>
              </div>
            {/each}
            <div class="card-footer">
              <button
                class="pill-btn"
                onclick={() => {
                  addingConnector = !addingConnector;
                  if (!addingConnector) connectorQuery = '';
                }}
              >
                {addingConnector ? 'Done' : 'Add connector'}
              </button>
            </div>
          {/if}

          {#if addingConnector}
            <div class="inline-picker-wrap">
              <div class="picker-search">
                <Search size={13} />
                <input
                  class="selectable"
                  placeholder="Search apps to connect..."
                  bind:value={connectorQuery}
                />
              </div>
              <div class="inline-picker">
                {#if availableConnectors.length === 0}
                  <span class="picker-empty">
                    {connectorQuery.trim()
                      ? 'No matching available apps.'
                      : 'All available apps are already connected.'}
                  </span>
                {:else}
                  {#each availableConnectors as app (app.id)}
                    <button
                      class="mini-app-btn"
                      onclick={async () => {
                        await store.addBotConnector(app);
                      }}
                    >
                      + {app.name}
                    </button>
                  {/each}
                {/if}
              </div>
            </div>
          {/if}
        </div>

        <div class="sec-label">Bot's Vault</div>
        <div class="section-card">
          {#if store.botVault.length === 0 && !addingVault}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Shield size={15} /></span>
                <div>
                  <div class="row-title">This Bot has no vault logins yet</div>
                  <div class="row-sub">Save a username and password</div>
                </div>
              </div>
              <button class="pill-btn" onclick={() => (addingVault = true)}>Add</button>
            </div>
          {:else}
            {#each store.botVault as v (v.id)}
              {#if editingVaultId === v.id}
                <div class="inline-form">
                  <input class="f-in selectable" placeholder="Label *" bind:value={editVaultLabel} />
                  <input class="f-in selectable" placeholder="URL (optional)" bind:value={editVaultUrl} />
                  <input class="f-in selectable" placeholder="Username / Email *" bind:value={editVaultUser} />
                  <input class="f-in selectable" type="password" placeholder="Password" bind:value={editVaultPass} />
                  <div class="edit-actions">
                    <button class="pill-ghost" onclick={() => (editingVaultId = null)}>Cancel</button>
                    <button
                      class="pill-white"
                      disabled={!canSaveVaultEdit || savingVaultEdit}
                      onclick={saveEditVault}
                    >
                      {savingVaultEdit ? 'Saving...' : 'Save changes'}
                    </button>
                  </div>
                </div>
              {:else}
                <div class="card-row">
                  <div class="row-left">
                    <span class="ico-box"><Shield size={15} /></span>
                    <div class="row-text">
                      <div class="row-title">{v.label}</div>
                      <div class="row-sub vault-sub-line">
                        <span>{v.username}</span>
                        {#if v.url}
                          <span class="dot-sep">·</span>
                          <span class="vault-url selectable">{v.url}</span>
                        {/if}
                        <span class="dot-sep">·</span>
                        <span class="vault-pass selectable">
                          {revealedVaultIds[v.id] ? v.password || '(empty)' : '••••••••'}
                        </span>
                      </div>
                    </div>
                  </div>
                  <div class="row-icon-actions">
                    <button
                      class="icon-act"
                      title={revealedVaultIds[v.id] ? 'Hide password' : 'Reveal password'}
                      aria-label={revealedVaultIds[v.id] ? 'Hide password' : 'Reveal password'}
                      onclick={() => toggleRevealVault(v.id)}
                    >
                      {#if revealedVaultIds[v.id]}
                        <EyeOff size={14} />
                      {:else}
                        <Eye size={14} />
                      {/if}
                    </button>
                    <button
                      class="icon-act"
                      title="Copy password"
                      aria-label="Copy password"
                      onclick={() => store.copyText(v.password, 'Password copied')}
                    >
                      <Copy size={14} />
                    </button>
                    <button
                      class="icon-act"
                      title="Edit login"
                      aria-label="Edit login"
                      onclick={() => startEditVault(v)}
                    >
                      <Pencil size={14} />
                    </button>
                    <button
                      class="icon-del"
                      title="Delete login"
                      aria-label="Delete login"
                      onclick={() => store.deleteVaultEntry(v.id)}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>
              {/if}
            {/each}
            {#if !addingVault}
              <div class="card-footer">
                <button class="pill-btn" onclick={() => (addingVault = true)}>Add login</button>
              </div>
            {/if}
          {/if}

          {#if addingVault}
            <div class="inline-form">
              <input class="f-in selectable" placeholder="Label (e.g. Staging Admin) *" bind:value={vaultLabel} />
              <input class="f-in selectable" placeholder="URL (optional)" bind:value={vaultUrl} />
              <input class="f-in selectable" placeholder="Username / Email *" bind:value={vaultUser} />
              <input class="f-in selectable" type="password" placeholder="Password" bind:value={vaultPass} />
              <div class="edit-actions">
                <button class="pill-ghost" onclick={() => (addingVault = false)}>Cancel</button>
                <button class="pill-white" disabled={!canSaveVault} onclick={saveVault}>Save login</button>
              </div>
            </div>
          {/if}
        </div>

        <div class="sec-label danger-label">Bot Management &amp; Danger Zone</div>
        <div class="section-card danger-card">
          <div class="card-row">
            <div class="row-left">
              <span class="ico-box"><Copy size={15} /></span>
              <div class="row-text">
                <div class="row-title">Duplicate Bot</div>
                <div class="row-sub">Create a copy with the same settings, prompt, and skills</div>
              </div>
            </div>
            <button class="pill-btn" disabled={duplicating} onclick={handleDuplicate}>
              <Copy size={13} />
              <span>{duplicating ? 'Duplicating...' : 'Duplicate'}</span>
            </button>
          </div>

          <div class="card-row">
            <div class="row-left">
              <span class="ico-box">
                {#if bot.hidden}
                  <RotateCcw size={15} />
                {:else}
                  <EyeOff size={15} />
                {/if}
              </span>
              <div class="row-text">
                <div class="row-title">{bot.hidden ? 'Restore to sidebar' : 'Hide from sidebar'}</div>
                <div class="row-sub">
                  {bot.hidden
                    ? 'Show this Bot in the sidebar again'
                    : 'Hide this Bot without deleting its chat history'}
                </div>
              </div>
            </div>
            {#if bot.hidden}
              <button class="pill-btn" onclick={() => store.unhideBot(bot.id)}>
                <RotateCcw size={13} />
                <span>Restore</span>
              </button>
            {:else}
              <button class="pill-btn" onclick={() => store.updateBot(bot.id, { hidden: true })}>
                <EyeOff size={13} />
                <span>Hide</span>
              </button>
            {/if}
          </div>

          <div class="card-row">
            <div class="row-left">
              <span class="ico-box danger-ico"><Eraser size={15} /></span>
              <div class="row-text">
                <div class="row-title">Clear chat history</div>
                <div class="row-sub">Remove all messages in this Bot's direct conversation</div>
              </div>
            </div>
            <div class="row-icon-actions">
              {#if confirmingClear}
                <button class="pill-ghost" onclick={() => (confirmingClear = false)}>Cancel</button>
              {/if}
              <button
                class="pill-btn danger-btn"
                disabled={clearingHistory}
                onclick={handleClearHistory}
              >
                <Eraser size={13} />
                <span>
                  {clearingHistory
                    ? 'Clearing...'
                    : confirmingClear
                      ? 'Confirm clear'
                      : 'Clear history'}
                </span>
              </button>
            </div>
          </div>

          <div class="card-row">
            <div class="row-left">
              <span class="ico-box danger-ico"><Trash2 size={15} /></span>
              <div class="row-text">
                <div class="row-title">Delete Bot</div>
                <div class="row-sub">Permanently remove this Bot and all of its messages</div>
              </div>
            </div>
            <button class="pill-btn danger-solid" onclick={() => (store.deleteTarget = bot)}>
              <Trash2 size={13} />
              <span>Delete Bot</span>
            </button>
          </div>
        </div>

      <!-- KNOWLEDGE TAB -->
      {:else}
        <div class="sec-label">Skills</div>
        <div class="section-card">
          {#if store.skills.length === 0 && !addingSkill}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><BookOpen size={15} /></span>
                <div>
                  <div class="row-title">No skills yet</div>
                  <div class="row-sub">Skills teach this Bot how to handle repeated tasks</div>
                </div>
              </div>
              <button class="pill-btn" onclick={() => (addingSkill = true)}>Add</button>
            </div>
          {:else}
            {#each store.skills as sk (sk.id)}
              {#if editingSkillId === sk.id}
                <div class="inline-form">
                  <input class="f-in selectable" placeholder="Skill name *" bind:value={editSkillName} />
                  <input class="f-in selectable" placeholder="Short description" bind:value={editSkillDesc} />
                  <textarea
                    class="field-ta selectable"
                    rows="3"
                    placeholder="Step-by-step instructions..."
                    bind:value={editSkillInst}
                  ></textarea>
                  <div class="edit-actions">
                    <button class="pill-ghost" onclick={() => (editingSkillId = null)}>Cancel</button>
                    <button
                      class="pill-white"
                      disabled={!canSaveSkillEdit || savingSkillEdit}
                      onclick={saveEditSkill}
                    >
                      <Check size={13} />
                      <span>{savingSkillEdit ? 'Saving...' : 'Save skill'}</span>
                    </button>
                  </div>
                </div>
              {:else}
                <div class="card-row">
                  <div class="row-left">
                    <span class="ico-box"><BookOpen size={15} /></span>
                    <div>
                      <div class="row-title">{sk.name}</div>
                      <div class="row-sub">{sk.description || sk.instructions}</div>
                    </div>
                  </div>
                  <div class="skill-right">
                    <button
                      class="pill-btn"
                      onclick={() => store.toggleSkill(sk)}
                    >
                      {sk.enabled ? 'Enabled' : 'Paused'}
                    </button>
                    <button
                      class="icon-act"
                      title="Edit skill"
                      aria-label="Edit skill"
                      onclick={() => startEditSkill(sk)}
                    >
                      <Pencil size={14} />
                    </button>
                    <button
                      class="icon-del"
                      title="Delete skill"
                      aria-label="Delete skill"
                      onclick={() => store.deleteSkill(sk.id)}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>
              {/if}
            {/each}
            {#if !addingSkill}
              <div class="card-footer">
                <button class="pill-btn" onclick={() => (addingSkill = true)}>Add skill</button>
              </div>
            {/if}
          {/if}

          {#if addingSkill}
            <div class="inline-form">
              <input class="f-in selectable" placeholder="Skill name *" bind:value={skillName} />
              <input class="f-in selectable" placeholder="Short description" bind:value={skillDesc} />
              <textarea class="field-ta selectable" rows="3" placeholder="Step-by-step instructions..." bind:value={skillInst}></textarea>
              <div class="edit-actions">
                <button class="pill-ghost" onclick={() => (addingSkill = false)}>Cancel</button>
                <button class="pill-white" disabled={!canSaveSkill} onclick={saveSkill}>Save skill</button>
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .settings-view {
    flex: 1;
    min-width: 0;
    height: 100%;
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }

  .banner {
    height: 124px;
    width: 100%;
    position: relative;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .banner-controls {
    position: absolute;
    top: 12px;
    right: 14px;
    display: flex;
    align-items: center;
    gap: 8px;
    -webkit-app-region: no-drag;
  }

  .private-anchor {
    position: relative;
  }

  .banner-pill {
    height: 36px;
    padding: 0 14px;
    border-radius: 999px;
    background: rgba(24, 24, 26, 0.82);
    backdrop-filter: blur(12px);
    color: #f0f0f0;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 500;
  }

  .banner-close {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: rgba(24, 24, 26, 0.82);
    backdrop-filter: blur(12px);
    color: #f0f0f0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .settings-body {
    padding: 0 32px 40px;
    max-width: 740px;
    width: 100%;
    margin: 0 auto;
  }

  .avatar-overlap {
    margin-top: -36px;
    margin-bottom: 10px;
    position: relative;
    z-index: 2;
  }

  .avatar-edit-btn {
    border-radius: 18px;
    transition: transform 0.14s ease;
  }

  .avatar-edit-btn:hover {
    transform: scale(1.04);
  }

  .avatar-picker-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 12px;
    margin-bottom: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .picker-shapes,
  .picker-colors {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }

  .p-shape {
    padding: 4px;
    border-radius: 9px;
    border: 1px solid transparent;
  }

  .p-shape.sel {
    border-color: var(--accent-color);
    background: var(--bg-surface-hover);
  }

  .p-swatch {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid transparent;
  }

  .p-swatch.sel {
    box-shadow: 0 0 0 2px var(--bg-surface), 0 0 0 3.5px var(--text-strong);
  }

  .bot-title-row {
    display: flex;
    align-items: center;
    min-height: 34px;
  }

  .bot-title-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 2px 6px 2px 0;
    border-radius: 8px;
    text-align: left;
  }

  .bot-title-btn:hover .title-edit-ico {
    opacity: 1;
  }

  .title-edit-ico {
    color: var(--text-secondary);
    opacity: 0.45;
    display: flex;
    transition: opacity 0.12s ease;
  }

  .bot-title {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.01em;
  }

  .bot-title-input {
    font-size: 22px;
    font-weight: 600;
    color: var(--text-strong);
    background: var(--bg-surface);
    border: 1px solid var(--accent-color);
    border-radius: 10px;
    padding: 4px 10px;
    outline: none;
    width: 100%;
    max-width: 380px;
  }

  .bot-privacy {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    font-size: 13.5px;
    color: var(--text-secondary);
    flex-wrap: wrap;
  }

  .control-col {
    width: 292px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 8px;
  }

  .tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 20px;
    margin-bottom: 22px;
  }

  .tab-btn {
    padding: 6px 14px;
    border-radius: 999px;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .tab-btn:hover {
    color: var(--text-strong);
  }

  .tab-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .sec-label {
    font-size: 13px;
    color: var(--text-secondary);
    margin: 18px 0 10px;
  }

  .danger-label {
    color: #f87171;
  }

  .section-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    overflow: hidden;
  }

  .danger-card {
    border-color: rgba(229, 57, 69, 0.28);
  }

  .info-text {
    font-size: 13.5px;
    color: var(--text-primary);
    margin-top: 3px;
    line-height: 1.45;
  }

  .info-text.muted {
    color: var(--text-muted);
  }

  .prompt-preview {
    margin: 6px 0 0;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 220px;
    overflow-y: auto;
  }

  .card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .card-row:last-child {
    border-bottom: none;
  }

  .row-left {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 0;
  }

  .row-left > div,
  .row-text {
    min-width: 0;
    flex: 1;
  }

  .card-row.align-top,
  .row-left.align-top {
    align-items: flex-start;
  }

  .vault-sub-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .dot-sep {
    opacity: 0.5;
  }

  .vault-url {
    color: var(--accent-color);
  }

  .vault-pass {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .ico-box {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .ico-box.danger-ico {
    background: rgba(229, 57, 69, 0.14);
    color: #f87171;
  }

  .row-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .row-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
    margin-top: 2px;
    line-height: 1.4;
    overflow-wrap: break-word;
  }

  .pill-btn {
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pill-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
  }

  .pill-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .danger-btn {
    color: #f87171;
    background: rgba(229, 57, 69, 0.14);
    border-color: rgba(229, 57, 69, 0.28);
  }

  .danger-btn:hover:not(:disabled) {
    background: rgba(229, 57, 69, 0.22);
  }

  .danger-solid {
    background: #e53945;
    border-color: transparent;
    color: #ffffff;
  }

  .danger-solid:hover:not(:disabled) {
    background: #f04450;
  }

  .card-footer {
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
  }

  .inline-picker-wrap {
    border-top: 1px solid var(--border-subtle);
    padding: 10px 14px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .picker-search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    color: var(--text-secondary);
  }

  .picker-search input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-size: 12.5px;
    color: var(--text-strong);
  }

  .inline-picker {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    max-height: 180px;
    overflow-y: auto;
  }

  .picker-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 4px 2px;
  }

  .mini-app-btn {
    padding: 6px 12px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    font-size: 12.5px;
    color: var(--text-strong);
  }

  .mini-app-btn:hover {
    background: var(--bg-surface-active);
  }

  .edit-box,
  .inline-form {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .inline-form {
    border: none;
    border-radius: 0;
    border-top: 1px solid var(--border-subtle);
  }

  .field-lbl {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .f-in,
  .field-ta {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    padding: 9px 11px;
    font-size: 13.5px;
    color: var(--text-strong);
    outline: none;
    resize: vertical;
  }

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .pill-ghost {
    padding: 7px 14px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 13px;
  }

  .pill-white {
    padding: 7px 16px;
    border-radius: 999px;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .pill-white:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .skill-right,
  .row-icon-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .icon-act {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .icon-act:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .icon-del {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .icon-del:hover {
    color: #f04d58;
    background: rgba(240, 77, 88, 0.1);
  }

  .runtime-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .rt-pill {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
  }

  .rt-pill.ok {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
  }

  .rt-pill.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .rt-pill.muted {
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .dir-input-group {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
  }

  .dir-pick-btn {
    height: 32px;
    width: 32px;
    border-radius: 9px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .dir-pick-btn:hover {
    background: var(--bg-surface-active);
  }

  .dark-sel,
  .dark-in {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 9px;
    padding: 0 11px;
    height: 32px;
    font-size: 13px;
    color: var(--text-strong);
    outline: none;
    width: 100%;
    max-width: none;
    min-width: 0;
    box-sizing: border-box;
  }

  .dir-input-group .dark-sel,
  .dir-input-group .dark-in {
    flex: 1;
    min-width: 0;
    width: auto;
    max-width: none;
  }

  .dark-sel:focus,
  .dark-in:focus {
    border-color: var(--accent-color);
  }

  @media (max-width: 640px) {
    .settings-body {
      padding: 0 18px 32px;
    }

    .card-row {
      flex-wrap: wrap;
      gap: 12px;
    }

    .row-left {
      flex: 1 1 200px;
    }

    .control-col {
      width: 100%;
    }
  }
</style>
