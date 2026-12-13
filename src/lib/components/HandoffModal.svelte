<script lang="ts">
  import { onMount } from 'svelte';
  import { X, ArrowRightLeft, GitBranch, Loader2 } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { GitDiffResponse } from '../types';

  let loading = $state(true);
  let submitting = $state(false);
  let error = $state<string | null>(null);

  let targetAgentId = $state('');
  let targetModel = $state('');
  let title = $state('');
  let summary = $state('');
  let instructions = $state('');
  let includeGitDiff = $state(true);
  let autoSend = $state(true);
  let gitDiff = $state<GitDiffResponse | null>(null);

  const enabledAgents = $derived(
    store.agents.filter((a) => a.enabled)
  );

  onMount(async () => {
    const chat = store.activeChat;
    if (!chat) {
      close();
      return;
    }

    title = `Handoff: ${chat.title}`;
    const otherAgent =
      enabledAgents.find((a) => a.id !== chat.agent_id && a.available) ??
      enabledAgents.find((a) => a.id !== chat.agent_id) ??
      enabledAgents[0];
    targetAgentId = otherAgent?.id || 'claude';
    targetModel = otherAgent?.default_model || '';

    try {
      const preview = await api.previewHandoff(chat.id);
      summary = preview.summary || '';
      gitDiff = preview.git_diff;
      includeGitDiff = Boolean(preview.git_diff?.available && preview.git_diff.files.length > 0);
    } catch (e: any) {
      error = e?.message || 'Failed to generate handoff preview';
    } finally {
      loading = false;
    }
  });

  function handleAgentChange(nextId: string) {
    targetAgentId = nextId;
    const found = enabledAgents.find((a) => a.id === nextId);
    if (found?.default_model) {
      targetModel = found.default_model;
    }
  }

  function close() {
    store.handoffModalOpen = false;
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (submitting || !targetAgentId.trim()) return;
    submitting = true;
    error = null;
    try {
      await store.handoffChat(
        {
          target_agent_id: targetAgentId.trim(),
          target_model: targetModel.trim() || undefined,
          title: title.trim() || undefined,
          summary: summary.trim() || undefined,
          instructions: instructions.trim() || undefined,
          include_git_diff: includeGitDiff
        },
        autoSend
      );
    } catch (err: any) {
      error = err?.message || 'Handoff failed';
    } finally {
      submitting = false;
    }
  }

  function diffLineClass(line: string): string {
    if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git')) {
      return 'diff-hdr';
    }
    if (line.startsWith('@@')) return 'diff-hunk';
    if (line.startsWith('+')) return 'diff-add';
    if (line.startsWith('-')) return 'diff-del';
    return '';
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="modal-backdrop" onclick={close}>
  <div
    class="modal-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="handoff-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="modal-header">
      <div class="hdr-title">
        <ArrowRightLeft size={16} />
        <h2 id="handoff-title">Hand off thread to another agent</h2>
      </div>
      <button type="button" class="close-btn" onclick={close} aria-label="Close handoff dialog">
        <X size={16} />
      </button>
    </header>

    <form class="modal-body" onsubmit={(e) => void submit(e)}>
      {#if loading}
        <div class="loading-box" role="status" aria-live="polite">
          <Loader2 size={16} class="spin" />
          <span>Building handoff summary &amp; git diff…</span>
        </div>
      {:else}
        {#if error}
          <div class="err-banner" role="alert">{error}</div>
        {/if}

        <div class="row-2">
          <div class="field">
            <label for="handoff-target-agent">Target agent</label>
            <select
              id="handoff-target-agent"
              value={targetAgentId}
              onchange={(e) => handleAgentChange((e.currentTarget as HTMLSelectElement).value)}
              required
            >
              {#each enabledAgents as agent (agent.id)}
                <option value={agent.id}>
                  {agent.name} ({agent.id}){agent.available ? '' : ' — unavailable'}
                </option>
              {/each}
              {#if enabledAgents.length === 0}
                <option value="agy">Antigravity CLI (agy)</option>
                <option value="claude">Claude Code (claude)</option>
                <option value="mock">Mock ACP Agent (mock)</option>
              {/if}
            </select>
          </div>

          <div class="field">
            <label for="handoff-target-model">Target model (optional)</label>
            <input
              id="handoff-target-model"
              type="text"
              placeholder="Default model"
              bind:value={targetModel}
            />
          </div>
        </div>

        <div class="field">
          <label for="handoff-thread-title">New thread title</label>
          <input
            id="handoff-thread-title"
            type="text"
            placeholder="Handoff thread title"
            bind:value={title}
          />
        </div>

        <div class="field">
          <label for="handoff-summary">Handoff summary</label>
          <textarea
            id="handoff-summary"
            rows={5}
            bind:value={summary}
            placeholder="Context and progress summary for the receiving agent…"
          ></textarea>
        </div>

        <div class="field">
          <label for="handoff-instructions">Instructions for next agent (optional)</label>
          <textarea
            id="handoff-instructions"
            rows={2}
            bind:value={instructions}
            placeholder="e.g. Review the diff, fix failing tests, or continue implementing step 2…"
          ></textarea>
        </div>

        {#if gitDiff}
          <details class="diff-preview" open={gitDiff.available && gitDiff.files.length > 0}>
            <summary>
              <GitBranch size={13} />
              <span>Git diff preview</span>
              {#if gitDiff.branch}
                <span class="branch-pill">{gitDiff.branch}</span>
              {/if}
              <span class="diff-count">
                {#if gitDiff.available}
                  {gitDiff.files.length} changed {gitDiff.files.length === 1 ? 'file' : 'files'}
                {:else}
                  unavailable
                {/if}
              </span>
            </summary>

            {#if gitDiff.available && gitDiff.files.length > 0}
              <ul class="diff-files">
                {#each gitDiff.files as f (f.path)}
                  <li>
                    <span class="file-status">{f.status}</span>
                    <span class="file-path selectable">{f.path}</span>
                    <span class="file-stat add">+{f.additions}</span>
                    <span class="file-stat del">-{f.deletions}</span>
                  </li>
                {/each}
              </ul>
              {#if gitDiff.raw_diff}
                <pre class="diff-code selectable">{#each gitDiff.raw_diff.split('\n') as line}<span class={diffLineClass(line)}>{line}</span>
{/each}</pre>
              {/if}
            {:else}
              <p class="diff-empty">{gitDiff.error || 'Working tree clean or not a git repository.'}</p>
            {/if}
          </details>
        {/if}

        <div class="checkboxes">
          <label class="check-row" for="handoff-include-diff">
            <input
              id="handoff-include-diff"
              type="checkbox"
              bind:checked={includeGitDiff}
              disabled={!gitDiff?.available}
            />
            <span>Include current git diff in handoff prompt</span>
          </label>

          <label class="check-row" for="handoff-auto-send">
            <input id="handoff-auto-send" type="checkbox" bind:checked={autoSend} />
            <span>Automatically send opening prompt to the new thread</span>
          </label>
        </div>
      {/if}

      <footer class="modal-footer">
        <button type="button" class="btn-secondary" onclick={close} disabled={submitting}>
          Cancel
        </button>
        <button
          type="submit"
          class="btn-primary"
          disabled={loading || submitting || !targetAgentId.trim()}
        >
          <ArrowRightLeft size={13} />
          <span>{submitting ? 'Creating…' : 'Create Handoff Thread'}</span>
        </button>
      </footer>
    </form>
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 420;
    padding: 20px;
  }

  .modal-card {
    width: 100%;
    max-width: 640px;
    max-height: 88vh;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.5);
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .hdr-title {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-strong);
  }

  .hdr-title h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .modal-body {
    padding: 16px 18px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .loading-box {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 20px 0;
    color: var(--text-secondary);
    font-size: 13px;
  }

  .loading-box :global(.spin) {
    animation: spin 1s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .err-banner {
    padding: 8px 10px;
    border-radius: 8px;
    background: rgba(229, 72, 77, 0.14);
    border: 1px solid rgba(229, 72, 77, 0.35);
    color: var(--danger);
    font-size: 12.5px;
  }

  .row-2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field label {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .field input,
  .field textarea,
  .field select {
    width: 100%;
    padding: 7px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    resize: vertical;
  }

  .diff-preview {
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-surface);
    padding: 8px 10px;
  }

  .diff-preview summary {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    cursor: pointer;
  }

  .branch-pill {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .diff-count {
    margin-left: auto;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .diff-files {
    list-style: none;
    margin: 8px 0 6px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11.5px;
    font-family: var(--font-mono);
  }

  .diff-files li {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .file-status {
    width: 18px;
    text-align: center;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 10.5px;
  }

  .file-path {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .file-stat.add {
    color: #22c55e;
  }

  .file-stat.del {
    color: var(--danger);
  }

  .diff-code {
    margin: 6px 0 0;
    padding: 8px;
    border-radius: 8px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.45;
    max-height: 180px;
    overflow: auto;
  }

  .diff-code .diff-add {
    color: #4ade80;
  }

  .diff-code .diff-del {
    color: #f87171;
  }

  .diff-code .diff-hunk {
    color: #818cf8;
  }

  .diff-code .diff-hdr {
    color: var(--text-strong);
    font-weight: 600;
  }

  .diff-empty {
    margin: 8px 0 2px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .checkboxes {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .btn-primary,
  .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 14px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-primary {
    background: var(--accent-color);
    color: #ffffff;
    border: none;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .btn-secondary {
    background: var(--bg-surface);
    color: var(--text-primary);
    border: 1px solid var(--border-medium);
  }

  .btn-secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }
</style>
