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
    Users,
    Sparkles,
    Copy,
    Trash2,
    RefreshCw,
    Terminal,
    Eye,
    EyeOff,
    Pencil,
    RotateCcw
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';

  let providerStatus = $state<string | null>(null);
  let testingProvider = $state(false);
  let refreshingIntegrations = $state(false);
  let testingClaude = $state(false);
  let claudeTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testingAntigravity = $state(false);
  let antigravityTestResult = $state<{ ok: boolean; message: string } | null>(null);

  let editingProfile = $state(false);
  let profileName = $state('');
  let profileEmail = $state('');
  let profileInitials = $state('');
  let savingProfile = $state(false);

  let revealedVaultIds = $state<Record<string, boolean>>({});

  let newVaultLabel = $state('');
  let newVaultUser = $state('');
  let newVaultPass = $state('');

  onMount(() => {
    store.loadHiddenBots();
  });

  $effect(() => {
    if (store.settingsTab === 'general') {
      store.loadHiddenBots();
    }
  });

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
    { id: 'models', label: 'AI Models & Integrations' },
    { id: 'computer', label: 'Computer' },
    { id: 'permissions', label: 'Permissions' },
    { id: 'vault', label: 'Vault' },
    { id: 'usage', label: 'Usage & billing' },
    { id: 'updates', label: 'Updates' }
  ];

  const claudeCheck = $derived(store.integrationStatus?.claude_code ?? null);
  const antigravityCheck = $derived(store.integrationStatus?.antigravity ?? null);

  async function refreshIntegrations() {
    refreshingIntegrations = true;
    try {
      await store.refreshIntegrationStatus();
    } finally {
      refreshingIntegrations = false;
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

  function formatVersion(v: string | null | undefined): string {
    if (!v) return '';
    return v.startsWith('v') ? v : `v${v}`;
  }

  async function runProviderTest() {
    testingProvider = true;
    providerStatus = null;
    try {
      const res = await api.testProvider();
      providerStatus = res.message;
    } catch (e: any) {
      providerStatus = e?.message || 'Connection test failed';
    } finally {
      testingProvider = false;
    }
  }

  async function addGlobalVault() {
    if (!newVaultLabel.trim() || !newVaultUser.trim()) return;
    await store.addVaultEntry({
      bot_id: null,
      label: newVaultLabel.trim(),
      username: newVaultUser.trim(),
      password: newVaultPass
    });
    newVaultLabel = '';
    newVaultUser = '';
    newVaultPass = '';
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.settingsOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <!-- Left nav sidebar matching 05_settings.png -->
    <nav class="nav-col">
      <div class="nav-items">
        {#each navItems as item}
          <button
            class="nav-btn"
            class:active={store.settingsTab === item.id}
            onclick={() => (store.settingsTab = item.id)}
          >
            {#if item.id === 'general'}<Settings size={15} />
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

      <button
        class="invite-btn"
        onclick={() => store.copyText('https://clankers.local/invite', 'Invite link copied')}
      >
        <Users size={15} />
        <span>Invite teammates</span>
      </button>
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
              <button class="pill-btn" onclick={() => store.showToast('Signed in locally')}>
                Sign out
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
              <option>System default</option>
              <option>MacBook Pro Microphone</option>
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
                <button
                  class="pill-btn restore-btn"
                  onclick={() => store.unhideBot(hb.id)}
                >
                  <RotateCcw size={12} />
                  <span>Restore</span>
                </button>
              </div>
            {/each}
          {/if}
        </div>

      {:else if store.settingsTab === 'models'}
        <h2>AI Models &amp; Integrations</h2>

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
                <div class="r-title">Claude Code CLI</div>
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

        <!-- Antigravity Card -->
        <div class="card runtime-card">
          <div class="row runtime-header">
            <div class="runtime-id">
              <span class="rt-icon rt-ag">✦</span>
              <div>
                <div class="r-title">Antigravity</div>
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
            <select
              class="dark-sel"
              value={store.settings.antigravity_mode}
              onchange={(e) => store.updateSettings({ antigravity_mode: e.currentTarget.value })}
            >
              <option value="acp">ACP — Subscription (agy acp)</option>
              <option value="auto">Auto-detect (ACP first)</option>
              <option value="conversation_service">Local Server (ConversationService)</option>
              <option value="cli">CLI one-shot (agy -p)</option>
              <option value="sdk">Python SDK (google-antigravity)</option>
            </select>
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

          {#if store.settings.antigravity_mode === 'conversation_service' || store.settings.antigravity_mode === 'auto'}
            <div class="row">
              <span class="r-title">Local server address</span>
              <input
                class="dark-in selectable"
                value={store.settings.antigravity_address}
                onchange={(e) => store.updateSettings({ antigravity_address: e.currentTarget.value })}
                placeholder="Auto from ANTIGRAVITY_LS_ADDRESS"
              />
            </div>

            <div class="row">
              <span class="r-title">CSRF token</span>
              <input
                class="dark-in selectable"
                type="password"
                value={store.settings.antigravity_token}
                onchange={(e) => store.updateSettings({ antigravity_token: e.currentTarget.value })}
                placeholder="Auto from ANTIGRAVITY_CSRF_TOKEN"
              />
            </div>
          {/if}

          <div class="row">
            <span class="r-title">Model tier</span>
            <select
              class="dark-sel"
              value={store.settings.antigravity_model}
              onchange={(e) => store.updateSettings({ antigravity_model: e.currentTarget.value })}
            >
              <option value="flash">Flash</option>
              <option value="pro">Pro</option>
              <option value="flash_lite">Flash Lite</option>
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
              onchange={(e) => {
                const p = e.currentTarget.value;
                const defaultModels: Record<string, string> = {
                  local_smart: 'local-smart',
                  claude_code: 'claude-sonnet-4-6',
                  antigravity: 'flash',
                  anthropic: 'claude-sonnet-4-6',
                  xai: 'grok-3-mini',
                  openai: 'gpt-4o-mini',
                  ollama: 'llama3.2'
                };
                store.updateSettings({ provider: p, model: defaultModels[p] || store.settings.model });
              }}
            >
              <option value="local_smart">Local Smart (No API key)</option>
              <option value="claude_code">Claude Code (Local CLI)</option>
              <option value="antigravity">Antigravity (Local Agent)</option>
              <option value="anthropic">Anthropic (Claude API)</option>
              <option value="xai">xAI (Grok API)</option>
              <option value="openai">OpenAI Compatible</option>
              <option value="ollama">Ollama (Local)</option>
            </select>
          </div>

          <div class="row">
            <span class="r-title">Model</span>
            <input
              class="dark-in selectable"
              value={store.settings.model}
              onchange={(e) => store.updateSettings({ model: e.currentTarget.value })}
              placeholder="e.g. claude-sonnet-4-6"
            />
          </div>

          {#if !['local_smart', 'ollama', 'claude_code', 'antigravity'].includes(store.settings.provider)}
            <div class="row">
              <span class="r-title">API Key</span>
              <input
                class="dark-in selectable"
                type="password"
                value={store.settings.api_key}
                onchange={(e) => store.updateSettings({ api_key: e.currentTarget.value })}
                placeholder="Paste key or set env var..."
              />
            </div>
          {/if}

          {#if store.settings.provider === 'openai' || store.settings.provider === 'ollama' || store.settings.provider === 'xai'}
            <div class="row">
              <span class="r-title">Base URL (optional)</span>
              <input
                class="dark-in selectable"
                value={store.settings.base_url}
                onchange={(e) => store.updateSettings({ base_url: e.currentTarget.value })}
                placeholder="Default endpoint"
              />
            </div>
          {/if}

          <div class="row">
            <span class="r-sub">{providerStatus || 'Test your active provider connection'}</span>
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
              <div class="r-sub">Let Grok Bot open files and run tasks on your computer. Auto-review still checks everything first.</div>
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
          <div class="row">
            <div>
              <div class="r-title">Route traffic through this computer</div>
              <div class="r-sub">Send a message from this computer to route through it instead.</div>
            </div>
            <button
              class="sw"
              class:on={store.settings.route_traffic}
              onclick={() => store.updateSettings({ route_traffic: !store.settings.route_traffic })}
              aria-label="Route traffic"
            >
              <span class="kn"></span>
            </button>
          </div>
        </div>

        <div class="sec-lbl">Manage devices</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Mac</div>
              <div class="r-sub"><span class="green-dot">●</span> Computer · Online now</div>
            </div>
            <span class="r-sub">This device</span>
          </div>
        </div>

        <div class="sec-lbl">Messages</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Read texts</div>
              <div class="r-sub">Lets Grok Bot read conversations and attachments in Messages on this Mac</div>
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
          <div class="row">
            <div>
              <div class="r-title">Send texts</div>
              <div class="r-sub">Lets Grok Bot send replies through Messages</div>
            </div>
            <button
              class="sw"
              class:on={store.settings.send_texts}
              onclick={() => store.updateSettings({ send_texts: !store.settings.send_texts })}
              aria-label="Send texts"
            >
              <span class="kn"></span>
            </button>
          </div>
        </div>

      {:else if store.settingsTab === 'permissions'}
        <h2>Permissions</h2>
        <div class="sec-lbl">macOS Access</div>
        <div class="card">
          <div class="row">
            <div>
              <div class="r-title">Local SQLite Storage</div>
              <div class="r-sub">Bots, chats, routines, skills, and attachments stored locally</div>
            </div>
            <span class="badge-ok">Granted</span>
          </div>
          <div class="row">
            <div>
              <div class="r-title">Rust Backend Sidecar</div>
              <div class="r-sub">Bound strictly to 127.0.0.1 loopback interface</div>
            </div>
            <span class="badge-ok">Active</span>
          </div>
        </div>

      {:else if store.settingsTab === 'vault'}
        <h2>Vault</h2>
        <div class="sec-lbl">Saved credentials</div>
        <div class="card">
          {#if store.allVault.length === 0}
            <div class="row"><span class="r-sub">No vault logins saved yet.</span></div>
          {:else}
            {#each store.allVault as v (v.id)}
              <div class="row">
                <div class="vault-meta">
                  <div class="r-title">{v.label}</div>
                  <div class="r-sub vault-sub-line">
                    <span>{v.username}</span>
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
                    class="del-btn"
                    title="Delete entry"
                    aria-label="Delete entry"
                    onclick={() => store.deleteVaultEntry(v.id)}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            {/each}
          {/if}
          <div class="vault-add">
            <input class="dark-in" placeholder="Label" bind:value={newVaultLabel} />
            <input class="dark-in" placeholder="Username" bind:value={newVaultUser} />
            <input class="dark-in" type="password" placeholder="Password" bind:value={newVaultPass} />
            <button class="pill-btn" onclick={addGlobalVault}>Add</button>
          </div>
        </div>

      {:else if store.settingsTab === 'usage'}
        <h2>Usage & billing</h2>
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
              <div class="r-title">Grok Bot Clone (Clankers) v1.0.0</div>
              <div class="r-sub">Electron + Svelte 5 + Rust (Axum & SQLite)</div>
            </div>
            <span class="badge-ok">Up to date</span>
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
    background: #171718;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 18px;
    display: flex;
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.72);
  }

  .nav-col {
    width: 222px;
    background: #141415;
    border-right: 1px solid rgba(255, 255, 255, 0.07);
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
    color: #c8c8ce;
    text-align: left;
  }

  .nav-btn:hover {
    background: rgba(255, 255, 255, 0.05);
    color: #ffffff;
  }

  .nav-btn.active {
    background: #252528;
    color: #ffffff;
    font-weight: 500;
  }

  .invite-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    height: 36px;
    border-radius: 999px;
    background: #1f1f22;
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 13px;
    color: #e4e4e7;
  }

  .invite-btn:hover {
    background: #29292d;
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
    color: #ffffff;
    background: rgba(255, 255, 255, 0.08);
  }

  h2 {
    margin: 0 0 18px;
    font-size: 18px;
    font-weight: 600;
    color: #f5f5f5;
  }

  .sec-lbl {
    font-size: 12.5px;
    color: var(--text-secondary);
    margin: 18px 0 8px;
  }

  .card {
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 14px;
    overflow: hidden;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 16px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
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
  }

  .acct-av {
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: #28282b;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 14px;
    font-weight: 500;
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

  .acct-btns {
    display: flex;
    gap: 8px;
  }

  .r-title {
    font-size: 13.5px;
    font-weight: 500;
    color: #f2f2f2;
  }

  .r-sub {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .pill-btn {
    padding: 7px 14px;
    border-radius: 999px;
    background: #27272b;
    color: #f0f0f0;
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
  }

  .pill-btn:hover {
    background: #333338;
  }

  .dark-sel,
  .dark-in {
    background: #252528;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 9px;
    padding: 6px 11px;
    font-size: 13px;
    color: #f0f0f0;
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
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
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
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .refresh-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.1);
    color: #f0f0f0;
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
    opacity: 0.6;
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
    display: flex;
    gap: 8px;
    padding: 12px 16px;
    flex-wrap: wrap;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .vault-add .dark-in {
    min-width: 0;
    flex: 1;
  }

  .del-btn {
    color: var(--text-secondary);
    padding: 6px;
  }

  .del-btn:hover {
    color: #f04d58;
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
    border-top: 1px solid rgba(255, 255, 255, 0.06);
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
    color: #ffffff;
    background: rgba(255, 255, 255, 0.08);
  }

  .usage-top {
    display: flex;
    justify-content: space-between;
    margin-bottom: 10px;
  }

  .bar-bg {
    height: 8px;
    border-radius: 999px;
    background: #2a2a2e;
    overflow: hidden;
  }

  .bar-fill {
    height: 100%;
    background: #4d9bff;
    border-radius: 999px;
  }
</style>
