<script lang="ts">
  import {
    X,
    RefreshCw,
    Unlink,
    FolderGit2,
    CheckCircle2,
    ExternalLink,
    Copy,
    Webhook,
    ShieldCheck
  } from 'lucide-svelte';
  import LinearConnectBanner from './LinearConnectBanner.svelte';
  import { store } from '../stores/app.svelte';

  let disconnecting = $state(false);
  let syncing = $state(false);
  let secretDraft = $state('');
  let savingSecret = $state(false);

  const org = $derived(store.linearWorkspace?.organization ?? null);
  const viewer = $derived(store.linearWorkspace?.viewer ?? null);
  const teams = $derived(store.linearWorkspace?.teams ?? []);
  const webhookConfig = $derived(store.linearWebhookConfig);
  const webhookUrl = $derived(
    webhookConfig?.local_url || 'http://127.0.0.1:47821/api/webhooks/linear'
  );

  $effect(() => {
    if (store.linearConnected) {
      void store.loadLinearWebhookConfig();
    }
  });

  async function handleSaveSecret() {
    const trimmed = secretDraft.trim();
    if (!trimmed || savingSecret) return;
    savingSecret = true;
    try {
      await store.updateLinearWebhookConfig(trimmed);
      secretDraft = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save webhook secret');
    } finally {
      savingSecret = false;
    }
  }

  async function handleClearSecret() {
    if (savingSecret) return;
    savingSecret = true;
    try {
      await store.updateLinearWebhookConfig(null);
      secretDraft = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to clear webhook secret');
    } finally {
      savingSecret = false;
    }
  }

  function closeModal() {
    if (disconnecting) return;
    store.linearConnectModalOpen = false;
  }

  async function handleSync() {
    if (syncing) return;
    syncing = true;
    try {
      await store.loadLinearWorkspace();
      await store.refreshLinearNotifications();
      store.showToast('Synced headless Linear workspace');
    } finally {
      syncing = false;
    }
  }

  async function handleDisconnect() {
    if (disconnecting) return;
    disconnecting = true;
    try {
      await store.disconnectLinear();
      store.linearConnectModalOpen = false;
    } finally {
      disconnecting = false;
    }
  }

  function shortenPath(p: string): string {
    return p.replace(/^\/Users\/[^/]+/, '~');
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="modal-backdrop" onclick={closeModal}>
  <div
    class="modal-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="linear-headless-modal-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="modal-hdr">
      <div class="hdr-left">
        <span class="l-glyph" aria-hidden="true">L</span>
        <h2 id="linear-headless-modal-title">Linear (Headless)</h2>
        {#if store.linearConnected}
          <span class="status-pill connected">
            <CheckCircle2 size={11} />
            <span>Connected</span>
          </span>
        {/if}
      </div>
      <button type="button" class="icon-close" aria-label="Close" onclick={closeModal}>
        <X size={14} />
      </button>
    </header>

    {#if !store.linearConnected}
      <div class="banner-slot">
        <LinearConnectBanner />
      </div>
    {:else}
      <div class="connected-body">
        <div class="ws-summary">
          <div class="ws-info">
            <div class="ws-name">{org?.name || 'Linear Workspace'}</div>
            {#if viewer}
              <div class="ws-sub">
                Signed in as <strong>{viewer.display_name || viewer.name}</strong>
                {#if viewer.email}· {viewer.email}{/if}
              </div>
            {/if}
          </div>

          <button
            type="button"
            class="hdr-btn"
            disabled={syncing}
            onclick={handleSync}
            aria-label="Sync Linear cache"
          >
            <RefreshCw size={12} class={syncing ? 'spin' : ''} />
            <span>{syncing ? 'Syncing…' : 'Sync'}</span>
          </button>
        </div>

        <p class="headless-note">
          Type <code>@</code> in any chat to reference Linear tickets (<code>@ENG-123</code>),
          projects, or teammates. Agents can read tickets, comment, mention teammates, and update
          Linear status headlessly.
        </p>

        {#if teams.length > 0}
          <div class="teams-section">
            <div class="sec-title">Team → Local Repo Mappings</div>
            <div class="team-list">
              {#each teams as t (t.id)}
                {@const mapping = store.getLinearRepoMapping(null, t.id)}
                <div class="team-row">
                  <div class="team-left">
                    <span class="team-key">{t.key}</span>
                    <span class="team-name">{t.name}</span>
                  </div>
                  <button
                    type="button"
                    class="repo-map-btn"
                    class:linked={Boolean(mapping?.repo_path)}
                    onclick={() => {
                      store.linearConnectModalOpen = false;
                      store.openLinearRepoMapping('team', t.id, t.name);
                    }}
                  >
                    <FolderGit2 size={12} />
                    <span>
                      {mapping?.repo_path ? shortenPath(mapping.repo_path) : 'Link repo'}
                    </span>
                  </button>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        <!-- Inbuilt Linear Webhook Section -->
        <section class="webhook-section" aria-labelledby="linear-webhook-heading">
          <div class="sec-hdr">
            <div class="sec-title-row">
              <Webhook size={12.5} />
              <span id="linear-webhook-heading" class="sec-title">Inbuilt Webhook</span>
            </div>
            {#if webhookConfig?.has_secret}
              <span class="secret-badge">
                <ShieldCheck size={11} />
                <span>HMAC verified</span>
              </span>
            {/if}
          </div>

          <div class="webhook-url-row">
            <code class="webhook-url-code" title={webhookUrl}>{webhookUrl}</code>
            <button
              type="button"
              class="hdr-btn"
              aria-label="Copy webhook URL"
              onclick={() => store.copyText(webhookUrl, 'Webhook URL copied')}
            >
              <Copy size={11.5} />
              <span>Copy</span>
            </button>
          </div>

          <p class="webhook-note">
            Expose this endpoint via <strong>Tailscale Funnel</strong>, <strong>Cloudflare Tunnel</strong>,
            or <strong>ngrok</strong> and add it in Linear Settings → Webhooks (Comment &amp; Issue events)
            for instant reply push. Running locally without a tunnel? Automatic 25s polling runs
            whenever a question is awaiting a reply.
          </p>

          <div class="secret-row">
            <label for="linear-webhook-secret" class="secret-label">
              Signing Secret <span class="opt-tag">(optional)</span>
            </label>
            <div class="secret-input-row">
              <input
                id="linear-webhook-secret"
                type="password"
                class="secret-input"
                autocomplete="off"
                placeholder={webhookConfig?.has_secret
                  ? 'Secret saved — enter new value to rotate'
                  : 'lin_wh_... from Linear Webhook settings'}
                bind:value={secretDraft}
                onkeydown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void handleSaveSecret();
                  }
                }}
              />
              <button
                type="button"
                class="hdr-btn primary"
                disabled={savingSecret || !secretDraft.trim()}
                onclick={handleSaveSecret}
              >
                {savingSecret ? 'Saving…' : 'Save'}
              </button>
              {#if webhookConfig?.has_secret}
                <button
                  type="button"
                  class="hdr-btn"
                  disabled={savingSecret}
                  onclick={handleClearSecret}
                >
                  Clear
                </button>
              {/if}
            </div>
          </div>
        </section>

        <footer class="connected-ftr">
          {#if org?.url_key}
            <button
              type="button"
              class="link-btn"
              onclick={() => store.openExternalUrl(`https://linear.app/${org.url_key}`)}
            >
              <ExternalLink size={12} />
              <span>Open Linear</span>
            </button>
          {:else}
            <span></span>
          {/if}

          <button
            type="button"
            class="disconnect-btn"
            disabled={disconnecting}
            onclick={handleDisconnect}
          >
            <Unlink size={12} />
            <span>{disconnecting ? 'Disconnecting…' : 'Disconnect'}</span>
          </button>
        </footer>
      </div>
    {/if}
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.56);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
    z-index: 920;
  }

  .modal-card {
    width: 100%;
    max-width: 540px;
    max-height: 86vh;
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    box-shadow: 0 22px 64px rgba(0, 0, 0, 0.58);
  }

  .modal-hdr {
    height: 44px;
    padding: 0 14px 0 16px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .hdr-left {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .l-glyph {
    width: 18px;
    height: 18px;
    border-radius: 4px;
    background: var(--accent-color, #5e6ad2);
    color: #ffffff;
    font-size: 10.5px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  h2 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .status-pill.connected {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 7px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
    color: #4ade80;
    font-size: 11px;
    font-weight: 550;
  }

  .icon-close {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .icon-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .banner-slot {
    overflow-y: auto;
  }

  .banner-slot :global(.linear-connect-wrap) {
    padding: 14px;
    background: transparent;
  }

  .banner-slot :global(.connect-card) {
    box-shadow: none;
    border: none;
    background: transparent;
    padding: 8px 10px 14px;
  }

  .connected-body {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
  }

  .ws-summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 11px 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .ws-name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .ws-sub {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .hdr-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 9px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .hdr-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .headless-note {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .headless-note code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .teams-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sec-title {
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-muted);
  }

  .team-list {
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    overflow: hidden;
  }

  .team-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 10px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
  }

  .team-row:last-child {
    border-bottom: none;
  }

  .team-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .team-key {
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--accent-soft, rgba(94, 106, 210, 0.16));
    color: #9ba5ff;
  }

  .team-name {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .repo-map-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px dashed var(--border-subtle);
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    cursor: pointer;
  }

  .repo-map-btn.linked {
    border-style: solid;
    color: var(--text-secondary);
    background: var(--bg-chat);
  }

  .repo-map-btn:hover {
    border-color: var(--border-medium);
    color: var(--text-primary);
  }

  .webhook-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 11px 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .sec-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .sec-title-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-secondary);
  }

  .secret-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 19px;
    padding: 0 7px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.12);
    border: 1px solid rgba(34, 197, 94, 0.28);
    color: #4ade80;
    font-size: 10.5px;
    font-weight: 550;
  }

  .webhook-url-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .webhook-url-code {
    flex: 1;
    min-width: 0;
    height: 28px;
    padding: 0 9px;
    border-radius: 6px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    line-height: 26px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: all;
  }

  .webhook-note {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .secret-row {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-top: 2px;
  }

  .secret-label {
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-primary);
  }

  .opt-tag {
    font-weight: 400;
    color: var(--text-muted);
  }

  .secret-input-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .secret-input {
    flex: 1;
    min-width: 0;
    height: 28px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12px;
  }

  .secret-input:focus {
    outline: none;
    border-color: var(--accent-color, #5e6ad2);
  }

  .hdr-btn.primary {
    background: var(--accent-color, #5e6ad2);
    border-color: transparent;
    color: #ffffff;
  }

  .hdr-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
    color: #ffffff;
  }

  .hdr-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .connected-ftr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .link-btn,
  .disconnect-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .link-btn {
    color: var(--text-secondary);
  }

  .link-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .disconnect-btn {
    color: #f87171;
    border-color: rgba(229, 72, 77, 0.3);
  }

  .disconnect-btn:hover:not(:disabled) {
    background: rgba(229, 72, 77, 0.12);
  }
</style>
