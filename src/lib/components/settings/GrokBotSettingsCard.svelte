<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Bot, ClipboardCopy, Copy, Globe, History, Pencil, Play, Plus, Send, Square, Trash2 } from 'lucide-svelte';
  import { GROK_ROUTINE_PROMPT, GrokBotApiError, slugifyGrokBotName } from '../../grokBotApi';
  import { store } from '../../stores/app.svelte';
  import { grokBotStore } from '../../stores/grokBot.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { formatAgo } from '../../teamDisplay';
  import type { GrokBot, GrokBotRequestStatus, GrokBotTunnelMode } from '../../types';
  import Badge from '../ui/Badge.svelte';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import ConfirmBar from '../ui/ConfirmBar.svelte';
  import EmptyState from '../ui/EmptyState.svelte';
  import IconButton from '../ui/IconButton.svelte';
  import SegmentedControl from '../ui/SegmentedControl.svelte';
  import FieldGrid from './FieldGrid.svelte';
  import type { StatusTone } from './model';
  import type { SettingsSearch } from './search.svelte';
  import SecretInput from './SecretInput.svelte';
  import SettingsCard from './SettingsCard.svelte';
  import SettingText from './SettingText.svelte';
  import StatusBadge from './StatusBadge.svelte';
  import TextInput from './TextInput.svelte';

  interface Props {
    search: SettingsSearch;
  }

  let { search }: Props = $props();

  const TEST_PROMPT = 'Reply with a one-line confirmation that the Clankers callback works.';
  const SNIPPET_LEN = 140;

  const entry = $derived(search.entry('grok-bots'));

  let loading = $state(true);
  let unavailable = $state<string | null>(null);
  let nowMs = $state(Date.now());

  let modeBusy = $state(false);
  let tunnelBusy = $state(false);
  let customUrl = $state('');
  let savingUrl = $state(false);
  let urlError = $state<string | null>(null);

  let formOpen = $state(false);
  let editingId = $state<string | null>(null);
  let formName = $state('');
  let formSlug = $state('');
  let formRole = $state('');
  let formWebhook = $state('');
  let formToken = $state('');
  let formClearToken = $state(false);
  let formTarget = $state('');
  let formSaving = $state(false);
  let formError = $state<string | null>(null);

  let confirmingDeleteId = $state<string | null>(null);
  let deletingId = $state<string | null>(null);
  let testingId = $state<string | null>(null);

  const config = $derived(grokBotStore.config);
  const editingBot = $derived(grokBotStore.getBot(editingId));
  const slugPlaceholder = $derived(slugifyGrokBotName(formName) || 'e.g. pm');

  const tunnelStatus = $derived.by((): { tone: StatusTone; label: string } => {
    if (!config) return { tone: 'neutral', label: 'Loading…' };
    if (config.tunnel_mode === 'custom') {
      return config.custom_callback_base_url
        ? { tone: 'ok', label: 'Custom URL' }
        : { tone: 'warn', label: 'URL required' };
    }
    if (config.tunnel_error) return { tone: 'error', label: 'Error' };
    if (config.tunnel_running) return { tone: 'ok', label: 'Tunnel live' };
    if (!config.cloudflared_installed) return { tone: 'warn', label: 'cloudflared missing' };
    return { tone: 'neutral', label: 'Standby · auto-starts on ask' };
  });

  const modeOptions: { value: GrokBotTunnelMode; label: string }[] = [
    { value: 'cloudflared', label: 'Auto (cloudflared)' },
    { value: 'custom', label: 'Custom HTTPS URL' }
  ];

  const REQUEST_STATUS: Record<GrokBotRequestStatus, { tone: StatusTone; label: string }> = {
    pending: { tone: 'neutral', label: 'Pending' },
    completed: { tone: 'ok', label: 'Completed' },
    failed: { tone: 'error', label: 'Failed' },
    expired: { tone: 'warn', label: 'Expired' }
  };

  onMount(() => {
    void load();
    const timer = setInterval(() => (nowMs = Date.now()), 30_000);
    return () => clearInterval(timer);
  });

  async function load() {
    loading = true;
    try {
      const [cfg] = await Promise.all([
        grokBotStore.loadConfig(),
        grokBotStore.loadBots(),
        grokBotStore.loadRequests()
      ]);
      customUrl = cfg.custom_callback_base_url;
      unavailable = null;
    } catch (err) {
      unavailable =
        err instanceof GrokBotApiError && err.status === 404
          ? 'This Clankers backend does not include the Grok Bot integration yet.'
          : messageOf(err, 'Failed to load Grok Bot settings');
    } finally {
      loading = false;
    }
  }

  function messageOf(err: unknown, fallback: string): string {
    return err instanceof Error && err.message ? err.message : fallback;
  }

  function snippet(text: string | null | undefined): string {
    const flat = (text ?? '').replace(/\s+/g, ' ').trim();
    return flat.length > SNIPPET_LEN ? `${flat.slice(0, SNIPPET_LEN - 1)}…` : flat;
  }

  function personaName(id: string | null | undefined): string | undefined {
    return id ? (teamStore.getPersona(id)?.name ?? id) : undefined;
  }

  async function copyText(text: string, label: string) {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(text);
      else await navigator.clipboard.writeText(text);
      store.showToast(`${label} copied`, { variant: 'success' });
    } catch {
      store.showToast(`Failed to copy ${label.toLowerCase()}`, { variant: 'error' });
    }
  }

  async function changeMode(mode: GrokBotTunnelMode) {
    if (modeBusy) return;
    modeBusy = true;
    try {
      await grokBotStore.updateConfig({ tunnel_mode: mode });
    } catch (err) {
      store.showToast(messageOf(err, 'Failed to switch tunnel mode'), { variant: 'error' });
    } finally {
      modeBusy = false;
    }
  }

  async function toggleTunnel() {
    if (tunnelBusy || !config) return;
    const stopping = config.tunnel_running;
    tunnelBusy = true;
    try {
      const next = stopping ? await grokBotStore.stopTunnel() : await grokBotStore.startTunnel();
      if (!stopping && next.tunnel_running) store.showToast('Callback tunnel is live', { variant: 'success' });
    } catch (err) {
      store.showToast(messageOf(err, stopping ? 'Failed to stop tunnel' : 'Failed to start tunnel'), {
        variant: 'error'
      });
      // A failed start returns an error body, not config; refetch so the badge shows tunnel_error.
      await refreshConfig();
    } finally {
      tunnelBusy = false;
    }
  }

  async function refreshConfig() {
    try {
      await grokBotStore.loadConfig();
    } catch {
      // Keep the last known config; the action's own error toast already explains the failure.
    }
  }

  async function saveCustomUrl() {
    if (savingUrl) return;
    const url = customUrl.trim().replace(/\/+$/, '');
    if (!/^https:\/\/[^\s/]+/i.test(url)) {
      urlError = 'Enter a public https:// URL that forwards to this Mac.';
      return;
    }
    urlError = null;
    savingUrl = true;
    try {
      const next = await grokBotStore.updateConfig({ custom_callback_base_url: url });
      customUrl = next.custom_callback_base_url;
      store.showToast('Callback URL saved', { variant: 'success' });
    } catch (err) {
      urlError = messageOf(err, 'Failed to save callback URL');
    } finally {
      savingUrl = false;
    }
  }

  function resetForm() {
    formOpen = false;
    editingId = null;
    formName = '';
    formSlug = '';
    formRole = '';
    formWebhook = '';
    formToken = '';
    formClearToken = false;
    formTarget = '';
    formError = null;
  }

  async function openAdd() {
    resetForm();
    formOpen = true;
    await tick();
    document.getElementById('grok-form-name')?.focus();
  }

  async function openEdit(bot: GrokBot) {
    resetForm();
    formOpen = true;
    editingId = bot.id;
    formName = bot.name;
    formSlug = bot.slug;
    formRole = bot.role;
    formWebhook = bot.webhook_url;
    formTarget = bot.default_target_persona_id ?? '';
    await tick();
    document.getElementById('grok-form-name')?.focus();
  }

  async function cancelForm() {
    const returnTo = editingId ? `grok-edit-${editingId}` : 'grok-add-bot';
    resetForm();
    await tick();
    document.getElementById(returnTo)?.focus();
  }

  async function submitForm() {
    if (formSaving) return;
    const name = formName.trim();
    const webhook = formWebhook.trim();
    if (!name) {
      formError = 'Name is required.';
      return;
    }
    if (!/^https?:\/\/\S+/i.test(webhook)) {
      formError = 'Webhook URL must start with https:// (or http:// for local testing).';
      return;
    }
    formError = null;
    formSaving = true;
    const slug = formSlug.trim();
    const token = formToken.trim();
    const target = formTarget || null;
    try {
      if (editingId) {
        const saved = await grokBotStore.updateBot(editingId, {
          name,
          slug: slug || slugifyGrokBotName(name),
          role: formRole.trim(),
          webhook_url: webhook,
          default_target_persona_id: target,
          ...(token ? { bearer_token: token } : {}),
          ...(formClearToken && !token ? { clear_bearer_token: true } : {})
        });
        store.showToast(`Saved ${saved.name}`, { variant: 'success' });
      } else {
        const created = await grokBotStore.createBot({
          name,
          webhook_url: webhook,
          default_target_persona_id: target,
          ...(slug ? { slug } : {}),
          ...(formRole.trim() ? { role: formRole.trim() } : {}),
          ...(token ? { bearer_token: token } : {})
        });
        store.showToast(`Added ${created.name}`, { variant: 'success' });
      }
      resetForm();
      await tick();
      document.getElementById('grok-add-bot')?.focus();
    } catch (err) {
      formError = messageOf(err, 'Failed to save Grok Bot');
    } finally {
      formSaving = false;
    }
  }

  async function changeDefaultTarget(bot: GrokBot, select: HTMLSelectElement) {
    try {
      await grokBotStore.updateBot(bot.id, { default_target_persona_id: select.value || null });
    } catch (err) {
      select.value = bot.default_target_persona_id ?? '';
      store.showToast(messageOf(err, 'Failed to update default bot'), { variant: 'error' });
    }
  }

  async function cancelDelete() {
    const id = confirmingDeleteId;
    confirmingDeleteId = null;
    await tick();
    if (id) document.getElementById(`grok-delete-${id}`)?.focus();
  }

  async function removeBot(bot: GrokBot) {
    deletingId = bot.id;
    try {
      await grokBotStore.deleteBot(bot.id);
      if (editingId === bot.id) resetForm();
      confirmingDeleteId = null;
      store.showToast(`Removed ${bot.name}`);
      await tick();
      document.getElementById('grok-add-bot')?.focus();
    } catch (err) {
      store.showToast(messageOf(err, 'Failed to delete Grok Bot'), { variant: 'error' });
    } finally {
      deletingId = null;
    }
  }

  async function testAsk(bot: GrokBot) {
    if (testingId) return;
    testingId = bot.id;
    try {
      await grokBotStore.ask(bot.id, { prompt: TEST_PROMPT, wait: false });
      store.showToast(`Asked ${bot.name} — waiting for reply…`);
    } catch (err) {
      store.showToast(messageOf(err, `Failed to ask ${bot.name}`), { variant: 'error' });
    } finally {
      testingId = null;
      // Asking in cloudflared standby auto-starts the tunnel (or records tunnel_error).
      await refreshConfig();
    }
  }
</script>

{#snippet personaOptions()}
  <option value="">None (reply only)</option>
  {#each teamStore.personas as persona (persona.id)}
    <option value={persona.id}>{persona.name}{persona.role ? ` — ${persona.role}` : ''}</option>
  {/each}
{/snippet}

<div class="grok-block">
  <SettingText labelId="grok-bots-label" label={entry.label} description={entry.description} {search} />

  {#if loading && !config}
    <p class="card-meta" aria-live="polite">Loading Grok Bot settings…</p>
  {:else if unavailable}
    <Banner tone="warning" compact title="Grok Bot unavailable">
      {unavailable}
      {#snippet actions()}
        <Button size="xs" loading={loading} onclick={() => void load()}>Retry</Button>
      {/snippet}
    </Banner>
  {:else if config}
    <SettingsCard as="section" aria-labelledby="grok-tunnel-title">
      {#snippet icon()}<Globe size={14} aria-hidden="true" />{/snippet}
      {#snippet heading()}<strong id="grok-tunnel-title">Callback tunnel</strong>{/snippet}
      {#snippet actions()}
        <StatusBadge tone={tunnelStatus.tone} label={tunnelStatus.label} />
      {/snippet}

      <p class="card-detail" id="grok-tunnel-desc">
        Exposes only single-use callback replies{config.callback_port > 0 ? ` on port ${config.callback_port}` : ''}
        — never chats or settings — and
        runs alongside <code>ngrok</code> or corporate VPNs without conflict.
      </p>

      <div class="tunnel-row">
        <SegmentedControl
          size="xs"
          ariaLabel="Callback tunnel mode"
          ariaDescribedBy="grok-tunnel-desc"
          options={modeOptions.map((o) => ({ ...o, disabled: modeBusy }))}
          value={config.tunnel_mode}
          onChange={(val) => void changeMode(val)}
        />
        {#if config.tunnel_mode === 'cloudflared'}
          <Button
            size="sm"
            variant={config.tunnel_running ? 'secondary' : 'primary'}
            loading={tunnelBusy}
            disabled={!config.tunnel_running && !config.cloudflared_installed}
            onclick={() => void toggleTunnel()}
          >
            {#if !tunnelBusy}
              {#if config.tunnel_running}<Square size={11} aria-hidden="true" />{:else}<Play size={11} aria-hidden="true" />{/if}
            {/if}
            <span>{config.tunnel_running ? 'Stop tunnel' : 'Start tunnel'}</span>
          </Button>
        {/if}
      </div>

      {#if config.tunnel_mode === 'cloudflared'}
        {#if config.tunnel_error}
          <Banner tone="error" compact>{config.tunnel_error}</Banner>
        {/if}
        {#if !config.cloudflared_installed}
          <p class="card-meta">
            Install with <code class="selectable">brew install cloudflared</code>, or switch to a custom HTTPS URL.
          </p>
        {/if}
        {#if config.tunnel_running && config.tunnel_url}
          <div class="url-line">
            <code class="selectable">{config.tunnel_url}</code>
            <IconButton
              variant="surface"
              size="xs"
              ariaLabel="Copy tunnel URL"
              onclick={() => void copyText(config.tunnel_url ?? '', 'Tunnel URL')}
            >
              <Copy size={12} aria-hidden="true" />
            </IconButton>
          </div>
        {/if}
      {:else}
        <form
          class="url-form"
          onsubmit={(e) => {
            e.preventDefault();
            void saveCustomUrl();
          }}
        >
          <label class="sr-only" for="grok-custom-url">Custom callback base URL</label>
          <TextInput
            id="grok-custom-url"
            type="url"
            fluid
            placeholder="https://callbacks.example.com"
            spellcheck="false"
            autocomplete="off"
            aria-invalid={urlError ? true : undefined}
            aria-describedby={urlError ? 'grok-custom-url-error' : 'grok-tunnel-desc'}
            bind:value={customUrl}
          />
          <Button
            type="submit"
            size="sm"
            variant="primary"
            loading={savingUrl}
            disabled={customUrl.trim() === config.custom_callback_base_url}
          >
            Save
          </Button>
        </form>
        {#if urlError}
          <p class="field-error" id="grok-custom-url-error" role="alert">{urlError}</p>
        {/if}
      {/if}
    </SettingsCard>

    <SettingsCard as="section" aria-labelledby="grok-list-title">
      {#snippet icon()}<Bot size={14} aria-hidden="true" />{/snippet}
      {#snippet heading()}<strong id="grok-list-title">Configured Grok Bots</strong>{/snippet}
      {#snippet actions()}
        <Button size="sm" variant="ghost" onclick={() => void copyText(GROK_ROUTINE_PROMPT, 'Routine prompt')}>
          <ClipboardCopy size={12} aria-hidden="true" />
          <span>Copy routine prompt</span>
        </Button>
        <Button id="grok-add-bot" size="sm" variant="secondary" onclick={() => void openAdd()}>
          <Plus size={12} aria-hidden="true" />
          <span>Add Grok Bot</span>
        </Button>
      {/snippet}

      <p class="card-detail">
        Paste the routine prompt into Grok Bot to create a webhook routine, then add its webhook URL and token here.
      </p>

      {#if grokBotStore.bots.length === 0 && !formOpen}
        <EmptyState
          compact
          title="No Grok Bots yet"
          description="Add a Grok Bot routine to ask it from the Bots tab and route its reply to one of your bots."
        >
          {#snippet icon()}<Bot size={16} />{/snippet}
        </EmptyState>
      {:else if grokBotStore.bots.length > 0}
        <ul class="bot-list" role="list" aria-labelledby="grok-list-title">
          {#each grokBotStore.bots as bot (bot.id)}
            {@const selectId = `grok-target-${bot.id}`}
            <li class="bot-item">
              <div class="bot-head">
                <div class="bot-title">
                  <strong>{bot.name}</strong>
                  <Badge size="xs" pill mono variant="outline">{bot.slug}</Badge>
                  {#if bot.has_bearer_token}
                    <Badge size="xs" pill mono tone="muted" title="Bearer token saved">
                      token {bot.bearer_token_preview || '••••'}
                    </Badge>
                  {:else}
                    <Badge size="xs" pill tone="muted">No token</Badge>
                  {/if}
                </div>
                <div class="bot-actions">
                  <Button
                    size="xs"
                    variant="secondary"
                    loading={testingId === bot.id}
                    onclick={() => void testAsk(bot)}
                  >
                    {#if testingId !== bot.id}<Send size={11} aria-hidden="true" />{/if}
                    <span>Test ask</span>
                  </Button>
                  <IconButton
                    id={`grok-edit-${bot.id}`}
                    ariaLabel={`Edit Grok Bot ${bot.name}`}
                    title="Edit Grok Bot"
                    onclick={() => void openEdit(bot)}
                  >
                    <Pencil size={13} aria-hidden="true" />
                  </IconButton>
                  {#if confirmingDeleteId !== bot.id}
                    <IconButton
                      id={`grok-delete-${bot.id}`}
                      variant="danger"
                      ariaLabel={`Delete Grok Bot ${bot.name}`}
                      title="Delete Grok Bot"
                      onclick={() => (confirmingDeleteId = bot.id)}
                    >
                      <Trash2 size={13} aria-hidden="true" />
                    </IconButton>
                  {/if}
                </div>
              </div>
              {#if confirmingDeleteId === bot.id}
                <ConfirmBar
                  compact
                  message={`Remove “${bot.name}”? Pending requests to it will expire.`}
                  confirmLabel="Delete Grok Bot"
                  busy={deletingId === bot.id}
                  onConfirm={() => void removeBot(bot)}
                  onCancel={() => void cancelDelete()}
                />
              {/if}
              {#if bot.role}
                <p class="card-detail">{bot.role}</p>
              {/if}
              <code class="bot-url selectable" title={bot.webhook_url}>{bot.webhook_url}</code>
              <div class="target-row">
                <label for={selectId}>On reply, trigger</label>
                <select
                  id={selectId}
                  class="grok-select"
                  value={bot.default_target_persona_id ?? ''}
                  onchange={(e) => void changeDefaultTarget(bot, e.currentTarget)}
                >
                  {@render personaOptions()}
                </select>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </SettingsCard>

    {#if formOpen}
      <SettingsCard
        as="form"
        aria-labelledby="grok-form-title"
        onsubmit={(e: SubmitEvent) => {
          e.preventDefault();
          void submitForm();
        }}
      >
        {#snippet icon()}
          {#if editingId}<Pencil size={14} aria-hidden="true" />{:else}<Plus size={14} aria-hidden="true" />{/if}
        {/snippet}
        {#snippet heading()}
          <strong id="grok-form-title">{editingBot ? `Edit ${editingBot.name}` : 'Add Grok Bot'}</strong>
        {/snippet}

        {#if formError}
          <Banner tone="error" compact>{formError}</Banner>
        {/if}

        <FieldGrid>
          <label for="grok-form-name">Name</label>
          <TextInput id="grok-form-name" fluid placeholder="e.g. Grok PM" bind:value={formName} required />

          <label for="grok-form-slug">Slug</label>
          <TextInput
            id="grok-form-slug"
            fluid
            placeholder={slugPlaceholder}
            spellcheck="false"
            autocomplete="off"
            bind:value={formSlug}
          />

          <label for="grok-form-role">Role</label>
          <TextInput
            id="grok-form-role"
            fluid
            placeholder="e.g. Product manager that triages feature requests"
            bind:value={formRole}
          />

          <label for="grok-form-webhook">Webhook URL</label>
          <TextInput
            id="grok-form-webhook"
            type="url"
            fluid
            placeholder="https://…"
            spellcheck="false"
            autocomplete="off"
            bind:value={formWebhook}
            required
          />

          <label for="grok-form-token">Bearer token</label>
          <div class="token-cell">
            <SecretInput
              id="grok-form-token"
              name="Grok Bot bearer token"
              fluid
              placeholder={editingBot?.has_bearer_token ? 'Leave blank to keep current' : 'Optional'}
              bind:value={formToken}
            />
            {#if editingBot?.has_bearer_token}
              <label class="check-label">
                <input type="checkbox" bind:checked={formClearToken} disabled={formToken.trim() !== ''} />
                Remove saved token
              </label>
            {/if}
          </div>

          <label for="grok-form-target">Trigger on reply</label>
          <select id="grok-form-target" class="grok-select fluid" bind:value={formTarget}>
            {@render personaOptions()}
          </select>
        </FieldGrid>

        {#snippet footer()}
          <Button variant="secondary" onclick={() => void cancelForm()}>Cancel</Button>
          <Button type="submit" variant="primary" loading={formSaving}>
            {formSaving ? 'Saving…' : editingId ? 'Save changes' : 'Add Grok Bot'}
          </Button>
        {/snippet}
      </SettingsCard>
    {/if}

    {#if grokBotStore.requests.length > 0}
      <details class="requests">
        <summary>
          <History size={13} aria-hidden="true" />
          <span>Recent requests</span>
          <Badge size="xs" pill tone="muted">{grokBotStore.requests.length}</Badge>
        </summary>
        <ul class="request-list" role="list">
          {#each grokBotStore.requests as request (request.id)}
            {@const status = REQUEST_STATUS[request.status]}
            {@const reply = request.summary || request.answer}
            <li class="request-item">
              <div class="request-head">
                <StatusBadge tone={status.tone} label={status.label} />
                <strong>{request.bot_name}</strong>
                <span class="card-meta">{formatAgo(request.created_at, nowMs)}</span>
                {#if request.triggered_id}
                  <Badge size="xs" pill tone="accent">
                    Triggered {personaName(request.target_persona_id) ?? 'bot'}
                  </Badge>
                {/if}
              </div>
              <p class="request-prompt">{snippet(request.prompt)}</p>
              {#if reply}
                <p class="request-reply">{snippet(reply)}</p>
              {/if}
              {#if request.error}
                <p class="field-error">{request.error}</p>
              {/if}
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  {/if}
</div>

<style>
  .grok-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .grok-block > :global(.setting-text) {
    flex: none;
  }

  .card-meta {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .card-meta code {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .tunnel-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .url-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .url-line code,
  .bot-url {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .url-form {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .url-form > :global(.settings-input) {
    flex: 1;
    min-width: 0;
  }

  .field-error {
    margin: 0;
    font-size: 11.5px;
    color: var(--danger);
  }

  .bot-list,
  .request-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  .bot-item,
  .request-item {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 0;
    min-width: 0;
  }

  .bot-item:not(:first-child),
  .request-item:not(:first-child) {
    border-top: 1px solid var(--border-subtle);
  }

  .bot-head,
  .request-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    min-width: 0;
  }

  .request-head {
    justify-content: flex-start;
  }

  .bot-title {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    min-width: 0;
    font-size: 13px;
    color: var(--text-strong);
  }

  .request-head strong {
    font-size: 12.5px;
    color: var(--text-strong);
  }

  .bot-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .target-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .grok-select {
    height: 28px;
    max-width: 260px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .grok-select.fluid {
    width: 100%;
    max-width: none;
    height: 30px;
  }

  .grok-select:hover:not(:disabled, :focus) {
    border-color: var(--border-medium);
  }

  .grok-select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .token-cell {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .check-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .requests {
    padding: 10px 14px;
    border-radius: 10px;
    background: var(--bg-surface);
  }

  .requests summary {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    cursor: pointer;
    list-style: none;
  }

  .requests summary::-webkit-details-marker {
    display: none;
  }

  .requests summary:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 4px;
  }

  .requests[open] summary {
    margin-bottom: 4px;
  }

  .request-prompt,
  .request-reply {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .request-prompt {
    color: var(--text-primary);
  }

  .request-reply {
    color: var(--text-secondary);
  }
</style>
