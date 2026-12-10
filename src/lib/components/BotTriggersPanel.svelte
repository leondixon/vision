<script lang="ts">
  import {
    Repeat,
    Webhook,
    Database,
    Play,
    Plus,
    Trash2,
    Pencil,
    Copy,
    RefreshCw,
    ChevronDown,
    ChevronRight,
    CheckCircle2,
    AlertTriangle,
    Loader2,
    ShieldCheck,
    Clock,
    Folder
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type {
    Bot,
    BotJobRun,
    BotTrigger,
    BotTriggerKind,
    BotTriggerQueryType,
    CreateBotTriggerReq,
    UpdateBotTriggerReq
  } from '../types';

  interface Props {
    bot: Bot;
  }

  let { bot }: Props = $props();

  let loading = $state(false);
  let formOpen = $state(false);
  let editingId = $state<string | null>(null);

  let nameDraft = $state('');
  let kindDraft = $state<BotTriggerKind>('loop');
  let promptDraft = $state('');
  let intervalDraft = $state(60);
  let webhookSecretDraft = $state('');
  let clearSecretDraft = $state(false);
  let queryTypeDraft = $state<BotTriggerQueryType>('http');
  let httpMethodDraft = $state<'GET' | 'POST'>('GET');
  let httpUrlDraft = $state('');
  let httpBodyDraft = $state('');
  let linearQueryDraft = $state('');
  let linearStateTypeDraft = $state('');
  let linearLimitDraft = $state(15);
  let shellCmdDraft = $state('');
  let onlyOnChangeDraft = $state(true);
  let saving = $state(false);

  let runningId = $state<string | null>(null);
  let deletingId = $state<string | null>(null);
  let expandedRunIds = $state<Record<string, boolean>>({});

  const triggers = $derived(store.botTriggersByBot[bot.id] ?? []);
  const jobRuns = $derived(store.botJobRunsByBot[bot.id] ?? []);
  const shortCodeDir = $derived(
    (bot.code_dir || '').replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')
  );

  const INTERVAL_PRESETS = [
    { label: '15m', minutes: 15 },
    { label: '1h', minutes: 60 },
    { label: '6h', minutes: 360 },
    { label: '24h', minutes: 1440 }
  ];

  $effect(() => {
    const id = bot.id;
    loading = true;
    Promise.all([store.loadBotTriggers(id), store.loadBotJobRuns(id)]).finally(() => {
      loading = false;
    });
  });

  function resetForm(kind: BotTriggerKind = 'loop') {
    editingId = null;
    nameDraft = '';
    kindDraft = kind;
    promptDraft =
      kind === 'webhook'
        ? 'Process this incoming webhook payload and report key actions:\n\n{{payload}}'
        : kind === 'query'
          ? 'Analyze the latest query result and highlight changes or required actions:\n\n{{query_result}}'
          : 'Check status, summarize progress, and surface anything needing attention.';
    intervalDraft = 60;
    webhookSecretDraft = '';
    clearSecretDraft = false;
    queryTypeDraft = 'http';
    httpMethodDraft = 'GET';
    httpUrlDraft = '';
    httpBodyDraft = '';
    linearQueryDraft = '';
    linearStateTypeDraft = '';
    linearLimitDraft = 15;
    shellCmdDraft = '';
    onlyOnChangeDraft = true;
  }

  function openCreate(kind: BotTriggerKind = 'loop') {
    resetForm(kind);
    formOpen = true;
  }

  function openEdit(t: BotTrigger) {
    editingId = t.id;
    nameDraft = t.name;
    kindDraft = (t.kind === 'webhook' || t.kind === 'query' ? t.kind : 'loop') as BotTriggerKind;
    promptDraft = t.prompt_template || '';
    intervalDraft = t.interval_minutes || 60;
    webhookSecretDraft = '';
    clearSecretDraft = false;

    const qt = t.query_type;
    queryTypeDraft = (qt === 'linear' || qt === 'shell' ? qt : 'http') as BotTriggerQueryType;
    const cfg = (t.query_config ?? {}) as Record<string, any>;
    httpMethodDraft = cfg.method === 'POST' ? 'POST' : 'GET';
    httpUrlDraft = typeof cfg.url === 'string' ? cfg.url : '';
    httpBodyDraft = typeof cfg.body === 'string' ? cfg.body : '';
    linearQueryDraft = typeof cfg.q === 'string' ? cfg.q : '';
    linearStateTypeDraft = typeof cfg.state_type === 'string' ? cfg.state_type : '';
    linearLimitDraft = typeof cfg.limit === 'number' ? cfg.limit : 15;
    shellCmdDraft = typeof cfg.command === 'string' ? cfg.command : '';
    onlyOnChangeDraft = Boolean(t.only_on_change);
    formOpen = true;
  }

  function buildQueryConfig(): Record<string, any> | null {
    if (kindDraft !== 'query') return null;
    if (queryTypeDraft === 'http') {
      return {
        method: httpMethodDraft,
        url: httpUrlDraft.trim(),
        ...(httpMethodDraft === 'POST' && httpBodyDraft.trim() ? { body: httpBodyDraft.trim() } : {})
      };
    }
    if (queryTypeDraft === 'linear') {
      return {
        ...(linearQueryDraft.trim() ? { q: linearQueryDraft.trim() } : {}),
        ...(linearStateTypeDraft ? { state_type: linearStateTypeDraft } : {}),
        limit: Math.max(1, Math.min(50, Number(linearLimitDraft) || 15))
      };
    }
    return { command: shellCmdDraft.trim() };
  }

  async function handleSave() {
    const cleanName = nameDraft.trim();
    const cleanPrompt = promptDraft.trim();
    if (!cleanName || !cleanPrompt || saving) return;
    if (kindDraft === 'query' && queryTypeDraft === 'http' && !httpUrlDraft.trim()) {
      store.showToast('Enter an HTTP URL for the query trigger');
      return;
    }
    if (kindDraft === 'query' && queryTypeDraft === 'shell' && !shellCmdDraft.trim()) {
      store.showToast('Enter a shell command for the query trigger');
      return;
    }

    saving = true;
    try {
      const interval = Math.max(1, Number(intervalDraft) || 60);
      if (editingId) {
        const patch: UpdateBotTriggerReq = {
          name: cleanName,
          kind: kindDraft,
          prompt_template: cleanPrompt,
          interval_minutes: interval,
          query_type: kindDraft === 'query' ? queryTypeDraft : null,
          query_config: buildQueryConfig(),
          only_on_change: kindDraft === 'query' ? onlyOnChangeDraft : false,
          ...(kindDraft === 'webhook' && clearSecretDraft
            ? { webhook_secret: '' }
            : kindDraft === 'webhook' && webhookSecretDraft.trim()
              ? { webhook_secret: webhookSecretDraft.trim() }
              : {})
        };
        await store.updateBotTrigger(bot.id, editingId, patch);
        store.showToast(`Updated "${cleanName}"`);
      } else {
        const req: CreateBotTriggerReq = {
          name: cleanName,
          kind: kindDraft,
          enabled: true,
          prompt_template: cleanPrompt,
          interval_minutes: interval,
          ...(kindDraft === 'webhook' && webhookSecretDraft.trim()
            ? { webhook_secret: webhookSecretDraft.trim() }
            : {}),
          ...(kindDraft === 'query'
            ? {
                query_type: queryTypeDraft,
                query_config: buildQueryConfig(),
                only_on_change: onlyOnChangeDraft
              }
            : {})
        };
        await store.createBotTrigger(bot.id, req);
      }
      formOpen = false;
      editingId = null;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save trigger');
    } finally {
      saving = false;
    }
  }

  async function handleToggle(t: BotTrigger) {
    try {
      await store.updateBotTrigger(bot.id, t.id, { enabled: !t.enabled });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to toggle trigger');
    }
  }

  async function handleRun(t: BotTrigger) {
    if (runningId) return;
    runningId = t.id;
    try {
      const samplePayload =
        t.kind === 'webhook'
          ? { event: 'test.webhook', trigger: t.name, timestamp: new Date().toISOString() }
          : undefined;
      await store.runBotTrigger(bot.id, t.id, samplePayload);
      setTimeout(() => {
        void store.loadBotJobRuns(bot.id);
      }, 2500);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to run trigger');
    } finally {
      runningId = null;
    }
  }

  async function handleDelete(t: BotTrigger) {
    if (deletingId) return;
    deletingId = t.id;
    try {
      await store.deleteBotTrigger(bot.id, t.id);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete trigger');
    } finally {
      deletingId = null;
    }
  }

  async function refreshAll() {
    loading = true;
    try {
      await Promise.all([store.loadBotTriggers(bot.id), store.loadBotJobRuns(bot.id)]);
    } finally {
      loading = false;
    }
  }

  function formatInterval(mins: number): string {
    if (mins < 60) return `Every ${mins}m`;
    if (mins % 1440 === 0) return `Every ${mins / 1440}d`;
    if (mins % 60 === 0) return `Every ${mins / 60}h`;
    return `Every ${mins}m`;
  }

  function formatTimeShort(iso?: string | null): string {
    if (!iso) return 'Never';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('en-US', {
      month: 'short',
      day: 'numeric',
      hour: 'numeric',
      minute: '2-digit'
    });
  }

  function toggleRunExpand(runId: string) {
    expandedRunIds = { ...expandedRunIds, [runId]: !expandedRunIds[runId] };
  }

  function triggerWebhookUrl(t: BotTrigger): string {
    return t.webhook_url || `http://127.0.0.1:47821/api/webhooks/bot/${t.id}`;
  }
</script>

<div class="triggers-panel">
  <div class="tp-top">
    <div class="tp-top-copy">
      <div class="tp-heading">Autonomous Job Loops, Webhooks &amp; Queries</div>
      <div class="tp-sub">
        Run <strong>{bot.name}</strong> on a recurring schedule, external HTTP webhooks, or live HTTP / Linear / Shell queries.
      </div>
      {#if shortCodeDir}
        <button
          type="button"
          class="tp-codedir-badge"
          title="Open bot persistent code workspace"
          onclick={() => (store.botSettingsTab = 'code')}
        >
          <Folder size={11} />
          <span>Runs in <code>{shortCodeDir}</code> — invoke <code>./scripts/...</code> directly</span>
        </button>
      {/if}
    </div>
    <div class="tp-top-actions">
      <button
        type="button"
        class="tp-btn"
        aria-label="Refresh triggers and job runs"
        disabled={loading}
        onclick={refreshAll}
      >
        <RefreshCw size={12} class={loading ? 'spin' : ''} />
        <span>Refresh</span>
      </button>
      <button
        type="button"
        class="tp-btn primary"
        onclick={() => openCreate('loop')}
      >
        <Plus size={12.5} />
        <span>New Trigger</span>
      </button>
    </div>
  </div>

  <!-- Create / Edit Trigger Form -->
  {#if formOpen}
    <div class="trigger-form" role="region" aria-label={editingId ? 'Edit trigger' : 'Create trigger'}>
      <div class="tf-hdr">
        <span class="tf-title">{editingId ? 'Edit Trigger' : 'New Autonomous Trigger'}</span>
        <div class="kind-tabs" role="radiogroup" aria-label="Trigger kind">
          <button
            type="button"
            role="radio"
            aria-checked={kindDraft === 'loop'}
            class="kind-tab"
            class:active={kindDraft === 'loop'}
            onclick={() => {
              kindDraft = 'loop';
              if (!editingId && !promptDraft.trim()) resetForm('loop');
            }}
          >
            <Repeat size={12} />
            <span>Loop</span>
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={kindDraft === 'webhook'}
            class="kind-tab"
            class:active={kindDraft === 'webhook'}
            onclick={() => {
              kindDraft = 'webhook';
              if (!editingId && promptDraft.includes('{{query_result}}')) {
                promptDraft = 'Process this incoming webhook payload and report key actions:\n\n{{payload}}';
              }
            }}
          >
            <Webhook size={12} />
            <span>Webhook</span>
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={kindDraft === 'query'}
            class="kind-tab"
            class:active={kindDraft === 'query'}
            onclick={() => {
              kindDraft = 'query';
              if (!editingId && promptDraft.includes('{{payload}}')) {
                promptDraft = 'Analyze the latest query result and highlight changes or required actions:\n\n{{query_result}}';
              }
            }}
          >
            <Database size={12} />
            <span>Query</span>
          </button>
        </div>
      </div>

      <div class="tf-grid">
        <div class="tf-field">
          <label for="trig-name" class="tf-lbl">Trigger Name</label>
          <input
            id="trig-name"
            type="text"
            class="tf-input"
            placeholder={kindDraft === 'loop'
              ? 'e.g. Hourly CI & PR triage'
              : kindDraft === 'webhook'
                ? 'e.g. GitHub Release Webhook'
                : 'e.g. Watch High-Priority Linear Bugs'}
            bind:value={nameDraft}
          />
        </div>

        {#if kindDraft === 'loop' || kindDraft === 'query'}
          <div class="tf-field">
            <label for="trig-interval" class="tf-lbl">Interval (minutes)</label>
            <div class="interval-row">
              {#each INTERVAL_PRESETS as preset (preset.minutes)}
                <button
                  type="button"
                  class="preset-chip"
                  class:active={intervalDraft === preset.minutes}
                  onclick={() => (intervalDraft = preset.minutes)}
                >
                  {preset.label}
                </button>
              {/each}
              <input
                id="trig-interval"
                type="number"
                min="1"
                max="10080"
                class="tf-input interval-num"
                bind:value={intervalDraft}
              />
            </div>
          </div>
        {/if}

        {#if kindDraft === 'webhook'}
          <div class="tf-field">
            <label for="trig-secret" class="tf-lbl">
              Webhook Secret <span class="opt">(optional — verifies X-Webhook-Secret / HMAC-SHA256)</span>
            </label>
            <input
              id="trig-secret"
              type="password"
              autocomplete="off"
              class="tf-input"
              placeholder={editingId ? 'Leave blank to keep existing secret' : 'Optional shared secret'}
              bind:value={webhookSecretDraft}
            />
            {#if editingId}
              <label class="tf-check">
                <input type="checkbox" bind:checked={clearSecretDraft} />
                <span>Clear saved webhook secret</span>
              </label>
            {/if}
          </div>
        {/if}

        {#if kindDraft === 'query'}
          <div class="tf-field">
            <label for="trig-query-type" class="tf-lbl">Query Source</label>
            <select id="trig-query-type" class="tf-select" bind:value={queryTypeDraft}>
              <option value="http">HTTP URL (GET / POST)</option>
              <option value="linear">Linear Issues Query</option>
              <option value="shell">Shell Command</option>
            </select>
          </div>

          {#if queryTypeDraft === 'http'}
            <div class="tf-field">
              <label for="trig-http-url" class="tf-lbl">Endpoint URL</label>
              <div class="http-row">
                <select class="tf-select http-method" aria-label="HTTP method" bind:value={httpMethodDraft}>
                  <option value="GET">GET</option>
                  <option value="POST">POST</option>
                </select>
                <input
                  id="trig-http-url"
                  type="url"
                  class="tf-input"
                  placeholder="https://api.example.com/status"
                  bind:value={httpUrlDraft}
                />
              </div>
            </div>
            {#if httpMethodDraft === 'POST'}
              <div class="tf-field">
                <label for="trig-http-body" class="tf-lbl">POST Body (optional JSON)</label>
                <textarea
                  id="trig-http-body"
                  class="tf-textarea mono"
                  rows="2"
                  placeholder={'{"query": "..."}'}
                  bind:value={httpBodyDraft}
                ></textarea>
              </div>
            {/if}
          {:else if queryTypeDraft === 'linear'}
            <div class="tf-two-col">
              <div class="tf-field">
                <label for="trig-lin-q" class="tf-lbl">Search filter (optional)</label>
                <input
                  id="trig-lin-q"
                  type="text"
                  class="tf-input"
                  placeholder="e.g. auth or urgent"
                  bind:value={linearQueryDraft}
                />
              </div>
              <div class="tf-field">
                <label for="trig-lin-state" class="tf-lbl">State type</label>
                <select id="trig-lin-state" class="tf-select" bind:value={linearStateTypeDraft}>
                  <option value="">Any active state</option>
                  <option value="triage">Triage</option>
                  <option value="backlog">Backlog</option>
                  <option value="unstarted">Todo</option>
                  <option value="started">In Progress</option>
                  <option value="completed">Done</option>
                </select>
              </div>
            </div>
          {:else}
            <div class="tf-field">
              <label for="trig-shell-cmd" class="tf-lbl">Shell Command (runs in bot working dir)</label>
              <input
                id="trig-shell-cmd"
                type="text"
                class="tf-input mono"
                placeholder="e.g. git status --short"
                bind:value={shellCmdDraft}
              />
            </div>
          {/if}

          <label class="tf-check">
            <input type="checkbox" bind:checked={onlyOnChangeDraft} />
            <span>Only run agent when query result changes (SHA-256 deduplicated)</span>
          </label>
        {/if}

        <div class="tf-field">
          <label for="trig-prompt" class="tf-lbl">
            Prompt Template
            {#if kindDraft === 'webhook'}
              <span class="opt">Use <code>{'{{payload}}'}</code> to inject JSON body</span>
            {:else if kindDraft === 'query'}
              <span class="opt">Use <code>{'{{query_result}}'}</code> to inject query output</span>
            {/if}
          </label>
          <textarea
            id="trig-prompt"
            class="tf-textarea selectable"
            rows="3"
            bind:value={promptDraft}
          ></textarea>
        </div>
      </div>

      <div class="tf-actions">
        <button type="button" class="tp-btn" disabled={saving} onclick={() => (formOpen = false)}>
          Cancel
        </button>
        <button
          type="button"
          class="tp-btn primary"
          disabled={saving || !nameDraft.trim() || !promptDraft.trim()}
          onclick={handleSave}
        >
          {saving ? 'Saving…' : editingId ? 'Save Changes' : 'Create Trigger'}
        </button>
      </div>
    </div>
  {/if}

  <!-- Triggers List -->
  {#if triggers.length === 0 && !formOpen}
    <div class="tp-empty-card">
      <div class="tp-empty-title">No autonomous triggers configured yet</div>
      <div class="tp-empty-sub">
        Give <strong>{bot.name}</strong> a recurring job loop, an inbound webhook URL, or a live HTTP / Linear / Shell query watcher.
      </div>
      <div class="tp-empty-btns">
        <button type="button" class="tp-btn" onclick={() => openCreate('loop')}>
          <Repeat size={12} />
          <span>Add Loop</span>
        </button>
        <button type="button" class="tp-btn" onclick={() => openCreate('webhook')}>
          <Webhook size={12} />
          <span>Add Webhook</span>
        </button>
        <button type="button" class="tp-btn" onclick={() => openCreate('query')}>
          <Database size={12} />
          <span>Add Query</span>
        </button>
      </div>
    </div>
  {:else if triggers.length > 0}
    <div class="trigger-list">
      {#each triggers as t (t.id)}
        <div class="trigger-card" class:disabled={!t.enabled}>
          <div class="tc-top">
            <div class="tc-title-row">
              <span class="kind-pill is-{t.kind}">
                {#if t.kind === 'webhook'}
                  <Webhook size={11} />
                  <span>Webhook</span>
                {:else if t.kind === 'query'}
                  <Database size={11} />
                  <span>Query{t.query_type ? ` · ${t.query_type}` : ''}</span>
                {:else}
                  <Repeat size={11} />
                  <span>Loop</span>
                {/if}
              </span>
              <span class="tc-name">{t.name}</span>
              {#if t.kind !== 'webhook'}
                <span class="tc-meta">
                  <Clock size={10.5} />
                  <span>{formatInterval(t.interval_minutes)}</span>
                </span>
              {/if}
              {#if t.kind === 'query' && t.only_on_change}
                <span class="tc-tag">On change</span>
              {/if}
              {#if t.kind === 'webhook' && t.has_secret}
                <span class="tc-tag secure">
                  <ShieldCheck size={10.5} />
                  <span>Secret</span>
                </span>
              {/if}
            </div>

            <div class="tc-actions">
              <button
                type="button"
                class="tp-btn sm"
                disabled={runningId === t.id}
                onclick={() => handleRun(t)}
                title={t.kind === 'webhook' ? 'Send sample test webhook payload' : 'Run trigger immediately'}
              >
                {#if runningId === t.id}
                  <Loader2 size={11} class="spin" />
                {:else}
                  <Play size={11} />
                {/if}
                <span>{t.kind === 'webhook' ? 'Test Webhook' : 'Run Now'}</span>
              </button>

              <button
                type="button"
                class="icon-btn"
                aria-label={`Edit ${t.name}`}
                title="Edit"
                onclick={() => openEdit(t)}
              >
                <Pencil size={12} />
              </button>

              <button
                type="button"
                class="icon-btn danger"
                aria-label={`Delete ${t.name}`}
                title="Delete"
                disabled={deletingId === t.id}
                onclick={() => handleDelete(t)}
              >
                <Trash2 size={12} />
              </button>

              <button
                type="button"
                role="switch"
                aria-checked={t.enabled}
                aria-label={t.enabled ? `Disable ${t.name}` : `Enable ${t.name}`}
                class="switch-btn"
                class:on={t.enabled}
                onclick={() => handleToggle(t)}
              >
                <span class="switch-knob"></span>
              </button>
            </div>
          </div>

          {#if t.kind === 'webhook'}
            {@const whUrl = triggerWebhookUrl(t)}
            <div class="tc-webhook-row">
              <code class="tc-wh-url" title={whUrl}>POST {whUrl}</code>
              <button
                type="button"
                class="tp-btn sm"
                aria-label="Copy webhook URL"
                onclick={() => store.copyText(whUrl, 'Bot webhook URL copied')}
              >
                <Copy size={11} />
                <span>Copy URL</span>
              </button>
            </div>
          {/if}

          <div class="tc-prompt">{t.prompt_template}</div>

          <div class="tc-foot">
            <span>Last run: {formatTimeShort(t.last_run_at)}</span>
          </div>
        </div>
      {/each}
    </div>
  {/if}

  <!-- Job Runs Feed -->
  <div class="runs-section">
    <div class="runs-hdr">
      <span class="runs-title">Recent Job Runs ({jobRuns.length})</span>
    </div>

    {#if jobRuns.length === 0}
      <div class="runs-empty">No job runs recorded yet. Click <strong>Run Now</strong> or <strong>Test Webhook</strong> on any trigger to test it live.</div>
    {:else}
      <div class="runs-list">
        {#each jobRuns as run (run.id)}
          {@const expanded = Boolean(expandedRunIds[run.id])}
          <div class="run-card">
            <button
              type="button"
              class="run-row"
              aria-expanded={expanded}
              onclick={() => toggleRunExpand(run.id)}
            >
              <span class="run-chev" aria-hidden="true">
                {#if expanded}
                  <ChevronDown size={12.5} />
                {:else}
                  <ChevronRight size={12.5} />
                {/if}
              </span>
              <span class="run-status is-{run.status}">
                {#if run.status === 'running'}
                  <Loader2 size={11} class="spin" />
                {:else if run.status === 'failed'}
                  <AlertTriangle size={11} />
                {:else}
                  <CheckCircle2 size={11} />
                {/if}
                <span>{run.status}</span>
              </span>
              <span class="run-kind">{run.trigger_kind || 'manual'}</span>
              <span class="run-name">{run.trigger_name || 'Manual run'}</span>
              <span class="run-right">
                {#if typeof run.duration_ms === 'number'}
                  <span class="run-dur">{run.duration_ms}ms</span>
                {/if}
                <span class="run-time">{formatTimeShort(run.started_at)}</span>
              </span>
            </button>

            {#if expanded}
              <div class="run-detail selectable">
                {#if run.error}
                  <div class="run-blk is-err">
                    <div class="run-blk-lbl">Error</div>
                    <pre>{run.error}</pre>
                  </div>
                {/if}
                {#if run.input_preview}
                  <div class="run-blk">
                    <div class="run-blk-lbl">Input</div>
                    <pre>{run.input_preview}</pre>
                  </div>
                {/if}
                {#if run.output_preview}
                  <div class="run-blk">
                    <div class="run-blk-lbl">Output</div>
                    <pre>{run.output_preview}</pre>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .triggers-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .tp-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .tp-heading {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tp-sub {
    font-size: 12px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .tp-codedir-badge {
    margin-top: 6px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .tp-codedir-badge:hover {
    border-color: var(--border-medium);
    color: var(--text-primary);
  }

  .tp-codedir-badge code {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    color: #a5aeff;
  }

  :global(:root[data-theme='light']) .tp-codedir-badge code {
    color: #4650b5;
  }

  .tp-top-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .tp-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .tp-btn.sm {
    height: 24px;
    padding: 0 8px;
    font-size: 11px;
  }

  .tp-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .tp-btn.primary {
    background: var(--accent-color, #5e6ad2);
    border-color: transparent;
    color: #ffffff;
  }

  .tp-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .tp-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .trigger-form {
    padding: 14px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .tf-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .tf-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .kind-tabs {
    display: inline-flex;
    padding: 2px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .kind-tab {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .kind-tab.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tf-grid {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .tf-two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .tf-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .tf-lbl {
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-secondary);
  }

  .tf-lbl .opt {
    font-weight: 400;
    color: var(--text-muted);
    margin-left: 4px;
  }

  .tf-input,
  .tf-select,
  .tf-textarea {
    width: 100%;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    padding: 6px 9px;
  }

  .tf-input:focus,
  .tf-select:focus,
  .tf-textarea:focus {
    outline: none;
    border-color: var(--accent-color, #5e6ad2);
  }

  .tf-input.mono,
  .tf-textarea.mono {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11.5px;
  }

  .interval-row,
  .http-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .preset-chip {
    height: 28px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }

  .preset-chip.active {
    background: rgba(94, 106, 210, 0.16);
    border-color: rgba(94, 106, 210, 0.4);
    color: #a5aeff;
  }

  .interval-num {
    width: 84px;
  }

  .http-method {
    width: 86px;
    flex-shrink: 0;
  }

  .tf-check {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .tf-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    padding-top: 4px;
  }

  .tp-empty-card {
    padding: 20px 16px;
    border-radius: 9px;
    border: 1px dashed var(--border-medium);
    background: var(--bg-surface);
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .tp-empty-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tp-empty-sub {
    font-size: 12px;
    color: var(--text-secondary);
    max-width: 440px;
  }

  .tp-empty-btns {
    display: flex;
    gap: 6px;
    margin-top: 4px;
  }

  .trigger-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .trigger-card {
    padding: 11px 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .trigger-card.disabled {
    opacity: 0.62;
  }

  .tc-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .tc-title-row {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .kind-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 7px;
    border-radius: 5px;
    font-size: 10.5px;
    font-weight: 600;
  }

  .kind-pill.is-loop {
    background: rgba(94, 106, 210, 0.14);
    color: #a5aeff;
  }

  .kind-pill.is-webhook {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .kind-pill.is-query {
    background: rgba(245, 158, 11, 0.14);
    color: #fbbf24;
  }

  .tc-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tc-meta {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .tc-tag {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 18px;
    padding: 0 6px;
    border-radius: 4px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: 550;
  }

  .tc-tag.secure {
    color: #4ade80;
    border-color: rgba(34, 197, 94, 0.28);
  }

  .tc-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .icon-btn.danger:hover {
    color: #f87171;
  }

  .switch-btn {
    width: 30px;
    height: 17px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    padding: 2px;
    display: inline-flex;
    align-items: center;
    cursor: pointer;
    transition: background-color 140ms ease;
  }

  .switch-btn.on {
    background: var(--accent-color, #5e6ad2);
    border-color: transparent;
    justify-content: flex-end;
  }

  .switch-knob {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: #ffffff;
  }

  .tc-webhook-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tc-wh-url {
    flex: 1;
    min-width: 0;
    padding: 4px 8px;
    border-radius: 5px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tc-prompt {
    font-size: 12px;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    white-space: pre-wrap;
  }

  .tc-foot {
    font-size: 11px;
    color: var(--text-muted);
  }

  .runs-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
  }

  .runs-title {
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .runs-empty {
    font-size: 12px;
    color: var(--text-muted);
    padding: 12px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .runs-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .run-card {
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .run-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }

  .run-row:hover {
    background: var(--bg-surface-hover);
  }

  .run-chev {
    color: var(--text-muted);
    display: inline-flex;
  }

  .run-status {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    text-transform: capitalize;
  }

  .run-status.is-completed {
    background: rgba(34, 197, 94, 0.14);
    color: #4ade80;
  }

  .run-status.is-running {
    background: rgba(245, 158, 11, 0.14);
    color: #fbbf24;
  }

  .run-status.is-failed {
    background: rgba(239, 68, 68, 0.14);
    color: #f87171;
  }

  .run-kind {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-chat);
    color: var(--text-secondary);
    text-transform: capitalize;
  }

  .run-name {
    font-weight: 550;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
    min-width: 0;
  }

  .run-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .run-dur {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
  }

  .run-detail {
    border-top: 1px solid var(--border-subtle);
    padding: 9px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    background: var(--bg-chat);
  }

  .run-blk-lbl {
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
    margin-bottom: 3px;
  }

  .run-blk pre {
    margin: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 180px;
    overflow-y: auto;
  }

  .run-blk.is-err pre {
    color: #f87171;
  }

  :global(.spin) {
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
