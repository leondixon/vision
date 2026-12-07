<script lang="ts">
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
    Check,
    Cloud,
    Laptop,
    Power,
    Terminal,
    ExternalLink
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api, getApiBase } from '../api';
  import {
    buildAntigravityQuickModelOptions,
    formatModelBadge,
    getBotClaudeModel,
    groupAntigravityModels
  } from '../models';
  import { store } from '../stores/app.svelte';
  import {
    findQuotaBucket,
    formatQuotaPct,
    formatResetCountdown,
    quotaFillColor
  } from '../usage';
  import type { Bot, CloudTestResponse, VaultEntry } from '../types';

  let refreshingIntegrations = $state(false);
  let testingAntigravity = $state(false);
  let antigravityTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingClaude = $state(false);
  let claudeTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingRex = $state(false);
  let installingRexSkill = $state(false);
  let rexActionResult = $state<{ ok: boolean; message: string } | null>(null);
  let revealGeminiKey = $state(false);

  // Cloud / Remote Computer settings state
  let cloudTestResult = $state<CloudTestResponse | null>(null);
  let testingCloud = $state(false);
  let revealCloudToken = $state(false);
  let cloudUrlDraft = $state('');
  let cloudTokenDraft = $state('');
  let cloudProjectDraft = $state('');
  let cloudZoneDraft = $state('us-central1-a');
  let cloudInstanceDraft = $state('clankers-cloud-vm');
  let cloudAutoSleepDraft = $state(30);
  let cloudBudgetDraft = $state(40);
  let cloudDraftsSynced = $state(false);
  let savingCloud = $state(false);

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
  let addingGlobalVault = $state(false);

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

  let loadedMics = false;
  let loadedDevice = false;

  const isBotsTab = $derived(store.settingsTab === 'bots');
  const allBots = $derived.by(() => {
    if (!isBotsTab) return [] as Bot[];
    const map = new Map<string, Bot>();
    for (const b of store.bots) map.set(b.id, b);
    for (const hb of store.hiddenBots) {
      if (!map.has(hb.id)) map.set(hb.id, hb);
    }
    return Array.from(map.values());
  });

  const filteredBots = $derived.by(() => {
    if (!isBotsTab) return [] as Bot[];
    const q = botSearch.trim().toLowerCase();
    return allBots.filter((b) => {
      if (botVisibility === 'visible' && b.hidden) return false;
      if (botVisibility === 'hidden' && !b.hidden) return false;
      if (!q) return true;
      return (
        b.name.toLowerCase().includes(q) ||
        (b.description || '').toLowerCase().includes(q) ||
        (b.provider || '').toLowerCase().includes(q) ||
        (b.model || '').toLowerCase().includes(q) ||
        (b.antigravity_model || '').toLowerCase().includes(q)
      );
    });
  });

  const microphoneSelectOptions = $derived.by(() => {
    const current = store.settings.microphone;
    return current && !micOptions.includes(current) ? [...micOptions, current] : micOptions;
  });

  const isElectron = typeof window !== 'undefined' && !!window.clankers;
  const backendUrl = getApiBase();

  $effect(() => {
    const tab = store.settingsTab;
    if (tab === 'general') {
      store.loadHiddenBots();
      if (!loadedMics) {
        loadedMics = true;
        void loadMicrophones();
      }
    } else if (tab === 'bots') {
      store.loadHiddenBots();
    } else if (tab === 'models') {
      void store.loadRexStatus();
    } else if (tab === 'permissions') {
      store.loadMacStatus();
      if (!loadedDevice) {
        loadedDevice = true;
        void loadDeviceAndVersion();
      }
    } else if (tab === 'computer') {
      syncCloudDraftsFromSettings();
      void store.refreshCloudComputerStatus();
      if (!loadedDevice) {
        loadedDevice = true;
        void loadDeviceAndVersion();
      }
    } else if (tab === 'updates' && !loadedDevice) {
      loadedDevice = true;
      void loadDeviceAndVersion();
    }
  });

  function syncCloudDraftsFromSettings() {
    cloudUrlDraft = store.settings.cloud_computer_url || '';
    cloudTokenDraft = store.settings.cloud_computer_token || '';
    cloudProjectDraft = store.settings.cloud_gcp_project || '';
    cloudZoneDraft = store.settings.cloud_gcp_zone || 'us-central1-a';
    cloudInstanceDraft = store.settings.cloud_gcp_instance || 'clankers-cloud-vm';
    cloudAutoSleepDraft = store.settings.cloud_auto_sleep_mins ?? 30;
    cloudBudgetDraft = store.settings.cloud_monthly_budget_usd ?? 40;
    cloudDraftsSynced = true;
  }

  function generateCloudToken() {
    const bytes = new Uint8Array(24);
    if (typeof crypto !== 'undefined' && crypto.getRandomValues) {
      crypto.getRandomValues(bytes);
    } else {
      for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
    }
    const token = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
    cloudTokenDraft = token;
    revealCloudToken = true;
    void saveCloudSettings();
  }

  async function saveCloudSettings(silent = false) {
    if (savingCloud) return;
    savingCloud = true;
    try {
      await store.updateSettings({
        cloud_computer_url: cloudUrlDraft.trim(),
        cloud_computer_token: cloudTokenDraft.trim(),
        cloud_gcp_project: cloudProjectDraft.trim(),
        cloud_gcp_zone: cloudZoneDraft.trim() || 'us-central1-a',
        cloud_gcp_instance: cloudInstanceDraft.trim() || 'clankers-cloud-vm',
        cloud_auto_sleep_mins: Math.max(0, Math.min(1440, Number(cloudAutoSleepDraft) || 0)),
        cloud_monthly_budget_usd: Math.max(0, Number(cloudBudgetDraft) || 40)
      });
      if (!silent) {
        store.showToast('Cloud computer settings saved');
      }
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save cloud computer settings');
    } finally {
      savingCloud = false;
    }
  }

  async function runCloudConnectionTest() {
    if (testingCloud) return;
    testingCloud = true;
    cloudTestResult = null;
    try {
      await saveCloudSettings(true);
      cloudTestResult = await store.testCloudComputer();
    } catch (e: any) {
      cloudTestResult = {
        ok: false,
        message: e?.message || 'Connection test failed',
        host_info: null
      };
    } finally {
      testingCloud = false;
    }
  }

  async function handleCloudWake() {
    try {
      await saveCloudSettings(true);
      const status = await store.startCloudComputer();
      if (status?.vm_external_ip && !cloudUrlDraft.trim()) {
        cloudUrlDraft = `http://${status.vm_external_ip}:8787`;
      }
    } catch {
      // toast shown by store
    }
  }

  async function handleCloudSleep() {
    try {
      await store.stopCloudComputer();
    } catch {
      // toast shown by store
    }
  }

  const cloudStatus = $derived(store.cloudComputerStatus);
  const cloudProvider = $derived(store.settings.cloud_computer_provider || 'none');
  const cloudBudgetUsedPct = $derived.by(() => {
    const u = cloudStatus?.usage;
    if (!u || !u.budget_usd || u.budget_usd <= 0) return 0;
    return Math.min(100, Math.max(0, (u.estimated_cost_usd / u.budget_usd) * 100));
  });
  const effectiveProvisionCmd = $derived.by(() => {
    if (cloudStatus?.provision_command && cloudDraftsSynced) {
      return cloudStatus.provision_command;
    }
    const inst = cloudInstanceDraft.trim() || 'clankers-cloud-vm';
    const zone = cloudZoneDraft.trim() || 'us-central1-a';
    const machine = store.settings.cloud_gcp_machine_type || 'e2-standard-2';
    const tok = cloudTokenDraft.trim() || '<YOUR_SECRET_TOKEN>';
    const proj = cloudProjectDraft.trim() ? ` --project=${cloudProjectDraft.trim()}` : '';
    return `gcloud compute instances create ${inst}${proj} --zone=${zone} --machine-type=${machine} --image-family=ubuntu-2404-lts-amd64 --image-project=ubuntu-os-cloud --tags=clankers-agent --metadata=clankers-token=${tok},clankers-auto-sleep-mins=${cloudAutoSleepDraft} --metadata-from-file=startup-script=scripts/gcp_vm_startup.sh && gcloud compute firewall-rules create allow-clankers-agent${proj} --allow=tcp:8787 --target-tags=clankers-agent`;
  });
  const effectiveLaunchCmd = $derived.by(() => {
    const tok = cloudTokenDraft.trim() || '<YOUR_SECRET_TOKEN>';
    return `python3 scripts/clankers_computer_agent.py --port 8787 --auto-sleep-mins 0 --token "${tok}"`;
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

  const navItems: Array<{ id: typeof store.settingsTab; label: string; icon: any }> = [
    { id: 'general', label: 'General', icon: Settings },
    { id: 'bots', label: 'Bots', icon: BotIcon },
    { id: 'models', label: 'AI Models & Integrations', icon: Sparkles },
    { id: 'computer', label: 'Computer', icon: Monitor },
    { id: 'permissions', label: 'Permissions', icon: Shield },
    { id: 'vault', label: 'Vault', icon: KeyRound },
    { id: 'usage', label: 'Usage & billing', icon: BarChart3 },
    { id: 'updates', label: 'Updates', icon: Download }
  ];

  const antigravityCheck = $derived(store.integrationStatus?.antigravity ?? null);
  const claudeCheck = $derived(store.integrationStatus?.claude_code ?? null);
  const claudeModels = $derived(store.providerModels?.claude_code?.models ?? []);
  const rexStatus = $derived(store.rexStatus);
  const rexConnected = $derived(Boolean(rexStatus?.available && rexStatus?.server_running));
  const rexDetailsSummary = $derived.by(() => {
    if (!rexStatus) return 'Checking Superlogical Rex connectivity...';
    if (rexConnected) {
      const parts: string[] = [];
      if (rexStatus.api_revision !== null && rexStatus.api_revision !== undefined) {
        parts.push(`API rev ${rexStatus.api_revision}`);
      }
      parts.push(`${rexStatus.session_count} ${rexStatus.session_count === 1 ? 'session' : 'sessions'}`);
      if (rexStatus.tailscale_state) {
        parts.push(`Tailscale: ${rexStatus.tailscale_state}`);
      }
      if (rexStatus.server_target) {
        parts.push(`Target: ${rexStatus.server_target}`);
      }
      return parts.join(' · ');
    }
    if (rexStatus.error) return rexStatus.error;
    if (rexStatus.available) {
      return 'Rex CLI detected, but the Rex server is not running. Open Rex to connect.';
    }
    return 'Superlogical Rex CLI not detected. Set CLI path or install Rex.app.';
  });

  async function refreshIntegrations() {
    refreshingIntegrations = true;
    try {
      await Promise.all([store.refreshIntegrationStatus(), store.loadRexStatus()]);
    } finally {
      refreshingIntegrations = false;
    }
  }

  async function runRexTest() {
    if (testingRex) return;
    testingRex = true;
    rexActionResult = null;
    try {
      const status = await store.testRex();
      if (status?.available && status.server_running) {
        const ver = status.version ? ` ${formatVersion(status.version)}` : '';
        rexActionResult = {
          ok: true,
          message: `Connected to Rex${ver} (${status.session_count} ${status.session_count === 1 ? 'session' : 'sessions'})`
        };
      } else {
        rexActionResult = {
          ok: false,
          message: status?.error || 'Rex server not detected'
        };
      }
    } catch (e: any) {
      rexActionResult = {
        ok: false,
        message: e?.message || 'Rex connection test failed'
      };
    } finally {
      testingRex = false;
    }
  }

  async function runRexSkillSetup() {
    if (installingRexSkill) return;
    installingRexSkill = true;
    rexActionResult = null;
    try {
      const res = await store.setupRexSkill();
      if (res) {
        rexActionResult = {
          ok: res.ok,
          message: res.output?.trim() || (res.ok ? 'Rex agent skills installed' : 'Rex skill setup failed')
        };
      } else {
        rexActionResult = {
          ok: false,
          message: 'Failed to install Rex agent skills'
        };
      }
    } catch (e: any) {
      rexActionResult = {
        ok: false,
        message: e?.message || 'Failed to install Rex agent skills'
      };
    } finally {
      installingRexSkill = false;
    }
  }

  async function saveRexSettings(patch: { rex_cli_path?: string; rex_server?: string }) {
    await store.updateSettings(patch);
    await store.loadRexStatus();
  }

  async function refreshPermissions() {
    refreshingPermissions = true;
    try {
      await Promise.all([store.loadMacStatus(), store.refreshIntegrationStatus()]);
    } finally {
      refreshingPermissions = false;
    }
  }

  async function runAntigravityTest() {
    testingAntigravity = true;
    antigravityTestResult = null;
    try {
      const res = await api.testIntegration('antigravity');
      antigravityTestResult = { ok: res.ok, message: res.message };
      await store.refreshIntegrationStatus();
      await store.loadProviderModels(true);
    } catch (e: any) {
      antigravityTestResult = { ok: false, message: e?.message || 'Antigravity test failed' };
    } finally {
      testingAntigravity = false;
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
    isBotsTab ? buildAntigravityQuickModelOptions(store.providerModels, store.settings) : []
  );
  const quickModelKeySet = $derived(new Set(quickModelOptions.map((q) => q.model ?? '')));
  const quickModelGroups = $derived.by(() => {
    if (!isBotsTab) return [] as Array<[string, typeof quickModelOptions]>;
    const map = new Map<string, typeof quickModelOptions>();
    for (const opt of quickModelOptions) {
      const list = map.get(opt.group);
      if (list) list.push(opt);
      else map.set(opt.group, [opt]);
    }
    return Array.from(map.entries());
  });
  const antigravityLiveModels = $derived(
    store.settingsTab === 'models' ? (store.providerModels?.antigravity?.models ?? []) : []
  );
  const antigravityGroupedModels = $derived(
    store.settingsTab === 'models' ? groupAntigravityModels(antigravityLiveModels) : null
  );

  function currentBotModelKey(bot: Bot): string {
    if (bot.provider === 'claude_code') return getBotClaudeModel(bot, store.providerModels);
    return (bot.antigravity_model || '').trim();
  }

  async function assignQuickModel(bot: Bot, nextVal: string) {
    const nextModel = nextVal.trim() || null;
    if (bot.provider === 'claude_code') {
      if (nextModel === (bot.model ?? null)) return;
      await store.updateBot(bot.id, { model: nextModel });
      return;
    }
    if (nextModel === (bot.antigravity_model ?? null)) return;
    await store.updateBot(bot.id, { antigravity_model: nextModel });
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
    if (!canAddVault || addingGlobalVault) return;
    addingGlobalVault = true;
    try {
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
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save vault entry');
    } finally {
      addingGlobalVault = false;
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
</script>

{#snippet bearerTokenField(inputId: string)}
  <div class="cloud-field span-2">
    <label for={inputId}>Bearer Token</label>
    <div class="token-row">
      <input
        id={inputId}
        type={revealCloudToken ? 'text' : 'password'}
        class="dark-in"
        placeholder="Shared secret token for agent auth"
        bind:value={cloudTokenDraft}
        onblur={() => saveCloudSettings(true)}
      />
      <button
        type="button"
        class="ico-btn"
        aria-label={revealCloudToken ? 'Hide bearer token' : 'Show bearer token'}
        title={revealCloudToken ? 'Hide token' : 'Show token'}
        onclick={() => (revealCloudToken = !revealCloudToken)}
      >
        {#if revealCloudToken}<EyeOff size={14} />{:else}<Eye size={14} />{/if}
      </button>
      <button
        type="button"
        class="pill-btn"
        aria-label="Generate random bearer token"
        onclick={generateCloudToken}
      >
        Generate
      </button>
    </div>
  </div>
{/snippet}

{#snippet cloudCmdBox(title: string, copyLabel: string, cmd: string, toastMsg: string)}
  <div class="cloud-cmd-box">
    <div class="cloud-cmd-head">
      <span class="cloud-cmd-lbl">
        <Terminal size={12} />
        <span>{title}</span>
      </span>
      <button
        type="button"
        class="pill-btn"
        aria-label={copyLabel}
        onclick={() => store.copyText(cmd, toastMsg)}
      >
        <Copy size={12} />
        <span>Copy</span>
      </button>
    </div>
    <pre class="cloud-cmd-pre selectable">{cmd}</pre>
  </div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.settingsOpen = false)}>
  <div
    class="modal"
    role="dialog"
    aria-modal="true"
    aria-label="Settings"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <nav class="nav-col" aria-label="Settings sections">
      <div class="nav-items">
        {#each navItems as item (item.id)}
          {@const Icon = item.icon}
          <button
            class="nav-btn"
            class:active={store.settingsTab === item.id}
            aria-current={store.settingsTab === item.id ? 'page' : undefined}
            onclick={() => (store.settingsTab = item.id)}
          >
            <Icon size={15} />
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
                class="pill-btn"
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
                    class="pill-btn"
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
              title="Refresh live models from Antigravity ACP"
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
              {@const currentModelKey = currentBotModelKey(b)}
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
                    {#if b.provider === 'claude_code'}
                      <option value="">
                        Default ({store.settings.claude_model || 'Claude Code default'})
                      </option>
                      <optgroup label="Claude Code">
                        {#each claudeModels as m (m.id)}
                          <option value={m.id}>{m.name}</option>
                        {/each}
                      </optgroup>
                    {:else}
                    {#if !quickModelKeySet.has(currentModelKey)}
                      <option value={currentModelKey}>
                        {badge ? `${badge.label} (custom)` : 'Custom model'}
                      </option>
                    {/if}
                    {#each quickModelGroups as [groupLabel, opts] (groupLabel)}
                      {#if groupLabel === 'Default'}
                        {#each opts as q (q.model ?? '')}
                          <option value={q.model ?? ''}>{q.label}</option>
                        {/each}
                      {:else}
                        <optgroup label={groupLabel}>
                          {#each opts as q (q.model ?? '')}
                            <option value={q.model ?? ''}>{q.label}</option>
                          {/each}
                        </optgroup>
                      {/if}
                    {/each}
                    {/if}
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
                      class="ico-btn"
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
                    class="ico-btn"
                    title="Duplicate bot"
                    aria-label="Duplicate bot"
                    disabled={duplicatingBotId === b.id}
                    onclick={() => handleDuplicateBot(b)}
                  >
                    <Copy size={13} />
                  </button>
                  {#if b.hidden}
                    <button
                      class="ico-btn"
                      title="Restore to sidebar"
                      aria-label="Restore to sidebar"
                      onclick={() => store.unhideBot(b.id)}
                    >
                      <RotateCcw size={13} />
                    </button>
                  {:else}
                    <button
                      class="ico-btn"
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

        <div class="sec-head-row">
          <div class="sec-lbl">Antigravity ACP Runtime</div>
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

        <!-- Antigravity Card -->
        <div class="card runtime-card">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-ag">✦</span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Antigravity</span>
                  <span class="badge-active antigravity">Active</span>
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
              <div class="r-title">Default Antigravity model</div>
              <div class="r-sub">
                {#if store.loadingProviderModels}
                  Fetching live models from Antigravity ACP...
                {:else if antigravityLiveModels.length > 0}
                  Default model for bots &amp; threads ({antigravityLiveModels.length} live ACP models)
                {:else}
                  Default model for bots &amp; threads · run `agy acp --login` and click Refresh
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

        <div class="sec-lbl">Claude Code (Claude Subscription)</div>
        <div class="card runtime-card" aria-label="Claude Code integration">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-claude" aria-hidden="true">✳</span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Claude Code</span>
                  {#if claudeCheck?.available}
                    <span class="badge-active claude">Signed in</span>
                  {/if}
                </div>
                <div class="r-sub">
                  {claudeCheck?.detail || 'Runs bots on your Claude subscription via the claude CLI (run claude auth login)'}
                </div>
              </div>
            </div>
            {#if claudeCheck}
              {#if claudeCheck.available}
                <span class="badge-ok">Detected · CLI</span>
              {:else}
                <span class="badge-warn">Not ready</span>
              {/if}
            {:else}
              <span class="badge-muted">Checking...</span>
            {/if}
          </div>

          <div class="row">
            <span class="r-title">Transport mode</span>
            <span class="r-sub">CLI — Subscription (<code>claude -p</code>)</span>
          </div>

          <div class="row">
            <label class="r-title" for="claude-cli-path">CLI binary path</label>
            <input
              id="claude-cli-path"
              class="dark-in selectable"
              value={store.settings.claude_cli_path}
              onchange={(e) => store.updateSettings({ claude_cli_path: e.currentTarget.value })}
              placeholder={claudeCheck?.binary_path || 'claude'}
            />
          </div>

          <div class="row">
            <label class="r-title" for="claude-permission-mode">Permission mode</label>
            <select
              id="claude-permission-mode"
              class="dark-sel"
              value={store.settings.claude_permission_mode}
              onchange={(e) => store.updateSettings({ claude_permission_mode: e.currentTarget.value })}
            >
              <option value="default">Default</option>
              <option value="acceptEdits">Accept Edits</option>
              <option value="auto">Auto</option>
              <option value="plan">Plan</option>
              <option value="dontAsk">Don't Ask</option>
              <option value="bypassPermissions">Bypass All Permissions</option>
            </select>
          </div>

          <div class="row">
            <div>
              <label class="r-title" for="claude-default-model">Default Claude model</label>
              <div class="r-sub">Used by Claude Code bots without their own model</div>
            </div>
            <select
              id="claude-default-model"
              class="dark-sel"
              value={store.settings.claude_model}
              onchange={(e) => store.updateSettings({ claude_model: e.currentTarget.value })}
            >
              <option value="">Claude Code default</option>
              {#each claudeModels as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </select>
          </div>

          <div class="row">
            <span
              class="r-sub test-msg"
              class:test-ok={claudeTestResult?.ok === true}
              class:test-err={claudeTestResult?.ok === false}
              aria-live="polite"
            >
              {claudeTestResult?.message || 'Verify the claude CLI is installed and signed in'}
            </span>
            <button class="pill-btn" disabled={testingClaude} onclick={runClaudeTest}>
              {testingClaude ? 'Testing...' : 'Test Claude Code'}
            </button>
          </div>
        </div>

        <div class="sec-lbl">Superlogical Rex (Terminal Orchestration)</div>
        <div class="card runtime-card" aria-label="Superlogical Rex integration">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-rex" aria-hidden="true">
                <Terminal size={16} />
              </span>
              <div>
                <div class="r-title runtime-title-flex">
                  <span>Superlogical Rex</span>
                  {#if rexConnected}
                    <span class="badge-active rex">Connected</span>
                  {/if}
                </div>
                <div class="r-sub">{rexDetailsSummary}</div>
              </div>
            </div>
            {#if rexStatus}
              {#if rexConnected}
                <span class="badge-ok">
                  Connected{rexStatus.version ? ` · ${formatVersion(rexStatus.version)}` : ''}
                </span>
              {:else}
                <span class="badge-warn">Not detected</span>
              {/if}
            {:else}
              <span class="badge-muted">Checking...</span>
            {/if}
          </div>

          <div class="row">
            <div>
              <label class="r-title" for="settings-rex-cli-path">Rex CLI Path</label>
              <div class="r-sub">Leave blank to auto-detect from Rex.app or PATH</div>
            </div>
            <input
              id="settings-rex-cli-path"
              type="text"
              class="dark-in selectable"
              value={store.settings.rex_cli_path}
              onchange={(e) => saveRexSettings({ rex_cli_path: e.currentTarget.value.trim() })}
              placeholder={rexStatus?.cli_path || '/Applications/Rex.app/Contents/MacOS/rex'}
            />
          </div>

          <div class="row">
            <div>
              <label class="r-title" for="settings-rex-server">Remote Rex Server (-S)</label>
              <div class="r-sub">Optional SSH or Tailscale host label for remote Rex sessions</div>
            </div>
            <input
              id="settings-rex-server"
              type="text"
              class="dark-in selectable"
              value={store.settings.rex_server}
              onchange={(e) => saveRexSettings({ rex_server: e.currentTarget.value.trim() })}
              placeholder="Local server (or SSH/Tailscale host label)"
            />
          </div>

          <div class="row rex-action-row">
            <span
              class="r-sub test-msg"
              class:test-ok={rexActionResult?.ok === true}
              class:test-err={rexActionResult?.ok === false}
              role="status"
              aria-live="polite"
            >
              {rexActionResult?.message ||
                (rexStatus?.skill_status
                  ? `Skills: ${rexStatus.skill_status}`
                  : 'Test Rex connectivity, install agent skills, or open Rex.app')}
            </span>
            <div class="rex-actions">
              <button
                type="button"
                class="pill-btn"
                disabled={testingRex}
                onclick={runRexTest}
              >
                {testingRex ? 'Testing...' : 'Test Connection'}
              </button>
              <button
                type="button"
                class="pill-btn"
                disabled={installingRexSkill}
                onclick={runRexSkillSetup}
              >
                {installingRexSkill ? 'Installing...' : 'Install Rex Agent Skills'}
              </button>
              <button
                type="button"
                class="pill-btn"
                onclick={() => store.openRexApp()}
                aria-label="Open Superlogical Rex app"
              >
                <ExternalLink size={12} />
                <span>Open Rex</span>
              </button>
            </div>
          </div>
        </div>

        <div class="sec-lbl">Gemini API (Video/Audio Teach-a-Task)</div>
        <div class="card">
          <div class="row">
            <div>
              <label class="r-title" for="settings-gemini-api-key">Gemini API key</label>
              <div class="r-sub">
                Used by Teach-a-Task to analyze uploaded or recorded video &amp; audio demos. You can also set the
                <code>GEMINI_API_KEY</code> environment variable as a fallback.
              </div>
            </div>
            <div class="token-row" style="min-width: 240px;">
              <input
                id="settings-gemini-api-key"
                type={revealGeminiKey ? 'text' : 'password'}
                class="dark-in selectable"
                autocomplete="off"
                value={store.settings.gemini_api_key}
                onchange={(e) => store.updateSettings({ gemini_api_key: e.currentTarget.value.trim() })}
                placeholder="AIza..."
              />
              <button
                type="button"
                class="ico-btn"
                aria-label={revealGeminiKey ? 'Hide Gemini API key' : 'Show Gemini API key'}
                aria-pressed={revealGeminiKey}
                title={revealGeminiKey ? 'Hide API key' : 'Show API key'}
                onclick={() => (revealGeminiKey = !revealGeminiKey)}
              >
                {#if revealGeminiKey}
                  <EyeOff size={14} />
                {:else}
                  <Eye size={14} />
                {/if}
              </button>
            </div>
          </div>

          <div class="row">
            <div>
              <label class="r-title" for="settings-gemini-teach-model">Gemini teach model</label>
              <div class="r-sub">Multimodal Gemini model used for step extraction (default: <code>gemini-2.5-pro</code>).</div>
            </div>
            <input
              id="settings-gemini-teach-model"
              type="text"
              class="dark-in selectable"
              value={store.settings.gemini_teach_model}
              onchange={(e) =>
                store.updateSettings({
                  gemini_teach_model: e.currentTarget.value.trim() || 'gemini-2.5-pro'
                })}
              placeholder="gemini-2.5-pro"
            />
          </div>
        </div>

      {:else if store.settingsTab === 'computer'}
        <h2>Computer</h2>
        <div class="sec-lbl">Your computer</div>
        <div class="card">
          <div class="row">
            <div>
              <label class="r-title" for="settings-execution-mode">Execution on this computer</label>
              <div class="r-sub">Let bots open files and run sandboxed tasks on your computer (and remote computer).</div>
            </div>
            <select
              id="settings-execution-mode"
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

        <div class="sec-head-row">
          <div class="sec-lbl">Cloud / Remote Computer</div>
          <button
            type="button"
            class="refresh-btn"
            disabled={store.cloudComputerLoading}
            aria-label="Refresh cloud computer status"
            onclick={() => store.refreshCloudComputerStatus()}
          >
            <RefreshCw size={12} class={store.cloudComputerLoading ? 'spin' : ''} />
            <span>{store.cloudComputerLoading ? 'Checking…' : 'Refresh'}</span>
          </button>
        </div>

        <div class="card cloud-card">
          <div class="row">
            <div>
              <label class="r-title" for="cloud-provider-select">Remote computer provider</label>
              <div class="r-sub">
                Run browser &amp; shell tasks on a shared auto-sleeping GCP VM or your Home MacBook over Tailscale/LAN.
              </div>
            </div>
            <select
              id="cloud-provider-select"
              class="dark-sel"
              value={cloudProvider}
              onchange={(e) => {
                cloudTestResult = null;
                void store.updateSettings({ cloud_computer_provider: e.currentTarget.value });
              }}
            >
              <option value="none">Local Mac only (Off)</option>
              <option value="gcp_vm">Shared GCP VM ($40/mo credit)</option>
              <option value="remote_host">Home MacBook / Remote Host ($0)</option>
            </select>
          </div>

          {#if cloudProvider === 'gcp_vm'}
            <div class="row cloud-status-row">
              <div class="cloud-status-left">
                <div class="r-title cloud-title-flex">
                  <Cloud size={15} />
                  <span>gcloud CLI</span>
                  {#if cloudStatus?.gcloud_installed}
                    <span class="cloud-badge ok">Detected</span>
                  {:else}
                    <span class="cloud-badge warn">Not installed</span>
                  {/if}
                </div>
                <div class="r-sub">
                  {#if cloudStatus?.gcloud_installed}
                    {cloudStatus.gcloud_account
                      ? `Signed in as ${cloudStatus.gcloud_account}`
                      : 'Installed — run `gcloud auth login` if VM start/stop fails.'}
                  {:else}
                    Install via Homebrew: <code>brew install --cask google-cloud-sdk &amp;&amp; gcloud auth login</code>
                  {/if}
                </div>
              </div>
              {#if !cloudStatus?.gcloud_installed}
                <button
                  type="button"
                  class="pill-btn"
                  aria-label="Copy gcloud install command"
                  onclick={() =>
                    store.copyText(
                      'brew install --cask google-cloud-sdk && gcloud auth login',
                      'gcloud install command copied'
                    )}
                >
                  <Copy size={12} />
                  <span>Copy setup</span>
                </button>
              {/if}
            </div>

            <div class="cloud-usage-box">
              <div class="cloud-usage-top">
                <div class="cloud-state-summary">
                  <span class="cloud-state-badge state-{cloudStatus?.state || 'asleep'}">
                    ● {cloudStatus?.state === 'awake'
                      ? 'Awake'
                      : cloudStatus?.state === 'unreachable'
                        ? 'Unreachable'
                        : cloudStatus?.state === 'unconfigured'
                          ? 'Not configured'
                          : 'Asleep'}
                  </span>
                  <span class="r-sub">{cloudStatus?.detail || 'Idle VMs stop automatically to preserve credit.'}</span>
                </div>
                <div class="cloud-cost-readout">
                  <strong>
                    {(cloudStatus?.usage?.month_hours ?? 0).toFixed(1)}h · ${(cloudStatus?.usage?.estimated_cost_usd ?? 0).toFixed(2)}
                  </strong>
                  <span>/ ${(cloudStatus?.usage?.budget_usd ?? cloudBudgetDraft).toFixed(0)}</span>
                </div>
              </div>
              <div
                class="bar-bg cloud-bar-bg"
                role="progressbar"
                aria-label="Monthly GCP VM budget usage"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(cloudBudgetUsedPct)}
              >
                <div class="bar-fill" style:width="{cloudBudgetUsedPct}%"></div>
              </div>
              <div class="cloud-usage-foot">
                <span>
                  Est. rate: ~${(cloudStatus?.usage?.hourly_rate_usd ?? 0.067).toFixed(3)}/hr
                </span>
                <span>
                  ${(cloudStatus?.usage?.remaining_usd ?? cloudBudgetDraft).toFixed(2)} remaining this month
                </span>
              </div>
            </div>

            <div class="cloud-form-grid">
              <label class="cloud-field" for="cloud-gcp-project">
                <span>GCP Project ID</span>
                <input
                  id="cloud-gcp-project"
                  class="dark-in"
                  placeholder="my-gcp-project"
                  bind:value={cloudProjectDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              <label class="cloud-field" for="cloud-gcp-zone">
                <span>Zone</span>
                <input
                  id="cloud-gcp-zone"
                  class="dark-in"
                  placeholder="us-central1-a"
                  bind:value={cloudZoneDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              <label class="cloud-field" for="cloud-gcp-instance">
                <span>Instance name</span>
                <input
                  id="cloud-gcp-instance"
                  class="dark-in"
                  placeholder="clankers-cloud-vm"
                  bind:value={cloudInstanceDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              <label class="cloud-field" for="cloud-gcp-machine">
                <span>Machine type</span>
                <select
                  id="cloud-gcp-machine"
                  class="dark-sel full-sel"
                  value={store.settings.cloud_gcp_machine_type}
                  onchange={(e) =>
                    store.updateSettings({ cloud_gcp_machine_type: e.currentTarget.value })}
                >
                  <option value="e2-medium">e2-medium (~$0.033/hr)</option>
                  <option value="e2-standard-2">e2-standard-2 (~$0.067/hr)</option>
                  <option value="e2-standard-4">e2-standard-4 (~$0.134/hr)</option>
                </select>
              </label>

              <label class="cloud-field" for="cloud-auto-sleep">
                <span>Auto-sleep after (mins)</span>
                <input
                  id="cloud-auto-sleep"
                  type="number"
                  min="0"
                  max="1440"
                  class="dark-in"
                  bind:value={cloudAutoSleepDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              <label class="cloud-field" for="cloud-budget-usd">
                <span>Monthly budget (USD)</span>
                <input
                  id="cloud-budget-usd"
                  type="number"
                  min="0"
                  step="1"
                  class="dark-in"
                  bind:value={cloudBudgetDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              <label class="cloud-field span-2" for="cloud-gcp-url">
                <span>Agent URL (auto-filled when VM wakes)</span>
                <input
                  id="cloud-gcp-url"
                  class="dark-in"
                  placeholder="http://34.x.y.z:8787"
                  bind:value={cloudUrlDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              {@render bearerTokenField('cloud-gcp-token')}
            </div>

            {@render cloudCmdBox(
              'One-command GCP VM provision',
              'Copy GCP VM provision command',
              effectiveProvisionCmd,
              'Provision command copied'
            )}

            <div class="row cloud-action-bar">
              <div class="cloud-diag" role="status" aria-live="polite">
                {#if cloudTestResult}
                  <span class={cloudTestResult.ok ? 'test-ok' : 'test-err'}>
                    {cloudTestResult.ok ? '● ' : '✕ '}{cloudTestResult.message}
                  </span>
                {:else}
                  <span class="r-sub">Save settings, wake the VM, or test `/health`.</span>
                {/if}
              </div>
              <div class="cloud-btns">
                <button
                  type="button"
                  class="pill-btn"
                  disabled={savingCloud}
                  onclick={() => saveCloudSettings(false)}
                >
                  {savingCloud ? 'Saving…' : 'Save'}
                </button>
                <button
                  type="button"
                  class="pill-btn"
                  disabled={testingCloud}
                  onclick={runCloudConnectionTest}
                >
                  {testingCloud ? 'Testing…' : 'Test'}
                </button>
                <button
                  type="button"
                  class="pill-btn primary"
                  disabled={store.cloudComputerBusy}
                  onclick={handleCloudWake}
                >
                  <Power size={12} />
                  <span>{store.cloudComputerBusy ? 'Working…' : 'Wake VM'}</span>
                </button>
                <button
                  type="button"
                  class="pill-btn"
                  disabled={store.cloudComputerBusy}
                  onclick={handleCloudSleep}
                >
                  <span>Sleep VM</span>
                </button>
              </div>
            </div>
          {:else if cloudProvider === 'remote_host'}
            <div class="row cloud-status-row">
              <div class="cloud-status-left">
                <div class="r-title cloud-title-flex">
                  <Laptop size={15} />
                  <span>Home MacBook / Remote Host</span>
                  <span class="cloud-state-badge state-{cloudStatus?.state || 'asleep'}">
                    ● {cloudStatus?.state === 'awake'
                      ? 'Online'
                      : cloudStatus?.state === 'unreachable'
                        ? 'Offline'
                        : 'Not set up'}
                  </span>
                </div>
                <div class="r-sub">
                  {cloudStatus?.detail || 'Zero cloud billing ($0/mo). Runs on your own Mac over Tailscale or LAN.'}
                </div>
              </div>
              <span class="cloud-badge ok">$0 / mo</span>
            </div>

            <div class="cloud-form-grid">
              <label class="cloud-field span-2" for="cloud-remote-url">
                <span>Remote Agent URL (Tailscale or LAN IP)</span>
                <input
                  id="cloud-remote-url"
                  class="dark-in"
                  placeholder="http://100.x.y.z:8787"
                  bind:value={cloudUrlDraft}
                  onblur={() => saveCloudSettings(true)}
                />
              </label>

              {@render bearerTokenField('cloud-remote-token')}
            </div>

            {@render cloudCmdBox(
              'Run this 1-line command on your Home MacBook',
              'Copy Home MacBook launch command',
              effectiveLaunchCmd,
              'Launch command copied'
            )}

            <div class="row cloud-action-bar">
              <div class="cloud-diag" role="status" aria-live="polite">
                {#if cloudTestResult}
                  <span class={cloudTestResult.ok ? 'test-ok' : 'test-err'}>
                    {cloudTestResult.ok ? '● ' : '✕ '}{cloudTestResult.message}
                  </span>
                {:else}
                  <span class="r-sub">Test connection after starting the agent on your Home Mac.</span>
                {/if}
              </div>
              <div class="cloud-btns">
                <button
                  type="button"
                  class="pill-btn"
                  disabled={savingCloud}
                  onclick={() => saveCloudSettings(false)}
                >
                  {savingCloud ? 'Saving…' : 'Save'}
                </button>
                <button
                  type="button"
                  class="pill-btn primary"
                  disabled={testingCloud}
                  onclick={runCloudConnectionTest}
                >
                  {testingCloud ? 'Testing…' : 'Test Connection'}
                </button>
              </div>
            </div>
          {/if}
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
                      class="ico-btn"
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
                      class="ico-btn"
                      title="Copy password"
                      aria-label="Copy password"
                      onclick={() => store.copyText(v.password, 'Password copied')}
                    >
                      <Copy size={14} />
                    </button>
                    <button
                      class="ico-btn"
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
            <button
              class="pill-btn primary"
              disabled={!canAddVault || addingGlobalVault}
              onclick={addGlobalVault}
            >
              {addingGlobalVault ? 'Adding...' : 'Add'}
            </button>
          </div>
        </div>

      {:else if store.settingsTab === 'usage'}
        <h2>Usage &amp; billing</h2>
        <div class="sec-head-row">
          <div class="sec-lbl">Antigravity quota (5h &amp; Weekly)</div>
          <button
            type="button"
            class="refresh-btn"
            disabled={store.antigravityUsageLoading}
            onclick={() => void store.refreshAntigravityUsage(true)}
          >
            <RefreshCw size={12} class={store.antigravityUsageLoading ? 'spin' : ''} />
            <span>{store.antigravityUsageLoading ? 'Refreshing…' : 'Refresh'}</span>
          </button>
        </div>

        {#if store.antigravityUsage?.available && store.antigravityUsage.groups.length > 0}
          {#each store.antigravityUsage.groups as group (group.name)}
            <div class="card usage-card">
              <div class="row runtime-header">
                <div>
                  <div class="r-title">{group.name}</div>
                  {#if group.description}
                    <div class="r-sub">{group.description}</div>
                  {/if}
                </div>
              </div>
              {#each ['5h', 'weekly'] as const as win}
                {@const bucket = findQuotaBucket(group, win)}
                {#if bucket}
                  {@const resetLabel = formatResetCountdown(bucket.reset_time)}
                  <div class="row col">
                    <div class="usage-top">
                      <span class="r-title">
                        {win === '5h' ? '5-hour limit' : 'Weekly limit'}
                      </span>
                      <span class="r-sub">
                        {formatQuotaPct(bucket.remaining_pct)} remaining · {formatQuotaPct(bucket.used_pct)} used
                        {#if resetLabel}
                          · resets in {resetLabel}
                        {/if}
                      </span>
                    </div>
                    <div class="bar-bg">
                      <div
                        class="bar-fill"
                        style:width="{bucket.remaining_pct}%"
                        style:background={quotaFillColor(bucket.remaining_pct)}
                      ></div>
                    </div>
                  </div>
                {/if}
              {/each}
            </div>
          {/each}
        {:else}
          <div class="card usage-card">
            <div class="row">
              <div class="r-sub">
                {#if store.antigravityUsageLoading}
                  Fetching Antigravity 5h &amp; Weekly quota…
                {:else}
                  {store.antigravityUsage?.error || 'Antigravity quota unavailable. Sign in with `agy acp --login`.'}
                {/if}
              </div>
            </div>
          </div>
        {/if}

        <div class="sec-lbl">Local workspace activity</div>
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

  .badge-ok, .badge-warn, .badge-muted {
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .badge-ok { background: rgba(20, 195, 112, 0.16); color: #3be08d; }
  .badge-warn { background: rgba(245, 158, 11, 0.16); color: #fbbf24; }
  .badge-muted { background: var(--bg-surface-hover); color: var(--text-secondary); }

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
    color: #f4b9a3;
    border: 1px solid rgba(217, 119, 87, 0.4);
  }

  .badge-active.antigravity {
    background: rgba(99, 102, 241, 0.2);
    color: #c7d2fe;
    border: 1px solid rgba(129, 140, 248, 0.4);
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

  .mini-tag.model-tag.kind-agy {
    background: rgba(24, 132, 252, 0.16);
    color: #60a5fa;
  }

  .mini-tag.model-tag.kind-claude {
    background: rgba(217, 119, 87, 0.18);
    color: #f4b9a3;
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

  .ico-btn, .del-btn {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .ico-btn:hover:not(:disabled) {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .ico-btn:disabled { opacity: 0.45; }

  .del-btn:hover {
    color: #f04d58;
    background: rgba(240, 77, 88, 0.1);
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

  .rt-ag {
    background: #4285f4;
    color: #ffffff;
  }

  .rt-claude {
    background: #d97757;
    color: #ffffff;
  }

  .rt-rex {
    background: #10b981;
    color: #052e1c;
  }

  .badge-active.rex {
    background: rgba(16, 185, 129, 0.16);
    color: #34d399;
  }

  .rex-action-row {
    flex-wrap: wrap;
    gap: 10px;
  }

  .rex-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    flex-shrink: 0;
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

  .usage-card, .runtime-card, .cloud-card { margin-bottom: 12px; }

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

  .cloud-status-row, .bot-mgmt-row { gap: 12px; }

  .cloud-status-left {
    min-width: 0;
    flex: 1;
  }

  .cloud-title-flex {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .cloud-badge {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .cloud-badge.ok {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
  }

  .cloud-badge.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .cloud-state-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .cloud-state-badge.state-awake {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
  }

  .cloud-state-badge.state-unreachable {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .cloud-usage-box {
    padding: 12px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cloud-usage-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .cloud-state-summary {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .cloud-cost-readout {
    font-size: 12.5px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .cloud-cost-readout strong {
    color: var(--text-strong);
  }

  .cloud-bar-bg {
    height: 6px;
  }

  .cloud-usage-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .cloud-form-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px 12px;
    padding: 14px 16px;
    border-top: 1px solid var(--border-subtle);
  }

  .cloud-field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .cloud-field.span-2 {
    grid-column: span 2;
  }

  .cloud-field .dark-in,
  .cloud-field .full-sel {
    width: 100%;
    min-width: 0;
  }

  .token-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .token-row .dark-in {
    flex: 1;
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .cloud-cmd-box {
    padding: 12px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cloud-cmd-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .cloud-cmd-lbl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .cloud-cmd-pre {
    margin: 0;
    padding: 9px 11px;
    border-radius: 10px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-all;
  }

  .cloud-action-bar {
    gap: 10px;
    flex-wrap: wrap;
  }

  .cloud-diag {
    flex: 1;
    min-width: 180px;
    font-size: 12px;
  }

  .cloud-btns {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .cloud-card button:focus-visible,
  .cloud-card input:focus-visible,
  .cloud-card select:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }
</style>
