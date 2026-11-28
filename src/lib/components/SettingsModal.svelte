<script lang="ts">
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
    Trash2
  } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';

  let providerStatus = $state<string | null>(null);
  let testingProvider = $state(false);
  let newVaultLabel = $state('');
  let newVaultUser = $state('');
  let newVaultPass = $state('');

  const navItems: Array<{ id: typeof store.settingsTab; label: string }> = [
    { id: 'general', label: 'General' },
    { id: 'models', label: 'AI Models' },
    { id: 'computer', label: 'Computer' },
    { id: 'permissions', label: 'Permissions' },
    { id: 'vault', label: 'Vault' },
    { id: 'usage', label: 'Usage & billing' },
    { id: 'updates', label: 'Updates' }
  ];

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
                  >
                    <Copy size={12} />
                  </button>
                </div>
              </div>
            </div>
            <div class="acct-btns">
              <button class="pill-btn" onclick={() => store.showToast('Local workspace account active')}>
                Add account
              </button>
              <button class="pill-btn" onclick={() => store.showToast('Signed in locally')}>
                Sign out
              </button>
            </div>
          </div>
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

      {:else if store.settingsTab === 'models'}
        <h2>AI Models</h2>
        <div class="sec-lbl">Rust Backend Inference Provider</div>
        <div class="card form-card">
          <div class="row">
            <div>
              <div class="r-title">Provider</div>
              <div class="r-sub">Handled directly by the local Rust backend</div>
            </div>
            <select
              class="dark-sel"
              value={store.settings.provider}
              onchange={(e) => {
                const p = e.currentTarget.value;
                const defaultModels: Record<string, string> = {
                  local_smart: 'local-smart',
                  xai: 'grok-3-mini',
                  openai: 'gpt-4o-mini',
                  anthropic: 'claude-3-5-sonnet-latest',
                  ollama: 'llama3.2'
                };
                store.updateSettings({ provider: p, model: defaultModels[p] || store.settings.model });
              }}
            >
              <option value="local_smart">Local Smart (No API key)</option>
              <option value="xai">xAI (Grok API)</option>
              <option value="openai">OpenAI Compatible</option>
              <option value="anthropic">Anthropic</option>
              <option value="ollama">Ollama (Local)</option>
            </select>
          </div>

          <div class="row">
            <span class="r-title">Model</span>
            <input
              class="dark-in selectable"
              value={store.settings.model}
              onchange={(e) => store.updateSettings({ model: e.currentTarget.value })}
              placeholder="e.g. grok-3-mini"
            />
          </div>

          {#if store.settings.provider !== 'local_smart' && store.settings.provider !== 'ollama'}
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
                <div>
                  <div class="r-title">{v.label}</div>
                  <div class="r-sub">{v.username}</div>
                </div>
                <button class="del-btn" onclick={() => store.deleteVaultEntry(v.id)}>
                  <Trash2 size={14} />
                </button>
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
    width: 204px;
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
