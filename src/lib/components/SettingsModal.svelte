<script lang="ts">
  import { onMount } from 'svelte';
  import {
    X,
    Settings,
    Monitor,
    Shield,
    KeyRound,
    BarChart3,
    Download,
    Sparkles,
    Copy,
    Trash2,
    RefreshCw,
    Terminal,
    Eye,
    EyeOff,
    Pencil,
    RotateCcw,
    Bot as BotIcon,
    Search,
    Plus,
    Pin,
    PinOff,
    SlidersHorizontal,
    Check
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api, getApiBase } from '../api';
  import {
    GLOBAL_PROVIDER_OPTIONS,
    buildEngineQuickModelOptions,
    formatModelBadge,
    getDefaultEngineModelLabel,
    getModelsForProvider,
    groupModelsForProvider,
    isClaudeModelId
  } from '../models';
  import { store } from '../stores/app.svelte';
  import type { Bot, VaultEntry } from '../types';

  let providerTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingProvider = $state(false);
  let refreshingIntegrations = $state(false);
  let testingClaude = $state(false);
  let claudeTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingAntigravity = $state(false);
  let antigravityTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingPi = $state(false);
  let piTestResult = $state<{ ok: boolean; message: string } | null>(null);

  let editingProfile = $state(false);
  let profileName = $state('');
  let profileEmail = $state('');
  let profileInitials = $state('');
  let savingProfile = $state(false);

  // Microphone devices
  let micOptions = $state<string[]>(['System default']);

  // Device info & app version
  let deviceInfo = $state<{
    hostname: string;
    platform: string;
    arch: string;
    osVersion: string;
  } | null>(null);
  let appVersion = $state<string | null>(null);
  let refreshingPermissions = $state(false);

  // Bots management tab
  let botSearch = $state('');
  let botVisibility = $state<'all' | 'visible' | 'hidden'>('all');
  let duplicatingBotId = $state<string | null>(null);

  // Vault state
  let revealedVaultIds = $state<Record<string, boolean>>({});
  let newVaultLabel = $state('');
  let newVaultUrl = $state('');
  let newVaultUser = $state('');
  let newVaultPass = $state('');

  let editingVaultId = $state<string | null>(null);
  let editVaultLabel = $state('');
  let editVaultUrl = $state('');
  let editVaultUser = $state('');
  let editVaultPass = $state('');
  let savingVaultEdit = $state(false);

  const canAddVault = $derived(
    newVaultLabel.trim().length > 0 && newVaultUser.trim().length > 0
  );

  const canSaveVaultEdit = $derived(
    editVaultLabel.trim().length > 0 && editVaultUser.trim().length > 0
  );

  const allBots = $derived.by(() => {
    const map = new Map<string, Bot>();
    for (const b of store.bots) map.set(b.id, b);
    for (const hb of store.hiddenBots) {
      if (!map.has(hb.id)) map.set(hb.id, hb);
    }
    return Array.from(map.values());
  });

  const filteredBots = $derived.by(() => {
    const q = botSearch.trim().toLowerCase();
    return allBots.filter((b) => {
      if (botVisibility === 'visible' && b.hidden) return false;
      if (botVisibility === 'hidden' && !b.hidden) return false;
      if (!q) return true;
      return (
        b.name.toLowerCase().includes(q) ||
        (b.description || '').toLowerCase().includes(q) ||
        (b.provider || '').toLowerCase().includes(q) ||
        (b.model || '').toLowerCase().includes(q)
      );
    });
  });

  const microphoneSelectOptions = $derived.by(() => {
    const list = [...micOptions];
    const current = store.settings.microphone;
    if (current && !list.includes(current)) {
      list.push(current);
    }
    return list;
  });

  const activeProvider = $derived(store.settings.provider);
  const currentProviderKey = $derived(
    store.settings.provider_keys?.[activeProvider] ?? store.settings.api_key ?? ''
  );
  const currentProviderBaseUrl = $derived(
    store.settings.provider_base_urls?.[activeProvider] ?? store.settings.base_url ?? ''
  );

  const isElectron = $derived(typeof window !== 'undefined' && !!window.clankers);
  const backendUrl = $derived(getApiBase());

  onMount(() => {
    store.loadHiddenBots();
    store.loadMacStatus();
    loadMicrophones();
    loadDeviceAndVersion();
  });

  $effect(() => {
    if (store.settingsTab === 'general' || store.settingsTab === 'bots') {
      store.loadHiddenBots();
    } else if (store.settingsTab === 'permissions') {
      store.loadMacStatus();
    }
  });

  async function loadMicrophones() {
    try {
      if (typeof navigator === 'undefined' || !navigator.mediaDevices?.enumerateDevices) return;
      const devices = await navigator.mediaDevices.enumerateDevices();
      const inputs = devices.filter((d) => d.kind === 'audioinput');
      const labels: string[] = ['System default'];
      let unnamedIdx = 1;
      for (const dev of inputs) {
        const raw = (dev.label || '').trim();
        if (!raw) {
          if (inputs.length > 1) {
            const fallback = `Microphone ${unnamedIdx++}`;
            if (!labels.includes(fallback)) labels.push(fallback);
          }
          continue;
        }
        if (raw.toLowerCase() === 'default' || raw.toLowerCase() === 'system default') continue;
        if (!labels.includes(raw)) labels.push(raw);
      }
      micOptions = labels;
    } catch {
      micOptions = ['System default'];
    }
  }

  async function loadDeviceAndVersion() {
    if (typeof window === 'undefined' || !window.clankers) return;
    try {
      if (window.clankers.getDeviceInfo) {
        deviceInfo = await window.clankers.getDeviceInfo();
      }
    } catch {
      deviceInfo = null;
    }
    try {
      if (window.clankers.getAppVersion) {
        appVersion = await window.clankers.getAppVersion();
      }
    } catch {
      appVersion = null;
    }
  }

  function startEditProfile() {
    profileName = store.settings.user_name;
    profileEmail = store.settings.user_email;
    profileInitials = store.settings.user_initials;
    editingProfile = true;
  }

  async function saveProfile() {
    if (savingProfile) return;
    savingProfile = true;
    try {
      const nextName = profileName.trim() || store.settings.user_name;
      const nextEmail = profileEmail.trim() || store.settings.user_email;
      const nextInitials =
        profileInitials.trim().slice(0, 3).toUpperCase() ||
        nextName
          .split(/\s+/)
          .map((w) => w[0] || '')
          .join('')
          .slice(0, 2)
          .toUpperCase() ||
        'U';
      await store.updateSettings({
        user_name: nextName,
        user_email: nextEmail,
        user_initials: nextInitials
      });
      editingProfile = false;
      store.showToast('Profile updated');
    } finally {
      savingProfile = false;
    }
  }

  function toggleRevealVault(id: string) {
    revealedVaultIds = { ...revealedVaultIds, [id]: !revealedVaultIds[id] };
  }

  const navItems: Array<{ id: typeof store.settingsTab; label: string }> = [
    { id: 'general', label: 'General' },
    { id: 'bots', label: 'Bots' },
    { id: 'models', label: 'AI Models & Integrations' },
    { id: 'computer', label: 'Computer' },
    { id: 'permissions', label: 'Permissions' },
    { id: 'vault', label: 'Vault' },
    { id: 'usage', label: 'Usage & billing' },
    { id: 'updates', label: 'Updates' }
  ];

  const claudeCheck = $derived(store.integrationStatus?.claude_code ?? null);
  const antigravityCheck = $derived(store.integrationStatus?.antigravity ?? null);
  const piCheck = $derived(store.integrationStatus?.pi ?? null);

  async function refreshIntegrations() {
    refreshingIntegrations = true;
    try {
      await store.refreshIntegrationStatus();
    } finally {
      refreshingIntegrations = false;
    }
  }

  async function refreshPermissions() {
    refreshingPermissions = true;
    try {
      await Promise.all([store.loadMacStatus(), store.refreshIntegrationStatus()]);
    } finally {
      refreshingPermissions = false;
    }
  }

  async function runClaudeTest() {
    testingClaude = true;
    claudeTestResult = null;
    try {
      const res = await api.testIntegration('claude_code');
      claudeTestResult = { ok: res.ok, message: res.message };
      await store.refreshIntegrationStatus();
    } catch (e: any) {
      claudeTestResult = { ok: false, message: e?.message || 'Claude Code test failed' };
    } finally {
      testingClaude = false;
    }
  }

  async function runAntigravityTest() {
    testingAntigravity = true;
    antigravityTestResult = null;
    try {
      const res = await api.testIntegration('antigravity');
      antigravityTestResult = { ok: res.ok, message: res.message };
      await store.refreshIntegrationStatus();
    } catch (e: any) {
      antigravityTestResult = { ok: false, message: e?.message || 'Antigravity test failed' };
    } finally {
      testingAntigravity = false;
    }
  }

  async function runPiTest() {
    testingPi = true;
    piTestResult = null;
    try {
      const res = await api.testIntegration('pi');
      piTestResult = { ok: res.ok, message: res.message };
      await store.refreshIntegrationStatus();
      await store.loadProviderModels(true);
    } catch (e: any) {
      piTestResult = { ok: false, message: e?.message || 'Pi test failed' };
    } finally {
      testingPi = false;
    }
  }

  function formatVersion(v: string | null | undefined): string {
    if (!v) return '';
    return v.startsWith('v') ? v : `v${v}`;
  }

  function formatPlatform(p: string | undefined): string {
    if (!p) return 'Local Device';
    if (p === 'darwin') return 'macOS';
    if (p === 'win32') return 'Windows';
    if (p === 'linux') return 'Linux';
    return p;
  }

  function handleProviderChange(p: string) {
    const defaultModels: Record<string, string> = {
      local_smart: 'local-smart',
      claude_code: 'claude-sonnet-4-6',
      antigravity: 'flash',
      pi: store.providerModels?.pi?.current_model_id || '',
      anthropic: 'claude-sonnet-4-6',
      xai: 'grok-3-mini',
      openai: 'gpt-4o-mini',
      ollama: 'llama3.2'
    };
    const savedKey = store.settings.provider_keys?.[p] ?? '';
    const savedBaseUrl = store.settings.provider_base_urls?.[p] ?? '';
    providerTestResult = null;
    store.updateSettings({
      provider: p,
      model: defaultModels[p] || store.settings.model,
      api_key: savedKey,
      base_url: savedBaseUrl
    });
  }

  function handleProviderKeyChange(val: string) {
    const p = store.settings.provider;
    const nextKeys = { ...(store.settings.provider_keys || {}), [p]: val };
    store.updateSettings({ api_key: val, provider_keys: nextKeys });
  }

  function handleProviderBaseUrlChange(val: string) {
    const p = store.settings.provider;
    const nextUrls = { ...(store.settings.provider_base_urls || {}), [p]: val };
    store.updateSettings({ base_url: val, provider_base_urls: nextUrls });
  }

  async function runProviderTest() {
    testingProvider = true;
    providerTestResult = null;
    try {
      const res = await api.testProvider();
      providerTestResult = { ok: !!res.ok, message: res.message || (res.ok ? 'Connected' : 'Test failed') };
    } catch (e: any) {
      providerTestResult = { ok: false, message: e?.message || 'Connection test failed' };
    } finally {
      testingProvider = false;
    }
  }

  async function openBotSettings(bot: Bot) {
    if (bot.hidden) {
      await store.unhideBot(bot.id);
    }
    await store.selectBot(bot.id);
    store.botSettingsTab = 'general';
    store.botSettingsOpen = true;
    store.settingsOpen = false;
  }

  const quickModelOptions = $derived(
    buildEngineQuickModelOptions(store.agentEngine, store.providerModels, store.settings)
  );
  const quickModelGroups = $derived.by(() => {
    const map = new Map<string, typeof quickModelOptions>();
    for (const opt of quickModelOptions) {
      const list = map.get(opt.group);
      if (list) list.push(opt);
      else map.set(opt.group, [opt]);
    }
    return Array.from(map.entries());
  });
  const antigravityLiveModels = $derived(store.providerModels?.antigravity?.models ?? []);
  const antigravityGroupedModels = $derived(
    groupModelsForProvider('antigravity', antigravityLiveModels)
  );
  const piLiveModels = $derived(store.providerModels?.pi?.models ?? []);
  const piGroupedModels = $derived(groupModelsForProvider('pi', piLiveModels));
  const claudeLiveModels = $derived.by(() => {
    const list = store.providerModels?.claude_code?.models ?? [];
    if (list.length > 0) return list;
    return [
      { id: 'opus', name: 'Claude Opus (Latest)', provider: 'claude_code', is_default: false },
      { id: 'sonnet', name: 'Claude Sonnet (Latest)', provider: 'claude_code', is_default: true },
      { id: 'haiku', name: 'Claude Haiku (Latest)', provider: 'claude_code', is_default: false }
    ];
  });
  const claudeDefaultModelLabel = $derived(
    getDefaultEngineModelLabel('claude', store.settings, store.providerModels)
  );
  const piDefaultModelLabel = $derived(
    getDefaultEngineModelLabel('pi', store.settings, store.providerModels)
  );
  const antigravityDefaultModelLabel = $derived(
    getDefaultEngineModelLabel('antigravity', store.settings, store.providerModels)
  );
  const globalProviderGroup = $derived(
    getModelsForProvider(store.settings.provider, store.providerModels)
  );
  const globalProviderModels = $derived(globalProviderGroup?.models ?? []);
  const globalProviderGroupedModels = $derived(
    groupModelsForProvider(store.settings.provider, globalProviderModels)
  );

  function quickModelKey(provider: string | null | undefined, model: string | null | undefined): string {
    return `${provider ?? ''}::${model ?? ''}`;
  }

  function currentBotEngineModel(bot: Bot): string | null {
    if (store.isAntigravity) {
      return (bot.antigravity_model || '').trim() || null;
    }
    if (store.isPi) {
      return (bot.pi_model || '').trim() || null;
    }
    const explicit = (bot.claude_model || '').trim();
    if (explicit) return explicit;
    const legacy = (bot.model || '').trim();
    if (legacy && isClaudeModelId(legacy)) return legacy;
    return null;
  }

  function currentBotQuickKey(bot: Bot): string {
    const m = currentBotEngineModel(bot);
    if (!m) return quickModelKey(null, null);
    const prov = store.isAntigravity
      ? 'antigravity'
      : store.isPi
        ? 'pi'
        : store.settings.provider === 'anthropic'
          ? 'anthropic'
          : 'claude_code';
    return quickModelKey(prov, m);
  }

  function hasQuickModelMatch(bot: Bot): boolean {
    const key = currentBotQuickKey(bot);
    return quickModelOptions.some((q) => quickModelKey(q.provider, q.model) === key);
  }

  async function assignQuickModel(bot: Bot, key: string) {
    const sep = key.indexOf('::');
    const mod = sep >= 0 ? key.slice(sep + 2) : '';
    const nextModel = mod || null;
    if (store.isAntigravity) {
      if (nextModel === (bot.antigravity_model ?? null)) return;
      await store.updateBot(bot.id, { antigravity_model: nextModel });
    } else if (store.isPi) {
      if (nextModel === (bot.pi_model ?? null)) return;
      await store.updateBot(bot.id, { pi_model: nextModel });
    } else {
      if (nextModel === currentBotEngineModel(bot)) return;
      await store.updateBot(bot.id, { claude_model: nextModel, model: nextModel });
    }
  }

  async function handleDuplicateBot(bot: Bot) {
    if (duplicatingBotId) return;
    duplicatingBotId = bot.id;
    try {
      await store.duplicateBot(bot);
    } catch (e: any) {
      store.showToast(e?.message || `Failed to duplicate "${bot.name}"`);
    } finally {
      duplicatingBotId = null;
    }
  }

  async function addGlobalVault() {
    if (!canAddVault) return;
    await store.addVaultEntry({
      bot_id: null,
      label: newVaultLabel.trim(),
      url: newVaultUrl.trim(),
      username: newVaultUser.trim(),
      password: newVaultPass
    });
    newVaultLabel = '';
    newVaultUrl = '';
    newVaultUser = '';
    newVaultPass = '';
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
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.settingsOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <!-- Left nav sidebar -->
    <nav class="nav-col">
      <div class="nav-items">
        {#each navItems as item}
          <button
            class="nav-btn"
            class:active={store.settingsTab === item.id}
            onclick={() => (store.settingsTab = item.id)}
          >
            {#if item.id === 'general'}<Settings size={15} />
            {:else if item.id === 'bots'}<BotIcon size={15} />
            {:else if item.id === 'models'}<Sparkles size={15} />
            {:else if item.id === 'computer'}<Monitor size={15} />
            {:else if item.id === 'permissions'}<Shield size={15} />
            {:else if item.id === 'vault'}<KeyRound size={15} />
            {:else if item.id === 'usage'}<BarChart3 size={15} />
            {:else}<Download size={15} />{/if}
            <span>{item.label}</span>
          </button>
        {/each}
      </div>
    </nav>

    <!-- Right content -->
    <div class="content-col">
      <button class="close-x" onclick={() => (store.settingsOpen = false)} aria-label="Close">
        <X size={16} />
      </button>

      {#if store.settingsTab === 'general'}
        <h2>General</h2>

        <div class="sec-lbl">Account</div>
        <div class="card">
          <div class="row">
            <div class="acct-left">
              <span class="acct-av">{store.settings.user_initials}</span>
              <div>
                <div class="r-title">{store.settings.user_name}</div>
                <div class="r-sub email-row">
                  <span>{store.settings.user_email}</span>
                  <button
                    class="copy-mini"
                    onclick={() => store.copyText(store.settings.user_email, 'Email copied')}
                    title="Copy email"
                  >
                    <Copy size={12} />
                  </button>
                </div>
              </div>
            </div>
            <div class="acct-btns">
              <button
                class="pill-btn edit-prof-btn"
                onclick={() => (editingProfile ? (editingProfile = false) : startEditProfile())}
              >
                <Pencil size={12} />
                <span>{editingProfile ? 'Cancel' : 'Edit Profile'}</span>
              </button>
            </div>
          </div>

          {#if editingProfile}
            <form
              class="profile-edit-form"
              onsubmit={(e) => {
                e.preventDefault();
                saveProfile();
              }}
            >
              <div class="prof-grid">
                <label class="prof-field">
                  <span>Display name</span>
                  <input class="dark-in selectable" bind:value={profileName} placeholder="Your name" />
                </label>
                <label class="prof-field">
                  <span>Email</span>
                  <input class="dark-in selectable" bind:value={profileEmail} placeholder="you@example.com" />
                </label>
                <label class="prof-field initials-field">
                  <span>Initials</span>
                  <input
                    class="dark-in selectable"
                    bind:value={profileInitials}
                    maxlength="3"
                    placeholder="LD"
                  />
                </label>
              </div>
              <div class="prof-actions">
                <button type="button" class="pill-btn" onclick={() => (editingProfile = false)}>
                  Cancel
                </button>
                <button type="submit" class="pill-btn primary" disabled={savingProfile}>
                  {savingProfile ? 'Saving...' : 'Save profile'}
                </button>
              </div>
            </form>
          {/if}
        </div>

        <div class="sec-lbl">Appearance</div>
        <div class="card">
          <div class="row">
            <span class="r-title">Theme</span>
            <select
              class="dark-sel"
              value={store.settings.theme}
              onchange={(e) => store.updateSettings({ theme: e.currentTarget.value })}
            >
              <option>Follow system</option>
              <option>Dark</option>
              <option>Light</option>
            </select>
          </div>
          <div class="row">
            <span class="r-title">Accent</span>
            <select
              class="dark-sel"
              value={store.settings.accent}
              onchange={(e) => store.updateSettings({ accent: e.currentTarget.value })}
            >
              <option>Bot color</option>
              <option>Graphite</option>
              <option>Blue</option>
            </select>
          </div>
          <div class="row">
            <span class="r-title">Language</span>
            <select
              class="dark-sel"
              value={store.settings.language}
              onchange={(e) => store.updateSettings({ language: e.currentTarget.value })}
            >
              <option>Follow system</option>
              <option>English (US)</option>
              <option>English (UK)</option>
            </select>
          </div>
          <div class="row">
            <span class="r-title">Check spelling while typing</span>
            <button
              class="sw"
              class:on={store.settings.spellcheck}
              onclick={() => store.updateSettings({ spellcheck: !store.settings.spellcheck })}
              aria-label="Toggle spellcheck"
            >
              <span class="kn"></span>
            </button>
          </div>
          <div class="row">
            <div>
              <div class="r-title">Send with ⌘↵</div>
              <div class="r-sub">Press ⌘↵ to send your message. Enter starts a new line.</div>
            </div>
            <button
              class="sw"
              class:on={store.settings.send_with_cmd_enter}
              onclick={() =>
                store.updateSettings({ send_with_cmd_enter: !store.settings.send_with_cmd_enter })}
              aria-label="Toggle cmd enter"
            >
              <span class="kn"></span>
            </button>
          </div>
        </div>

        <div class="sec-lbl">System</div>
        <div class="card">
          <div class="row">
            <span class="r-title">Microphone</span>
            <select
              class="dark-sel"
              value={store.settings.microphone}
              onchange={(e) => store.updateSettings({ microphone: e.currentTarget.value })}
            >
              {#each microphoneSelectOptions as mic}
                <option value={mic}>{mic}</option>
              {/each}
            </select>
          </div>
          <div class="row">
            <span class="r-title">Use hardware acceleration</span>
            <button
              class="sw"
              class:on={store.settings.hardware_acceleration}
              onclick={() =>
                store.updateSettings({
                  hardware_acceleration: !store.settings.hardware_acceleration
                })}
              aria-label="Toggle hardware acceleration"
            >
              <span class="kn"></span>
            </button>
          </div>
        </div>

        <div class="sec-lbl">Hidden Bots</div>
        <div class="card">
          {#if store.hiddenBots.length === 0}
            <div class="row">
              <span class="r-sub">No hidden bots. Bots you hide from the sidebar appear here.</span>
            </div>
          {:else}
            {#each store.hiddenBots as hb (hb.id)}
              <div class="row">
                <div class="acct-left">
                  <BotAvatar shape={hb.shape} color={hb.color} size={30} />
                  <div>
                    <div class="r-title">{hb.name}</div>
                    <div class="r-sub">{hb.description || 'Hidden from sidebar'}</div>
                  </div>
                </div>
                <div class="row-actions">
                  <button
                    class="pill-btn restore-btn"
                    onclick={() => store.unhideBot(hb.id)}
                  >
                    <RotateCcw size={12} />
                    <span>Restore</span>
                  </button>
                  <button
                    class="pill-btn danger-pill"
                    onclick={() => (store.deleteTarget = hb)}
                  >
                    <Trash2 size={12} />
                    <span>Delete</span>
                  </button>
                </div>
              </div>
            {/each}
          {/if}
        </div>

      {:else if store.settingsTab === 'bots'}
        <div class="bots-header-row">
          <h2>Bots</h2>
          <div style="display:flex;align-items:center;gap:8px;">
            <button
              class="refresh-btn"
              disabled={store.loadingProviderModels}
              onclick={() => store.loadProviderModels(true)}
              title="Refresh live models from Antigravity ACP & Anthropic"
            >
              <RefreshCw size={12} class={store.loadingProviderModels ? 'spin' : ''} />
              <span>{store.loadingProviderModels ? 'Loading models...' : 'Refresh models'}</span>
            </button>
            <button
              class="pill-btn primary create-bot-btn"
              onclick={() => {
                store.settingsOpen = false;
                store.createBotOpen = true;
              }}
            >
              <Plus size={14} />
              <span>Create Bot</span>
            </button>
          </div>
        </div>

        <div class="bots-toolbar">
          <div class="bots-search">
            <Search size={14} />
            <input
              class="selectable"
              placeholder="Search bots..."
              bind:value={botSearch}
            />
          </div>
          <div class="vis-filter" role="radiogroup" aria-label="Global Engine">
            <button
              type="button"
              role="radio"
              aria-checked={store.agentEngine === 'claude'}
              class="vis-pill"
              class:active={store.agentEngine === 'claude'}
              onclick={() => store.setAgentEngine('claude')}
            >
              Claude
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={store.isPi}
              class="vis-pill"
              class:active={store.isPi}
              onclick={() => store.setAgentEngine('pi')}
            >
              Pi
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={store.isAntigravity}
              class="vis-pill"
              class:active={store.isAntigravity}
              onclick={() => store.setAgentEngine('antigravity')}
            >
              Antigravity
            </button>
          </div>
          <div class="vis-filter">
            <button
              class="vis-pill"
              class:active={botVisibility === 'all'}
              onclick={() => (botVisibility = 'all')}
            >
              All ({allBots.length})
            </button>
            <button
              class="vis-pill"
              class:active={botVisibility === 'visible'}
              onclick={() => (botVisibility = 'visible')}
            >
              Visible ({store.bots.length})
            </button>
            <button
              class="vis-pill"
              class:active={botVisibility === 'hidden'}
              onclick={() => (botVisibility = 'hidden')}
            >
              Hidden ({store.hiddenBots.length})
            </button>
          </div>
        </div>

        <div class="card">
          {#if filteredBots.length === 0}
            <div class="row">
              <span class="r-sub">
                {botSearch.trim() ? 'No bots match your search.' : 'No bots in this view.'}
              </span>
            </div>
          {:else}
            {#each filteredBots as b (b.id)}
              {@const badge = formatModelBadge(b, store.settings, store.providerModels)}
              {@const currentModelKey = currentBotQuickKey(b)}
              <div class="row bot-mgmt-row">
                <div class="acct-left bot-mgmt-info">
                  <BotAvatar shape={b.shape} color={b.color} size={34} />
                  <div class="bot-mgmt-text">
                    <div class="r-title bot-name-line">
                      <span>{b.name}</span>
                      {#if badge}
                        <span class="mini-tag model-tag kind-{badge.kind}">{badge.label}</span>
                      {/if}
                      {#if b.pinned}
                        <span class="mini-tag">Pinned</span>
                      {/if}
                      {#if b.hidden}
                        <span class="mini-tag warn">Hidden</span>
                      {/if}
                      {#if b.role === 'chief_of_staff'}
                        <span class="mini-tag accent">Chief of Staff</span>
                      {/if}
                    </div>
                    <div class="r-sub bot-desc-line">
                      {b.description || 'Specialist persona'}
                    </div>
                  </div>
                </div>
                <div class="bot-mgmt-actions">
                  <select
                    class="bot-model-sel"
                    title="Assign model for {b.name}"
                    aria-label="Assigned model for {b.name}"
                    value={currentModelKey}
                    onchange={(e) => assignQuickModel(b, e.currentTarget.value)}
                  >
                    {#if !hasQuickModelMatch(b)}
                      <option value={currentModelKey}>
                        {badge ? `${badge.label} (custom)` : 'Custom model'}
                      </option>
                    {/if}
                    {#each quickModelGroups as [groupLabel, opts] (groupLabel)}
                      {#if groupLabel === 'Default'}
                        {#each opts as q (quickModelKey(q.provider, q.model))}
                          <option value={quickModelKey(q.provider, q.model)}>{q.label}</option>
                        {/each}
                      {:else}
                        <optgroup label={groupLabel}>
                          {#each opts as q (quickModelKey(q.provider, q.model))}
                            <option value={quickModelKey(q.provider, q.model)}>{q.label}</option>
                          {/each}
                        </optgroup>
                      {/if}
                    {/each}
                  </select>
                  <button
                    class="bot-act-btn"
                    title="Open Bot Settings"
                    onclick={() => openBotSettings(b)}
                  >
                    <SlidersHorizontal size={13} />
                    <span>Settings</span>
                  </button>
                  {#if !b.hidden}
                    <button
                      class="bot-ico-btn"
                      title={b.pinned ? 'Unpin bot' : 'Pin bot'}
                      aria-label={b.pinned ? 'Unpin bot' : 'Pin bot'}
                      onclick={() => store.updateBot(b.id, { pinned: !b.pinned })}
                    >
                      {#if b.pinned}
                        <PinOff size={13} />
                      {:else}
                        <Pin size={13} />
                      {/if}
                    </button>
                  {/if}
                  <button
                    class="bot-ico-btn"
                    title="Duplicate bot"
                    aria-label="Duplicate bot"
                    disabled={duplicatingBotId === b.id}
                    onclick={() => handleDuplicateBot(b)}
                  >
                    <Copy size={13} />
                  </button>
                  {#if b.hidden}
                    <button
                      class="bot-ico-btn"
                      title="Restore to sidebar"
                      aria-label="Restore to sidebar"
                      onclick={() => store.unhideBot(b.id)}
                    >
                      <RotateCcw size={13} />
                    </button>
                  {:else}
                    <button
                      class="bot-ico-btn"
                      title="Hide from sidebar"
                      aria-label="Hide from sidebar"
                      onclick={() => store.updateBot(b.id, { hidden: true })}
                    >
                      <EyeOff size={13} />
                    </button>
                  {/if}
                  <button
                    class="del-btn"
                    title="Delete bot"
                    aria-label="Delete bot"
                    onclick={() => (store.deleteTarget = b)}
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>
            {/each}
          {/if}
        </div>

      {:else if store.settingsTab === 'models'}
        <h2>AI Models &amp; Integrations</h2>

        <div class="sec-lbl">Global Agent Engine</div>
        <div class="card engine-choice-card">
          <div class="engine-choice-copy">
            <div class="r-title">Active engine for all threads</div>
            <div class="r-sub">
              Switching applies immediately to existing and new threads. Each engine keeps its own default models for your bots.
            </div>
          </div>
          <div class="global-engine-grid" role="radiogroup" aria-label="Global Agent Engine">
            <button
              type="button"
              role="radio"
              aria-checked={store.agentEngine === 'claude'}
              class="global-engine-opt claude"
              class:active={store.agentEngine === 'claude'}
              onclick={() => store.setAgentEngine('claude')}
            >
              <div class="ge-head">
                <span class="ge-icon claude"><Terminal size={14} /></span>
                <span class="ge-name">Claude</span>
                {#if store.agentEngine === 'claude'}
                  <span class="ge-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </div>
              <div class="ge-sub">
                Claude Code / Anthropic API · Default: {claudeDefaultModelLabel}
              </div>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={store.isPi}
              class="global-engine-opt pi"
              class:active={store.isPi}
              onclick={() => store.setAgentEngine('pi')}
            >
              <div class="ge-head">
                <span class="ge-icon pi">π</span>
                <span class="ge-name">Pi</span>
                {#if store.isPi}
                  <span class="ge-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </div>
              <div class="ge-sub">
                Pi CLI (RPC) · Default: {piDefaultModelLabel}
              </div>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={store.isAntigravity}
              class="global-engine-opt antigravity"
              class:active={store.isAntigravity}
              onclick={() => store.setAgentEngine('antigravity')}
            >
              <div class="ge-head">
                <span class="ge-icon antigravity">✦</span>
                <span class="ge-name">Antigravity</span>
                {#if store.isAntigravity}
                  <span class="ge-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </div>
              <div class="ge-sub">
                Antigravity ACP (agy acp) · Default: {antigravityDefaultModelLabel}
              </div>
            </button>
          </div>
        </div>

        <div class="sec-head-row">
          <div class="sec-lbl">Connected Agent Runtimes</div>
          <button
            class="refresh-btn"
            disabled={refreshingIntegrations}
            onclick={refreshIntegrations}
            title="Refresh runtime detection"
          >
            <RefreshCw size={12} class={refreshingIntegrations ? 'spin' : ''} />
            <span>{refreshingIntegrations ? 'Refreshing...' : 'Refresh'}</span>
          </button>
        </div>

        <!-- Claude Code CLI Card -->
        <div class="card runtime-card">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-claude">
                <Terminal size={15} />
              </span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Claude Code CLI</span>
                  {#if store.agentEngine === 'claude'}
                    <span class="badge-active claude">Active</span>
                  {/if}
                </div>
                <div class="r-sub">
                  {claudeCheck?.detail || 'Local Claude Code agentic CLI runtime'}
                </div>
              </div>
            </div>
            {#if claudeCheck}
              {#if claudeCheck.available}
                <span class="badge-ok">
                  Detected{claudeCheck.version ? ` ${formatVersion(claudeCheck.version)}` : ''}
                </span>
              {:else}
                <span class="badge-warn">Not detected</span>
              {/if}
            {:else}
              <span class="badge-muted">Checking...</span>
            {/if}
          </div>

          <div class="row">
            <span class="r-title">CLI binary path</span>
            <input
              class="dark-in selectable"
              value={store.settings.claude_cli_path}
              onchange={(e) => store.updateSettings({ claude_cli_path: e.currentTarget.value })}
              placeholder="claude"
            />
          </div>

          <div class="row">
            <span class="r-title">Default working directory</span>
            <input
              class="dark-in selectable"
              value={store.settings.claude_working_dir}
              onchange={(e) => store.updateSettings({ claude_working_dir: e.currentTarget.value })}
              placeholder="/path/to/repo (optional)"
            />
          </div>

          <div class="row">
            <span class="r-title">Permission mode</span>
            <select
              class="dark-sel"
              value={store.settings.claude_permission_mode}
              onchange={(e) => store.updateSettings({ claude_permission_mode: e.currentTarget.value })}
            >
              <option value="default">Default</option>
              <option value="plan">Plan</option>
              <option value="acceptEdits">Accept Edits</option>
              <option value="dontAsk">Don't Ask</option>
            </select>
          </div>

          <div class="row">
            <div>
              <div class="r-title">Default Claude model</div>
              <div class="r-sub">
                Default model for bots when Claude is active
              </div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.claude_model}
              onchange={(e) => store.updateSettings({ claude_model: e.currentTarget.value })}
            >
              {#if store.settings.claude_model && !claudeLiveModels.some((m) => m.id === store.settings.claude_model)}
                <option value={store.settings.claude_model}>
                  {store.settings.claude_model}
                </option>
              {/if}
              {#each claudeLiveModels as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </select>
          </div>

          <div class="row">
            <span
              class="r-sub test-msg"
              class:test-ok={claudeTestResult?.ok === true}
              class:test-err={claudeTestResult?.ok === false}
            >
              {claudeTestResult?.message ||
                (claudeCheck?.binary_path ? `Binary: ${claudeCheck.binary_path}` : 'Verify Claude Code CLI connectivity')}
            </span>
            <button class="pill-btn" disabled={testingClaude} onclick={runClaudeTest}>
              {testingClaude ? 'Testing...' : 'Test Claude'}
            </button>
          </div>
        </div>

        <!-- Pi CLI (RPC) Card -->
        <div class="card runtime-card">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-pi">π</span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Pi CLI (RPC)</span>
                  {#if store.isPi}
                    <span class="badge-active pi">Active</span>
                  {/if}
                </div>
                <div class="r-sub">
                  {piCheck?.detail || 'Multi-provider local coding agent via `pi --mode rpc` (uses ~/.pi/agent auth)'}
                </div>
              </div>
            </div>
            {#if piCheck}
              {#if piCheck.available}
                <span class="badge-ok">
                  Detected{piCheck.version ? ` ${formatVersion(piCheck.version)}` : ''}
                </span>
              {:else}
                <span class="badge-warn">Not detected</span>
              {/if}
            {:else}
              <span class="badge-muted">Checking...</span>
            {/if}
          </div>

          <div class="row">
            <span class="r-title">CLI binary path</span>
            <input
              class="dark-in selectable"
              value={store.settings.pi_cli_path}
              onchange={(e) => store.updateSettings({ pi_cli_path: e.currentTarget.value })}
              placeholder="pi"
            />
          </div>

          <div class="row">
            <div>
              <div class="r-title">Default Pi model</div>
              <div class="r-sub">
                {#if store.loadingProviderModels}
                  Fetching live models from Pi RPC...
                {:else if piLiveModels.length > 0}
                  Default model for bots when Pi is active ({piLiveModels.length} authenticated models)
                {:else}
                  Run `pi` and `/login` to connect subscriptions or API keys, then click Refresh
                {/if}
              </div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.pi_model}
              onchange={(e) => store.updateSettings({ pi_model: e.currentTarget.value })}
            >
              <option value="">Pi Default</option>
              {#if store.settings.pi_model && !piLiveModels.some((m) => m.id === store.settings.pi_model)}
                <option value={store.settings.pi_model}>
                  {store.settings.pi_model}
                </option>
              {/if}
              {#if piGroupedModels}
                {#each piGroupedModels as grp (grp.label)}
                  <optgroup label={grp.label}>
                    {#each grp.models as m (m.id)}
                      <option value={m.id}>{m.name}</option>
                    {/each}
                  </optgroup>
                {/each}
              {:else}
                {#each piLiveModels as m (m.id)}
                  <option value={m.id}>{m.name}</option>
                {/each}
              {/if}
            </select>
          </div>

          <div class="row">
            <span class="r-title">Thinking level</span>
            <select
              class="dark-sel"
              value={store.settings.pi_thinking_level}
              onchange={(e) => store.updateSettings({ pi_thinking_level: e.currentTarget.value })}
            >
              <option value="">Pi Default</option>
              <option value="off">Off</option>
              <option value="minimal">Minimal</option>
              <option value="low">Low</option>
              <option value="medium">Medium</option>
              <option value="high">High</option>
              <option value="xhigh">Extra High</option>
            </select>
          </div>

          <div class="row">
            <span
              class="r-sub test-msg"
              class:test-ok={piTestResult?.ok === true}
              class:test-err={piTestResult?.ok === false}
            >
              {piTestResult?.message ||
                (piCheck?.binary_path ? `Binary: ${piCheck.binary_path}` : 'Verify Pi CLI & authenticated models')}
            </span>
            <button class="pill-btn" disabled={testingPi} onclick={runPiTest}>
              {testingPi ? 'Testing...' : 'Test Pi'}
            </button>
          </div>
        </div>

        <!-- Antigravity Card -->
        <div class="card runtime-card">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-ag">✦</span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Antigravity</span>
                  {#if store.isAntigravity}
                    <span class="badge-active antigravity">Active</span>
                  {/if}
                </div>
                <div class="r-sub">
                  {antigravityCheck?.detail || 'Subscription-backed local agent via agy acp (run agy acp --login)'}
                </div>
              </div>
            </div>
            {#if antigravityCheck}
              {#if antigravityCheck.available}
                <span class="badge-ok">
                  {antigravityCheck.active_transport
                    ? `Detected · ${antigravityCheck.active_transport === 'acp' ? 'ACP' : antigravityCheck.active_transport}`
                    : 'Detected'}
                </span>
              {:else}
                <span class="badge-warn">Not detected</span>
              {/if}
            {:else}
              <span class="badge-muted">Checking...</span>
            {/if}
          </div>

          <div class="row">
            <span class="r-title">Transport mode</span>
            <span class="r-sub">ACP — Subscription (<code>agy acp</code>)</span>
          </div>

          <div class="row">
            <span class="r-title">CLI binary path</span>
            <input
              class="dark-in selectable"
              value={store.settings.antigravity_cli_path}
              onchange={(e) => store.updateSettings({ antigravity_cli_path: e.currentTarget.value })}
              placeholder="agy"
            />
          </div>

          <div class="row">
            <span class="r-title">Default working directory</span>
            <input
              class="dark-in selectable"
              value={store.settings.antigravity_working_dir}
              onchange={(e) => store.updateSettings({ antigravity_working_dir: e.currentTarget.value })}
              placeholder="/path/to/repo (optional)"
            />
          </div>

          <div class="row">
            <span class="r-title">Permission mode</span>
            <select
              class="dark-sel"
              value={store.settings.antigravity_permission_mode}
              onchange={(e) => store.updateSettings({ antigravity_permission_mode: e.currentTarget.value })}
            >
              <option value="default">Default</option>
              <option value="accept-edits">Accept Edits</option>
              <option value="auto">Auto</option>
              <option value="plan">Plan</option>
              <option value="bypass">Bypass All Permissions</option>
            </select>
          </div>

          <div class="row">
            <div>
              <div class="r-title">Thread execution mode</div>
              <div class="r-sub">Default mode for new top-level threads when Antigravity is active</div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.antigravity_thread_mode}
              onchange={(e) => store.updateSettings({ antigravity_thread_mode: e.currentTarget.value })}
            >
              <option value="orchestrated">Multi-bot Orchestrated (matches Claude)</option>
              <option value="acp_swarm">Native ACP Swarm</option>
            </select>
          </div>

          <div class="row">
            <div>
              <div class="r-title">Default Antigravity model</div>
              <div class="r-sub">
                {#if store.loadingProviderModels}
                  Fetching live models from Antigravity ACP...
                {:else if antigravityLiveModels.length > 0}
                  Default model for bots &amp; swarm sessions ({antigravityLiveModels.length} live ACP models)
                {:else}
                  Default model for bots &amp; swarm sessions · run `agy acp --login` and click Refresh
                {/if}
              </div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.antigravity_model}
              onchange={(e) => store.updateSettings({ antigravity_model: e.currentTarget.value })}
            >
              {#if store.settings.antigravity_model && !antigravityLiveModels.some((m) => m.id === store.settings.antigravity_model)}
                <option value={store.settings.antigravity_model}>
                  {store.settings.antigravity_model}
                </option>
              {/if}
              {#if antigravityGroupedModels}
                {#each antigravityGroupedModels as grp (grp.label)}
                  <optgroup label={grp.label}>
                    {#each grp.models as m (m.id)}
                      <option value={m.id}>{m.name}</option>
                    {/each}
                  </optgroup>
                {/each}
              {:else if antigravityLiveModels.length > 0}
                {#each antigravityLiveModels as m (m.id)}
                  <option value={m.id}>{m.name}</option>
                {/each}
              {:else}
                <option value="">ACP Default</option>
              {/if}
            </select>
          </div>

          <div class="row">
            <span
              class="r-sub test-msg"
              class:test-ok={antigravityTestResult?.ok === true}
              class:test-err={antigravityTestResult?.ok === false}
            >
              {antigravityTestResult?.message ||
                (antigravityCheck?.active_transport
                  ? `Active transport: ${antigravityCheck.active_transport}`
                  : 'Verify Antigravity runtime connectivity')}
            </span>
            <button class="pill-btn" disabled={testingAntigravity} onclick={runAntigravityTest}>
              {testingAntigravity ? 'Testing...' : 'Test Antigravity'}
            </button>
          </div>
        </div>

        <div class="sec-lbl">Default Inference Provider</div>
        <div class="card form-card">
          <div class="row">
            <div>
              <div class="r-title">Provider</div>
              <div class="r-sub">Used by bots set to inherit the global default</div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.provider}
              onchange={(e) => handleProviderChange(e.currentTarget.value)}
            >
              {#if !GLOBAL_PROVIDER_OPTIONS.some((p) => p.id === store.settings.provider)}
                <option value={store.settings.provider}>
                  {store.settings.provider} (legacy)
                </option>
              {/if}
              {#each GLOBAL_PROVIDER_OPTIONS as opt (opt.id)}
                <option value={opt.id}>{opt.label}</option>
              {/each}
            </select>
          </div>

          <div class="row">
            <span class="r-title">Default Model</span>
            {#if globalProviderModels.length > 0}
              <select
                class="dark-sel"
                value={store.settings.model}
                onchange={(e) => store.updateSettings({ model: e.currentTarget.value })}
              >
                <option value="">Provider default</option>
                {#if store.settings.model && !globalProviderModels.some((m) => m.id === store.settings.model)}
                  <option value={store.settings.model}>{store.settings.model} (custom)</option>
                {/if}
                {#if globalProviderGroupedModels}
                  {#each globalProviderGroupedModels as grp (grp.label)}
                    <optgroup label={grp.label}>
                      {#each grp.models as m (m.id)}
                        <option value={m.id}>{m.name}</option>
                      {/each}
                    </optgroup>
                  {/each}
                {:else}
                  {#each globalProviderModels as m (m.id)}
                    <option value={m.id}>{m.name}</option>
                  {/each}
                {/if}
              </select>
            {:else}
              <input
                class="dark-in selectable"
                value={store.settings.model}
                onchange={(e) => store.updateSettings({ model: e.currentTarget.value })}
                placeholder="Provider default (optional)"
              />
            {/if}
          </div>

          {#if activeProvider === 'anthropic'}
            <div class="row">
              <div>
                <div class="r-title">API Key</div>
                <div class="r-sub">Saved per provider ({activeProvider})</div>
              </div>
              <input
                class="dark-in selectable"
                type="password"
                value={currentProviderKey}
                onchange={(e) => handleProviderKeyChange(e.currentTarget.value)}
                placeholder="Paste key or set env var..."
              />
            </div>
          {/if}

          {#if ['anthropic', 'openai', 'ollama', 'xai'].includes(activeProvider)}
            <div class="row">
              <div>
                <div class="r-title">Base URL (optional)</div>
                <div class="r-sub">Custom endpoint for {activeProvider}</div>
              </div>
              <input
                class="dark-in selectable"
                value={currentProviderBaseUrl}
                onchange={(e) => handleProviderBaseUrlChange(e.currentTarget.value)}
                placeholder="Default endpoint"
              />
            </div>
          {/if}

          <div class="row">
            <span
              class="r-sub test-msg"
              class:test-ok={providerTestResult?.ok === true}
              class:test-err={providerTestResult?.ok === false}
              title={providerTestResult?.message || ''}
            >
              {providerTestResult?.message || 'Test your active provider connection'}
            </span>
            <button class="pill-btn" disabled={testingProvider} onclick={runProviderTest}>
              {testingProvider ? 'Testing...' : 'Test connection'}
            </button>
          </div>
        </div>

      {:else if store.settingsTab === 'computer'}
        <h2>Computer</h2>
        <div class="sec-lbl">Your computer</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Execution on this computer</div>
              <div class="r-sub">Let bots open files and run sandboxed tasks on your computer.</div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.execution_mode}
              onchange={(e) => store.updateSettings({ execution_mode: e.currentTarget.value })}
            >
              <option>Ask every time</option>
              <option>Auto-approve safe tasks</option>
              <option>Off</option>
            </select>
          </div>
        </div>

        <div class="sec-lbl">Manage devices</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">
                {deviceInfo?.hostname || (isElectron ? formatPlatform(window.clankers?.platform) : 'Browser Session')}
              </div>
              <div class="r-sub">
                <span class="green-dot">●</span>
                {#if deviceInfo}
                  {formatPlatform(deviceInfo.platform)} ({deviceInfo.arch}) · {deviceInfo.osVersion} · Online now
                {:else if isElectron}
                  Desktop runtime · Online now
                {:else}
                  Web client connected to {backendUrl}
                {/if}
              </div>
            </div>
            <span class="r-sub">This device</span>
          </div>
        </div>

        <div class="sec-lbl">Messages</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Read texts</div>
              <div class="r-sub">Allow bots to read conversations in Messages on this Mac</div>
            </div>
            <button
              class="sw"
              class:on={store.settings.read_texts}
              onclick={() => store.updateSettings({ read_texts: !store.settings.read_texts })}
              aria-label="Read texts"
            >
              <span class="kn"></span>
            </button>
          </div>
        </div>

      {:else if store.settingsTab === 'permissions'}
        <div class="sec-head-row top-head">
          <h2>Permissions</h2>
          <button
            class="refresh-btn"
            disabled={refreshingPermissions}
            onclick={refreshPermissions}
          >
            <RefreshCw size={12} class={refreshingPermissions ? 'spin' : ''} />
            <span>{refreshingPermissions ? 'Refreshing...' : 'Refresh'}</span>
          </button>
        </div>

        <div class="sec-lbl">Runtime &amp; Backend</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Desktop Environment</div>
              <div class="r-sub">
                {#if deviceInfo}
                  Electron desktop on {formatPlatform(deviceInfo.platform)} ({deviceInfo.arch})
                {:else if isElectron}
                  Electron desktop bridge active
                {:else}
                  Running in browser mode (native desktop APIs unavailable)
                {/if}
              </div>
            </div>
            <span class={isElectron ? 'badge-ok' : 'badge-muted'}>
              {isElectron ? 'Desktop' : 'Web'}
            </span>
          </div>
          <div class="row">
            <div>
              <div class="r-title">Local Backend Server</div>
              <div class="r-sub selectable">{backendUrl}</div>
            </div>
            <span class={store.ready ? 'badge-ok' : 'badge-warn'}>
              {store.ready ? 'Connected' : 'Offline'}
            </span>
          </div>
          {#if claudeCheck}
            <div class="row">
              <div>
                <div class="r-title">Claude Code Runtime</div>
                <div class="r-sub">{claudeCheck.detail || 'Local CLI integration'}</div>
              </div>
              <span class={claudeCheck.available ? 'badge-ok' : 'badge-warn'}>
                {claudeCheck.available ? 'Available' : 'Unavailable'}
              </span>
            </div>
          {/if}
          {#if antigravityCheck}
            <div class="row">
              <div>
                <div class="r-title">Antigravity Runtime</div>
                <div class="r-sub">{antigravityCheck.detail || 'Local agent integration'}</div>
              </div>
              <span class={antigravityCheck.available ? 'badge-ok' : 'badge-warn'}>
                {antigravityCheck.available ? 'Available' : 'Unavailable'}
              </span>
            </div>
          {/if}
        </div>

        <div class="sec-lbl">macOS App Access</div>
        <div class="card">
          {#if store.macAppStatus.length === 0}
            <div class="row">
              <span class="r-sub">No macOS app permission checks reported by backend.</span>
            </div>
          {:else}
            {#each store.macAppStatus as app (app.app_id)}
              <div class="row">
                <div>
                  <div class="r-title">{app.name}</div>
                  <div class="r-sub">{app.detail || (app.supported ? 'Local macOS integration' : 'Unsupported on this platform')}</div>
                </div>
                {#if !app.supported}
                  <span class="badge-muted">Unsupported</span>
                {:else if app.connected}
                  <span class="badge-ok">Connected</span>
                {:else}
                  <span class="badge-warn">Not granted</span>
                {/if}
              </div>
            {/each}
          {/if}
        </div>

      {:else if store.settingsTab === 'vault'}
        <h2>Vault</h2>
        <div class="sec-lbl">Saved credentials</div>
        <div class="card">
          {#if store.allVault.length === 0}
            <div class="row"><span class="r-sub">No vault logins saved yet.</span></div>
          {:else}
            {#each store.allVault as v (v.id)}
              {#if editingVaultId === v.id}
                <div class="vault-edit-form">
                  <div class="vault-edit-grid">
                    <input class="dark-in selectable" placeholder="Label *" bind:value={editVaultLabel} />
                    <input class="dark-in selectable" placeholder="URL (optional)" bind:value={editVaultUrl} />
                    <input class="dark-in selectable" placeholder="Username *" bind:value={editVaultUser} />
                    <input class="dark-in selectable" type="password" placeholder="Password" bind:value={editVaultPass} />
                  </div>
                  <div class="prof-actions">
                    <button class="pill-btn" onclick={() => (editingVaultId = null)}>Cancel</button>
                    <button
                      class="pill-btn primary"
                      disabled={!canSaveVaultEdit || savingVaultEdit}
                      onclick={saveEditVault}
                    >
                      <Check size={12} />
                      <span>{savingVaultEdit ? 'Saving...' : 'Save'}</span>
                    </button>
                  </div>
                </div>
              {:else}
                <div class="row">
                  <div class="vault-meta">
                    <div class="r-title">{v.label}</div>
                    <div class="r-sub vault-sub-line">
                      <span>{v.username}</span>
                      {#if v.url}
                        <span class="vault-dot">·</span>
                        <span class="vault-url selectable">{v.url}</span>
                      {/if}
                      <span class="vault-dot">·</span>
                      <span class="vault-pass selectable">
                        {revealedVaultIds[v.id] ? v.password || '(empty)' : '••••••••'}
                      </span>
                    </div>
                  </div>
                  <div class="vault-actions">
                    <button
                      class="vault-ico-btn"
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
                      class="vault-ico-btn"
                      title="Copy password"
                      aria-label="Copy password"
                      onclick={() => store.copyText(v.password, 'Password copied')}
                    >
                      <Copy size={14} />
                    </button>
                    <button
                      class="vault-ico-btn"
                      title="Edit entry"
                      aria-label="Edit entry"
                      onclick={() => startEditVault(v)}
                    >
                      <Pencil size={14} />
                    </button>
                    <button
                      class="del-btn"
                      title="Delete entry"
                      aria-label="Delete entry"
                      onclick={() => store.deleteVaultEntry(v.id)}
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>
              {/if}
            {/each}
          {/if}
          <div class="vault-add">
            <input class="dark-in selectable" placeholder="Label *" bind:value={newVaultLabel} />
            <input class="dark-in selectable" placeholder="URL (optional)" bind:value={newVaultUrl} />
            <input class="dark-in selectable" placeholder="Username *" bind:value={newVaultUser} />
            <input class="dark-in selectable" type="password" placeholder="Password" bind:value={newVaultPass} />
            <button class="pill-btn primary" disabled={!canAddVault} onclick={addGlobalVault}>Add</button>
          </div>
        </div>

      {:else if store.settingsTab === 'usage'}
        <h2>Usage &amp; billing</h2>
        <div class="sec-lbl">Weekly usage</div>
        <div class="card">
          <div class="row col">
            <div class="usage-top">
              <span class="r-title">{store.settings.weekly_usage_pct}% used</span>
              <span class="r-sub">{store.settings.messages_sent} messages sent</span>
            </div>
            <div class="bar-bg">
              <div class="bar-fill" style:width="{Math.max(store.settings.weekly_usage_pct, 2)}%"></div>
            </div>
          </div>
        </div>

      {:else}
        <h2>Updates</h2>
        <div class="sec-lbl">Version</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">
                Clankers {appVersion ? formatVersion(appVersion) : '(Local build)'}
              </div>
              <div class="r-sub">
                {#if deviceInfo}
                  {formatPlatform(deviceInfo.platform)} ({deviceInfo.arch}) · {deviceInfo.osVersion}
                {:else}
                  Electron + Svelte 5 + Rust (Axum &amp; SQLite)
                {/if}
              </div>
            </div>
            <span class="badge-ok">Installed</span>
          </div>
        </div>
      {/if}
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
    width: 896px;
    max-width: calc(100vw - 48px);
    height: 660px;
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    display: flex;
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.72);
  }

  .nav-col {
    width: 222px;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-subtle);
    padding: 16px 12px 14px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .nav-items {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .nav-btn {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 10px;
    font-size: 13.5px;
    color: var(--text-secondary);
    text-align: left;
  }

  .nav-btn:hover {
    background: var(--bg-surface);
    color: var(--text-strong);
  }

  .nav-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-weight: 500;
  }

  .content-col {
    flex: 1;
    overflow-y: auto;
    padding: 26px 32px 32px;
    position: relative;
  }

  .close-x {
    position: absolute;
    top: 18px;
    right: 18px;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .close-x:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  h2 {
    margin: 0 0 18px;
    font-size: 18px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .top-head {
    margin-top: 0 !important;
    margin-bottom: 18px !important;
    padding-right: 36px;
  }

  .top-head h2 {
    margin: 0;
  }

  .sec-lbl {
    font-size: 12.5px;
    color: var(--text-secondary);
    margin: 18px 0 8px;
  }

  .card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    overflow: hidden;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .row:last-child {
    border-bottom: none;
  }

  .row.col {
    flex-direction: column;
    align-items: stretch;
  }

  .acct-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .acct-av {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
    font-weight: 500;
    flex-shrink: 0;
  }

  .email-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .copy-mini {
    color: var(--text-secondary);
    display: flex;
  }

  .acct-btns,
  .row-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .r-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .r-sub {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .pill-btn {
    padding: 7px 14px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .pill-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
  }

  .danger-pill {
    color: #f87171;
    background: rgba(229, 57, 69, 0.14);
  }

  .danger-pill:hover:not(:disabled) {
    background: rgba(229, 57, 69, 0.24);
  }

  .dark-sel,
  .dark-in {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 9px;
    padding: 6px 11px;
    font-size: 13px;
    color: var(--text-strong);
    outline: none;
  }

  .dark-in {
    min-width: 220px;
  }

  .sw {
    width: 38px;
    height: 22px;
    border-radius: 999px;
    background: #35353a;
    padding: 2px;
    display: flex;
    align-items: center;
    flex-shrink: 0;
    transition: background 0.16s ease;
  }

  .sw.on {
    background: #2f80ed;
  }

  .kn {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform 0.16s ease;
  }

  .sw.on .kn {
    transform: translateX(16px);
  }

  .green-dot {
    color: #14c370;
  }

  .badge-ok {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .badge-warn {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .badge-muted {
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .runtime-title-flex {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .badge-active {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .badge-active.claude {
    background: rgba(217, 119, 87, 0.18);
    color: #f6b299;
    border: 1px solid rgba(217, 119, 87, 0.35);
  }

  .badge-active.pi {
    background: rgba(16, 185, 129, 0.2);
    color: #6ee7b7;
    border: 1px solid rgba(16, 185, 129, 0.4);
  }

  .badge-active.antigravity {
    background: rgba(99, 102, 241, 0.2);
    color: #c7d2fe;
    border: 1px solid rgba(129, 140, 248, 0.4);
  }

  .engine-choice-card {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-bottom: 18px;
  }

  .engine-choice-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .global-engine-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
  }

  .global-engine-opt {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 12px 13px;
    border-radius: 11px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    text-align: left;
    cursor: pointer;
    transition: border-color 0.14s ease, background 0.14s ease, box-shadow 0.14s ease;
  }

  .global-engine-opt:hover {
    background: var(--bg-surface-hover);
  }

  .global-engine-opt.claude.active {
    border-color: rgba(217, 119, 87, 0.65);
    background: rgba(217, 119, 87, 0.1);
    box-shadow: 0 0 0 1px rgba(217, 119, 87, 0.25);
  }

  .global-engine-opt.pi.active {
    border-color: rgba(16, 185, 129, 0.68);
    background: rgba(16, 185, 129, 0.11);
    box-shadow: 0 0 0 1px rgba(16, 185, 129, 0.26);
  }

  .global-engine-opt.antigravity.active {
    border-color: rgba(129, 140, 248, 0.7);
    background: rgba(99, 102, 241, 0.12);
    box-shadow: 0 0 0 1px rgba(129, 140, 248, 0.28);
  }

  .ge-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ge-icon {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    flex-shrink: 0;
  }

  .ge-icon.claude {
    background: rgba(217, 119, 87, 0.2);
    color: #f6b299;
  }

  .ge-icon.pi {
    background: rgba(16, 185, 129, 0.22);
    color: #6ee7b7;
    font-weight: 700;
  }

  .ge-icon.antigravity {
    background: rgba(99, 102, 241, 0.22);
    color: #c7d2fe;
  }

  .ge-name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    flex: 1;
  }

  .ge-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-strong);
  }

  .ge-sub {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.35;
  }

  /* Bots tab */
  .bots-header-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 36px;
    margin-bottom: 14px;
  }

  .bots-header-row h2 {
    margin: 0;
  }

  .create-bot-btn {
    padding: 6px 13px;
    font-size: 12.5px;
  }

  .bots-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 14px;
    flex-wrap: wrap;
  }

  .bots-search {
    flex: 1;
    min-width: 180px;
    height: 34px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 999px;
    padding: 0 12px;
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-secondary);
  }

  .bots-search input {
    flex: 1;
    background: transparent !important;
    border: none !important;
    outline: none;
    font-size: 13px;
    color: var(--text-strong);
  }

  .vis-filter {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .vis-pill {
    padding: 5px 11px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
  }

  .vis-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .vis-pill.active {
    background: var(--text-strong);
    color: var(--bg-chat);
    border-color: transparent;
  }

  .bot-mgmt-row {
    gap: 12px;
  }

  .bot-mgmt-info {
    flex: 1;
    min-width: 0;
  }

  .bot-mgmt-text {
    min-width: 0;
    flex: 1;
  }

  .bot-name-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .bot-desc-line {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mini-tag {
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 500;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .mini-tag.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .mini-tag.accent {
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .mini-tag.model-tag.kind-anthropic,
  .mini-tag.model-tag.kind-claude {
    background: rgba(249, 103, 14, 0.14);
    color: #fb923c;
  }

  .mini-tag.model-tag.kind-openai {
    background: rgba(20, 195, 112, 0.14);
    color: #3be08d;
  }

  .mini-tag.model-tag.kind-xai {
    background: rgba(144, 90, 251, 0.16);
    color: #b794f4;
  }

  .mini-tag.model-tag.kind-ollama {
    background: rgba(19, 184, 163, 0.16);
    color: #2dd4bf;
  }

  .mini-tag.model-tag.kind-agy {
    background: rgba(24, 132, 252, 0.16);
    color: #60a5fa;
  }

  .mini-tag.model-tag.kind-pi {
    background: rgba(16, 185, 129, 0.18);
    color: #34d399;
  }

  .bot-mgmt-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .bot-model-sel {
    height: 28px;
    max-width: 168px;
    padding: 0 8px;
    border-radius: 8px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 11.5px;
    outline: none;
    cursor: pointer;
  }

  .bot-model-sel:focus {
    border-color: var(--accent-color);
  }

  .bot-act-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
  }

  .bot-act-btn:hover {
    background: var(--bg-surface-active);
  }

  .bot-ico-btn {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .bot-ico-btn:hover:not(:disabled) {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .bot-ico-btn:disabled {
    opacity: 0.45;
  }

  .sec-head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 18px 0 8px;
  }

  .sec-head-row .sec-lbl {
    margin: 0;
  }

  .refresh-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .refresh-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .refresh-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .runtime-card {
    margin-bottom: 12px;
  }

  .runtime-header {
    background: rgba(255, 255, 255, 0.015);
  }

  .runtime-id {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .rt-icon {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 16px;
    font-weight: 700;
    flex-shrink: 0;
  }

  .rt-claude {
    background: #d97757;
    color: #ffffff;
  }

  .rt-ag {
    background: #4285f4;
    color: #ffffff;
  }

  .rt-pi {
    background: #10b981;
    color: #ffffff;
  }

  .test-msg {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .test-ok {
    color: #3be08d;
  }

  .test-err {
    color: #f87171;
  }

  .pill-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  :global(.spin) {
    animation: rt-spin 0.9s linear infinite;
  }

  @keyframes rt-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .vault-add {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr 1fr auto;
    gap: 8px;
    padding: 12px 16px;
    border-top: 1px solid var(--border-subtle);
    align-items: center;
  }

  .vault-add .dark-in {
    min-width: 0;
    width: 100%;
  }

  .vault-edit-form {
    padding: 12px 16px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .vault-edit-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .vault-edit-grid .dark-in {
    min-width: 0;
    width: 100%;
  }

  .del-btn {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .del-btn:hover {
    color: #f04d58;
    background: rgba(240, 77, 88, 0.1);
  }

  .edit-prof-btn,
  .restore-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .pill-btn.primary {
    background: #f2f2f2;
    color: #111111;
  }

  .pill-btn.primary:hover:not(:disabled) {
    background: #ffffff;
  }

  .profile-edit-form {
    padding: 12px 16px 14px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .prof-grid {
    display: grid;
    grid-template-columns: 1fr 1fr 90px;
    gap: 10px;
  }

  .prof-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .prof-field .dark-in {
    min-width: 0;
    width: 100%;
  }

  .prof-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .vault-meta {
    min-width: 0;
    flex: 1;
  }

  .vault-sub-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .vault-url {
    color: var(--accent-color);
  }

  .vault-dot {
    opacity: 0.5;
  }

  .vault-pass {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .vault-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .vault-ico-btn {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .vault-ico-btn:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .usage-top {
    display: flex;
    justify-content: space-between;
    margin-bottom: 10px;
  }

  .bar-bg {
    height: 8px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    overflow: hidden;
  }

  .bar-fill {
    height: 100%;
    background: #4d9bff;
    border-radius: 999px;
  }
</style>
