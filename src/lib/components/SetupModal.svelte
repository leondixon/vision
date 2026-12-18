<script lang="ts">
  import { ExternalLink, LogIn, RefreshCw } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { SetupGroup, SetupTool } from '../types';
  import Modal from './Modal.svelte';
  import StatusBadge from './settings/StatusBadge.svelte';
  import type { StatusTone } from './settings/model';
  import Button from './ui/Button.svelte';

  let rechecking = $state(false);

  const GROUPS: { id: SetupGroup; title: string; hint: string }[] = [
    { id: 'required', title: 'Required', hint: 'Roger needs these to run coding chats.' },
    { id: 'agent', title: 'AI engine', hint: 'Install and sign in to at least one.' },
    { id: 'optional', title: 'Optional', hint: 'Unlocks extra features. You can add these later.' }
  ];

  const status = $derived(store.setupStatus);

  function badge(tool: SetupTool): { tone: StatusTone; label: string } {
    if (tool.installing) return { tone: 'neutral', label: 'Installing…' };
    if (tool.ready) return { tone: 'ok', label: tool.version ? `Ready · ${tool.version}` : 'Ready' };
    if (tool.installed) return { tone: 'warn', label: tool.can_sign_in ? 'Not signed in' : 'Needs attention' };
    return { tone: tool.group === 'optional' ? 'neutral' : 'warn', label: 'Not installed' };
  }

  async function recheck() {
    rechecking = true;
    try {
      await store.refreshSetupStatus();
    } finally {
      rechecking = false;
    }
  }

  function openLink(url: string) {
    if (window.clankers?.openExternal) void window.clankers.openExternal(url);
    else window.open(url, '_blank', 'noopener');
  }
</script>

<Modal
  open={store.setupOpen}
  onClose={() => store.closeSetup()}
  title="Set up Roger"
  subtitle="Roger uses tools on this Mac. Install what's missing here; nothing needs an admin password."
  maxWidth="640px"
>
  {#if !status}
    <p class="muted">Checking this Mac…</p>
  {:else}
    {#each GROUPS as group (group.id)}
      {@const tools = status.tools.filter((t) => t.group === group.id)}
      <section class="group" aria-labelledby={`setup-group-${group.id}`}>
        <header class="group-head">
          <h3 id={`setup-group-${group.id}`}>{group.title}</h3>
          <span class="muted">{group.hint}</span>
        </header>
        <ul class="tools">
          {#each tools as tool (tool.id)}
            {@const b = badge(tool)}
            <li class="tool">
              <div class="tool-main">
                <div class="tool-title">
                  <strong>{tool.name}</strong>
                  <StatusBadge tone={b.tone} label={b.label} />
                </div>
                <span class="purpose">{tool.purpose}</span>
                {#if !tool.ready && tool.detail}
                  <span class="detail">{tool.detail}</span>
                {/if}
                {#if tool.last_error}
                  <span class="error" role="alert">{tool.last_error}</span>
                {/if}
              </div>
              <div class="tool-actions">
                {#if tool.install?.kind === 'auto'}
                  <Button
                    variant={tool.group === 'optional' ? 'secondary' : 'primary'}
                    size="sm"
                    loading={tool.installing}
                    title={tool.install.label}
                    onclick={() => void store.installSetupTool(tool.id)}
                  >
                    <span>{tool.installing ? 'Installing…' : 'Install'}</span>
                  </Button>
                {:else if tool.install?.kind === 'link'}
                  {@const url = tool.install.url}
                  <Button variant="secondary" size="sm" onclick={() => openLink(url)}>
                    <ExternalLink size={12} aria-hidden="true" />
                    <span>{tool.install.label}</span>
                  </Button>
                {/if}
                {#if tool.can_sign_in}
                  <Button variant="primary" size="sm" onclick={() => void store.signInSetupTool(tool.id)}>
                    <LogIn size={12} aria-hidden="true" />
                    <span>Sign in</span>
                  </Button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
    {#if !status.homebrew}
      <p class="muted note">
        Homebrew isn't installed, so optional tools link to their download pages instead of installing in one click.
      </p>
    {/if}
  {/if}

  {#snippet footer()}
    <div class="footer">
      <Button variant="ghost" size="sm" loading={rechecking} onclick={() => void recheck()}>
        {#if !rechecking}<RefreshCw size={12} aria-hidden="true" />{/if}
        <span>Re-check</span>
      </Button>
      <Button variant={status?.ready ? 'primary' : 'secondary'} size="sm" onclick={() => store.closeSetup()}>
        <span>{status?.ready ? 'Done' : 'Skip for now'}</span>
      </Button>
    </div>
  {/snippet}
</Modal>

<style>
  .group + .group {
    margin-top: 18px;
  }

  .group-head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 4px;
  }

  .group-head h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tools {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .tool {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 10px 0;
  }

  .tool + .tool {
    border-top: 1px solid var(--border-subtle);
  }

  .tool-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .tool-title {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-primary);
  }

  .purpose {
    color: var(--text-secondary);
    font-size: 12px;
  }

  .detail,
  .muted {
    color: var(--text-muted);
    font-size: 12px;
  }

  .error {
    color: var(--danger);
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .tool-actions {
    flex: none;
    display: flex;
    gap: 6px;
  }

  .note {
    margin: 14px 0 0;
  }

  .footer {
    display: flex;
    justify-content: space-between;
    width: 100%;
  }
</style>
