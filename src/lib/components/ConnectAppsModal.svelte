<script lang="ts">
  import { X, Search, ExternalLink, Eye, KeyRound, BookOpen, Check } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Connector, MacQueryResponse } from '../types';

  let query = $state('');
  let category = $state('All');
  let onlyConnected = $state(false);
  let previewLoadingId = $state<string | null>(null);
  let macPreview = $state<{ appName: string; data: MacQueryResponse } | null>(null);

  let editingTokenId = $state<string | null>(null);
  let tokenDraft = $state('');
  let savingToken = $state(false);

  const categories = [
    'All',
    'AI Agents',
    'Mac',
    'Password managers',
    'Productivity',
    'Communication',
    'Design & media',
    'Developer tools'
  ];

  const connectedCount = $derived(
    store.globalConnectors.filter((c) => c.connected).length
  );

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return store.globalConnectors.filter((c) => {
      if (onlyConnected && !c.connected) return false;
      const catOk = category === 'All' || c.category === category;
      const qOk =
        !q ||
        c.name.toLowerCase().includes(q) ||
        c.subtitle.toLowerCase().includes(q) ||
        c.category.toLowerCase().includes(q);
      return catOk && qOk;
    });
  });

  const matchingSkills = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q || onlyConnected) return [];
    return store.skills.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        (s.description || '').toLowerCase().includes(q) ||
        (s.instructions || '').toLowerCase().includes(q)
    );
  });

  const recommended = $derived(filtered.filter((c) => c.category !== 'Mac'));
  const macApps = $derived(filtered.filter((c) => c.category === 'Mac'));

  function resetFilters() {
    category = 'All';
    onlyConnected = false;
    query = '';
  }

  function iconColors(key: string): { bg: string; fg: string; glyph: string } {
    const map: Record<string, { bg: string; fg: string; glyph: string }> = {
      gmail: { bg: '#ffffff', fg: '#ea4335', glyph: 'M' },
      gdrive: { bg: '#ffffff', fg: '#1a73e8', glyph: '△' },
      notion: { bg: '#ffffff', fg: '#111111', glyph: 'N' },
      vercel: { bg: '#ffffff', fg: '#000000', glyph: '▲' },
      datadog: { bg: '#ffffff', fg: '#632ca6', glyph: 'D' },
      superpowers: { bg: '#1e1e22', fg: '#ffffff', glyph: '⚡' },
      messages: { bg: '#30d158', fg: '#ffffff', glyph: '💬' },
      notes: { bg: '#ffd60a', fg: '#1c1c1e', glyph: '📝' },
      reminders: { bg: '#ffffff', fg: '#0a84ff', glyph: '☰' },
      calendar: { bg: '#ffffff', fg: '#ff3b30', glyph: '28' },
      location: { bg: '#0a84ff', fg: '#ffffff', glyph: '📍' },
      contacts: { bg: '#8e8e93', fg: '#ffffff', glyph: '👤' },
      slack: { bg: '#ffffff', fg: '#4a154b', glyph: '#' },
      linear: { bg: '#5e6ad2', fg: '#ffffff', glyph: 'L' },
      github: { bg: '#24292f', fg: '#ffffff', glyph: 'GH' },
      '1password': { bg: '#0094f5', fg: '#ffffff', glyph: '1P' },
      figma: { bg: '#1e1e1e', fg: '#a259ff', glyph: 'F' },
      claude: { bg: '#d97757', fg: '#ffffff', glyph: 'C' },
      antigravity: { bg: '#4285f4', fg: '#ffffff', glyph: '✦' },
      pi: { bg: '#10b981', fg: '#ffffff', glyph: 'π' }
    };
    return map[key] || { bg: '#2a2a2e', fg: '#ffffff', glyph: key.slice(0, 1).toUpperCase() };
  }

  function isClaudeApp(app: Connector): boolean {
    return app.app_id === 'claude-code' || app.icon_key === 'claude';
  }

  function isAntigravityApp(app: Connector): boolean {
    return app.app_id === 'antigravity' || app.icon_key === 'antigravity';
  }

  function isPiApp(app: Connector): boolean {
    return app.app_id === 'pi' || app.icon_key === 'pi';
  }

  function isAgentRuntimeApp(app: Connector): boolean {
    return isClaudeApp(app) || isAntigravityApp(app) || isPiApp(app);
  }

  function supportsApiToken(app: Connector): boolean {
    return !isAgentRuntimeApp(app) && app.category !== 'Mac';
  }

  function runtimeSubtitle(app: Connector): { text: string; ok: boolean } | null {
    const status = store.integrationStatus;
    if (!status) return null;
    if (isClaudeApp(app)) {
      const cc = status.claude_code;
      if (cc.available) {
        const ver = cc.version ? ` v${cc.version.replace(/^v/, '')}` : '';
        const tr = cc.active_transport ? ` · ${cc.active_transport.toUpperCase()}` : '';
        return { text: `Detected${ver}${tr}`, ok: true };
      }
      return { text: cc.detail || 'Not detected', ok: false };
    }
    if (isAntigravityApp(app)) {
      const ag = status.antigravity;
      if (ag.available) {
        const ver = ag.version ? ` v${ag.version.replace(/^v/, '')}` : '';
        const tr = ag.active_transport
          ? ` · ${ag.active_transport === 'acp' ? 'ACP' : ag.active_transport}`
          : '';
        return { text: `Detected${ver}${tr}`, ok: true };
      }
      return { text: ag.detail || 'Not detected', ok: false };
    }
    if (isPiApp(app)) {
      const pi = status.pi;
      if (pi?.available) {
        const ver = pi.version ? ` v${pi.version.replace(/^v/, '')}` : '';
        return { text: `Detected${ver} · RPC`, ok: true };
      }
      return { text: pi?.detail || 'Not detected', ok: false };
    }
    return null;
  }

  function openRuntimeSettings() {
    store.connectAppsOpen = false;
    store.settingsTab = 'models';
    store.settingsOpen = true;
  }

  function openSkillInSettings() {
    store.connectAppsOpen = false;
    store.botSettingsTab = 'knowledge';
    store.botSettingsOpen = true;
  }

  function toggleTokenEditor(app: Connector) {
    if (editingTokenId === app.id) {
      editingTokenId = null;
      tokenDraft = '';
    } else {
      editingTokenId = app.id;
      tokenDraft = '';
    }
  }

  async function saveToken(app: Connector) {
    if (savingToken) return;
    savingToken = true;
    try {
      await store.saveConnectorCredentials(app.id, { token: tokenDraft.trim() });
      editingTokenId = null;
      tokenDraft = '';
    } catch (e: any) {
      store.showToast(e?.message || `Failed to save token for ${app.name}`);
    } finally {
      savingToken = false;
    }
  }

  async function previewMacApp(app: Connector) {
    if (previewLoadingId) return;
    previewLoadingId = app.id;
    try {
      const data = await api.queryMacApp({ app: app.app_id });
      macPreview = { appName: app.name, data };
    } catch (e: any) {
      store.showToast(e?.message || `Could not preview ${app.name}`);
    } finally {
      previewLoadingId = null;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.connectAppsOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <button class="close-x" onclick={() => (store.connectAppsOpen = false)} aria-label="Close">
      <X size={16} />
    </button>

    <div class="top-row">
      <h2>Connect apps</h2>
      <button
        class="connected-pill"
        class:active={onlyConnected}
        onclick={() => (onlyConnected = !onlyConnected)}
        title={onlyConnected ? 'Show all apps' : 'Filter to connected apps'}
      >
        <span class="conn-dot" class:on={connectedCount > 0}></span>
        <span>{connectedCount} connected</span>
      </button>
    </div>

    <div class="search-row">
      <div class="search-box">
        <Search size={15} />
        <input
          class="selectable"
          placeholder="Search across apps and skills"
          bind:value={query}
        />
      </div>
      <button
        class="templates-btn"
        onclick={() => {
          store.connectAppsOpen = false;
          store.teamBotsOpen = true;
        }}
      >
        <BotAvatar shape="circle" color="#ffffff" size={18} />
        <span>Bot templates</span>
        <ExternalLink size={13} />
      </button>
    </div>

    <div class="cats">
      {#each categories as cat}
        <button
          class="cat-pill"
          class:active={category === cat}
          onclick={() => (category = cat)}
        >
          {cat}
        </button>
      {/each}
    </div>

    <div class="apps-scroll">
      {#if recommended.length > 0}
        <div class="sec-head">
          <span>{onlyConnected ? 'Connected apps' : 'Recommended for you'}</span>
          {#if category !== 'All' || onlyConnected || query.trim()}
            <button class="view-all-btn" onclick={resetFilters}>View all</button>
          {/if}
        </div>
        <div class="apps-grid">
          {#each recommended as app (app.id)}
            {@render appCard(app)}
          {/each}
        </div>
      {/if}

      {#if macApps.length > 0}
        <div class="sec-head">
          <span>This Mac</span>
          {#if recommended.length === 0 && (category !== 'All' || onlyConnected || query.trim())}
            <button class="view-all-btn" onclick={resetFilters}>View all</button>
          {/if}
        </div>
        <div class="apps-grid">
          {#each macApps as app (app.id)}
            {@render appCard(app)}
          {/each}
        </div>
      {/if}

      {#if matchingSkills.length > 0}
        <div class="sec-head">
          <span>Matching skills ({store.activeBot?.name || 'Active bot'})</span>
        </div>
        <div class="apps-grid">
          {#each matchingSkills as sk (sk.id)}
            <div class="app-card">
              <div class="app-card-main">
                <div class="app-left">
                  <div class="app-icon skill-icon">
                    <BookOpen size={17} />
                  </div>
                  <div class="app-meta">
                    <div class="app-name">{sk.name}</div>
                    <div class="app-sub">{sk.description || sk.instructions || 'Bot skill'}</div>
                  </div>
                </div>
                <div class="app-actions">
                  <button class="cfg-btn" onclick={openSkillInSettings}>Manage</button>
                  <button
                    class="conn-btn"
                    class:connected={sk.enabled}
                    onclick={() => store.toggleSkill(sk)}
                  >
                    {sk.enabled ? 'Enabled' : 'Paused'}
                  </button>
                </div>
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if recommended.length === 0 && macApps.length === 0 && matchingSkills.length === 0}
        <div class="empty-state">
          <p>
            {onlyConnected
              ? 'No connected apps match your current filter.'
              : 'No apps or skills match your search.'}
          </p>
          <button class="view-all-btn" onclick={resetFilters}>View all apps</button>
        </div>
      {/if}
    </div>

    {#if macPreview}
      <div class="mac-preview-banner">
        <div class="preview-head">
          <div class="preview-title">
            <strong>{macPreview.appName} preview</strong>
            {#if macPreview.data.detail}
              <span class="preview-detail">{macPreview.data.detail}</span>
            {/if}
          </div>
          <button
            class="preview-close"
            onclick={() => (macPreview = null)}
            aria-label="Dismiss preview"
          >
            <X size={14} />
          </button>
        </div>

        {#if macPreview.data.items.length > 0}
          <ul class="preview-items selectable">
            {#each macPreview.data.items as item}
              <li>{item}</li>
            {/each}
          </ul>
        {:else if !macPreview.data.detail}
          <div class="preview-empty">No recent items returned.</div>
        {/if}
      </div>
    {/if}
  </div>
</div>

{#snippet appCard(app: Connector)}
  {@const ic = iconColors(app.icon_key)}
  {@const rt = runtimeSubtitle(app)}
  {@const isRuntime = isAgentRuntimeApp(app)}
  {@const canToken = supportsApiToken(app)}
  <div class="app-card">
    <div class="app-card-main">
      <div class="app-left">
        <div class="app-icon" style:background={ic.bg} style:color={ic.fg}>
          {ic.glyph}
        </div>
        <div class="app-meta">
          <div class="app-name-row">
            <span class="app-name">{app.name}</span>
            {#if canToken && app.connected}
              {#if app.has_credentials}
                <span class="cred-badge saved">API token saved</span>
              {:else}
                <span class="cred-badge context">Context-only</span>
              {/if}
            {/if}
          </div>
          {#if rt}
            <div class="app-sub" class:rt-ok={rt.ok} class:rt-warn={!rt.ok} title={rt.text}>
              {rt.text}
            </div>
          {:else}
            <div class="app-sub">{app.subtitle}</div>
          {/if}
        </div>
      </div>
      <div class="app-actions">
        {#if isRuntime}
          <button class="cfg-btn" onclick={openRuntimeSettings}>Configure</button>
        {:else if canToken}
          <button
            class="cfg-btn token-btn"
            class:active={editingTokenId === app.id}
            title={app.has_credentials ? 'Update API token' : 'Configure API token'}
            onclick={() => toggleTokenEditor(app)}
          >
            <KeyRound size={12} />
            <span>{app.has_credentials ? 'Token' : 'API key'}</span>
          </button>
        {/if}
        {#if app.category === 'Mac' && app.connected}
          <button
            class="cfg-btn preview-btn"
            disabled={previewLoadingId === app.id}
            onclick={() => previewMacApp(app)}
          >
            <Eye size={12} />
            <span>{previewLoadingId === app.id ? 'Loading...' : 'Preview'}</span>
          </button>
        {/if}
        <button
          class="conn-btn"
          class:connected={app.connected}
          onclick={() => store.toggleGlobalConnector(app.id)}
        >
          {app.connected ? 'Enabled' : 'Enable'}
        </button>
      </div>
    </div>

    {#if editingTokenId === app.id}
      <form
        class="token-editor"
        onsubmit={(e) => {
          e.preventDefault();
          saveToken(app);
        }}
      >
        <input
          class="token-input selectable"
          type="password"
          bind:value={tokenDraft}
          placeholder={app.has_credentials ? 'Enter new token (or leave blank to clear)...' : `Paste ${app.name} API token...`}
        />
        <button type="submit" class="token-save-btn" disabled={savingToken}>
          <Check size={12} />
          <span>{savingToken ? 'Saving...' : 'Save'}</span>
        </button>
        <button
          type="button"
          class="token-cancel-btn"
          onclick={() => {
            editingTokenId = null;
            tokenDraft = '';
          }}
        >
          Cancel
        </button>
      </form>
    {/if}
  </div>
{/snippet}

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
    width: 890px;
    max-width: calc(100vw - 48px);
    height: 660px;
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    padding: 28px 30px 20px;
    position: relative;
    display: flex;
    flex-direction: column;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.7);
  }

  .close-x {
    position: absolute;
    top: 16px;
    right: 16px;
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

  .top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 34px;
    margin-bottom: 18px;
  }

  .top-row h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .connected-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .connected-pill:hover {
    background: var(--bg-surface-hover);
  }

  .connected-pill.active {
    background: rgba(20, 195, 112, 0.16);
    border-color: rgba(20, 195, 112, 0.35);
    color: #3be08d;
  }

  .conn-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .conn-dot.on {
    background: #14c370;
  }

  .search-row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 14px;
  }

  .search-box {
    flex: 1;
    height: 38px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 999px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
  }

  .search-box input {
    flex: 1;
    background: transparent !important;
    border: none !important;
    outline: none;
    font-size: 13.5px;
    color: var(--text-strong);
  }

  .templates-btn {
    height: 38px;
    padding: 0 14px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .templates-btn:hover {
    background: var(--bg-surface-hover);
  }

  .cats {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-bottom: 18px;
  }

  .cat-pill {
    padding: 6px 13px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .cat-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .cat-pill.active {
    background: var(--text-strong);
    color: var(--bg-chat);
  }

  .apps-scroll {
    flex: 1;
    overflow-y: auto;
    padding-right: 4px;
  }

  .sec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    margin: 14px 0 14px;
  }

  .view-all-btn {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--accent-color);
    padding: 3px 8px;
    border-radius: 6px;
  }

  .view-all-btn:hover {
    background: var(--accent-soft);
  }

  .apps-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px 24px;
    margin-bottom: 24px;
  }

  .app-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .app-card-main {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .app-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .app-icon {
    width: 40px;
    height: 40px;
    border-radius: 10px;
    font-size: 16px;
    font-weight: 700;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    border: 1px solid var(--border-subtle);
  }

  .skill-icon {
    background: var(--bg-surface-hover);
    color: var(--accent-color);
  }

  .app-meta {
    min-width: 0;
  }

  .app-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .app-name {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .cred-badge {
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    white-space: nowrap;
  }

  .cred-badge.saved {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
  }

  .cred-badge.context {
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .app-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .app-sub.rt-ok {
    color: #3be08d;
  }

  .app-sub.rt-warn {
    color: #fbbf24;
  }

  .app-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .cfg-btn {
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .cfg-btn:hover,
  .cfg-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .conn-btn {
    height: 30px;
    min-width: 74px;
    padding: 0 12px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    transition: background 0.12s ease;
  }

  .conn-btn:hover {
    background: var(--bg-surface-active);
  }

  .conn-btn.connected {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
    border: 1px solid rgba(20, 195, 112, 0.28);
  }

  .token-editor {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .token-input {
    flex: 1;
    min-width: 0;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 8px;
    padding: 5px 9px;
    font-size: 12px;
    color: var(--text-strong);
    outline: none;
  }

  .token-save-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 10px;
    border-radius: 8px;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 500;
  }

  .token-save-btn:disabled {
    opacity: 0.5;
  }

  .token-cancel-btn {
    height: 28px;
    padding: 0 8px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .token-cancel-btn:hover {
    color: var(--text-strong);
  }

  .preview-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .empty-state {
    padding: 40px 20px;
    text-align: center;
    color: var(--text-secondary);
    font-size: 13.5px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .empty-state p {
    margin: 0;
  }

  .mac-preview-banner {
    margin-top: 12px;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    flex-shrink: 0;
    max-height: 150px;
    overflow-y: auto;
  }

  .preview-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }

  .preview-title {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 13px;
    color: var(--text-strong);
  }

  .preview-detail {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .preview-close {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .preview-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .preview-items {
    margin: 8px 0 0;
    padding-left: 18px;
    font-size: 12.5px;
    color: var(--text-primary);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .preview-empty {
    margin-top: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
