<script lang="ts">
  import { Eye, EyeOff, KeyRound, ExternalLink, Loader2, Sparkles } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';

  let apiKey = $state('');
  let showKey = $state(false);
  let submitting = $state(false);
  let errorMsg = $state<string | null>(null);

  async function handleConnect(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = apiKey.trim();
    if (!trimmed || submitting) return;
    submitting = true;
    errorMsg = null;
    try {
      await store.connectLinear(trimmed);
      apiKey = '';
    } catch (err: any) {
      errorMsg = err?.message || 'Unable to verify Linear API key';
    } finally {
      submitting = false;
    }
  }

  function openLinearSecuritySettings() {
    const url = 'https://linear.app/settings/account/security';
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(url);
    } else {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }
</script>

<section class="linear-connect-wrap" aria-label="Connect Linear Workspace">
  <div class="connect-card">
    <div class="connect-badge">
      <span class="linear-glyph" aria-hidden="true">L</span>
      <span>Linear Source of Truth</span>
    </div>

    <h1>Connect your Linear workspace</h1>
    <p class="connect-sub">
      Browse Linear teams, projects, cycles, and tickets right inside Clankers. Start autonomous
      <strong>Neon</strong> &amp; <strong>Hydrogen</strong> swarms directly from any ticket and sync
      proposed solutions back to Linear.
    </p>

    <form class="connect-form" onsubmit={handleConnect}>
      <label class="field-label" for="linear-api-key">Personal API Key</label>
      <div class="key-input-row">
        <span class="key-ico" aria-hidden="true"><KeyRound size={15} /></span>
        <input
          id="linear-api-key"
          class="key-input selectable"
          type={showKey ? 'text' : 'password'}
          placeholder="lin_api_..."
          autocomplete="off"
          spellcheck="false"
          bind:value={apiKey}
          disabled={submitting}
        />
        <button
          type="button"
          class="eye-btn"
          aria-label={showKey ? 'Hide API key' : 'Show API key'}
          onclick={() => (showKey = !showKey)}
        >
          {#if showKey}
            <EyeOff size={15} />
          {:else}
            <Eye size={15} />
          {/if}
        </button>
      </div>

      {#if errorMsg || store.linearError}
        <p class="error-note" role="alert">{errorMsg || store.linearError}</p>
      {/if}

      <div class="connect-actions">
        <button
          type="submit"
          class="primary-btn"
          disabled={!apiKey.trim() || submitting}
        >
          {#if submitting}
            <Loader2 size={15} class="spin" />
            <span>Connecting…</span>
          {:else}
            <Sparkles size={15} />
            <span>Connect Linear</span>
          {/if}
        </button>

        <button
          type="button"
          class="secondary-btn"
          onclick={openLinearSecuritySettings}
        >
          <ExternalLink size={14} />
          <span>Get Linear API Key</span>
        </button>
      </div>
    </form>

    <ol class="setup-steps">
      <li>Open <strong>Linear → Settings → Account → Security &amp; access</strong>.</li>
      <li>Create a Personal API key and paste it above (stored encrypted locally).</li>
      <li>Link a local git repo to each Linear Team or Project to launch swarms in worktrees.</li>
    </ol>
  </div>
</section>

<style>
  .linear-connect-wrap {
    flex: 1;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 32px 24px;
    background: var(--bg-chat);
    overflow-y: auto;
  }

  .connect-card {
    width: 100%;
    max-width: 520px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 16px;
    padding: 28px 30px;
    box-shadow: 0 18px 42px rgba(0, 0, 0, 0.22);
  }

  .connect-badge {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 5px 10px;
    border-radius: 999px;
    background: rgba(94, 106, 210, 0.14);
    color: #8b96f8;
    font-size: 12px;
    font-weight: 600;
    margin-bottom: 14px;
  }

  .linear-glyph {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    background: #5e6ad2;
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
    font-weight: 700;
  }

  h1 {
    margin: 0 0 8px;
    font-size: 22px;
    font-weight: 650;
    color: var(--text-primary);
    letter-spacing: -0.02em;
  }

  .connect-sub {
    margin: 0 0 22px;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .connect-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .field-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .key-input-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    height: 40px;
    border-radius: 10px;
    background: var(--bg-elevated, rgba(255, 255, 255, 0.04));
    border: 1px solid var(--border-subtle);
  }

  .key-input-row:focus-within {
    border-color: #5e6ad2;
  }

  .key-ico {
    color: var(--text-muted);
    display: inline-flex;
  }

  .key-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13.5px;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }

  .eye-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 4px;
    border-radius: 6px;
    display: inline-flex;
  }

  .eye-btn:hover {
    color: var(--text-primary);
  }

  .error-note {
    margin: 2px 0 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.28);
    color: #f87171;
    font-size: 12.5px;
  }

  .connect-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 6px;
    flex-wrap: wrap;
  }

  .primary-btn,
  .secondary-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 36px;
    padding: 0 14px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
  }

  .primary-btn {
    background: #5e6ad2;
    color: #ffffff;
  }

  .primary-btn:hover:not(:disabled) {
    background: #6c77df;
  }

  .primary-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .secondary-btn {
    background: transparent;
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .secondary-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.04);
  }

  .setup-steps {
    margin: 22px 0 0;
    padding: 16px 0 0 18px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.65;
  }

  :global(.spin) {
    animation: linear-spin 0.9s linear infinite;
  }

  @keyframes linear-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
