<script lang="ts">
  import { Archive, ArchiveRestore, Check, ExternalLink, Link2, Trash2, X } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import type { ClaudeDesktopHandoff } from '../../types';

  interface Props {
    showArchived?: boolean;
  }

  let { showArchived = false }: Props = $props();

  let editingId = $state<string | null>(null);
  let urlDraft = $state('');
  let savingId = $state<string | null>(null);

  const items = $derived(
    store.claudeDesktopHandoffs.filter((h) => Boolean(h.archived) === showArchived)
  );

  function projectNameFor(projectId: string | null): string | null {
    if (!projectId) return null;
    return store.projects.find((p) => p.id === projectId)?.name ?? null;
  }

  function startLinkEdit(handoff: ClaudeDesktopHandoff) {
    editingId = handoff.id;
    urlDraft = handoff.claude_chat_url || handoff.artifact_url || '';
  }

  function cancelLinkEdit() {
    editingId = null;
    urlDraft = '';
  }

  async function saveLinkEdit(handoff: ClaudeDesktopHandoff) {
    if (savingId) return;
    savingId = handoff.id;
    try {
      const cleaned = urlDraft.trim() || null;
      await store.updateClaudeDesktopHandoff(handoff.id, { claude_chat_url: cleaned });
      editingId = null;
      urlDraft = '';
    } finally {
      savingId = null;
    }
  }

  function handleUrlKeydown(e: KeyboardEvent, handoff: ClaudeDesktopHandoff) {
    if (e.key === 'Enter') {
      e.preventDefault();
      void saveLinkEdit(handoff);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      cancelLinkEdit();
    }
  }

  function rowTooltip(handoff: ClaudeDesktopHandoff): string {
    if (handoff.claude_chat_url) {
      return `Open linked chat in Claude Desktop (${handoff.claude_chat_url})`;
    }
    if (handoff.artifact_url) {
      return `Open artifact in Claude Desktop (${handoff.artifact_url})`;
    }
    return 'Open in Claude Desktop with pre-filled prompt';
  }
</script>

{#if items.length > 0}
  <section class="cd-section" aria-labelledby="sb-group-claude-desktop">
    <div class="cd-hdr">
      <h2 class="cd-label" id="sb-group-claude-desktop">
        {showArchived ? 'Archived Claude Desktop' : 'Claude Desktop'}
        <span class="cd-count">{items.length}</span>
      </h2>
    </div>

    <ul class="cd-list" role="list">
      {#each items as handoff (handoff.id)}
        {@const projName = projectNameFor(handoff.project_id)}
        {@const isLinked = Boolean(handoff.claude_chat_url)}
        <li class="cd-item">
          <div class="cd-row">
            <button
              type="button"
              class="cd-main-btn"
              title={rowTooltip(handoff)}
              aria-label={`Open ${handoff.title} in Claude Desktop`}
              onclick={() => store.openClaudeDesktopHandoff(handoff)}
            >
              <ExternalLink size={13} class="cd-icon" aria-hidden="true" />
              <span class="cd-text">
                <span class="cd-title-line">
                  {#if handoff.ticket_code}
                    <span class="cd-ticket">{handoff.ticket_code}</span>
                  {/if}
                  <span class="cd-title">{handoff.title}</span>
                </span>
                <span class="cd-meta">
                  {#if projName}
                    <span class="cd-proj">{projName}</span>
                  {/if}
                  <span class="cd-status" class:linked={isLinked}>
                    {isLinked ? 'Linked chat' : 'Handoff'}
                  </span>
                </span>
              </span>
            </button>

            <div class="cd-actions">
              <button
                type="button"
                class="cd-act-btn"
                title={isLinked ? 'Edit linked Claude chat URL' : 'Link Claude chat URL'}
                aria-label={isLinked ? 'Edit linked Claude chat URL' : 'Link Claude chat URL'}
                onclick={() =>
                  editingId === handoff.id ? cancelLinkEdit() : startLinkEdit(handoff)
                }
              >
                <Link2 size={12} aria-hidden="true" />
              </button>
              <button
                type="button"
                class="cd-act-btn"
                title={showArchived ? 'Restore handoff' : 'Archive handoff'}
                aria-label={showArchived ? 'Restore handoff' : 'Archive handoff'}
                onclick={() =>
                  void store.updateClaudeDesktopHandoff(handoff.id, {
                    archived: !handoff.archived
                  })
                }
              >
                {#if showArchived}
                  <ArchiveRestore size={12} aria-hidden="true" />
                {:else}
                  <Archive size={12} aria-hidden="true" />
                {/if}
              </button>
              {#if showArchived}
                <button
                  type="button"
                  class="cd-act-btn danger"
                  title="Delete handoff"
                  aria-label="Delete handoff"
                  onclick={() => void store.deleteClaudeDesktopHandoff(handoff.id)}
                >
                  <Trash2 size={12} aria-hidden="true" />
                </button>
              {/if}
            </div>
          </div>

          {#if editingId === handoff.id}
            <div class="cd-link-editor">
              <input
                type="url"
                class="cd-link-input"
                placeholder="Paste claude.ai/chat/... URL"
                aria-label="Claude Desktop chat URL"
                bind:value={urlDraft}
                onkeydown={(e) => handleUrlKeydown(e, handoff)}
              />
              <button
                type="button"
                class="cd-link-save"
                title="Save chat URL"
                aria-label="Save chat URL"
                disabled={savingId === handoff.id}
                onclick={() => void saveLinkEdit(handoff)}
              >
                <Check size={12} aria-hidden="true" />
              </button>
              <button
                type="button"
                class="cd-link-cancel"
                title="Cancel"
                aria-label="Cancel"
                onclick={cancelLinkEdit}
              >
                <X size={12} aria-hidden="true" />
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .cd-section {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin-bottom: 6px;
  }

  .cd-hdr {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px 2px;
  }

  .cd-label {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .cd-count {
    margin-left: 2px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
  }

  .cd-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cd-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .cd-row {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: 7px;
    padding-right: 4px;
    transition: background-color 120ms ease;
  }

  .cd-row:hover,
  .cd-row:focus-within {
    background: var(--bg-hover);
  }

  .cd-main-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 6px 6px 8px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    border-radius: 7px;
  }

  .cd-main-btn :global(.cd-icon) {
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--accent-text);
  }

  .cd-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cd-title-line {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .cd-ticket {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-text);
  }

  .cd-title {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cd-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-muted);
    min-width: 0;
  }

  .cd-proj {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cd-status {
    flex-shrink: 0;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .cd-status.linked {
    color: var(--accent-text);
  }

  .cd-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .cd-row:hover .cd-actions,
  .cd-row:focus-within .cd-actions {
    opacity: 1;
  }

  .cd-act-btn {
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
  }

  .cd-act-btn:hover {
    background: var(--bg-active);
    color: var(--text-primary);
  }

  .cd-act-btn.danger:hover {
    color: var(--danger);
  }

  .cd-link-editor {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px 4px 8px;
  }

  .cd-link-input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 7px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11.5px;
  }

  .cd-link-save,
  .cd-link-cancel {
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    cursor: pointer;
    padding: 0;
  }

  .cd-link-save:hover {
    color: var(--accent-text);
    border-color: var(--accent);
  }
</style>
