<script lang="ts">
  import {
    Folder,
    FileCode2,
    FileText,
    Copy,
    RefreshCw,
    Plus,
    Play,
    Save,
    Trash2,
    Terminal,
    ChevronDown,
    ChevronRight,
    CheckCircle2,
    AlertTriangle,
    Loader2,
    X
  } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Bot, BotCodeExecResponse, BotCodeFileEntry } from '../types';

  interface Props {
    bot: Bot;
  }

  let { bot }: Props = $props();

  let codeDir = $state('');
  let files = $state<BotCodeFileEntry[]>([]);
  let loadingTree = $state(false);
  let treeError = $state<string | null>(null);

  let selectedPath = $state<string | null>(null);
  let editorContent = $state('');
  let savedContent = $state('');
  let loadingFile = $state(false);
  let fileTruncated = $state(false);
  let saving = $state(false);

  let newScriptOpen = $state(false);
  let newScriptPath = $state('scripts/run.py');
  let creatingScript = $state(false);

  let confirmDelete = $state(false);
  let deleting = $state(false);

  let running = $state(false);
  let execResult = $state<BotCodeExecResponse | null>(null);
  let consoleOpen = $state(true);

  const isDirty = $derived(selectedPath !== null && editorContent !== savedContent);
  const canRunSelected = $derived(
    Boolean(selectedPath && /\.(py|ts|js|mjs|sh)$/i.test(selectedPath))
  );
  const displayCodeDir = $derived(shortenPath(codeDir || bot.code_dir || '~/.clankers/bots/'));

  $effect(() => {
    const id = bot.id;
    selectedPath = null;
    editorContent = '';
    savedContent = '';
    execResult = null;
    confirmDelete = false;
    newScriptOpen = false;
    void loadTree(id, true);
  });

  function shortenPath(p: string): string {
    return (p || '').replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
  }

  function formatBytes(n: number): string {
    if (!Number.isFinite(n) || n <= 0) return '0 B';
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  }

  function entryDepth(relPath: string): number {
    return Math.max(0, relPath.split('/').length - 1);
  }

  function starterTemplate(relPath: string): string {
    const lower = relPath.toLowerCase();
    if (lower.endsWith('.py')) {
      return `#!/usr/bin/env python3\n"""Reusable script for ${bot.name}."""\n\nimport json\nimport os\n\ndef main() -> None:\n    print(json.dumps({"bot": ${JSON.stringify(bot.name)}, "cwd": os.getcwd()}))\n\nif __name__ == "__main__":\n    main()\n`;
    }
    if (lower.endsWith('.ts') || lower.endsWith('.js') || lower.endsWith('.mjs')) {
      return `// Reusable script for ${bot.name}\nconsole.log(JSON.stringify({ bot: ${JSON.stringify(bot.name)}, cwd: process.cwd() }));\n`;
    }
    if (lower.endsWith('.sh')) {
      return `#!/usr/bin/env bash\nset -euo pipefail\n\necho "Running ${relPath} for ${bot.name} in $(pwd)"\n`;
    }
    return `# ${relPath}\n`;
  }

  async function loadTree(botId = bot.id, autoSelectFirst = false) {
    loadingTree = true;
    treeError = null;
    try {
      const res = await api.getBotCode(botId);
      codeDir = res.code_dir || '';
      files = res.files ?? [];
      if (autoSelectFirst && !selectedPath) {
        const preferred =
          files.find((f) => !f.is_dir && f.rel_path === 'BOT.md') ??
          files.find((f) => !f.is_dir);
        if (preferred) {
          void openFile(preferred.rel_path);
        }
      }
    } catch (e: any) {
      treeError = e?.message || 'Unable to load bot code workspace';
    } finally {
      loadingTree = false;
    }
  }

  async function openFile(relPath: string) {
    if (loadingFile) return;
    loadingFile = true;
    confirmDelete = false;
    execResult = null;
    try {
      const res = await api.readBotCodeFile(bot.id, relPath);
      selectedPath = res.rel_path;
      editorContent = res.content;
      savedContent = res.content;
      fileTruncated = Boolean(res.truncated);
    } catch (e: any) {
      store.showToast(e?.message || `Failed to read ${relPath}`);
    } finally {
      loadingFile = false;
    }
  }

  async function handleSave() {
    if (!selectedPath || saving || !isDirty) return;
    saving = true;
    try {
      await api.writeBotCodeFile(bot.id, selectedPath, editorContent);
      savedContent = editorContent;
      store.showToast(`Saved ${selectedPath}`);
      void loadTree(bot.id, false);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save file');
    } finally {
      saving = false;
    }
  }

  async function handleCreateScript() {
    const clean = newScriptPath.trim().replace(/^\/+/, '');
    if (!clean || creatingScript) return;
    creatingScript = true;
    try {
      const boilerplate = starterTemplate(clean);
      await api.writeBotCodeFile(bot.id, clean, boilerplate);
      newScriptOpen = false;
      await loadTree(bot.id, false);
      await openFile(clean);
      store.showToast(`Created ${clean}`);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create script');
    } finally {
      creatingScript = false;
    }
  }

  async function handleDelete() {
    if (!selectedPath || deleting) return;
    const target = selectedPath;
    deleting = true;
    try {
      await api.deleteBotCodeFile(bot.id, target);
      selectedPath = null;
      editorContent = '';
      savedContent = '';
      confirmDelete = false;
      execResult = null;
      store.showToast(`Deleted ${target}`);
      await loadTree(bot.id, true);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete file');
    } finally {
      deleting = false;
    }
  }

  async function handleRunScript() {
    if (!selectedPath || !canRunSelected || running) return;
    if (isDirty) {
      await handleSave();
    }
    running = true;
    consoleOpen = true;
    try {
      execResult = await api.execBotCode(bot.id, { path: selectedPath });
    } catch (e: any) {
      execResult = {
        ok: false,
        exit_code: 1,
        stdout: '',
        stderr: e?.message || 'Execution failed',
        duration_ms: 0
      };
    } finally {
      running = false;
    }
  }

  function handleEditorKeydown(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
      e.preventDefault();
      void handleSave();
      return;
    }
    if (e.key === 'Tab') {
      e.preventDefault();
      const target = e.currentTarget as HTMLTextAreaElement;
      const start = target.selectionStart;
      const end = target.selectionEnd;
      editorContent = editorContent.slice(0, start) + '  ' + editorContent.slice(end);
      requestAnimationFrame(() => {
        target.selectionStart = target.selectionEnd = start + 2;
      });
    }
  }
</script>

<div class="code-panel">
  <!-- Header Bar -->
  <div class="cp-hdr">
    <div class="cp-path-group">
      <Folder size={13.5} class="cp-folder-ico" />
      <code class="cp-path-code" title={codeDir || bot.code_dir || ''}>{displayCodeDir}</code>
      <button
        type="button"
        class="cp-btn sm"
        aria-label="Copy bot code path"
        onclick={() => store.copyText(codeDir || bot.code_dir || '', 'Bot code path copied')}
      >
        <Copy size={11} />
        <span>Copy path</span>
      </button>
    </div>

    <div class="cp-hdr-actions">
      <button
        type="button"
        class="cp-btn"
        disabled={loadingTree}
        aria-label="Refresh files"
        onclick={() => loadTree(bot.id, false)}
      >
        <RefreshCw size={12} class={loadingTree ? 'spin' : ''} />
        <span>Refresh</span>
      </button>
      <button
        type="button"
        class="cp-btn primary"
        onclick={() => {
          newScriptOpen = !newScriptOpen;
          newScriptPath = 'scripts/run.py';
        }}
      >
        <Plus size={12.5} />
        <span>New Script</span>
      </button>
    </div>
  </div>

  <!-- Inline New Script Creator -->
  {#if newScriptOpen}
    <div class="new-script-bar" role="region" aria-label="Create new bot script">
      <div class="ns-top">
        <label for="new-script-path" class="ns-lbl">New file path (relative to workspace)</label>
        <div class="ns-presets">
          <button type="button" class="ns-preset" onclick={() => (newScriptPath = 'scripts/run.py')}>
            scripts/run.py
          </button>
          <button type="button" class="ns-preset" onclick={() => (newScriptPath = 'scripts/run.ts')}>
            scripts/run.ts
          </button>
          <button type="button" class="ns-preset" onclick={() => (newScriptPath = 'scripts/run.sh')}>
            scripts/run.sh
          </button>
        </div>
      </div>
      <div class="ns-input-row">
        <input
          id="new-script-path"
          type="text"
          class="ns-input"
          placeholder="scripts/my_task.py"
          bind:value={newScriptPath}
          onkeydown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              void handleCreateScript();
            }
            if (e.key === 'Escape') newScriptOpen = false;
          }}
        />
        <button
          type="button"
          class="cp-btn primary"
          disabled={creatingScript || !newScriptPath.trim()}
          onclick={handleCreateScript}
        >
          {creatingScript ? 'Creating…' : 'Create'}
        </button>
        <button
          type="button"
          class="cp-btn"
          aria-label="Cancel new script"
          onclick={() => (newScriptOpen = false)}
        >
          <X size={12} />
        </button>
      </div>
    </div>
  {/if}

  {#if treeError}
    <div class="cp-error" role="alert">{treeError}</div>
  {/if}

  <!-- Two-column File Tree + Editor -->
  <div class="cp-workspace">
    <aside class="cp-tree" aria-label="Bot code files">
      {#if loadingTree && files.length === 0}
        <div class="tree-empty">Loading workspace…</div>
      {:else if files.length === 0}
        <div class="tree-empty">No files yet. Click <strong>New Script</strong> to add one.</div>
      {:else}
        {#each files as entry (entry.rel_path)}
          {@const depth = entryDepth(entry.rel_path)}
          {#if entry.is_dir}
            <div class="tree-dir" style:padding-left={`${8 + depth * 12}px`}>
              <Folder size={12} class="tree-ico dir" />
              <span class="tree-name">{entry.name}/</span>
            </div>
          {:else}
            <button
              type="button"
              class="tree-file"
              class:active={selectedPath === entry.rel_path}
              aria-current={selectedPath === entry.rel_path ? 'true' : undefined}
              style:padding-left={`${8 + depth * 12}px`}
              onclick={() => openFile(entry.rel_path)}
            >
              {#if /\.(py|ts|js|mjs|sh|json)$/i.test(entry.name)}
                <FileCode2 size={12} class="tree-ico code" />
              {:else}
                <FileText size={12} class="tree-ico" />
              {/if}
              <span class="tree-name">{entry.name}</span>
              <span class="tree-size">{formatBytes(entry.size)}</span>
            </button>
          {/if}
        {/each}
      {/if}
    </aside>

    <div class="cp-editor-col">
      {#if !selectedPath}
        <div class="editor-empty">
          <FileCode2 size={22} />
          <p>Select a file from the left or create a reusable script for <strong>{bot.name}</strong>.</p>
        </div>
      {:else}
        <div class="editor-hdr">
          <div class="editor-path-wrap">
            <code class="editor-path">{selectedPath}</code>
            {#if isDirty}
              <span class="dirty-pill">Unsaved</span>
            {/if}
            {#if fileTruncated}
              <span class="trunc-pill">Truncated (256KB max)</span>
            {/if}
          </div>

          <div class="editor-actions">
            {#if canRunSelected}
              <button
                type="button"
                class="cp-btn sm run-btn"
                disabled={running}
                onclick={handleRunScript}
                title="Execute script inside bot workspace"
              >
                {#if running}
                  <Loader2 size={11} class="spin" />
                {:else}
                  <Play size={11} />
                {/if}
                <span>{running ? 'Running…' : 'Run'}</span>
              </button>
            {/if}

            <button
              type="button"
              class="cp-btn sm primary"
              disabled={!isDirty || saving}
              onclick={handleSave}
              title="Save file (⌘S)"
            >
              <Save size={11} />
              <span>{saving ? 'Saving…' : 'Save'}</span>
            </button>

            {#if confirmDelete}
              <button
                type="button"
                class="cp-btn sm danger"
                disabled={deleting}
                onclick={handleDelete}
              >
                {deleting ? 'Deleting…' : 'Confirm delete'}
              </button>
              <button
                type="button"
                class="cp-btn sm"
                disabled={deleting}
                onclick={() => (confirmDelete = false)}
              >
                Cancel
              </button>
            {:else}
              <button
                type="button"
                class="cp-btn sm danger-ghost"
                aria-label={`Delete ${selectedPath}`}
                title="Delete file"
                onclick={() => (confirmDelete = true)}
              >
                <Trash2 size={11.5} />
              </button>
            {/if}
          </div>
        </div>

        {#if loadingFile}
          <div class="editor-empty">Loading {selectedPath}…</div>
        {:else}
          <label for="bot-code-editor" class="sr-only">Editing {selectedPath}</label>
          <textarea
            id="bot-code-editor"
            class="code-textarea selectable"
            spellcheck="false"
            bind:value={editorContent}
            onkeydown={handleEditorKeydown}
          ></textarea>
        {/if}

        <!-- Output Console -->
        {#if execResult}
          <div class="console-box">
            <button
              type="button"
              class="console-hdr"
              aria-expanded={consoleOpen}
              onclick={() => (consoleOpen = !consoleOpen)}
            >
              <span class="console-hdr-left">
                {#if consoleOpen}
                  <ChevronDown size={12} />
                {:else}
                  <ChevronRight size={12} />
                {/if}
                <Terminal size={12} />
                <span>Output</span>
                <span class="exit-pill" class:ok={execResult.ok} class:err={!execResult.ok}>
                  {#if execResult.ok}
                    <CheckCircle2 size={10.5} />
                  {:else}
                    <AlertTriangle size={10.5} />
                  {/if}
                  <span>exit {execResult.exit_code}</span>
                </span>
              </span>
              <span class="console-dur">{execResult.duration_ms}ms</span>
            </button>

            {#if consoleOpen}
              <div class="console-body selectable">
                {#if execResult.stdout}
                  <pre class="console-out">{execResult.stdout}</pre>
                {/if}
                {#if execResult.stderr}
                  <pre class="console-err">{execResult.stderr}</pre>
                {/if}
                {#if !execResult.stdout && !execResult.stderr}
                  <div class="console-empty">(No output)</div>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .code-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .cp-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .cp-path-group {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .cp-path-group :global(.cp-folder-ico) {
    color: var(--accent-color, #5e6ad2);
    flex-shrink: 0;
  }

  .cp-path-code {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11.5px;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 5px;
    padding: 3px 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cp-hdr-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .cp-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 27px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
  }

  .cp-btn.sm {
    height: 24px;
    padding: 0 7px;
    font-size: 11px;
  }

  .cp-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .cp-btn.primary {
    background: var(--accent-color, #5e6ad2);
    border-color: transparent;
    color: #ffffff;
  }

  .cp-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .cp-btn.run-btn {
    background: rgba(16, 185, 129, 0.14);
    border-color: rgba(16, 185, 129, 0.34);
    color: #34d399;
  }

  :global(:root[data-theme='light']) .cp-btn.run-btn {
    color: #047857;
  }

  .cp-btn.danger {
    background: rgba(239, 68, 68, 0.16);
    border-color: rgba(239, 68, 68, 0.4);
    color: #f87171;
  }

  .cp-btn.danger-ghost:hover:not(:disabled) {
    color: #f87171;
    border-color: rgba(239, 68, 68, 0.35);
  }

  .cp-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .new-script-bar {
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .ns-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ns-lbl {
    font-size: 11px;
    font-weight: 550;
    color: var(--text-secondary);
  }

  .ns-presets {
    display: inline-flex;
    gap: 4px;
  }

  .ns-preset {
    height: 20px;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-secondary);
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    cursor: pointer;
  }

  .ns-preset:hover {
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .ns-input-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .ns-input {
    flex: 1;
    min-width: 0;
    height: 27px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 12px;
  }

  .ns-input:focus {
    outline: none;
    border-color: var(--accent-color, #5e6ad2);
  }

  .cp-error {
    padding: 8px 10px;
    border-radius: 6px;
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.3);
    color: #f87171;
    font-size: 12px;
  }

  .cp-workspace {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    min-height: 360px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .cp-tree {
    border-right: 1px solid var(--border-subtle);
    padding: 6px 4px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    overflow-y: auto;
    max-height: 460px;
  }

  .tree-empty {
    padding: 12px 10px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .tree-dir {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding-right: 8px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .tree-file {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding-right: 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }

  .tree-file:hover {
    background: var(--bg-surface-hover);
  }

  .tree-file.active {
    background: rgba(94, 106, 210, 0.16);
    color: var(--text-strong);
  }

  .tree-file :global(.tree-ico),
  .tree-dir :global(.tree-ico) {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .tree-file :global(.tree-ico.code) {
    color: #a5aeff;
  }

  .tree-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tree-size {
    font-size: 10px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .cp-editor-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: var(--bg-chat);
  }

  .editor-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px;
    color: var(--text-muted);
    font-size: 12.5px;
    text-align: center;
  }

  .editor-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    flex-wrap: wrap;
  }

  .editor-path-wrap {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .editor-path {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dirty-pill {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
  }

  .trunc-pill {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-chat);
    color: var(--text-muted);
  }

  .editor-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .code-textarea {
    flex: 1;
    width: 100%;
    min-height: 250px;
    padding: 11px 12px;
    border: none;
    outline: none;
    resize: vertical;
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 12px;
    line-height: 1.55;
    tab-size: 2;
  }

  .console-box {
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .console-hdr {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 550;
    cursor: pointer;
  }

  .console-hdr:hover {
    background: var(--bg-surface-hover);
  }

  .console-hdr-left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .exit-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 4px;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    font-weight: 600;
  }

  .exit-pill.ok {
    background: rgba(34, 197, 94, 0.14);
    color: #4ade80;
  }

  .exit-pill.err {
    background: rgba(239, 68, 68, 0.14);
    color: #f87171;
  }

  .console-dur {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .console-body {
    border-top: 1px solid var(--border-subtle);
    padding: 8px 10px;
    background: var(--bg-chat);
    max-height: 180px;
    overflow-y: auto;
  }

  .console-out,
  .console-err {
    margin: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11.5px;
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .console-out {
    color: var(--text-primary);
  }

  .console-err {
    color: #f87171;
    margin-top: 4px;
  }

  .console-empty {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  @media (max-width: 680px) {
    .cp-workspace {
      grid-template-columns: 1fr;
    }

    .cp-tree {
      border-right: none;
      border-bottom: 1px solid var(--border-subtle);
      max-height: 160px;
    }
  }
</style>
