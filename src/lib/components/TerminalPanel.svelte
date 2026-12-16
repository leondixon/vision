<script lang="ts">
  import {
    Terminal,
    Plus,
    X,
    Maximize2,
    Minimize2,
    CornerDownLeft
  } from 'lucide-svelte';
  import TerminalView from './TerminalView.svelte';
  import { store } from '../stores/app.svelte';
  import { terminalStore } from '../stores/terminal.svelte';

  interface Props {
    fullscreen?: boolean;
  }

  let { fullscreen = false }: Props = $props();

  const chatSessions = $derived(terminalStore.sessionsForChat(store.activeChatId));
  const activeSession = $derived.by(() => {
    const picked = terminalStore.getSession(terminalStore.activeSessionId);
    if (picked) return picked;
    return chatSessions[0] ?? null;
  });

  $effect(() => {
    if (!terminalStore.activeSessionId && chatSessions.length > 0) {
      terminalStore.activeSessionId = chatSessions[0].id;
    }
  });

  const canDockInline = $derived(
    Boolean(activeSession && terminalStore.hasInlineAnchor(activeSession.id))
  );

  function sessionLabel(cmd: string | null, index: number): string {
    if (!cmd) return `Shell ${index + 1}`;
    return cmd.length > 26 ? `${cmd.slice(0, 25)}…` : cmd;
  }

  function cwdBasename(cwd: string): string {
    const parts = cwd.split(/[\\/]/).filter(Boolean);
    return parts[parts.length - 1] ?? cwd;
  }

  async function spawnNewTerminal() {
    const created = await terminalStore.createSession({
      chatId: store.activeChatId,
      selectInPanel: true
    });
    if (created) {
      terminalStore.activeSessionId = created.id;
    }
  }

  function toggleFullscreen() {
    if (fullscreen) {
      terminalStore.fullscreen = false;
      store.openContextDrawer('terminal');
    } else if (activeSession) {
      terminalStore.setFullscreen(true, activeSession.id);
    }
  }

  function dockInline() {
    terminalStore.fullscreen = false;
    if (store.contextDrawerOpen && store.contextDrawerTab === 'terminal') {
      store.contextDrawerOpen = false;
    }
  }
</script>

<div class="term-panel" class:fullscreen>
  <div class="term-panel-bar">
    <div class="term-tabs" role="tablist" aria-label="Terminal sessions">
      {#each chatSessions as sess, idx (sess.id)}
        {@const selected = activeSession?.id === sess.id}
        <div class="term-tab-wrap" class:active={selected}>
          <button
            type="button"
            role="tab"
            class="term-tab"
            aria-selected={selected}
            title={sess.command ? `${sess.command} (${sess.cwd})` : sess.cwd}
            onclick={() => (terminalStore.activeSessionId = sess.id)}
          >
            <span
              class="term-tab-dot"
              class:running={sess.status === 'running'}
              class:failed={sess.status !== 'running' && sess.exit_code !== null && sess.exit_code !== 0}
              aria-hidden="true"
            ></span>
            <span class="term-tab-label">{sessionLabel(sess.command, idx)}</span>
          </button>
          <button
            type="button"
            class="term-tab-close"
            aria-label={`Close terminal ${sessionLabel(sess.command, idx)}`}
            title="Close terminal"
            onclick={() => void terminalStore.closeSession(sess.id)}
          >
            <X size={11} aria-hidden="true" />
          </button>
        </div>
      {/each}

      <button
        type="button"
        class="term-new-btn"
        aria-label="New terminal session"
        title="New terminal"
        disabled={terminalStore.loading}
        onclick={() => void spawnNewTerminal()}
      >
        <Plus size={13} aria-hidden="true" />
      </button>
    </div>

    <div class="term-panel-actions">
      {#if activeSession}
        <span class="term-panel-cwd" title={activeSession.cwd}>
          {cwdBasename(activeSession.cwd)}
        </span>
      {/if}
      {#if canDockInline}
        <button
          type="button"
          class="term-act-btn"
          title="Return terminal inline to chat"
          aria-label="Return terminal inline to chat"
          onclick={dockInline}
        >
          <CornerDownLeft size={13} aria-hidden="true" />
          <span>Inline</span>
        </button>
      {/if}
      {#if activeSession}
        <button
          type="button"
          class="term-act-btn"
          title={fullscreen ? 'Return to side panel' : 'Expand terminal full screen'}
          aria-label={fullscreen ? 'Return to side panel' : 'Expand terminal full screen'}
          onclick={toggleFullscreen}
        >
          {#if fullscreen}
            <Minimize2 size={13} aria-hidden="true" />
            <span>Side panel</span>
          {:else}
            <Maximize2 size={13} aria-hidden="true" />
            <span>Full screen</span>
          {/if}
        </button>
      {/if}
    </div>
  </div>

  {#if activeSession}
    <div class="term-panel-viewport">
      <TerminalView sessionId={activeSession.id} autofocus />
    </div>
  {:else}
    <div class="term-empty">
      <div class="term-empty-icon" aria-hidden="true">
        <Terminal size={22} />
      </div>
      <p class="term-empty-title">No terminal sessions open</p>
      <p class="term-empty-sub">
        Run a command from chat or open an interactive shell in this workspace.
      </p>
      <button
        type="button"
        class="term-empty-cta"
        disabled={terminalStore.loading}
        onclick={() => void spawnNewTerminal()}
      >
        <Plus size={14} aria-hidden="true" />
        <span>New terminal</span>
      </button>
    </div>
  {/if}
</div>

<style>
  .term-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-chat);
  }

  .term-panel-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    flex-shrink: 0;
  }

  .term-tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-track);
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .term-tabs::-webkit-scrollbar {
    display: none;
  }

  .term-tab-wrap {
    display: inline-flex;
    align-items: center;
    border-radius: 6px;
    border: none;
    background: transparent;
    max-width: 170px;
    flex-shrink: 0;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      box-shadow var(--dur-fast) var(--ease-out);
  }

  .term-tab-wrap.active {
    background: var(--bg-track-active);
    box-shadow: var(--shadow-track-active);
  }

  .term-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 6px 3px 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
    min-width: 0;
  }

  .term-tab-wrap.active .term-tab {
    color: var(--text-strong);
    font-weight: 500;
  }

  .term-tab-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .term-tab-dot.running {
    background: var(--success, #22c55e);
  }

  .term-tab-dot.failed {
    background: var(--danger, #ef4444);
  }

  .term-tab-label {
    font-family: var(--font-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .term-tab-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    margin-right: 3px;
    border-radius: 4px;
    color: var(--text-muted);
    background: transparent;
    border: none;
    cursor: pointer;
    flex-shrink: 0;
  }

  .term-tab-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .term-new-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
    flex-shrink: 0;
  }

  .term-new-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .term-panel-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .term-panel-cwd {
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-muted);
    max-width: 120px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .term-act-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    cursor: pointer;
    transition: background-color 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .term-act-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .term-panel-viewport {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .term-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px;
    text-align: center;
  }

  .term-empty-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .term-empty-title {
    margin: 4px 0 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .term-empty-sub {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    max-width: 260px;
  }

  .term-empty-cta {
    margin-top: 8px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: var(--accent-color);
    color: var(--text-on-accent);
    border: none;
    cursor: pointer;
  }

  .term-empty-cta:hover {
    background: var(--accent-hover);
  }
</style>
