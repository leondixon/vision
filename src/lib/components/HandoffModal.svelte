<script lang="ts">
  import { onMount } from 'svelte';
  import { ArrowRightLeft, GitBranch, Loader2 } from 'lucide-svelte';
  import GitDiffView from './GitDiffView.svelte';
  import Modal from './Modal.svelte';
  import { api } from '../api';
  import { extractClaudeArtifactUrl } from '../claudeDesktop';
  import { store } from '../stores/app.svelte';
  import type { GitDiffResponse, ProviderModelOption } from '../types';

  let modalRef = $state<ReturnType<typeof Modal> | null>(null);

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
  let baseline = $state<{ title: string; summary: string; instructions: string; targetModel: string } | null>(null);

  const dirty = $derived(
    baseline !== null &&
      (title !== baseline.title ||
        summary !== baseline.summary ||
        instructions !== baseline.instructions ||
        targetModel !== baseline.targetModel)
  );

  const enabledAgents = $derived(
    store.agents.filter((a) => a.enabled)
  );

  // Suggestions from discovered provider models; the input still accepts custom ids.
  const modelOptions = $derived.by((): ProviderModelOption[] => {
    const id = targetAgentId.toLowerCase();
    const groups = store.providerModels;
    const lists = id.includes('claude')
      ? [groups?.claude_code?.models]
      : id === 'agy' || id.includes('antigravity')
        ? [groups?.antigravity?.models]
        : [groups?.antigravity?.models, groups?.claude_code?.models];
    const agentDefault = enabledAgents.find((a) => a.id === targetAgentId)?.default_model;
    const seen = new Set<string>();
    const out: ProviderModelOption[] = [];
    const push = (m: ProviderModelOption) => {
      if (!m.id || seen.has(m.id)) return;
      seen.add(m.id);
      out.push(m);
    };
    if (agentDefault) push({ id: agentDefault, name: 'Agent default', provider: targetAgentId });
    for (const list of lists) for (const m of list ?? []) push(m);
    return out;
  });

  const shownError = $derived(error ?? store.handoffError);

  onMount(async () => {
    store.handoffError = null;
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
      baseline = { title, summary, instructions, targetModel };
    }
  });

  const isClaudeDesktopTarget = $derived(targetAgentId === 'claude-desktop');

  function handleAgentChange(nextId: string) {
    targetAgentId = nextId;
    if (nextId === 'claude-desktop') {
      targetModel = '';
      if (baseline) baseline = { ...baseline, targetModel: '' };
      return;
    }
    const found = enabledAgents.find((a) => a.id === nextId);
    if (found?.default_model) {
      targetModel = found.default_model;
      if (baseline) baseline = { ...baseline, targetModel };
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
      if (isClaudeDesktopTarget) {
        const chat = store.activeChat;
        const proj = chat?.project_id
          ? store.projects.find((p) => p.id === chat.project_id) ?? null
          : null;
        const parts: string[] = [];
        if (proj) parts.push(`Repository: ${proj.name} (${proj.path})`);
        if (summary.trim()) parts.push(`Context:\n${summary.trim()}`);
        if (instructions.trim()) parts.push(`Instructions:\n${instructions.trim()}`);
        const prompt = parts.join('\n\n').trim() || title.trim() || 'Continue work in Claude Desktop';
        const artifactUrl =
          extractClaudeArtifactUrl(summary) || extractClaudeArtifactUrl(instructions);
        const created = await store.sendToClaudeDesktop({
          title: title.trim() || chat?.title || 'Claude Desktop handoff',
          prompt,
          project_id: chat?.project_id ?? null,
          source_chat_id: chat?.id ?? null,
          artifact_url: artifactUrl
        });
        if (created) close();
        return;
      }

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
      // handoffChat throws after setting store.handoffError; keep the modal open with the reason inline.
      error = err?.message || store.handoffError || 'Handoff failed';
    } finally {
      submitting = false;
    }
  }
</script>

<Modal
  bind:this={modalRef}
  open={store.handoffModalOpen}
  onClose={close}
  title="Hand off thread to another agent"
  maxWidth="640px"
  {dirty}
  {submitting}
>
  <form id="handoff-form" class="handoff-form" onsubmit={(e) => void submit(e)}>
    {#if loading}
      <div class="loading-box" role="status" aria-live="polite">
        <Loader2 size={16} class="spin" aria-hidden="true" />
        <span>Building handoff summary &amp; git diff…</span>
      </div>
    {:else}
      {#if shownError}
        <div class="err-banner" role="alert">{shownError}</div>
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
              <option value="agy">Antigravity ACP (agy)</option>
              <option value="claude">Claude Code (ACP) (claude)</option>
            {/if}
            <option value="claude-desktop">Claude Desktop (Artifacts)</option>
          </select>
        </div>

        {#if !isClaudeDesktopTarget}
          <div class="field">
            <label for="handoff-target-model">Target model (optional)</label>
            <input
              id="handoff-target-model"
              type="text"
              placeholder="Default model"
              list="handoff-model-options"
              autocomplete="off"
              bind:value={targetModel}
            />
            <datalist id="handoff-model-options">
              {#each modelOptions as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </datalist>
          </div>
        {/if}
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
            <GitBranch size={13} aria-hidden="true" />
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
            <div class="diff-view-wrap">
              <GitDiffView
                rawDiff={gitDiff.raw_diff}
                files={gitDiff.files}
                compact
                maxHeight="220px"
              />
            </div>
          {:else}
            <p class="diff-empty">{gitDiff.error || 'Working tree clean or not a git repository.'}</p>
          {/if}
        </details>
      {/if}

      {#if !isClaudeDesktopTarget}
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
    {/if}
  </form>

  {#snippet footer()}
    <button
      type="button"
      class="btn btn-secondary"
      onclick={() => modalRef?.requestClose()}
      disabled={submitting}
    >
      Cancel
    </button>
    <button
      type="submit"
      form="handoff-form"
      class="btn btn-primary"
      disabled={loading || submitting || !targetAgentId.trim()}
    >
      <ArrowRightLeft size={13} aria-hidden="true" />
      <span>{submitting ? 'Creating…' : 'Create Handoff Thread'}</span>
    </button>
  {/snippet}
</Modal>

<style>
  .handoff-form {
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
    border-radius: var(--radius-md);
    background: var(--danger-soft);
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
    border: none;
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    resize: vertical;
  }

  .diff-preview {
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
    color: var(--accent-text);
  }

  .diff-count {
    margin-left: auto;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .diff-view-wrap {
    margin-top: 8px;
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
</style>
