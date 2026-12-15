<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import {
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
    EyeOff,
    Cloud,
    Laptop
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import type { TeamBrainConfig, TeamBrainMode, TeamConnectionTestResult } from '../teamTypes';
  import { getPermissionModesForAgent } from '../permissions';
  import type { AgentStatusView, ProviderModelOption } from '../types';
  import Modal from './Modal.svelte';

  type SettingsTab = 'general' | 'agents' | 'providers' | 'integrations' | 'brain';
  const TABS: { id: SettingsTab; label: string }[] = [
    { id: 'general', label: 'General' },
    { id: 'agents', label: 'Agents' },
    { id: 'providers', label: 'Models & Providers' },
    { id: 'integrations', label: 'Integrations' },
    { id: 'brain', label: 'Cloud Brain' }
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

  // Cloud Brain (Team VM) form state
  let brainMode = $state<TeamBrainMode>(teamStore.brainConfig.mode);
  let brainUrl = $state(teamStore.brainConfig.remoteUrl);
  let brainToken = $state(teamStore.brainConfig.authToken);
  let showBrainToken = $state(false);
  let testingBrain = $state(false);
  let savingBrain = $state(false);
  let brainTestResult = $state<TeamConnectionTestResult | null>(null);
  let brainError = $state<string | null>(null);

  $effect(() => {
    const config = teamStore.brainConfig;
    brainMode = config.mode;
    brainUrl = config.remoteUrl;
    brainToken = config.authToken;
  });

  const brainDirty = $derived(
    brainMode !== teamStore.brainConfig.mode ||
      (brainMode === 'remote' &&
        (brainUrl.trim() !== teamStore.brainConfig.remoteUrl ||
          brainToken.trim() !== teamStore.brainConfig.authToken))
  );

  const BRAIN_STATUS_LABELS = {
    connected: 'Connected',
    connecting: 'Connecting…',
    disconnected: 'Disconnected',
    error: 'Connection error'
  } as const;

  function normalizeBrainUrl(raw: string): { url: string } | { error: string } {
    const trimmed = raw.trim();
    if (!trimmed) return { error: 'Enter the VM backend URL.' };
    let parsed: URL;
    try {
      parsed = new URL(trimmed);
    } catch {
      return { error: 'Enter a full URL, e.g. http://my-vm.tailnet:47821.' };
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return { error: 'URL must use http:// or https://.' };
    }
    if (parsed.username || parsed.password) {
      return { error: 'Remove credentials from the URL; use the Auth Token field instead.' };
    }
    if (parsed.search || parsed.hash) {
      return { error: 'URL must not include a query string or #fragment.' };
    }
    return { url: `${parsed.origin}${parsed.pathname.replace(/\/+$/, '')}` };
  }

  function buildBrainConfig(): TeamBrainConfig | null {
    let remoteUrl = brainUrl.trim();
    if (brainMode === 'remote') {
      const result = normalizeBrainUrl(brainUrl);
      if ('error' in result) {
        brainError = result.error;
        return null;
      }
      remoteUrl = result.url;
    }
    brainError = null;
    return { mode: brainMode, remoteUrl, authToken: brainToken.trim() };
  }

  function resetBrainFeedback() {
    brainTestResult = null;
    brainError = null;
  }

  async function testBrainConnection() {
    const config = buildBrainConfig();
    if (!config) return;
    testingBrain = true;
    brainTestResult = null;
    try {
      brainTestResult = await teamStore.testConnection(config);
    } catch (err: any) {
      brainTestResult = { ok: false, latencyMs: 0, message: err?.message || 'Connection test failed' };
    } finally {
      testingBrain = false;
    }
  }

  async function saveBrainConfig(e: SubmitEvent) {
    e.preventDefault();
    const config = buildBrainConfig();
    if (!config) return;
    savingBrain = true;
    try {
      await teamStore.setBrainConfig(config);
      brainUrl = config.remoteUrl;
      brainToken = config.authToken;
      // setBrainConfig reports connection failures via connectionStatus rather than throwing.
      if (teamStore.connectionStatus === 'error') {
        brainError = teamStore.connectionError || 'Saved, but the team backend could not be reached.';
        store.showToast('Saved, but could not connect to the team backend', { variant: 'error' });
      } else if (teamStore.connectionStatus === 'connected') {
        store.showToast(
          config.mode === 'remote' ? 'Saved — Team connected to Cloud VM' : `Saved — Team running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      } else {
        store.showToast(
          config.mode === 'remote' ? 'Saved — connecting to Cloud VM…' : `Saved — Team running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      }
    } catch (err: any) {
      brainError = err?.message || 'Failed to save Cloud Brain settings';
    } finally {
      savingBrain = false;
    }
  }

  const LOCAL_MACHINE =
    typeof window !== 'undefined' && window.clankers?.platform === 'darwin' ? 'on this Mac' : 'locally';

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

  let confirmingDeleteId = $state<string | null>(null);
  let deletingAgentId = $state<string | null>(null);
  let cancelDeleteEl = $state<HTMLButtonElement | null>(null);
  let agentsRefreshEl = $state<HTMLButtonElement | null>(null);
  let destroyed = false;

  type AutoSaveKey = 'antigravity_cli_path' | 'antigravity_model' | 'claude_cli_path' | 'claude_model';
  const AUTO_SAVE_MS = 400;
  const SAVED_HINT_MS = 2000;

  // Local drafts so an in-flight save can't overwrite what the user is still typing.
  let fieldDrafts = $state<Record<AutoSaveKey, string>>({
    antigravity_cli_path: store.settings.antigravity_cli_path ?? '',
    antigravity_model: store.settings.antigravity_model ?? '',
    claude_cli_path: store.settings.claude_cli_path ?? '',
    claude_model: store.settings.claude_model ?? ''
  });
  type SavedFeedbackKey = AutoSaveKey | 'antigravity_permission_mode' | 'claude_permission_mode';
  let savedField = $state<SavedFeedbackKey | null>(null);
  const saveTimers = new Map<AutoSaveKey, ReturnType<typeof setTimeout>>();
  let savedHintTimer: ReturnType<typeof setTimeout> | null = null;

  const agentFormDirty = $derived(
    Boolean(
      agentId.trim() ||
        agentName.trim() ||
        agentDescription.trim() ||
        agentCommand.trim() ||
        agentArgs.trim() ||
        agentDefaultModel.trim()
    )
  );
  const credentialsDirty = $derived(
    linearKeyDraft !== (store.settings.linear_api_key ?? '') ||
      slackTokenDraft !== (store.settings.slack_bot_token ?? '')
  );
  const dirty = $derived(agentFormDirty || credentialsDirty || brainDirty);
  const submitting = $derived(savingAgent || savingExternalKeys || deletingAgentId !== null);

  function updateDraft(key: AutoSaveKey, value: string) {
    fieldDrafts[key] = value;
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.set(key, setTimeout(() => void flushSave(key), AUTO_SAVE_MS));
  }

  async function flushSave(key: AutoSaveKey) {
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.delete(key);
    const value = fieldDrafts[key];
    if (value === store.settings[key]) return;
    await store.patchSettings({ [key]: value });
    if (destroyed) return;
    // patchSettings reports its own failures; only confirm when the server echoed our value.
    if (store.settings[key] !== value) return;
    flashSaved(key);
  }

  function flashSaved(key: SavedFeedbackKey) {
    savedField = key;
    if (savedHintTimer) clearTimeout(savedHintTimer);
    savedHintTimer = setTimeout(() => {
      if (savedField === key) savedField = null;
    }, SAVED_HINT_MS);
  }

  async function savePermissionMode(
    key: 'antigravity_permission_mode' | 'claude_permission_mode',
    value: string
  ) {
    await store.patchSettings({ [key]: value });
    if (destroyed || store.settings[key] !== value) return;
    flashSaved(key);
  }

  function uniqueModels(models: ProviderModelOption[] | undefined): ProviderModelOption[] {
    const seen = new Set<string>();
    return (models ?? []).filter((m) => {
      if (!m.id || seen.has(m.id)) return false;
      seen.add(m.id);
      return true;
    });
  }

  // Datalist suggestions keep custom model ids possible while surfacing discovered ones.
  const antigravityModelOptions = $derived(uniqueModels(store.providerModels?.antigravity?.models));
  const claudeModelOptions = $derived(uniqueModels(store.providerModels?.claude_code?.models));
  const allModelOptions = $derived(uniqueModels([...antigravityModelOptions, ...claudeModelOptions]));

  onDestroy(() => {
    destroyed = true;
    for (const key of [...saveTimers.keys()]) void flushSave(key);
    if (savedHintTimer) clearTimeout(savedHintTimer);
  });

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
    for (const key of [...saveTimers.keys()]) void flushSave(key);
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
      await store.patchSettings({
        linear_api_key: linearKey,
        slack_bot_token: slackToken
      });
      const saved =
        (store.settings.linear_api_key ?? '') === linearKey &&
        (store.settings.slack_bot_token ?? '') === slackToken;
      if (saved) {
        linearKeyDraft = linearKey;
        slackTokenDraft = slackToken;
        store.showToast('API credentials saved', { variant: 'success' });
      }
    } finally {
      savingExternalKeys = false;
    }
  }

  async function runTest(id: 'antigravity' | 'claude_code') {
    testingId = id;
    try {
      const check = await store.testIntegration(id);
      store.showToast(`${check.name}: ${check.available ? 'Connected' : 'Unavailable'}`, {
        variant: check.available ? 'success' : 'error'
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Test failed', { variant: 'error' });
    } finally {
      testingId = null;
    }
  }

  async function refreshModels() {
    refreshingModels = true;
    try {
      await store.refreshProviderModels(true);
      store.showToast('Models refreshed', { variant: 'success' });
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
      store.showToast('Integration status refreshed', { variant: 'success' });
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
      store.showToast(e?.message || 'Failed to update agent', { variant: 'error' });
    }
  }

  async function armDelete(id: string) {
    confirmingDeleteId = id;
    await tick();
    cancelDeleteEl?.focus();
  }

  async function cancelDelete() {
    const id = confirmingDeleteId;
    confirmingDeleteId = null;
    await tick();
    if (id) document.getElementById(`agent-delete-${id}`)?.focus();
  }

  // Sits above the Modal's Escape layer so Escape backs out of the delete confirmation first.
  $effect(() => {
    if (!confirmingDeleteId) return;
    return untrack(() =>
      registerEscapeLayer('settings-agent-delete-confirm', () => {
        if (deletingAgentId) return false;
        void cancelDelete();
        return true;
      })
    );
  });

  async function removeAgent(agent: AgentStatusView) {
    if (deletingAgentId) return;
    deletingAgentId = agent.id;
    try {
      await store.deleteAgent(agent.id);
      confirmingDeleteId = null;
      store.showToast(`Deleted agent ${agent.name}`, { variant: 'success' });
      // The deleted row held focus; keep it inside the modal so focusTrap still applies.
      await tick();
      (agentsRefreshEl ?? tablistEl?.querySelector<HTMLElement>('[aria-selected="true"]'))?.focus();
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete agent', { variant: 'error' });
    } finally {
      deletingAgentId = null;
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
      store.showToast(`Added agent ${name}`, { variant: 'success' });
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

<Modal open={store.settingsOpen} onClose={close} title="Settings" maxWidth="600px" {dirty} {submitting}>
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
        aria-controls={selected ? `settings-panel-${tab.id}` : undefined}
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

  <div class="settings-panels">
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
            class="btn btn-secondary"
            bind:this={agentsRefreshEl}
            onclick={() => void store.refreshAgents()}
          >
            <RefreshCw size={13} aria-hidden="true" />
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
                  {#if !agent.builtin && confirmingDeleteId !== agent.id}
                    <button
                      type="button"
                      id={`agent-delete-${agent.id}`}
                      class="btn btn-ghost icon-danger"
                      onclick={() => void armDelete(agent.id)}
                      aria-label={`Delete agent ${agent.name}`}
                      title="Delete custom agent"
                    >
                      <Trash2 size={13} aria-hidden="true" />
                    </button>
                  {/if}
                </div>
              </div>
              {#if confirmingDeleteId === agent.id}
                <div
                  class="confirm-row"
                  role="group"
                  aria-labelledby={`agent-delete-consequence-${agent.id}`}
                >
                  <p id={`agent-delete-consequence-${agent.id}`} class="confirm-text" role="alert">
                    Removes “{agent.name}” from agents.json. New chats can no longer use it.
                  </p>
                  <div class="confirm-actions">
                    <button
                      type="button"
                      class="btn btn-secondary"
                      bind:this={cancelDeleteEl}
                      disabled={deletingAgentId === agent.id}
                      onclick={() => void cancelDelete()}
                    >
                      Cancel
                    </button>
                    <button
                      type="button"
                      class="btn btn-danger"
                      aria-disabled={deletingAgentId === agent.id}
                      onclick={() => void removeAgent(agent)}
                    >
                      <Trash2 size={13} aria-hidden="true" />
                      <span>{deletingAgentId === agent.id ? 'Deleting…' : 'Delete agent'}</span>
                    </button>
                  </div>
                </div>
              {/if}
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
            <Plus size={14} aria-hidden="true" />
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
              list="settings-all-models"
              autocomplete="off"
              bind:value={agentDefaultModel}
            />
            <datalist id="settings-all-models">
              {#each allModelOptions as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </datalist>

            <label for="new-agent-desc">Description</label>
            <input
              id="new-agent-desc"
              type="text"
              placeholder="Short description"
              bind:value={agentDescription}
            />
          </div>

          <div class="form-actions">
            <button type="submit" class="btn btn-primary" disabled={savingAgent}>
              <Plus size={13} aria-hidden="true" />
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
            class="btn btn-secondary"
            disabled={refreshingModels}
            onclick={() => void refreshModels()}
          >
            <RefreshCw size={13} aria-hidden="true" />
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
              class="btn btn-secondary"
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
            <div class="label-cell">
              <label for="agy-cli">CLI path (optional)</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'antigravity_cli_path' ? 'Saved ✓' : ''}
              </span>
            </div>
            <input
              id="agy-cli"
              type="text"
              placeholder="agy"
              value={fieldDrafts.antigravity_cli_path}
              oninput={(e) => updateDraft('antigravity_cli_path', (e.currentTarget as HTMLInputElement).value)}
              onblur={() => void flushSave('antigravity_cli_path')}
            />

            <div class="label-cell">
              <label for="agy-model">Default model</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'antigravity_model' ? 'Saved ✓' : ''}
              </span>
            </div>
            <input
              id="agy-model"
              type="text"
              placeholder="neon"
              list="settings-agy-models"
              autocomplete="off"
              value={fieldDrafts.antigravity_model}
              oninput={(e) => updateDraft('antigravity_model', (e.currentTarget as HTMLInputElement).value)}
              onblur={() => void flushSave('antigravity_model')}
            />
            <datalist id="settings-agy-models">
              {#each antigravityModelOptions as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </datalist>

            <div class="label-cell">
              <label for="agy-perm">Permission mode</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'antigravity_permission_mode' ? 'Saved ✓' : ''}
              </span>
            </div>
            <select
              id="agy-perm"
              value={store.settings.antigravity_permission_mode}
              onchange={(e) =>
                void savePermissionMode(
                  'antigravity_permission_mode',
                  (e.currentTarget as HTMLSelectElement).value
                )}
            >
              {#each getPermissionModesForAgent('agy', store.providerModels, store.agents) as mode (mode.id)}
                <option value={mode.id}>{mode.name}</option>
              {/each}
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
              class="btn btn-secondary"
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
            <div class="label-cell">
              <label for="claude-cli">CLI path (optional)</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'claude_cli_path' ? 'Saved ✓' : ''}
              </span>
            </div>
            <input
              id="claude-cli"
              type="text"
              placeholder="claude"
              value={fieldDrafts.claude_cli_path}
              oninput={(e) => updateDraft('claude_cli_path', (e.currentTarget as HTMLInputElement).value)}
              onblur={() => void flushSave('claude_cli_path')}
            />

            <div class="label-cell">
              <label for="claude-model">Default model</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'claude_model' ? 'Saved ✓' : ''}
              </span>
            </div>
            <input
              id="claude-model"
              type="text"
              placeholder="sonnet"
              list="settings-claude-models"
              autocomplete="off"
              value={fieldDrafts.claude_model}
              oninput={(e) => updateDraft('claude_model', (e.currentTarget as HTMLInputElement).value)}
              onblur={() => void flushSave('claude_model')}
            />
            <datalist id="settings-claude-models">
              {#each claudeModelOptions as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </datalist>

            <div class="label-cell">
              <label for="claude-perm">Permission mode</label>
              <span class="saved-hint" aria-live="polite">
                {savedField === 'claude_permission_mode' ? 'Saved ✓' : ''}
              </span>
            </div>
            <select
              id="claude-perm"
              value={store.settings.claude_permission_mode}
              onchange={(e) =>
                void savePermissionMode(
                  'claude_permission_mode',
                  (e.currentTarget as HTMLSelectElement).value
                )}
            >
              {#each getPermissionModesForAgent('claude', store.providerModels, store.agents) as mode (mode.id)}
                <option value={mode.id}>{mode.name}</option>
              {/each}
            </select>
          </div>
        </section>
      </div>
    {:else if activeTab === 'integrations'}
      <div id="settings-panel-integrations" role="tabpanel" aria-labelledby="settings-tab-integrations" class="tab-content">
        <div class="provider-toolbar">
          <span class="hint">External tools available to agents via the Roger CLI &amp; approval gate.</span>
          <button
            type="button"
            class="btn btn-secondary"
            disabled={refreshingExternal}
            onclick={() => void refreshExternal()}
          >
            <RefreshCw size={13} aria-hidden="true" />
            <span>{refreshingExternal ? 'Refreshing…' : 'Refresh'}</span>
          </button>
        </div>

        <form class="provider-card" aria-label="API credentials" onsubmit={(e) => void saveExternalCredentials(e)}>
          <div class="provider-title">
            <KeyRound size={14} />
            <strong>API Credentials</strong>
          </div>
          <p class="provider-detail">
            Stored locally in Roger settings and never exposed to agent subprocesses. Environment variables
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
                  <EyeOff size={13} aria-hidden="true" />
                {:else}
                  <Eye size={13} aria-hidden="true" />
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
                  <EyeOff size={13} aria-hidden="true" />
                {:else}
                  <Eye size={13} aria-hidden="true" />
                {/if}
              </button>
            </div>
          </div>

          <div class="form-actions">
            <button type="submit" class="btn btn-primary" disabled={savingExternalKeys}>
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
    {:else if activeTab === 'brain'}
      <div id="settings-panel-brain" role="tabpanel" aria-labelledby="settings-tab-brain" class="tab-content">
        <div class="provider-toolbar">
          <span class="hint">
            Choose where your Team personas think. Coding chats always run {LOCAL_MACHINE}.
          </span>
          <span
            class="status-pill"
            class:ok={teamStore.connectionStatus === 'connected'}
            class:warn={teamStore.connectionStatus === 'connecting'}
            role="status"
            aria-live="polite"
          >
            {#if teamStore.connectionStatus === 'connected'}
              <CheckCircle2 size={11} aria-hidden="true" />
            {:else}
              <AlertCircle size={11} aria-hidden="true" />
            {/if}
            {teamStore.brainConfig.mode === 'remote' ? 'Cloud VM' : 'Local'} ·
            {BRAIN_STATUS_LABELS[teamStore.connectionStatus]}
          </span>
        </div>

        {#if teamStore.connectionStatus === 'error' && teamStore.connectionError}
          <p class="form-err" role="alert">{teamStore.connectionError}</p>
        {/if}

        <form class="provider-card" aria-labelledby="brain-card-title" onsubmit={(e) => void saveBrainConfig(e)}>
          <div class="provider-title">
            <Cloud size={14} aria-hidden="true" />
            <strong id="brain-card-title">Cloud Brain (Team VM)</strong>
          </div>

          <fieldset class="brain-modes">
            <legend class="sr-only">Team brain location</legend>
            <label class="brain-mode" class:selected={brainMode === 'local'}>
              <input
                type="radio"
                name="brain-mode"
                value="local"
                bind:group={brainMode}
                onchange={resetBrainFeedback}
              />
              <span class="brain-mode-icon" aria-hidden="true"><Laptop size={15} /></span>
              <span class="brain-mode-text">
                <strong>Local Backend</strong>
                <span>Runs personas {LOCAL_MACHINE}. Default — no setup required.</span>
              </span>
            </label>
            <label class="brain-mode" class:selected={brainMode === 'remote'}>
              <input
                type="radio"
                name="brain-mode"
                value="remote"
                bind:group={brainMode}
                onchange={resetBrainFeedback}
              />
              <span class="brain-mode-icon" aria-hidden="true"><Cloud size={15} /></span>
              <span class="brain-mode-text">
                <strong>Remote Cloud VM</strong>
                <span>Team rail connects to your always-on VM over Tailscale/HTTPS; coding chats stay local.</span>
              </span>
            </label>
          </fieldset>

          {#if brainMode === 'remote'}
            <div class="field-grid">
              <label for="brain-url">VM Backend URL</label>
              <input
                id="brain-url"
                type="url"
                inputmode="url"
                placeholder="http://my-vm.tailnet:47821"
                autocomplete="off"
                spellcheck="false"
                required
                aria-invalid={brainError ? 'true' : undefined}
                aria-describedby={brainError ? 'brain-error' : undefined}
                bind:value={brainUrl}
                oninput={resetBrainFeedback}
              />

              <label for="brain-token">Auth Token</label>
              <div class="secret-input-row">
                <input
                  id="brain-token"
                  type={showBrainToken ? 'text' : 'password'}
                  placeholder="Optional bearer token"
                  autocomplete="off"
                  spellcheck="false"
                  bind:value={brainToken}
                  oninput={resetBrainFeedback}
                />
                <button
                  type="button"
                  class="icon-toggle"
                  onclick={() => (showBrainToken = !showBrainToken)}
                  aria-label={showBrainToken ? 'Hide auth token' : 'Show auth token'}
                  aria-pressed={showBrainToken}
                >
                  {#if showBrainToken}
                    <EyeOff size={13} aria-hidden="true" />
                  {:else}
                    <Eye size={13} aria-hidden="true" />
                  {/if}
                </button>
              </div>
            </div>
          {/if}

          {#if brainError}
            <p id="brain-error" class="form-err" role="alert">{brainError}</p>
          {/if}

          <div class="form-actions brain-actions">
            <div class="brain-test-result" role="status" aria-live="polite">
              {#if testingBrain}
                <span class="hint">Testing connection…</span>
              {:else if brainTestResult}
                <span class="status-pill" class:ok={brainTestResult.ok}>
                  {#if brainTestResult.ok}
                    <CheckCircle2 size={11} aria-hidden="true" /> Reachable · {Math.round(brainTestResult.latencyMs)} ms
                  {:else}
                    <AlertCircle size={11} aria-hidden="true" /> Unreachable
                  {/if}
                </span>
                {#if brainTestResult.message}
                  <span class="hint">{brainTestResult.message}</span>
                {/if}
              {/if}
            </div>

            {#if brainMode === 'remote'}
              <button
                type="button"
                class="btn btn-secondary"
                disabled={testingBrain || savingBrain}
                aria-busy={testingBrain}
                onclick={() => void testBrainConnection()}
              >
                <Plug size={13} aria-hidden="true" />
                <span>{testingBrain ? 'Testing…' : 'Test Connection'}</span>
              </button>
            {/if}
            <button
              type="submit"
              class="btn btn-primary"
              disabled={savingBrain || testingBrain || (!brainDirty && teamStore.connectionStatus === 'connected')}
              aria-busy={savingBrain}
            >
              <span>
                {savingBrain
                  ? 'Saving…'
                  : brainMode === 'remote'
                    ? 'Save & Connect'
                    : 'Use Local Backend'}
              </span>
            </button>
          </div>
        </form>

        <p class="provider-detail brain-note">
          New to the Team VM? See <code>docs/team-vm-setup.md</code> to run the Roger backend on an
          always-on VM and reach it privately over Tailscale (or HTTPS behind an auth token).
        </p>
      </div>
    {/if}
  </div>
</Modal>

<style>






  /* Pinned under Modal's header while the body scrolls; offsets cancel Modal's 18px body padding. */
  .tabs {
    position: sticky;
    top: -18px;
    z-index: 1;
    display: flex;
    gap: 4px;
    margin: -18px -18px 16px;
    padding: 8px 18px 0;
    background: var(--bg-elevated);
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



  .icon-danger {
    width: 26px;
    height: 26px;
    padding: 0;
    color: var(--danger);
  }

  .confirm-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
  }

  .confirm-text {
    margin: 0;
    font-size: 12px;
    color: var(--text-primary);
  }

  .confirm-actions {
    display: flex;
    gap: 6px;
    flex: none;
  }

  .label-cell {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
  }

  .saved-hint {
    font-size: 11px;
    color: var(--success);
    white-space: nowrap;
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
    background: var(--danger-soft);
    color: var(--danger);
  }

  .status-pill.ok {
    background: var(--success-soft);
    color: var(--success);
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
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12px;
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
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
    color: var(--accent-text);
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

  .status-pill.warn {
    background: var(--warning-soft);
    color: var(--warning);
  }

  .brain-modes {
    margin: 0;
    padding: 0;
    border: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .brain-mode {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    cursor: pointer;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .brain-mode:hover {
    background: var(--bg-surface-hover);
  }

  .brain-mode.selected {
    border-color: var(--accent-color);
    background: var(--accent-soft);
  }

  .brain-mode input {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
    margin: 0;
  }

  .brain-mode:has(input:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .brain-mode-icon {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .brain-mode.selected .brain-mode-icon {
    background: var(--accent-color);
    color: #ffffff;
  }

  .brain-mode-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .brain-mode-text strong {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .brain-mode-text span {
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .brain-test-result {
    margin-right: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .brain-actions {
    align-items: center;
    gap: 8px;
  }

  .brain-note {
    line-height: 1.45;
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

  @media (max-width: 560px) {
    .brain-modes {
      grid-template-columns: 1fr;
    }
  }
</style>
