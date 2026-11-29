<script lang="ts">
  import { Lock, X, Plug, Shield, BookOpen, Info, Trash2, Cpu } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import SharePopover from './SharePopover.svelte';
  import { store } from '../stores/app.svelte';
  import { BOT_SHAPES, BOT_SWATCHES, getSwatch } from '../colors';

  let shareOpen = $state(false);
  let editingAvatar = $state(false);
  let editingAbout = $state(false);
  let descDraft = $state('');
  let promptDraft = $state('');
  let modelDraft = $state('');
  let workingDirDraft = $state('');

  let addingConnector = $state(false);
  let addingVault = $state(false);
  let vaultLabel = $state('');
  let vaultUrl = $state('');
  let vaultUser = $state('');
  let vaultPass = $state('');

  let addingSkill = $state(false);
  let skillName = $state('');
  let skillDesc = $state('');
  let skillInst = $state('');

  const bot = $derived(store.activeBot);
  const swatch = $derived(getSwatch(bot?.color || '#a16b39'));
  const botRuntimeCheck = $derived.by(() => {
    if (!bot || !store.integrationStatus) return null;
    if (bot.provider === 'claude_code') return store.integrationStatus.claude_code;
    if (bot.provider === 'antigravity') return store.integrationStatus.antigravity;
    return null;
  });

  $effect(() => {
    modelDraft = bot?.model ?? '';
    workingDirDraft = bot?.working_dir ?? '';
  });

  async function saveModelOverride() {
    if (!bot) return;
    const next = modelDraft.trim() || null;
    if (next === (bot.model ?? null)) return;
    await store.updateBot(bot.id, { model: next });
  }

  async function saveWorkingDir() {
    if (!bot) return;
    const next = workingDirDraft.trim() || null;
    if (next === (bot.working_dir ?? null)) return;
    await store.updateBot(bot.id, { working_dir: next });
  }

  function startEditAbout() {
    if (!bot) return;
    descDraft = bot.description;
    promptDraft = bot.system_prompt;
    editingAbout = true;
  }

  async function saveAbout() {
    if (!bot) return;
    await store.updateBot(bot.id, {
      description: descDraft.trim(),
      system_prompt: promptDraft.trim()
    });
    editingAbout = false;
    store.showToast('Bot details saved');
  }

  async function saveVault() {
    if (!bot || !vaultLabel.trim() || !vaultUser.trim()) return;
    await store.addVaultEntry({
      bot_id: bot.id,
      label: vaultLabel.trim(),
      url: vaultUrl.trim(),
      username: vaultUser.trim(),
      password: vaultPass
    });
    vaultLabel = '';
    vaultUrl = '';
    vaultUser = '';
    vaultPass = '';
    addingVault = false;
  }

  async function saveSkill() {
    if (!skillName.trim()) return;
    await store.createSkill(skillName.trim(), skillDesc.trim(), skillInst.trim());
    skillName = '';
    skillDesc = '';
    skillInst = '';
    addingSkill = false;
  }
</script>

<svelte:window onclick={() => (shareOpen = false)} />

{#if bot}
  <section class="settings-view">
    <!-- Blurred pastel gradient banner tinted to bot color (03d_bot_settings.png) -->
    <div class="banner" style:background={swatch.bannerGradient}>
      <div class="banner-controls">
        <div class="private-anchor">
          <button
            class="banner-pill"
            onclick={(e) => {
              e.stopPropagation();
              shareOpen = !shareOpen;
            }}
          >
            <Lock size={14} />
            <span>{bot.is_private ? 'Private' : 'Shared'}</span>
          </button>
          {#if shareOpen}
            <SharePopover {bot} onclose={() => (shareOpen = false)} />
          {/if}
        </div>
        <button
          class="banner-close"
          title="Back to chat"
          onclick={() => (store.botSettingsOpen = false)}
        >
          <X size={16} />
        </button>
      </div>
    </div>

    <div class="settings-body">
      <div class="avatar-overlap">
        <button
          class="avatar-edit-btn"
          title="Change Bot shape or color"
          onclick={() => (editingAvatar = !editingAvatar)}
        >
          <BotAvatar shape={bot.shape} color={bot.color} size={72} outlined={true} />
        </button>
      </div>

      {#if editingAvatar}
        <div class="avatar-picker-card">
          <div class="picker-shapes">
            {#each BOT_SHAPES as s}
              <button
                class="p-shape"
                class:sel={bot.shape === s}
                onclick={() => store.updateBot(bot.id, { shape: s })}
              >
                <BotAvatar shape={s} color={bot.color} size={28} />
              </button>
            {/each}
          </div>
          <div class="picker-colors">
            {#each BOT_SWATCHES as sw}
              <button
                class="p-swatch"
                class:sel={bot.color.toLowerCase() === sw.hex.toLowerCase()}
                style:background={sw.hex}
                aria-label={sw.id}
                onclick={() => store.updateBot(bot.id, { color: sw.hex })}
              ></button>
            {/each}
          </div>
        </div>
      {/if}

      <h1 class="bot-title">{bot.name}</h1>
      <div class="bot-privacy">
        <Lock size={13} />
        <span>{bot.is_private ? 'Private to you' : 'Shared with team'}</span>
      </div>

      <div class="tabs">
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'about'}
          onclick={() => (store.botSettingsTab = 'about')}
        >
          About
        </button>
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'general'}
          onclick={() => (store.botSettingsTab = 'general')}
        >
          General
        </button>
        <button
          class="tab-btn"
          class:active={store.botSettingsTab === 'knowledge'}
          onclick={() => (store.botSettingsTab = 'knowledge')}
        >
          Knowledge
        </button>
      </div>

      <!-- ABOUT TAB (03e_bot_settings_about.png) -->
      {#if store.botSettingsTab === 'about'}
        <div class="sec-label">What it's for</div>
        {#if editingAbout}
          <div class="edit-box">
            <label class="field-lbl">
              <span>Description</span>
              <textarea class="field-ta" rows="2" bind:value={descDraft} placeholder="Describe what this Bot does..."></textarea>
            </label>
            <label class="field-lbl">
              <span>System instructions</span>
              <textarea class="field-ta" rows="3" bind:value={promptDraft} placeholder="Custom instructions for this Bot..."></textarea>
            </label>
            <div class="edit-actions">
              <button class="pill-ghost" onclick={() => (editingAbout = false)}>Cancel</button>
              <button class="pill-white" onclick={saveAbout}>Save</button>
            </div>
          </div>
        {:else}
          <div class="info-card">
            <div class="info-left">
              <span class="ico-box"><Info size={15} /></span>
              <span class="info-text">
                {bot.description || "The owner hasn't written a description yet"}
              </span>
            </div>
            <button class="pill-btn" onclick={startEditAbout}>Edit</button>
          </div>
        {/if}

      <!-- GENERAL TAB (03d_bot_settings.png) -->
      {:else if store.botSettingsTab === 'general'}
        <div class="sec-label">Integration &amp; Runtime</div>
        <div class="section-card">
          <div class="card-row">
            <div class="row-left">
              <span class="ico-box"><Cpu size={15} /></span>
              <div>
                <div class="row-title">Role</div>
                <div class="row-sub">Controls whether this Bot coordinates work and threads</div>
              </div>
            </div>
            <select
              class="dark-sel"
              value={bot.role || 'specialist'}
              onchange={(e) => store.updateBot(bot.id, { role: e.currentTarget.value })}
            >
              <option value="specialist">Specialist Bot</option>
              <option value="chief_of_staff">Chief of Staff — orientates work &amp; creates threads</option>
            </select>
          </div>

          <div class="card-row">
            <div class="row-left">
              <div>
                <div class="row-title runtime-title-row">
                  <span>Provider / Engine</span>
                  {#if bot.provider === 'claude_code' || bot.provider === 'antigravity'}
                    {#if botRuntimeCheck}
                      {#if botRuntimeCheck.available}
                        <span class="rt-pill ok">
                          {botRuntimeCheck.version
                            ? `Detected v${botRuntimeCheck.version.replace(/^v/, '')}`
                            : botRuntimeCheck.active_transport
                              ? `Detected · ${botRuntimeCheck.active_transport}`
                              : 'Detected'}
                        </span>
                      {:else}
                        <span class="rt-pill warn" title={botRuntimeCheck.detail}>Not detected</span>
                      {/if}
                    {:else}
                      <span class="rt-pill muted">Checking...</span>
                    {/if}
                  {/if}
                </div>
                <div class="row-sub">
                  {#if botRuntimeCheck?.detail}
                    {botRuntimeCheck.detail}
                  {:else}
                    Override the global inference provider for this Bot
                  {/if}
                </div>
              </div>
            </div>
            <select
              class="dark-sel"
              value={bot.provider ?? ''}
              onchange={(e) =>
                store.updateBot(bot.id, { provider: e.currentTarget.value || null })}
            >
              <option value="">Inherit global default</option>
              <option value="claude_code">Claude Code (Local CLI)</option>
              <option value="antigravity">Antigravity (Local Agent)</option>
              <option value="anthropic">Anthropic (Claude API)</option>
              <option value="xai">xAI (Grok API)</option>
              <option value="openai">OpenAI Compatible</option>
              <option value="ollama">Ollama (Local)</option>
              <option value="local_smart">Local Smart (No API key)</option>
            </select>
          </div>

          <div class="card-row">
            <div>
              <div class="row-title">Model override</div>
              <div class="row-sub">Leave blank to use the provider default</div>
            </div>
            <input
              class="dark-in selectable"
              bind:value={modelDraft}
              onblur={saveModelOverride}
              onchange={saveModelOverride}
              placeholder={bot.provider === 'antigravity' ? 'e.g. flash, pro' : 'e.g. claude-sonnet-4-6'}
            />
          </div>

          {#if bot.provider === 'claude_code' || bot.provider === 'antigravity'}
            <div class="card-row">
              <div>
                <div class="row-title">Working directory</div>
                <div class="row-sub">Default workspace path for local agent tasks</div>
              </div>
              <input
                class="dark-in selectable"
                bind:value={workingDirDraft}
                onblur={saveWorkingDir}
                onchange={saveWorkingDir}
                placeholder="/path/to/repo (optional)"
              />
            </div>
          {/if}
        </div>

        <div class="sec-label">Bot's connectors</div>
        <div class="section-card">
          {#if store.botConnectors.length === 0}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Plug size={15} /></span>
                <div>
                  <div class="row-title">This Bot has no connectors yet</div>
                  <div class="row-sub">Connect an app as this Bot</div>
                </div>
              </div>
              <button class="pill-btn" onclick={() => (addingConnector = !addingConnector)}>Add</button>
            </div>
          {:else}
            {#each store.botConnectors as c (c.id)}
              <div class="card-row">
                <div class="row-left">
                  <span class="ico-box"><Plug size={15} /></span>
                  <div>
                    <div class="row-title">{c.name}</div>
                    <div class="row-sub">{c.subtitle || c.category}</div>
                  </div>
                </div>
                <button class="icon-del" onclick={() => store.deleteBotConnector(c.id)}>
                  <Trash2 size={14} />
                </button>
              </div>
            {/each}
            <div class="card-footer">
              <button class="pill-btn" onclick={() => (addingConnector = !addingConnector)}>Add connector</button>
            </div>
          {/if}

          {#if addingConnector}
            <div class="inline-picker">
              {#each store.globalConnectors.slice(0, 8) as app (app.id)}
                <button
                  class="mini-app-btn"
                  onclick={async () => {
                    await store.addBotConnector(app);
                    addingConnector = false;
                  }}
                >
                  + {app.name}
                </button>
              {/each}
            </div>
          {/if}
        </div>

        <div class="sec-label">Bot's Vault</div>
        <div class="section-card">
          {#if store.botVault.length === 0 && !addingVault}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><Shield size={15} /></span>
                <div>
                  <div class="row-title">This Bot has no vault logins yet</div>
                  <div class="row-sub">Save a username and password</div>
                </div>
              </div>
              <button class="pill-btn" onclick={() => (addingVault = true)}>Add</button>
            </div>
          {:else}
            {#each store.botVault as v (v.id)}
              <div class="card-row">
                <div class="row-left">
                  <span class="ico-box"><Shield size={15} /></span>
                  <div>
                    <div class="row-title">{v.label}</div>
                    <div class="row-sub">{v.username}{v.url ? ` · ${v.url}` : ''}</div>
                  </div>
                </div>
                <button class="icon-del" onclick={() => store.deleteVaultEntry(v.id)}>
                  <Trash2 size={14} />
                </button>
              </div>
            {/each}
            {#if !addingVault}
              <div class="card-footer">
                <button class="pill-btn" onclick={() => (addingVault = true)}>Add login</button>
              </div>
            {/if}
          {/if}

          {#if addingVault}
            <div class="inline-form">
              <input class="f-in" placeholder="Label (e.g. Staging Admin)" bind:value={vaultLabel} />
              <input class="f-in" placeholder="URL (optional)" bind:value={vaultUrl} />
              <input class="f-in" placeholder="Username / Email" bind:value={vaultUser} />
              <input class="f-in" type="password" placeholder="Password" bind:value={vaultPass} />
              <div class="edit-actions">
                <button class="pill-ghost" onclick={() => (addingVault = false)}>Cancel</button>
                <button class="pill-white" onclick={saveVault}>Save login</button>
              </div>
            </div>
          {/if}
        </div>

      <!-- KNOWLEDGE TAB (03f_bot_settings_knowledge.png) -->
      {:else}
        <div class="sec-label">Skills</div>
        <div class="section-card">
          {#if store.skills.length === 0 && !addingSkill}
            <div class="card-row">
              <div class="row-left">
                <span class="ico-box"><BookOpen size={15} /></span>
                <div>
                  <div class="row-title">No skills yet</div>
                  <div class="row-sub">Skills teach this Bot how to handle repeated tasks</div>
                </div>
              </div>
              <button class="pill-btn" onclick={() => (addingSkill = true)}>Add ▾</button>
            </div>
          {:else}
            {#each store.skills as sk (sk.id)}
              <div class="card-row">
                <div class="row-left">
                  <span class="ico-box"><BookOpen size={15} /></span>
                  <div>
                    <div class="row-title">{sk.name}</div>
                    <div class="row-sub">{sk.description || sk.instructions}</div>
                  </div>
                </div>
                <div class="skill-right">
                  <button
                    class="pill-btn"
                    onclick={() => store.toggleSkill(sk)}
                  >
                    {sk.enabled ? 'Enabled' : 'Paused'}
                  </button>
                  <button class="icon-del" onclick={() => store.deleteSkill(sk.id)}>
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            {/each}
            {#if !addingSkill}
              <div class="card-footer">
                <button class="pill-btn" onclick={() => (addingSkill = true)}>Add skill</button>
              </div>
            {/if}
          {/if}

          {#if addingSkill}
            <div class="inline-form">
              <input class="f-in" placeholder="Skill name" bind:value={skillName} />
              <input class="f-in" placeholder="Short description" bind:value={skillDesc} />
              <textarea class="field-ta" rows="3" placeholder="Step-by-step instructions..." bind:value={skillInst}></textarea>
              <div class="edit-actions">
                <button class="pill-ghost" onclick={() => (addingSkill = false)}>Cancel</button>
                <button class="pill-white" onclick={saveSkill}>Save skill</button>
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </section>
{/if}

<style>
  .settings-view {
    flex: 1;
    min-width: 0;
    height: 100%;
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }

  .banner {
    height: 124px;
    width: 100%;
    position: relative;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .banner-controls {
    position: absolute;
    top: 12px;
    right: 14px;
    display: flex;
    align-items: center;
    gap: 8px;
    -webkit-app-region: no-drag;
  }

  .private-anchor {
    position: relative;
  }

  .banner-pill {
    height: 36px;
    padding: 0 14px;
    border-radius: 999px;
    background: rgba(24, 24, 26, 0.85);
    backdrop-filter: blur(12px);
    color: #f0f0f0;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 500;
  }

  .banner-close {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: rgba(24, 24, 26, 0.85);
    backdrop-filter: blur(12px);
    color: #f0f0f0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .settings-body {
    padding: 0 32px 40px;
    max-width: 740px;
    width: 100%;
  }

  .avatar-overlap {
    margin-top: -36px;
    margin-bottom: 10px;
    position: relative;
    z-index: 2;
  }

  .avatar-edit-btn {
    border-radius: 18px;
    transition: transform 0.14s ease;
  }

  .avatar-edit-btn:hover {
    transform: scale(1.04);
  }

  .avatar-picker-card {
    background: #1a1a1c;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 14px;
    padding: 12px;
    margin-bottom: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .picker-shapes,
  .picker-colors {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }

  .p-shape {
    padding: 4px;
    border-radius: 9px;
    border: 1px solid transparent;
  }

  .p-shape.sel {
    border-color: rgba(255, 255, 255, 0.35);
    background: rgba(255, 255, 255, 0.07);
  }

  .p-swatch {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid transparent;
  }

  .p-swatch.sel {
    box-shadow: 0 0 0 2px #1a1a1c, 0 0 0 3.5px rgba(255, 255, 255, 0.7);
  }

  .bot-title {
    margin: 0;
    font-size: 24px;
    font-weight: 600;
    color: #f5f5f5;
    letter-spacing: -0.01em;
  }

  .bot-privacy {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    font-size: 13.5px;
    color: var(--text-secondary);
  }

  .tabs {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 20px;
    margin-bottom: 22px;
  }

  .tab-btn {
    padding: 6px 14px;
    border-radius: 999px;
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .tab-btn:hover {
    color: #e4e4e7;
  }

  .tab-btn.active {
    background: #232326;
    color: #ffffff;
  }

  .sec-label {
    font-size: 13px;
    color: var(--text-secondary);
    margin: 18px 0 10px;
  }

  .info-card,
  .section-card {
    background: #18181a;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px;
    overflow: hidden;
  }

  .info-card {
    padding: 14px 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .info-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .info-text {
    font-size: 13.5px;
    color: #d4d4d8;
  }

  .card-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }

  .card-row:last-child {
    border-bottom: none;
  }

  .row-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .ico-box {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: #242427;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .row-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .row-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
    margin-top: 2px;
  }

  .pill-btn {
    padding: 6px 14px;
    border-radius: 999px;
    background: #252528;
    border: 1px solid rgba(255, 255, 255, 0.07);
    color: #f0f0f0;
    font-size: 13px;
    font-weight: 500;
  }

  .pill-btn:hover {
    background: #303034;
  }

  .card-footer {
    padding: 10px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.05);
  }

  .inline-picker {
    padding: 10px 14px 14px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .mini-app-btn {
    padding: 6px 12px;
    border-radius: 999px;
    background: #242427;
    font-size: 12.5px;
    color: #e4e4e7;
  }

  .mini-app-btn:hover {
    background: #323236;
  }

  .edit-box,
  .inline-form {
    background: #18181a;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .inline-form {
    border: none;
    border-radius: 0;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .field-lbl {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .f-in,
  .field-ta {
    width: 100%;
    background: #121214;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 10px;
    padding: 9px 11px;
    font-size: 13.5px;
    color: #ffffff;
    outline: none;
    resize: vertical;
  }

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .pill-ghost {
    padding: 7px 14px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
    font-size: 13px;
  }

  .pill-white {
    padding: 7px 16px;
    border-radius: 999px;
    background: #f2f2f2;
    color: #111111;
    font-size: 13px;
    font-weight: 500;
  }

  .skill-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .icon-del {
    color: var(--text-secondary);
    padding: 6px;
    border-radius: 8px;
  }

  .icon-del:hover {
    color: #f04d58;
    background: rgba(240, 77, 88, 0.1);
  }

  .runtime-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .rt-pill {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
  }

  .rt-pill.ok {
    background: rgba(20, 195, 112, 0.16);
    color: #3be08d;
  }

  .rt-pill.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .rt-pill.muted {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .dark-sel,
  .dark-in {
    background: #242427;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 9px;
    padding: 6px 11px;
    font-size: 13px;
    color: #f0f0f0;
    outline: none;
    max-width: 260px;
  }

  .dark-in {
    min-width: 210px;
  }

  .dark-sel:focus,
  .dark-in:focus {
    border-color: rgba(255, 255, 255, 0.25);
  }
</style>
