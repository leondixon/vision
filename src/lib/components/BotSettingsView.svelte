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
    Sparkles,
    ArrowLeft,
    ThumbsUp,
    ThumbsDown,
    Terminal
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import SharePopover from './SharePopover.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import { BOT_SHAPES, BOT_SWATCHES, getEffectiveSwatch } from '../colors';
  import {
    getBotClaudeModel,
    getAntigravityModels,
    getDefaultAntigravityModelLabel,
    groupAntigravityModels
  } from '../models';
  import type { Skill, VaultEntry } from '../types';
  import { REX_EFFORT_LEVELS } from '../types';

  let shareOpen = $state(false);
  let editingAvatar = $state(false);
  let editingName = $state(false);
  let nameDraft = $state('');
  let savingName = $state(false);

  let editingAbout = $state(false);
  let descDraft = $state('');
  let promptDraft = $state('');
  let savingAbout = $state(false);
  let antigravityModelDraft = $state('');
  let customAntigravityModelMode = $state(false);
  let rexCommandDraft = $state('claude');
  let savingRexOverride = $state(false);
  let customRexCommandMode = $state(false);
  let workingDirDraft = $state('');
  let savingModel = $state(false);
  let savingProvider = $state(false);
  let savingWorkingDir = $state(false);

  let addingConnector = $state(false);
  let connectorQuery = $state('');

  let addingVault = $state(false);
  let vaultLabel = $state('');
  let vaultUrl = $state('');
  let vaultUser = $state('');
  let vaultPass = $state('');
  let savingVault = $state(false);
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
  let savingSkill = $state(false);

  let editingSkillId = $state<string | null>(null);
  let editSkillName = $state('');
  let editSkillDesc = $state('');
  let editSkillInst = $state('');
  let savingSkillEdit = $state(false);

  let addingLesson = $state(false);
  let lessonText = $state('');
  let lessonPolarity = $state<'positive' | 'negative'>('negative');
  let lessonScope = $state<'bot' | 'all'>('bot');
  let lessonCategory = $state('general');
  let savingLesson = $state(false);

  let confirmingClear = $state(false);
  let clearingHistory = $state(false);
  let duplicating = $state(false);

  const bot = $derived(store.activeBot);
  const swatch = $derived(
    getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent)
  );
  const antigravityProviderGroup = $derived(getAntigravityModels(store.providerModels));
  const antigravityAvailableModels = $derived(antigravityProviderGroup?.models ?? []);
  const antigravityGroupedModels = $derived(
    store.botSettingsTab === 'general' ? groupAntigravityModels(antigravityAvailableModels) : null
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
    getDefaultAntigravityModelLabel(store.settings, store.providerModels)
  );
  const botRuntimeCheck = $derived(store.integrationStatus?.antigravity ?? null);
  const botProvider = $derived(
    bot?.provider === 'rex' || bot?.provider === 'claude_code' ? bot.provider : 'antigravity'
  );
  const isRexProvider = $derived(botProvider === 'rex');
  const rexUsesClaude = $derived(['', 'claude'].includes((bot?.rex_command || '').trim().toLowerCase()));
  const botRexModel = $derived(bot?.rex_model ?? '');
  const botRexEffort = $derived(bot?.rex_effort ?? '');
  const isClaudeProvider = $derived(botProvider === 'claude_code');
  const claudeRuntimeCheck = $derived(store.integrationStatus?.claude_code ?? null);
  const claudeModels = $derived(store.providerModels?.claude_code?.models ?? []);
  const botClaudeModel = $derived(bot ? getBotClaudeModel(bot, store.providerModels) : '');
  const effectiveRexCommand = $derived((bot?.rex_command || '').trim());
  const rexCommandIsPreset = $derived(
    effectiveRexCommand === 'claude' ||
      effectiveRexCommand === 'agy' ||
      effectiveRexCommand === 'zsh'
  );
  const showCustomRexCommandInput = $derived(
    customRexCommandMode || (Boolean(effectiveRexCommand) && !rexCommandIsPreset)
  );
  const rexCommandSelectValue = $derived(
    showCustomRexCommandInput
      ? '__custom__'
      : rexCommandIsPreset
        ? effectiveRexCommand
        : 'claude'
  );
  const rexStatus = $derived(store.rexStatus);
  const rexConnected = $derived(Boolean(rexStatus?.available && rexStatus?.server_running));

  const availableConnectors = $derived.by(() => {
    if (!addingConnector) return [];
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
  const canSaveLesson = $derived(lessonText.trim().length > 0);
  const canPickDirectory = typeof window !== 'undefined' && !!window.clankers?.pickDirectory;

  let lastBotId = '';
  $effect(() => {
    const currentId = bot?.id ?? '';
    antigravityModelDraft = effectiveBotAntigravityModel;
    rexCommandDraft = effectiveRexCommand || 'claude';
    workingDirDraft = bot?.working_dir ?? '';
    if (currentId !== lastBotId) {
      lastBotId = currentId;
      editingName = false;
      editingAvatar = false;
      editingAbout = false;
      addingConnector = false;
      connectorQuery = '';
      addingVault = false;
      editingVaultId = null;
      addingSkill = false;
      editingSkillId = null;
      addingLesson = false;
      lessonText = '';
      confirmingClear = false;
      customAntigravityModelMode = false;
      customRexCommandMode = false;
      if (currentId) {
        void store.loadBotLessons(currentId);
      }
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

  async function handleProviderChange(nextVal: string) {
    if (!bot || savingProvider) return;
    const nextProvider = nextVal === 'rex' || nextVal === 'claude_code' ? nextVal : 'antigravity';
    if (nextProvider === botProvider) return;
    savingProvider = true;
    try {
      const patch: { provider: string; rex_command?: string } = { provider: nextProvider };
      if (nextProvider === 'rex' && !bot.rex_command?.trim()) {
        patch.rex_command = 'claude';
        rexCommandDraft = 'claude';
        customRexCommandMode = false;
      }
      await store.updateBot(bot.id, patch);
    } finally {
      savingProvider = false;
    }
  }

  async function handleClaudeModelChange(val: string) {
    if (!bot || savingModel) return;
    const next = val.trim() || null;
    if (next === (bot.model ?? null)) return;
    savingModel = true;
    try {
      await store.updateBot(bot.id, { model: next });
    } finally {
      savingModel = false;
    }
  }

  async function handleRexCommandSelectChange(val: string) {
    if (!bot || savingProvider) return;
    if (val === '__custom__') {
      customRexCommandMode = true;
      return;
    }
    customRexCommandMode = false;
    rexCommandDraft = val;
    if (val === (bot.rex_command ?? null)) return;
    savingProvider = true;
    try {
      await store.updateBot(bot.id, { rex_command: val });
    } finally {
      savingProvider = false;
    }
  }

  async function saveRexOverride(field: 'rex_model' | 'rex_effort', raw: string) {
    if (!bot || savingRexOverride) return;
    const next = raw.trim() || null;
    if (next === (bot[field] ?? null)) return;
    savingRexOverride = true;
    try {
      await store.updateBot(bot.id, { [field]: next });
    } finally {
      savingRexOverride = false;
    }
  }

  async function saveCustomRexCommand() {
    if (!bot || savingProvider) return;
    const next = rexCommandDraft.trim() || 'claude';
    if (next === (bot.rex_command ?? null)) return;
    savingProvider = true;
    try {
      await store.updateBot(bot.id, { rex_command: next });
    } finally {
      savingProvider = false;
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
    if (!bot || savingAbout) return;
    savingAbout = true;
    try {
      await store.updateBot(bot.id, {
        description: descDraft.trim(),
        system_prompt: promptDraft.trim()
      });
      editingAbout = false;
      store.showToast('Bot details saved');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save Bot details');
    } finally {
      savingAbout = false;
    }
  }

  function toggleRevealVault(id: string) {
    revealedVaultIds = { ...revealedVaultIds, [id]: !revealedVaultIds[id] };
  }

  async function saveVault() {
    if (!bot || !canSaveVault || savingVault) return;
    savingVault = true;
    try {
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
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save login');
    } finally {
      savingVault = false;
    }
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
    if (!canSaveSkill || savingSkill) return;
    savingSkill = true;
    try {
      await store.createSkill(skillName.trim(), skillDesc.trim(), skillInst.trim());
      skillName = '';
      skillDesc = '';
      skillInst = '';
      addingSkill = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create skill');
    } finally {
      savingSkill = false;
    }
  }

  async function saveLesson() {
    if (!bot || !canSaveLesson || savingLesson) return;
    savingLesson = true;
    try {
      await store.createLesson({
        bot_id: lessonScope === 'bot' ? bot.id : null,
        polarity: lessonPolarity,
        lesson: lessonText.trim(),
        category: lessonCategory.trim() || 'general',
        enabled: true
      });
      lessonText = '';
      lessonCategory = 'general';
      addingLesson = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save lesson');
    } finally {
      savingLesson = false;
    }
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
      {#if store.botSettingsReturnView === 'all_agents' || store.botSettingsReturnView === 'thread'}
        <button
          type="button"
          class="banner-pill banner-back"
          title="Go back"
          onclick={() => store.closeBotSettings()}
        >
          <ArrowLeft size={14} />
          <span>
            {store.botSettingsReturnView === 'all_agents'
              ? 'Back to All Agents'
              : 'Back to thread'}
          </span>
        </button>
      {/if}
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
          onclick={() => store.closeBotSettings()}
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
                e.preventDefault();
                e.stopPropagation();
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
              <button class="pill-ghost" disabled={savingAbout} onclick={() => (editingAbout = false)}>Cancel</button>
              <button class="pill-white" disabled={savingAbout} onclick={saveAbout}>
                {savingAbout ? 'Saving...' : 'Save'}
              </button>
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
              <span class="ico-box"><Terminal size={15} /></span>
              <div class="row-text">
                <label class="row-title" for="bot-provider-select">Runtime / Provider</label>
                <div class="row-sub">Choose Antigravity ACP, Claude Code (your Claude subscription) or Superlogical Rex terminal blocks</div>
              </div>
            </div>
            <div class="control-col">
              <select
                id="bot-provider-select"
                class="dark-sel"
                value={botProvider}
                disabled={savingProvider}
                onchange={(e) => handleProviderChange(e.currentTarget.value)}
              >
                <option value="antigravity">Antigravity ACP</option>
                <option value="claude_code">Claude Code (subscription)</option>
                <option value="rex">Superlogical Rex (Terminal)</option>
              </select>
            </div>
          </div>

          {#if isClaudeProvider}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Sparkles size={15} /></span>
                <div class="row-text">
                  <div class="row-title runtime-title-row">
                    <label for="bot-claude-model-select">Model</label>
                    {#if claudeRuntimeCheck}
                      {#if claudeRuntimeCheck.available}
                        <span class="rt-pill ok">
                          {claudeRuntimeCheck.version
                            ? `Claude Code v${claudeRuntimeCheck.version.replace(/^v/, '').split(' ')[0]}`
                            : 'Claude Code Ready'}
                        </span>
                      {:else}
                        <span class="rt-pill warn" title={claudeRuntimeCheck.detail}>Claude Code not ready</span>
                      {/if}
                    {/if}
                  </div>
                  <div class="row-sub">Claude Code model for this persona, billed to your Claude subscription</div>
                </div>
              </div>
              <div class="control-col">
                <select
                  id="bot-claude-model-select"
                  class="dark-sel"
                  value={botClaudeModel}
                  disabled={savingModel}
                  onchange={(e) => handleClaudeModelChange(e.currentTarget.value)}
                >
                  <option value="">
                    Default ({store.settings.claude_model || 'Claude Code default'})
                  </option>
                  {#each claudeModels as m (m.id)}
                    <option value={m.id}>{m.name}</option>
                  {/each}
                </select>
              </div>
            </div>
          {:else if isRexProvider}
            <div class="card-row" class:align-top={showCustomRexCommandInput}>
              <div class="row-left" class:align-top={showCustomRexCommandInput}>
                <span class="ico-box"><Terminal size={15} /></span>
                <div class="row-text">
                  <div class="row-title runtime-title-row">
                    <label for="bot-rex-cli-select">Agent CLI</label>
                    {#if rexStatus}
                      {#if rexConnected}
                        <span class="rt-pill ok">
                          {rexStatus.version
                            ? `Rex v${rexStatus.version.replace(/^v/, '')}`
                            : 'Rex Ready'}
                        </span>
                      {:else}
                        <span class="rt-pill warn" title={rexStatus.error || 'Rex server not detected'}>
                          Rex not detected
                        </span>
                      {/if}
                    {/if}
                  </div>
                  <div class="row-sub">CLI agent launched inside Superlogical Rex terminal blocks</div>
                </div>
              </div>
              <div class="control-col">
                <select
                  id="bot-rex-cli-select"
                  class="dark-sel"
                  value={rexCommandSelectValue}
                  disabled={savingProvider}
                  onchange={(e) => handleRexCommandSelectChange(e.currentTarget.value)}
                >
                  <option value="claude">Claude Code (claude)</option>
                  <option value="agy">Antigravity CLI (agy)</option>
                  <option value="zsh">Shell (zsh)</option>
                  <option value="__custom__">
                    {effectiveRexCommand && !rexCommandIsPreset
                      ? `Custom (${effectiveRexCommand})`
                      : 'Custom command...'}
                  </option>
                </select>
                {#if showCustomRexCommandInput}
                  <input
                    class="dark-in selectable"
                    aria-label="Custom Rex agent CLI command"
                    bind:value={rexCommandDraft}
                    onblur={saveCustomRexCommand}
                    onkeydown={(e) => {
                      if (e.key === 'Enter') e.currentTarget.blur();
                    }}
                    placeholder="Enter CLI command (e.g. codex, aider)"
                  />
                {/if}
              </div>
            </div>
          {#if rexUsesClaude}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Sparkles size={15} /></span>
                <div class="row-text">
                  <div class="row-title"><label for="bot-rex-model-select">Model (Claude Code)</label></div>
                  <div class="row-sub">Passed to claude --model when this bot's Rex block starts</div>
                </div>
              </div>
              <div class="control-col">
                <select
                  id="bot-rex-model-select"
                  class="dark-sel"
                  value={botRexModel}
                  disabled={savingRexOverride}
                  onchange={(e) => saveRexOverride('rex_model', e.currentTarget.value)}
                >
                  <option value="">
                    Default ({store.settings.claude_model || 'Claude Code default'})
                  </option>
                  {#each claudeModels as m (m.id)}
                    <option value={m.id}>{m.name}</option>
                  {/each}
                </select>
              </div>
            </div>
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Sparkles size={15} /></span>
                <div class="row-text">
                  <div class="row-title"><label for="bot-rex-effort-select">Effort</label></div>
                  <div class="row-sub">Passed to claude --effort when this bot's Rex block starts</div>
                </div>
              </div>
              <div class="control-col">
                <select
                  id="bot-rex-effort-select"
                  class="dark-sel"
                  value={botRexEffort}
                  disabled={savingRexOverride}
                  onchange={(e) => saveRexOverride('rex_effort', e.currentTarget.value)}
                >
                  <option value="">Claude Code default</option>
                  {#each REX_EFFORT_LEVELS as level (level)}
                    <option value={level}>{level}</option>
                  {/each}
                </select>
              </div>
            </div>
          {/if}
          {:else}
            <div class="card-row" class:align-top={showCustomAntigravityModelInput}>
              <div class="row-left" class:align-top={showCustomAntigravityModelInput}>
                <span class="ico-box"><Sparkles size={15} /></span>
                <div class="row-text">
                  <div class="row-title runtime-title-row">
                    <span>Model</span>
                    {#if botRuntimeCheck}
                      {#if botRuntimeCheck.available}
                        <span class="rt-pill ok">
                          {botRuntimeCheck.version
                            ? `ACP v${botRuntimeCheck.version.replace(/^v/, '')}`
                            : 'ACP Ready'}
                        </span>
                      {:else}
                        <span class="rt-pill warn" title={botRuntimeCheck.detail}>ACP not detected</span>
                      {/if}
                    {/if}
                  </div>
                  <div class="row-sub">Antigravity ACP model for this persona</div>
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
          {/if}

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
                <button class="pill-ghost" disabled={savingVault} onclick={() => (addingVault = false)}>Cancel</button>
                <button class="pill-white" disabled={!canSaveVault || savingVault} onclick={saveVault}>
                  {savingVault ? 'Saving...' : 'Save login'}
                </button>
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
                <button class="pill-ghost" disabled={savingSkill} onclick={() => (addingSkill = false)}>Cancel</button>
                <button class="pill-white" disabled={!canSaveSkill || savingSkill} onclick={saveSkill}>
                  {savingSkill ? 'Saving...' : 'Save skill'}
                </button>
              </div>
            </div>
          {/if}
        </div>

        <div class="sec-label">Learned Lessons</div>
        <div class="section-card" role="region" aria-label="Learned lessons">
          {#if store.botLessons.length === 0 && !addingLesson}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Sparkles size={15} /></span>
                <div>
                  <div class="row-title">No learned lessons yet</div>
                  <div class="row-sub">
                    Use 👍 / 👎 on any bot message or add a rule here to adapt behavior on the very next turn.
                  </div>
                </div>
              </div>
              <button
                type="button"
                class="pill-btn"
                onclick={() => (addingLesson = true)}
              >
                Add lesson
              </button>
            </div>
          {:else}
            {#each store.botLessons as ls (ls.id)}
              <div class="card-row" class:lesson-disabled={!ls.enabled}>
                <div class="row-left">
                  <span
                    class="ico-box"
                    class:lesson-pos-ico={ls.polarity === 'positive'}
                    class:lesson-neg-ico={ls.polarity !== 'positive'}
                    aria-hidden="true"
                  >
                    {#if ls.polarity === 'positive'}
                      <ThumbsUp size={14} />
                    {:else}
                      <ThumbsDown size={14} />
                    {/if}
                  </span>
                  <div class="row-text">
                    <div class="row-title lesson-title-row">
                      <span
                        class="lesson-badge"
                        class:pos={ls.polarity === 'positive'}
                        class:neg={ls.polarity !== 'positive'}
                      >
                        {ls.polarity === 'positive' ? 'Do' : 'Avoid'}
                      </span>
                      <span class="lesson-scope-tag">
                        {#if ls.project_id}
                          {@const projName = store.projects.find((p) => p.id === ls.project_id)?.name}
                          Project: {projName || ls.project_id}
                        {:else}
                          {ls.bot_id ? 'This bot' : 'All bots'}
                        {/if}
                      </span>
                      {#if ls.applied_count > 0}
                        <span class="lesson-meta-tag">Applied {ls.applied_count}×</span>
                      {/if}
                    </div>
                    <div class="row-sub lesson-body selectable">{ls.lesson}</div>
                  </div>
                </div>
                <div class="skill-right">
                  <button
                    type="button"
                    class="pill-btn"
                    role="switch"
                    aria-checked={ls.enabled}
                    aria-label={ls.enabled ? `Pause lesson: ${ls.lesson}` : `Enable lesson: ${ls.lesson}`}
                    onclick={() => store.toggleLesson(ls)}
                  >
                    {ls.enabled ? 'Active' : 'Paused'}
                  </button>
                  <button
                    type="button"
                    class="icon-del"
                    title="Delete lesson"
                    aria-label={`Delete lesson: ${ls.lesson}`}
                    onclick={() => store.deleteLesson(ls.id)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            {/each}
            {#if !addingLesson}
              <div class="card-footer">
                <button
                  type="button"
                  class="pill-btn"
                  onclick={() => (addingLesson = true)}
                >
                  Add lesson
                </button>
              </div>
            {/if}
          {/if}

          {#if addingLesson}
            <div class="inline-form">
              <div class="lesson-form-controls">
                <div class="lesson-seg" role="group" aria-label="Lesson polarity">
                  <button
                    type="button"
                    class="lesson-seg-btn"
                    class:active={lessonPolarity === 'negative'}
                    aria-pressed={lessonPolarity === 'negative'}
                    onclick={() => (lessonPolarity = 'negative')}
                  >
                    Avoid / Fix
                  </button>
                  <button
                    type="button"
                    class="lesson-seg-btn"
                    class:active={lessonPolarity === 'positive'}
                    aria-pressed={lessonPolarity === 'positive'}
                    onclick={() => (lessonPolarity = 'positive')}
                  >
                    Do / Reinforce
                  </button>
                </div>

                <div class="lesson-seg" role="group" aria-label="Lesson scope">
                  <button
                    type="button"
                    class="lesson-seg-btn"
                    class:active={lessonScope === 'bot'}
                    aria-pressed={lessonScope === 'bot'}
                    onclick={() => (lessonScope = 'bot')}
                  >
                    This bot
                  </button>
                  <button
                    type="button"
                    class="lesson-seg-btn"
                    class:active={lessonScope === 'all'}
                    aria-pressed={lessonScope === 'all'}
                    onclick={() => (lessonScope = 'all')}
                  >
                    All bots
                  </button>
                </div>
              </div>

              <label class="sr-only" for="new-lesson-input">Lesson rule</label>
              <input
                id="new-lesson-input"
                type="text"
                class="f-in selectable"
                placeholder={lessonPolarity === 'positive'
                  ? 'e.g., Always include exact file paths and test commands'
                  : 'e.g., Never skip running cargo test before declaring done'}
                bind:value={lessonText}
                onkeydown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void saveLesson();
                  } else if (e.key === 'Escape') {
                    e.preventDefault();
                    addingLesson = false;
                  }
                }}
              />
              <div class="edit-actions">
                <button
                  type="button"
                  class="pill-ghost"
                  disabled={savingLesson}
                  onclick={() => (addingLesson = false)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  class="pill-white"
                  disabled={!canSaveLesson || savingLesson}
                  onclick={() => void saveLesson()}
                >
                  {savingLesson ? 'Saving...' : 'Save lesson'}
                </button>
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

  .banner-back {
    position: absolute;
    top: 12px;
    left: 16px;
    border: 1px solid rgba(255, 255, 255, 0.14);
    cursor: pointer;
    -webkit-app-region: no-drag;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .banner-back:hover {
    background: rgba(24, 24, 26, 0.94);
    border-color: rgba(255, 255, 255, 0.28);
  }

  .private-anchor {
    position: relative;
  }

  .banner-pill {
    height: 36px;
    padding: 0 14px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.86);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #f5f5f5;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .banner-pill:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.2);
  }

  .banner-close {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: rgba(31, 31, 33, 0.86);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #f5f5f5;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .banner-close:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.2);
  }

  .settings-body {
    padding: 0 28px 44px;
    max-width: 780px;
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
    border: 1px solid var(--border-subtle);
    border-radius: 18px;
    padding: 14px;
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
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    margin-top: 20px;
    margin-bottom: 22px;
    flex-wrap: wrap;
  }

  .tab-btn {
    height: 32px;
    padding: 0 14px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.14s ease, color 0.14s ease;
  }

  .tab-btn:hover {
    color: var(--text-strong);
  }

  .tab-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-weight: 600;
  }

  .sec-label {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
    margin: 18px 4px 10px;
  }

  .danger-label {
    color: #ef4444;
  }

  .section-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 18px;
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
    border-radius: 18px;
    padding: 16px;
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
    border-radius: 12px;
    padding: 9px 12px;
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
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .icon-act:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .icon-del {
    color: var(--text-secondary);
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .icon-del:hover {
    color: #ef4444;
    background: rgba(239, 68, 68, 0.12);
  }

  .runtime-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .rt-pill {
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }

  .rt-pill.ok {
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .rt-pill.warn {
    background: rgba(245, 158, 11, 0.14);
    color: #f59e0b;
  }

  .dir-input-group {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
  }

  .dir-pick-btn {
    height: 34px;
    width: 34px;
    border-radius: 50%;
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
    border-radius: 12px;
    padding: 0 12px;
    height: 34px;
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

  .lesson-disabled {
    opacity: 0.58;
  }

  .lesson-pos-ico {
    color: #34d399;
    background: rgba(52, 211, 153, 0.14);
  }

  .lesson-neg-ico {
    color: #f87171;
    background: rgba(248, 113, 113, 0.14);
  }

  .lesson-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin-bottom: 3px;
  }

  .lesson-badge {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 999px;
  }

  .lesson-badge.pos {
    background: rgba(52, 211, 153, 0.15);
    color: #34d399;
  }

  .lesson-badge.neg {
    background: rgba(248, 113, 113, 0.15);
    color: #f87171;
  }

  .lesson-scope-tag,
  .lesson-meta-tag {
    font-size: 11px;
    color: var(--text-muted);
    background: var(--bg-surface-hover);
    padding: 1px 7px;
    border-radius: 999px;
  }

  .lesson-body {
    color: var(--text-strong);
    white-space: normal;
  }

  .lesson-form-controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .lesson-seg {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .lesson-seg-btn {
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
  }

  .lesson-seg-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .lesson-seg-btn:focus-visible,
  .pill-btn:focus-visible,
  .icon-del:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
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
