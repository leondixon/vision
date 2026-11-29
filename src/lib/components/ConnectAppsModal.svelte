<script lang="ts">
  import { X, Search, ExternalLink, ChevronRight, Eye } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Connector, MacQueryResponse } from '../types';

  let query = $state('');
  let category = $state('All');
  let previewLoadingId = $state<string | null>(null);
  let macPreview = $state<{ appName: string; data: MacQueryResponse } | null>(null);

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
      const catOk = category === 'All' || c.category === category;
      const qOk =
        !q ||
        c.name.toLowerCase().includes(q) ||
        c.subtitle.toLowerCase().includes(q) ||
        c.category.toLowerCase().includes(q);
      return catOk && qOk;
    });
  });

  const recommended = $derived(filtered.filter((c) => c.category !== 'Mac'));
  const macApps = $derived(filtered.filter((c) => c.category === 'Mac'));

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
      antigravity: { bg: '#4285f4', fg: '#ffffff', glyph: '✦' }
    };
    return map[key] || { bg: '#2a2a2e', fg: '#ffffff', glyph: key.slice(0, 1).toUpperCase() };
  }

  function isClaudeApp(app: Connector): boolean {
    return app.app_id === 'claude-code' || app.icon_key === 'claude';
  }

  function isAntigravityApp(app: Connector): boolean {
    return app.app_id === 'antigravity' || app.icon_key === 'antigravity';
  }

  function isAgentRuntimeApp(app: Connector): boolean {
    return isClaudeApp(app) || isAntigravityApp(app);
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
    return null;
  }

  function openRuntimeSettings() {
    store.connectAppsOpen = false;
    store.settingsTab = 'models';
    store.settingsOpen = true;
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
      <div class="connected-badge">
        <div class="mini-stack">
          <span class="ms" style:background="#24292f">GH</span>
          <span class="ms" style:background="#ffffff" style:color="#000">▲</span>
          <span class="ms" style:background="#ffffff" style:color="#ea4335">M</span>
          <span class="ms" style:background="#0a84ff">28</span>
        </div>
        <span>{connectedCount} connected</span>
        <ChevronRight size={14} />
      </div>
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
          <span>Recommended for you</span>
          <span class="view-all">View all</span>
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
        </div>
        <div class="apps-grid">
          {#each macApps as app (app.id)}
            {@render appCard(app)}
          {/each}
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
  <div class="app-card">
    <div class="app-left">
      <div class="app-icon" style:background={ic.bg} style:color={ic.fg}>
        {ic.glyph}
      </div>
      <div class="app-meta">
        <div class="app-name">{app.name}</div>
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
        {app.connected ? 'Connected' : 'Connect'}
      </button>
    </div>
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
    background: #1a1a1c;
    border: 1px solid rgba(255, 255, 255, 0.09);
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
    color: #ffffff;
    background: rgba(255, 255, 255, 0.08);
  }

  .top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 30px;
    margin-bottom: 18px;
  }

  .top-row h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: #f5f5f5;
  }

  .connected-badge {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .mini-stack {
    display: flex;
    align-items: center;
  }

  .ms {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    font-size: 9px;
    font-weight: 700;
    color: #fff;
    display: flex;
    align-items: center;
    justify-content: center;
    margin-left: -4px;
    border: 1.5px solid #1a1a1c;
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
    background: #141416;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 999px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
  }

  .search-box input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-size: 13.5px;
    color: #f0f0f0;
  }

  .templates-btn {
    height: 38px;
    padding: 0 14px;
    border-radius: 999px;
    background: #222225;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: #f0f0f0;
    font-size: 13px;
    font-weight: 500;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .templates-btn:hover {
    background: #2b2b2f;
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
    background: #232326;
    color: #d4d4d8;
    font-size: 13px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .cat-pill:hover {
    background: #2e2e32;
  }

  .cat-pill.active {
    background: #f5f5f5;
    color: #111111;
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
    color: #e4e4e7;
    margin: 14px 0 14px;
  }

  .view-all {
    font-size: 12.5px;
    font-weight: 400;
    color: var(--text-secondary);
  }

  .apps-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px 28px;
    margin-bottom: 24px;
  }

  .app-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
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
  }

  .app-meta {
    min-width: 0;
  }

  .app-name {
    font-size: 14px;
    font-weight: 500;
    color: #f3f3f3;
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
    padding: 0 11px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid rgba(255, 255, 255, 0.13);
    color: #d4d4d8;
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .cfg-btn:hover {
    background: rgba(255, 255, 255, 0.08);
    color: #ffffff;
  }

  .conn-btn {
    height: 30px;
    min-width: 88px;
    padding: 0 14px;
    border-radius: 999px;
    background: #27272a;
    color: #e4e4e7;
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    transition: background 0.12s ease;
  }

  .conn-btn:hover {
    background: #343438;
  }

  .conn-btn.connected {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
    border: 1px solid rgba(20, 195, 112, 0.28);
  }

  .preview-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .preview-btn:disabled {
    opacity: 0.55;
    cursor: default;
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
