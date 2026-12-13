<script lang="ts">
  import {
    X,
    RefreshCw,
    CheckCircle2,
    AlertCircle,
    Sparkles,
    Cpu,
    Bot,
    Plus,
    Trash2,
    Plug,
    KeyRound,
    Eye,
    EyeOff
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { AgentStatusView } from '../types';

  type SettingsTab = 'general' | 'agents' | 'providers' | 'integrations';
  const TABS: { id: SettingsTab; label: string }[] = [
    { id: 'general', label: 'General' },
    { id: 'agents', label: 'Agents' },
    { id: 'providers', label: 'Models & Providers' },
    { id: 'integrations', label: 'Integrations' }
  ];

  let activeTab = $derived(store.settingsTab);
  let tablistEl = $state<HTMLDivElement | null>(null);
  let testingId = $state<'antigravity' | 'claude_code' | null>(null);
  let refreshingModels = $state(false);
  let refreshingUsage = $state(false);
  let refreshingExternal = $state(false);

  // External API credentials form state
  let linearKeyDraft = $state(store.settings.linear_api_key ?? '');
  let slackTokenDraft = $state(store.settings.slack_bot_token ?? '');
  let showLinearKey = $state(false);
  let showSlackToken = $state(false);
  let savingExternalKeys = $state(false);

  $effect(() => {
    linearKeyDraft = store.settings.linear_api_key ?? '';
    slackTokenDraft = store.settings.slack_bot_token ?? '';
  });

  // Add custom ACP agent form state
  let agentId = $state('');
  let agentName = $state('');
  let agentDescription = $state('');
  let agentTransport = $state('acp');
  let agentCommand = $state('');
  let agentArgs = $state('');
  let agentDefaultModel = $state('');
  let savingAgent = $state(false);
  let agentError = $state<string | null>(null);

  $effect(() => {
    if (activeTab === 'providers') {
      void store.refreshIntegrations();
      if (!store.antigravityUsage) {
        void store.refreshAntigravityUsage(false);
      }
    } else if (activeTab === 'agents') {
      void store.refreshAgents();
    } else if (activeTab === 'integrations') {
      void store.refreshExternalStatus();
    }
  });

  function close() {
    store.settingsOpen = false;
  }

  function handleTabKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % TABS.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + TABS.length) % TABS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = TABS.length - 1;
    else return;

    e.preventDefault();
    store.settingsTab = TABS[nextIdx].id;
    const tabs = tablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }

  async function saveExternalCredentials(e: SubmitEvent) {
    e.preventDefault();
    savingExternalKeys = true;
    try {
      const linearKey = linearKeyDraft.trim();
      const slackToken = slackTokenDraft.trim();
      const patch: Partial<typeof store.settings> = {
        linear_api_key: linearKey,
        slack_bot_token: slackToken
      };
      if ((linearKey || slackToken) && store.settings.mock_integrations) {
        patch.mock_integrations = false;
      }
      await store.patchSettings(patch);
      store.showToast(
        patch.mock_integrations === false
          ? 'API credentials saved (switched to live mode)'
          : 'API credentials saved'
      );
    } finally {
      savingExternalKeys = false;
    }
  }

  async function runTest(id: 'antigravity' | 'claude_code') {
    testingId = id;
    try {
      const check = await store.testIntegration(id);
      store.showToast(`${check.name}: ${check.available ? 'Connected' : 'Unavailable'}`);
    } catch (e: any) {
      store.showToast(e?.message || 'Test failed');
    } finally {
      testingId = null;
    }
  }

  async function refreshModels() {
    refreshingModels = true;
    try {
      await store.refreshProviderModels(true);
      store.showToast('Models refreshed');
    } finally {
      refreshingModels = false;
    }
  }

  async function refreshUsage() {
    refreshingUsage = true;
    try {
      await store.refreshAntigravityUsage(true);
    } finally {
      refreshingUsage = false;
    }
  }

  async function refreshExternal() {
    refreshingExternal = true;
    try {
      await store.refreshExternalStatus();
      store.showToast('Integration status refreshed');
    } finally {
      refreshingExternal = false;
    }
  }

  async function toggleAgentEnabled(agent: AgentStatusView) {
    try {
      await store.upsertAgent({
        id: agent.id,
        name: agent.name,
        description: agent.description,
        transport: agent.transport,
        command: agent.command,
        args: agent.args,
        env: agent.env,
        default_model: agent.default_model,
        enabled: !agent.enabled
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update agent');
    }
  }

  async function removeAgent(id: string) {
    try {
      await store.deleteAgent(id);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete agent');
    }
  }

  async function handleAddAgent(e: SubmitEvent) {
    e.preventDefault();
    agentError = null;
    const id = agentId.trim();
    const name = agentName.trim();
    const command = agentCommand.trim();
    if (!id || !name || !command) {
      agentError = 'ID, Name, and Command are required.';
      return;
    }
    const parsedArgs = agentArgs
      .trim()
      .split(/\s+/)
      .filter(Boolean);

    savingAgent = true;
    try {
      await store.upsertAgent({
        id,
        name,
        description: agentDescription.trim(),
        transport: agentTransport,
        command,
        args: parsedArgs,
        env: {},
        default_model: agentDefaultModel.trim(),
        enabled: true
      });
      agentId = '';
      agentName = '';
      agentDescription = '';
      agentCommand = '';
      agentArgs = '';
      agentDefaultModel = '';
    } catch (err: any) {
      agentError = err?.message || 'Failed to save agent';
    } finally {
      savingAgent = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="modal-backdrop" onclick={close}>
  <div
    class="modal-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="settings-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="modal-header">
      <h2 id="settings-title">Settings</h2>
      <button type="button" class="close-btn" onclick={close} aria-label="Close settings">
        <X size={16} />
      </button>
    </header>

    <div
      bind:this={tablistEl}
      class="tabs"
      role="tablist"
      aria-label="Settings sections"
    >
      {#each TABS as tab, idx (tab.id)}
        {@const selected = activeTab === tab.id}
        <button
          type="button"
          role="tab"
          id={`settings-tab-${tab.id}`}
          aria-selected={selected}
          aria-controls={`settings-panel-${tab.id}`}
          tabindex={selected ? 0 : -1}
          class="tab-btn"
          class:active={selected}
          onclick={() => (store.settingsTab = tab.id)}
          onkeydown={(e) => handleTabKeydown(e, idx)}
        >
          {tab.label}
        </button>
      {/each}
    </div>

    <div class="modal-body">
      {#if activeTab === 'general'}
        <div id="settings-panel-general" role="tabpanel" aria-labelledby="settings-tab-general" class="tab-content">
          <div class="field-row">
            <label for="setting-theme">Theme</label>
            <select
              id="setting-theme"
              value={store.settings.theme}
              onchange={(e) =>
                void store.patchSettings({ theme: (e.currentTarget as HTMLSelectElement).value })}
            >
              <option value="Follow system">Follow system</option>
              <option value="Dark">Dark</option>
              <option value="Light">Light</option>
            </select>
          </div>

          <div class="field-row">
            <label for="setting-accent">Accent color</label>
            <select
              id="setting-accent"
              value={['Indigo', 'Blue', 'Graphite'].includes(store.settings.accent)
                ? store.settings.accent
                : 'Indigo'}
              onchange={(e) =>
                void store.patchSettings({ accent: (e.currentTarget as HTMLSelectElement).value })}
            >
              <option value="Indigo">Indigo</option>
              <option value="Blue">Blue</option>
              <option value="Graphite">Graphite</option>
            </select>
          </div>

          <div class="field-row">
            <label for="setting-cmd-enter">Send with Cmd/Ctrl + Enter</label>
            <input
              id="setting-cmd-enter"
              type="checkbox"
              checked={store.settings.send_with_cmd_enter}
              onchange={(e) =>
                void store.patchSettings({
                  send_with_cmd_enter: (e.currentTarget as HTMLInputElement).checked
                })}
            />
          </div>
        </div>
      {:else if activeTab === 'agents'}
        <div id="settings-panel-agents" role="tabpanel" aria-labelledby="settings-tab-agents" class="tab-content">
          <div class="provider-toolbar">
            <span class="hint">Manage ACP and CLI coding agents configured in agents.json.</span>
            <button
              type="button"
              class="btn-secondary"
              onclick={() => void store.refreshAgents()}
            >
              <RefreshCw size={13} />
              <span>Refresh</span>
            </button>
          </div>

          <ul class="agent-list" role="list">
            {#each store.agents as agent (agent.id)}
              <li class="provider-card">
                <div class="provider-hdr">
                  <div class="provider-title">
                    <Bot size={15} />
                    <strong>{agent.name}</strong>
                    <span class="mono-pill">{agent.id}</span>
                    <span class="status-pill" class:ok={agent.available}>
                      {#if agent.available}
                        <CheckCircle2 size={11} /> Available
                      {:else}
                        <AlertCircle size={11} /> Unavailable
                      {/if}
                    </span>
                  </div>
                  <div class="agent-row-controls">
                    <label class="toggle-inline" for={`agent-enable-${agent.id}`}>
                      <input
                        id={`agent-enable-${agent.id}`}
                        type="checkbox"
                        checked={agent.enabled}
                        onchange={() => void toggleAgentEnabled(agent)}
                      />
                      <span>Enabled</span>
                    </label>
                    {#if !agent.builtin}
                      <button
                        type="button"
                        class="btn-danger-icon"
                        onclick={() => void removeAgent(agent.id)}
                        aria-label={`Delete agent ${agent.name}`}
                        title="Delete custom agent"
                      >
                        <Trash2 size={13} />
                      </button>
                    {/if}
                  </div>
                </div>
                {#if agent.description}
                  <p class="provider-detail">{agent.description}</p>
                {/if}
                <div class="agent-cmd-line">
                  <span class="mono-pill">{agent.transport}</span>
                  <code class="selectable">
                    {agent.resolved_command || agent.command}
                    {agent.args.length > 0 ? ` ${agent.args.join(' ')}` : ''}
                  </code>
                </div>
              </li>
            {/each}
          </ul>

          <form class="provider-card" onsubmit={(e) => void handleAddAgent(e)}>
            <div class="provider-title">
              <Plus size={14} />
              <strong>Add custom ACP agent</strong>
            </div>

            {#if agentError}
              <p class="form-err" role="alert">{agentError}</p>
            {/if}

            <div class="field-grid">
              <label for="new-agent-id">Agent ID</label>
              <input
                id="new-agent-id"
                type="text"
                placeholder="e.g. codex-acp"
                bind:value={agentId}
                required
              />

              <label for="new-agent-name">Display name</label>
              <input
                id="new-agent-name"
                type="text"
                placeholder="e.g. Codex ACP"
                bind:value={agentName}
                required
              />

              <label for="new-agent-transport">Transport</label>
              <select id="new-agent-transport" bind:value={agentTransport}>
                <option value="acp">ACP (JSON-RPC stdio)</option>
                <option value="claude_cli">Claude CLI</option>
              </select>

              <label for="new-agent-command">Command</label>
              <input
                id="new-agent-command"
                type="text"
                placeholder="e.g. npx or /usr/local/bin/my-agent"
                bind:value={agentCommand}
                required
              />

              <label for="new-agent-args">Arguments</label>
              <input
                id="new-agent-args"
                type="text"
                placeholder="Space-separated args (e.g. acp --stdio)"
                bind:value={agentArgs}
              />

              <label for="new-agent-model">Default model</label>
              <input
                id="new-agent-model"
                type="text"
                placeholder="Optional default model"
                bind:value={agentDefaultModel}
              />

              <label for="new-agent-desc">Description</label>
              <input
                id="new-agent-desc"
                type="text"
                placeholder="Short description"
                bind:value={agentDescription}
              />
            </div>

            <div class="form-actions">
              <button type="submit" class="btn-primary" disabled={savingAgent}>
                <Plus size={13} />
                <span>{savingAgent ? 'Saving…' : 'Add Agent'}</span>
              </button>
            </div>
          </form>
        </div>
      {:else if activeTab === 'providers'}
        <div id="settings-panel-providers" role="tabpanel" aria-labelledby="settings-tab-providers" class="tab-content">
          <div class="provider-toolbar">
            <span class="hint">Models are discovered from your local Antigravity and Claude CLIs.</span>
            <button
              type="button"
              class="btn-secondary"
              disabled={refreshingModels}
              onclick={() => void refreshModels()}
            >
              <RefreshCw size={13} />
              <span>{refreshingModels ? 'Refreshing…' : 'Refresh models'}</span>
            </button>
          </div>

          <!-- Antigravity ACP -->
          <section class="provider-card" aria-label="Antigravity ACP settings">
            <div class="provider-hdr">
              <div class="provider-title">
                <Sparkles size={15} />
                <strong>Antigravity ACP</strong>
                {#if store.integrations?.antigravity}
                  <span
                    class="status-pill"
                    class:ok={store.integrations.antigravity.available}
                  >
                    {#if store.integrations.antigravity.available}
                      <CheckCircle2 size={12} /> Connected
                    {:else}
                      <AlertCircle size={12} /> Unavailable
                    {/if}
                  </span>
                {/if}
              </div>
              <button
                type="button"
                class="btn-secondary"
                disabled={testingId === 'antigravity'}
                onclick={() => void runTest('antigravity')}
              >
                {testingId === 'antigravity' ? 'Checking…' : 'Test'}
              </button>
            </div>
            {#if store.integrations?.antigravity?.detail}
              <p class="provider-detail">{store.integrations.antigravity.detail}</p>
            {/if}

            <div class="field-grid">
              <label for="agy-cli">CLI path (optional)</label>
              <input
                id="agy-cli"
                type="text"
                placeholder="agy"
                value={store.settings.antigravity_cli_path}
                onblur={(e) =>
                  void store.patchSettings({
                    antigravity_cli_path: (e.currentTarget as HTMLInputElement).value
                  })}
              />

              <label for="agy-model">Default model</label>
              <input
                id="agy-model"
                type="text"
                placeholder="neon"
                value={store.settings.antigravity_model}
                onblur={(e) =>
                  void store.patchSettings({
                    antigravity_model: (e.currentTarget as HTMLInputElement).value
                  })}
              />

              <label for="agy-perm">Permission mode</label>
              <select
                id="agy-perm"
                value={store.settings.antigravity_permission_mode}
                onchange={(e) =>
                  void store.patchSettings({
                    antigravity_permission_mode: (e.currentTarget as HTMLSelectElement).value
                  })}
              >
                <option value="default">Default</option>
                <option value="accept-edits">Accept edits</option>
                <option value="auto">Auto</option>
                <option value="plan">Plan</option>
                <option value="bypass">Bypass</option>
              </select>
            </div>

            {#if store.antigravityUsage?.available && store.antigravityUsage.groups.length > 0}
              <div class="quota-box">
                <div class="quota-hdr">
                  <span>Antigravity Quota</span>
                  <button
                    type="button"
                    class="link-btn"
                    disabled={refreshingUsage}
                    onclick={() => void refreshUsage()}
                  >
                    {refreshingUsage ? 'Updating…' : 'Refresh'}
                  </button>
                </div>
                {#each store.antigravityUsage.groups as grp}
                  {#each grp.buckets as b}
                    <div class="quota-row">
                      <span>{b.name}</span>
                      <span>{Math.round(b.remaining_pct)}% left</span>
                    </div>
                  {/each}
                {/each}
              </div>
            {/if}
          </section>

          <!-- Claude Code -->
          <section class="provider-card" aria-label="Claude Code settings">
            <div class="provider-hdr">
              <div class="provider-title">
                <Cpu size={15} />
                <strong>Claude Code</strong>
                {#if store.integrations?.claude_code}
                  <span
                    class="status-pill"
                    class:ok={store.integrations.claude_code.available}
                  >
                    {#if store.integrations.claude_code.available}
                      <CheckCircle2 size={12} /> Connected
                    {:else}
                      <AlertCircle size={12} /> Unavailable
                    {/if}
                  </span>
                {/if}
              </div>
              <button
                type="button"
                class="btn-secondary"
                disabled={testingId === 'claude_code'}
                onclick={() => void runTest('claude_code')}
              >
                {testingId === 'claude_code' ? 'Checking…' : 'Test'}
              </button>
            </div>
            {#if store.integrations?.claude_code?.detail}
              <p class="provider-detail">{store.integrations.claude_code.detail}</p>
            {/if}

            <div class="field-grid">
              <label for="claude-cli">CLI path (optional)</label>
              <input
                id="claude-cli"
                type="text"
                placeholder="claude"
                value={store.settings.claude_cli_path}
                onblur={(e) =>
                  void store.patchSettings({
                    claude_cli_path: (e.currentTarget as HTMLInputElement).value
                  })}
              />

              <label for="claude-model">Default model</label>
              <input
                id="claude-model"
                type="text"
                placeholder="sonnet"
                value={store.settings.claude_model}
                onblur={(e) =>
                  void store.patchSettings({
                    claude_model: (e.currentTarget as HTMLInputElement).value
                  })}
              />

              <label for="claude-perm">Permission mode</label>
              <select
                id="claude-perm"
                value={store.settings.claude_permission_mode}
                onchange={(e) =>
                  void store.patchSettings({
                    claude_permission_mode: (e.currentTarget as HTMLSelectElement).value
                  })}
              >
                <option value="default">Default</option>
                <option value="acceptEdits">Accept edits</option>
                <option value="auto">Auto</option>
                <option value="plan">Plan</option>
                <option value="dontAsk">Don't ask</option>
                <option value="bypassPermissions">Bypass permissions</option>
              </select>
            </div>
          </section>
        </div>
      {:else}
        <div id="settings-panel-integrations" role="tabpanel" aria-labelledby="settings-tab-integrations" class="tab-content">
          <div class="provider-toolbar">
            <span class="hint">External tools available to agents via the Clankers CLI &amp; approval gate.</span>
            <button
              type="button"
              class="btn-secondary"
              disabled={refreshingExternal}
              onclick={() => void refreshExternal()}
            >
              <RefreshCw size={13} />
              <span>{refreshingExternal ? 'Refreshing…' : 'Refresh'}</span>
            </button>
          </div>

          <section class="provider-card" aria-label="Mock integrations setting">
            <div class="field-row">
              <div class="toggle-desc">
                <label for="setting-mock-integrations"><strong>Mock Integrations</strong></label>
                <span class="hint">
                  Use built-in mock Linear &amp; Slack fixtures instead of live API requests.
                </span>
              </div>
              <input
                id="setting-mock-integrations"
                type="checkbox"
                checked={store.settings.mock_integrations}
                onchange={(e) =>
                  void store.patchSettings({
                    mock_integrations: (e.currentTarget as HTMLInputElement).checked
                  })}
              />
            </div>
          </section>

          <form class="provider-card" aria-label="API credentials" onsubmit={(e) => void saveExternalCredentials(e)}>
            <div class="provider-title">
              <KeyRound size={14} />
              <strong>API Credentials</strong>
            </div>
            <p class="provider-detail">
              Stored locally in Clankers settings and never exposed to agent subprocesses. Environment variables
              <code>LINEAR_API_KEY</code> and <code>SLACK_BOT_TOKEN</code> are also supported as fallbacks.
            </p>

            <div class="field-grid">
              <label for="setting-linear-api-key">Linear API key</label>
              <div class="secret-input-row">
                <input
                  id="setting-linear-api-key"
                  type={showLinearKey ? 'text' : 'password'}
                  placeholder="lin_api_…"
                  autocomplete="off"
                  spellcheck="false"
                  bind:value={linearKeyDraft}
                />
                <button
                  type="button"
                  class="icon-toggle"
                  onclick={() => (showLinearKey = !showLinearKey)}
                  aria-label={showLinearKey ? 'Hide Linear API key' : 'Show Linear API key'}
                  aria-pressed={showLinearKey}
                >
                  {#if showLinearKey}
                    <EyeOff size={13} />
                  {:else}
                    <Eye size={13} />
                  {/if}
                </button>
              </div>

              <label for="setting-slack-bot-token">Slack Bot token</label>
              <div class="secret-input-row">
                <input
                  id="setting-slack-bot-token"
                  type={showSlackToken ? 'text' : 'password'}
                  placeholder="xoxb-…"
                  autocomplete="off"
                  spellcheck="false"
                  bind:value={slackTokenDraft}
                />
                <button
                  type="button"
                  class="icon-toggle"
                  onclick={() => (showSlackToken = !showSlackToken)}
                  aria-label={showSlackToken ? 'Hide Slack Bot token' : 'Show Slack Bot token'}
                  aria-pressed={showSlackToken}
                >
                  {#if showSlackToken}
                    <EyeOff size={13} />
                  {:else}
                    <Eye size={13} />
                  {/if}
                </button>
              </div>
            </div>

            <div class="form-actions">
              <button type="submit" class="btn-primary" disabled={savingExternalKeys}>
                <span>{savingExternalKeys ? 'Saving…' : 'Save credentials'}</span>
              </button>
            </div>
          </form>

          <section class="provider-card" aria-label="External integration statuses">
            <div class="provider-title">
              <Plug size={14} />
              <strong>Integration Status</strong>
            </div>

            <div class="ext-status-list">
              <div class="ext-status-row">
                <div>
                  <strong>Linear</strong>
                  <div class="hint">Issue search, detail lookup, comments &amp; updates (approval gated)</div>
                </div>
                <div class="badge-group">
                  {#if store.externalStatus?.linear.configured}
                    <span class="status-pill ok"><CheckCircle2 size={11} /> Configured</span>
                  {:else}
                    <span class="status-pill"><AlertCircle size={11} /> Not configured</span>
                  {/if}
                  {#if store.externalStatus?.linear.mock}
                    <span class="status-pill warn">Mock active</span>
                  {/if}
                </div>
              </div>

              <div class="ext-status-row">
                <div>
                  <strong>Slack</strong>
                  <div class="hint">Channel listing, history/threads &amp; posting (approval gated)</div>
                </div>
                <div class="badge-group">
                  {#if store.externalStatus?.slack.configured}
                    <span class="status-pill ok"><CheckCircle2 size={11} /> Configured</span>
                  {:else}
                    <span class="status-pill"><AlertCircle size={11} /> Not configured</span>
                  {/if}
                  {#if store.externalStatus?.slack.mock}
                    <span class="status-pill warn">Mock active</span>
                  {/if}
                </div>
              </div>

              <div class="ext-status-row">
                <div>
                  <strong>Browser (Playwright)</strong>
                  <div class="hint">Headless page capture &amp; screenshot gallery</div>
                </div>
                <div class="badge-group">
                  {#if store.externalStatus?.browser.playwright_available}
                    <span class="status-pill ok"><CheckCircle2 size={11} /> Playwright ready</span>
                  {:else}
                    <span class="status-pill"><AlertCircle size={11} /> Fallback mode</span>
                  {/if}
                </div>
              </div>
            </div>
          </section>
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 400;
    padding: 20px;
  }

  .modal-card {
    width: 100%;
    max-width: 600px;
    max-height: 85vh;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.5);
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .modal-header h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .tabs {
    display: flex;
    gap: 4px;
    padding: 8px 18px 0;
    border-bottom: 1px solid var(--border-subtle);
    overflow-x: auto;
  }

  .tab-btn {
    padding: 8px 12px;
    border: none;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .tab-btn.active {
    color: var(--text-strong);
    border-bottom-color: var(--accent-color);
  }

  .modal-body {
    padding: 16px 18px 20px;
    overflow-y: auto;
  }

  .tab-content {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .field-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13.5px;
    color: var(--text-primary);
  }

  .toggle-desc {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .field-row select,
  .field-grid select,
  .field-grid input {
    padding: 6px 10px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 13px;
  }

  .provider-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .hint {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .agent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .provider-card {
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .provider-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .provider-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    color: var(--text-strong);
    flex-wrap: wrap;
  }

  .agent-row-controls {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .toggle-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .btn-danger-icon {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: 1px solid rgba(229, 72, 77, 0.28);
    background: rgba(229, 72, 77, 0.1);
    color: var(--danger);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .btn-danger-icon:hover {
    background: rgba(229, 72, 77, 0.2);
  }

  .agent-cmd-line {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow-x: auto;
  }

  .agent-cmd-line code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .mono-pill {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: rgba(229, 72, 77, 0.14);
    color: var(--danger);
  }

  .status-pill.ok {
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .status-pill.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #f59e0b;
  }

  .provider-detail {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .field-grid {
    display: grid;
    grid-template-columns: 140px 1fr;
    align-items: center;
    gap: 8px 12px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .form-err {
    margin: 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: rgba(229, 72, 77, 0.14);
    color: var(--danger);
    font-size: 12px;
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
  }

  .btn-primary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 7px;
    background: var(--accent-color);
    border: none;
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-secondary:hover {
    background: var(--bg-surface-hover);
  }

  .ext-status-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .ext-status-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .ext-status-row:first-child {
    padding-top: 0;
    border-top: none;
  }

  .badge-group {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .quota-box {
    margin-top: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .quota-hdr {
    display: flex;
    justify-content: space-between;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .quota-row {
    display: flex;
    justify-content: space-between;
    color: var(--text-primary);
  }

  .link-btn {
    border: none;
    background: transparent;
    color: var(--accent-color);
    font-size: 11.5px;
    cursor: pointer;
  }

  .secret-input-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .secret-input-row input {
    flex: 1;
    min-width: 0;
  }

  .icon-toggle {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }
</style>
