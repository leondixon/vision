<script lang="ts">
  import { onMount } from 'svelte';
  import {
    X,
    RefreshCw,
    Folder,
    File,
    Terminal,
    Play,
    ShieldAlert,
    Check,
    Ban,
    Power,
    SlidersHorizontal
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';

  let commandInput = $state('');
  let runningCmd = $state(false);
  let refreshing = $state(false);
  let busyLogId = $state<string | null>(null);

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent));
  const compState = $derived(
    bot && store.computerState?.bot_id === bot.id ? store.computerState : null
  );

  const pendingLogs = $derived(
    (compState?.logs ?? []).filter((l) => l.status === 'pending_approval')
  );

  const historyLogs = $derived(
    (compState?.logs ?? []).filter((l) => l.status !== 'pending_approval')
  );

  const isAwake = $derived(bot?.computer_status === 'awake');
  const executionMode = $derived(compState?.execution_mode || store.settings.execution_mode || 'Ask every time');

  onMount(() => {
    if (bot) {
      refreshState();
    }
  });

  async function refreshState() {
    if (!bot) return;
    refreshing = true;
    try {
      await store.loadComputerState(bot.id);
    } finally {
      refreshing = false;
    }
  }

  async function togglePower() {
    if (!bot) return;
    const next = bot.computer_status === 'awake' ? 'asleep' : 'awake';
    await store.updateBot(bot.id, { computer_status: next });
    await store.loadComputerState(bot.id);
  }

  function openComputerSettings() {
    store.computerModalOpen = false;
    store.settingsTab = 'computer';
    store.settingsOpen = true;
  }

  async function runCommand() {
    if (!bot) return;
    const cmd = commandInput.trim();
    if (!cmd || runningCmd) return;
    runningCmd = true;
    try {
      await store.execComputerCommand(bot.id, cmd);
      commandInput = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to execute command');
    } finally {
      runningCmd = false;
    }
  }

  async function handleApprove(logId: string) {
    if (!bot || busyLogId) return;
    busyLogId = logId;
    try {
      await store.approveComputerLog(bot.id, logId);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to approve command');
    } finally {
      busyLogId = null;
    }
  }

  async function handleReject(logId: string) {
    if (!bot || busyLogId) return;
    busyLogId = logId;
    try {
      await store.rejectComputerLog(bot.id, logId);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to reject command');
    } finally {
      busyLogId = null;
    }
  }

  function formatSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
  }

  function formatTime(iso: string): string {
    try {
      return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
    } catch {
      return '';
    }
  }
</script>

{#if bot}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (store.computerModalOpen = false)}>
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <!-- Header -->
      <div class="modal-header">
        <div class="header-left">
          <BotAvatar
            shape={bot.shape}
            color={bot.color}
            size={34}
            expression={isAwake ? 'neutral' : 'sleeping'}
          />
          <div class="title-block">
            <h2>{bot.name}'s Computer</h2>
            <span class="subtitle">Local sandboxed command console &amp; workspace</span>
          </div>
        </div>

        <div class="header-actions">
          <button
            class="status-pill"
            class:awake={isAwake}
            onclick={togglePower}
            title={isAwake ? 'Put computer to sleep' : 'Wake computer'}
          >
            <Power size={13} />
            <span>{isAwake ? 'Awake' : 'Asleep'}</span>
          </button>

          <button
            class="mode-badge"
            onclick={openComputerSettings}
            title="Configure execution mode in Settings"
          >
            <SlidersHorizontal size={12} />
            <span>{executionMode}</span>
          </button>

          <button
            class="icon-btn"
            onclick={refreshState}
            disabled={refreshing}
            title="Refresh workspace and logs"
            aria-label="Refresh"
          >
            <RefreshCw size={14} class={refreshing ? 'spin' : ''} />
          </button>

          <button
            class="icon-btn"
            onclick={() => (store.computerModalOpen = false)}
            aria-label="Close"
          >
            <X size={16} />
          </button>
        </div>
      </div>

      <!-- Split Body -->
      <div class="split-body">
        <!-- Left Column: Workspace Files -->
        <section class="files-col">
          <div class="col-head">
            <span>Workspace Files</span>
            <span class="count-pill">{compState?.files.length ?? 0}</span>
          </div>

          <div class="working-dir selectable" title={compState?.working_dir || ''}>
            {compState?.working_dir || 'Loading workspace...'}
          </div>

          <div class="files-list">
            {#if !compState}
              <div class="empty-note">Loading files...</div>
            {:else if compState.files.length === 0}
              <div class="empty-note">Workspace directory is empty.</div>
            {:else}
              {#each compState.files as entry (entry.path)}
                <div class="file-row" title={entry.path}>
                  <span class="file-ico" class:is-dir={entry.is_dir}>
                    {#if entry.is_dir}
                      <Folder size={14} />
                    {:else}
                      <File size={14} />
                    {/if}
                  </span>
                  <span class="file-name selectable">{entry.name}</span>
                  {#if !entry.is_dir}
                    <span class="file-size">{formatSize(entry.size)}</span>
                  {/if}
                </div>
              {/each}
            {/if}
          </div>
        </section>

        <!-- Right Column: Command Console & Approvals -->
        <section class="console-col">
          <form
            class="cmd-bar"
            onsubmit={(e) => {
              e.preventDefault();
              runCommand();
            }}
          >
            <span class="prompt-ico"><Terminal size={14} /></span>
            <input
              class="cmd-input selectable"
              placeholder="Run a command in workspace (e.g. git status, ls -la)..."
              bind:value={commandInput}
              disabled={runningCmd}
            />
            <button
              type="submit"
              class="run-btn"
              style:background={swatch.btnBg}
              style:color={swatch.textOnAccent}
              disabled={runningCmd || !commandInput.trim()}
            >
              <Play size={12} />
              <span>{runningCmd ? 'Running...' : 'Run'}</span>
            </button>
          </form>

          <div class="console-scroll">
            {#if pendingLogs.length > 0}
              <div class="section-label amber">
                <ShieldAlert size={13} />
                <span>Pending Approval ({pendingLogs.length})</span>
              </div>

              <div class="pending-list">
                {#each pendingLogs as log (log.id)}
                  <div class="pending-card">
                    <div class="pending-top">
                      <code class="cmd-text selectable">$ {log.command}</code>
                      <span class="log-time">{formatTime(log.created_at)}</span>
                    </div>
                    <div class="pending-dir selectable">{log.working_dir}</div>
                    <div class="pending-actions">
                      <button
                        class="approve-btn"
                        disabled={busyLogId === log.id}
                        onclick={() => handleApprove(log.id)}
                      >
                        <Check size={13} />
                        <span>{busyLogId === log.id ? 'Running...' : 'Approve & Run'}</span>
                      </button>
                      <button
                        class="reject-btn"
                        disabled={busyLogId === log.id}
                        onclick={() => handleReject(log.id)}
                      >
                        <Ban size={13} />
                        <span>Reject</span>
                      </button>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}

            <div class="section-label">
              <span>Command History</span>
              <span class="count-pill">{historyLogs.length}</span>
            </div>

            {#if historyLogs.length === 0}
              <div class="empty-console">
                No commands run yet. Enter a shell command above to execute in this workspace.
              </div>
            {:else}
              <div class="history-list">
                {#each historyLogs as log (log.id)}
                  <div class="log-card">
                    <div class="log-head">
                      <code class="cmd-text selectable">$ {log.command}</code>
                      <div class="log-meta">
                        {#if log.exit_code !== null}
                          <span class="exit-code">exit {log.exit_code}</span>
                        {/if}
                        <span class="status-tag status-{log.status}">{log.status}</span>
                      </div>
                    </div>

                    {#if log.stdout}
                      <pre class="log-output selectable">{log.stdout}</pre>
                    {/if}
                    {#if log.stderr}
                      <pre class="log-output stderr selectable">{log.stderr}</pre>
                    {/if}
                    {#if !log.stdout && !log.stderr}
                      <div class="log-no-output">
                        {log.status === 'rejected' ? 'Execution rejected by user.' : '(no output)'}
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        </section>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.12s ease-out;
  }

  .modal {
    width: 940px;
    max-width: calc(100vw - 48px);
    height: 660px;
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    padding: 16px 20px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .title-block h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .subtitle {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .status-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .status-pill.awake {
    background: rgba(20, 195, 112, 0.14);
    border-color: rgba(20, 195, 112, 0.3);
    color: #2fd684;
  }

  .mode-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease;
  }

  .mode-badge:hover {
    background: var(--bg-surface-hover);
  }

  .icon-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .icon-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .split-body {
    flex: 1;
    display: grid;
    grid-template-columns: 270px 1fr;
    min-height: 0;
  }

  .files-col {
    border-right: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--bg-sidebar);
  }

  .col-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 13px 16px 8px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .count-pill {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
  }

  .working-dir {
    margin: 0 12px 10px;
    padding: 6px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .files-list {
    flex: 1;
    overflow-y: auto;
    padding: 0 8px 14px;
  }

  .file-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .file-row:hover {
    background: var(--bg-surface);
  }

  .file-ico {
    color: var(--text-secondary);
    display: flex;
    flex-shrink: 0;
  }

  .file-ico.is-dir {
    color: #4d9bff;
  }

  .file-name {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .file-size {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .empty-note {
    padding: 16px 12px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .console-col {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 14px 18px 18px;
    gap: 14px;
  }

  .cmd-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 6px 12px;
    border-radius: 12px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    flex-shrink: 0;
  }

  .prompt-ico {
    color: var(--text-secondary);
    display: flex;
    flex-shrink: 0;
  }

  .cmd-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    font-family: var(--font-mono);
    font-size: 12.5px;
    color: var(--text-strong);
  }

  .cmd-input::placeholder {
    color: var(--text-muted);
    font-family: var(--font-sans);
  }

  .run-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 14px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    transition: opacity 0.12s ease;
  }

  .run-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .console-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-right: 4px;
  }

  .section-label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .section-label.amber {
    color: #f59e0b;
  }

  .pending-list,
  .history-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .pending-card {
    background: rgba(245, 158, 11, 0.1);
    border: 1px solid rgba(245, 158, 11, 0.32);
    border-radius: 12px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .pending-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .pending-dir {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .pending-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 2px;
  }

  .approve-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    background: #14c370;
    color: #041d11;
    font-size: 12.5px;
    font-weight: 600;
  }

  .approve-btn:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  .reject-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    background: rgba(229, 57, 69, 0.14);
    border: 1px solid rgba(229, 57, 69, 0.3);
    color: #f87171;
    font-size: 12.5px;
    font-weight: 500;
  }

  .reject-btn:hover:not(:disabled) {
    background: rgba(229, 57, 69, 0.22);
  }

  .approve-btn:disabled,
  .reject-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .log-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    padding: 11px 13px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .log-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .cmd-text {
    font-family: var(--font-mono);
    font-size: 12.5px;
    color: var(--text-strong);
    word-break: break-all;
  }

  .log-time {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .log-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .exit-code {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
  }

  .status-tag {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    text-transform: capitalize;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .status-completed {
    background: rgba(20, 195, 112, 0.15);
    color: #2fd684;
  }

  .status-failed {
    background: rgba(229, 57, 69, 0.16);
    color: #f87171;
  }

  .status-rejected {
    background: rgba(161, 161, 170, 0.16);
    color: var(--text-secondary);
  }

  .status-running {
    background: rgba(77, 155, 255, 0.16);
    color: #6ab0ff;
  }

  .log-output {
    margin: 0;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg-sidebar);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-primary);
    max-height: 200px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .log-output.stderr {
    border-color: rgba(229, 57, 69, 0.28);
    color: #f87171;
  }

  .log-no-output {
    font-size: 12px;
    color: var(--text-muted);
    font-style: italic;
  }

  .empty-console {
    padding: 28px 18px;
    text-align: center;
    border-radius: 12px;
    border: 1px dashed var(--border-medium);
    color: var(--text-muted);
    font-size: 13px;
  }

  :global(.spin) {
    animation: comp-spin 0.9s linear infinite;
  }

  @keyframes comp-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
