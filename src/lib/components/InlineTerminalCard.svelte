<script lang="ts">
  import {
    Terminal,
    RotateCw,
    PanelRightOpen,
    Maximize2,
    X,
    CornerDownLeft
  } from 'lucide-svelte';
  import TerminalView from './TerminalView.svelte';
  import { store } from '../stores/app.svelte';
  import { terminalStore, type InlineTerminalEntry } from '../stores/terminal.svelte';

  interface Props {
    entry: InlineTerminalEntry;
  }

  let { entry }: Props = $props();

  const session = $derived(terminalStore.getSession(entry.sessionId));
  const isRunning = $derived(session?.status === 'running');
  const exitCode = $derived(session?.exit_code ?? null);
  const cwdBasename = $derived.by(() => {
    const raw = session?.cwd ?? '';
    if (!raw) return '';
    const parts = raw.split(/[\\/]/).filter(Boolean);
    return parts[parts.length - 1] ?? raw;
  });
  const commandLabel = $derived(
    session?.command ||
      entry.rawCommand
        .split('\n')
        .map((l) => l.trim())
        .find((l) => l && !l.startsWith('#')) ||
      'Terminal'
  );

  const inFullscreen = $derived(
    terminalStore.fullscreen && terminalStore.activeSessionId === entry.sessionId
  );
  const inSidePanel = $derived(
    !inFullscreen &&
      store.contextDrawerOpen &&
      store.contextDrawerTab === 'terminal' &&
      terminalStore.activeSessionId === entry.sessionId
  );
  const dockedExternally = $derived(inSidePanel || inFullscreen);

  function expandToSidePanel() {
    terminalStore.activeSessionId = entry.sessionId;
    terminalStore.fullscreen = false;
    store.showChatWorkspace();
    store.openContextDrawer('terminal');
  }

  function expandFullscreen() {
    store.showChatWorkspace();
    terminalStore.setFullscreen(true, entry.sessionId);
  }

  function showInline() {
    terminalStore.fullscreen = false;
    if (store.contextDrawerOpen && store.contextDrawerTab === 'terminal') {
      store.contextDrawerOpen = false;
    }
  }

  function rerun() {
    void terminalStore.rerunInlineEntry(entry);
  }

  function close() {
    void terminalStore.closeSession(entry.sessionId);
  }
</script>

<section class="inline-term" aria-label={`Terminal session: ${commandLabel}`}>
  <header class="inline-term-hdr">
    <div class="inline-term-title">
      <span
        class="term-dot"
        class:running={isRunning}
        class:failed={!isRunning && exitCode !== null && exitCode !== 0}
        aria-hidden="true"
      ></span>
      <Terminal size={12} aria-hidden="true" />
      <span class="term-cmd" title={commandLabel}>{commandLabel}</span>
      {#if cwdBasename}
        <span class="term-cwd" title={session?.cwd}>{cwdBasename}</span>
      {/if}
      {#if !isRunning}
        <span class="term-exit" class:err={exitCode !== null && exitCode !== 0}>
          {exitCode === 0 ? 'done' : exitCode !== null ? `exit ${exitCode}` : 'exited'}
        </span>
      {/if}
    </div>

    <div class="inline-term-actions">
      <button
        type="button"
        class="inline-term-btn"
        title="Re-run command"
        aria-label="Re-run command in terminal"
        onclick={rerun}
      >
        <RotateCw size={12} aria-hidden="true" />
      </button>
      {#if dockedExternally}
        <button
          type="button"
          class="inline-term-btn label"
          title="Return terminal inline to chat"
          onclick={showInline}
        >
          <CornerDownLeft size={12} aria-hidden="true" />
          <span>Show inline</span>
        </button>
      {:else}
        <button
          type="button"
          class="inline-term-btn label"
          title="Expand terminal in side panel"
          aria-label="Expand terminal in side panel"
          onclick={expandToSidePanel}
        >
          <PanelRightOpen size={12} aria-hidden="true" />
          <span>Side panel</span>
        </button>
        <button
          type="button"
          class="inline-term-btn"
          title="Expand terminal full screen"
          aria-label="Expand terminal full screen"
          onclick={expandFullscreen}
        >
          <Maximize2 size={12} aria-hidden="true" />
        </button>
      {/if}
      <button
        type="button"
        class="inline-term-btn close"
        title="Close terminal session"
        aria-label="Close terminal session"
        onclick={close}
      >
        <X size={12} aria-hidden="true" />
      </button>
    </div>
  </header>

  {#if dockedExternally}
    <div class="inline-term-docked">
      <span>
        {inFullscreen ? 'Expanded full screen' : 'Running in side panel'}
      </span>
      <button type="button" class="docked-link" onclick={showInline}>Show inline</button>
    </div>
  {:else}
    <div class="inline-term-body">
      <TerminalView sessionId={entry.sessionId} compact autofocus />
    </div>
  {/if}
</section>

<style>
  .inline-term {
    margin-top: 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
    background: var(--bg-0);
  }

  .inline-term-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    background: var(--bg-1);
    border-bottom: 1px solid var(--border);
    min-height: 32px;
  }

  .inline-term-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .term-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .term-dot.running {
    background: var(--success, #22c55e);
  }

  .term-dot.failed {
    background: var(--danger, #ef4444);
  }

  .term-cmd {
    font-family: var(--font-mono);
    color: var(--text-primary);
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .term-cwd {
    font-size: 10.5px;
    color: var(--text-muted);
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-2);
    flex-shrink: 0;
  }

  .term-exit {
    font-size: 10.5px;
    font-family: var(--font-mono);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .term-exit.err {
    color: var(--danger, #ef4444);
  }

  .inline-term-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .inline-term-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 6px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    background: transparent;
    border: 1px solid transparent;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .inline-term-btn:hover {
    background: var(--bg-2);
    color: var(--text-primary);
  }

  .inline-term-btn.label {
    border-color: var(--border);
    background: var(--bg-0);
  }

  .inline-term-btn.close:hover {
    color: var(--danger, #ef4444);
  }

  .inline-term-body {
    height: 240px;
    min-height: 140px;
    max-height: 520px;
    resize: vertical;
    overflow: hidden;
  }

  .inline-term-docked {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px;
    font-size: 12px;
    color: var(--text-secondary);
    background: var(--bg-0);
  }

  .docked-link {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--accent);
    background: transparent;
    border: none;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 5px;
  }

  .docked-link:hover {
    background: var(--bg-2);
  }
</style>
