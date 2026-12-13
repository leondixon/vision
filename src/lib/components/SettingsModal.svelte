<script lang="ts">
  import { X, RefreshCw, CheckCircle2, AlertCircle, Sparkles, Cpu } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';

  let activeTab = $state<'general' | 'providers'>('general');
  let testingId = $state<'antigravity' | 'claude_code' | null>(null);
  let refreshingModels = $state(false);
  let refreshingUsage = $state(false);

  $effect(() => {
    if (activeTab === 'providers') {
      void store.refreshIntegrations();
      if (!store.antigravityUsage) {
        void store.refreshAntigravityUsage(false);
      }
    }
  });

  function close() {
    store.settingsOpen = false;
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

    <div class="tabs" role="tablist" aria-label="Settings sections">
      <button
        type="button"
        role="tab"
        class="tab-btn"
        class:active={activeTab === 'general'}
        aria-selected={activeTab === 'general'}
        onclick={() => (activeTab = 'general')}
      >
        General
      </button>
      <button
        type="button"
        role="tab"
        class="tab-btn"
        class:active={activeTab === 'providers'}
        aria-selected={activeTab === 'providers'}
        onclick={() => (activeTab = 'providers')}
      >
        Models &amp; Providers
      </button>
    </div>

    <div class="modal-body">
      {#if activeTab === 'general'}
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
      {:else}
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
    max-width: 560px;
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
  }

  .tab-btn.active {
    color: var(--text-strong);
    border-bottom-color: var(--accent-color);
  }

  .modal-body {
    padding: 16px 18px 20px;
    overflow-y: auto;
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
  }

  .provider-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    color: var(--text-strong);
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
</style>
