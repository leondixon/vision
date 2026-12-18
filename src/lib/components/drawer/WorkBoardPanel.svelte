<script lang="ts">
  import { onMount } from 'svelte';
  import {
    AlertTriangle,
    ArrowUpRight,
    CheckCircle2,
    ChevronDown,
    ChevronRight,
    CircleDot,
    Eye,
    GitBranch,
    Layers,
    MessageSquareText,
    Plus,
    RefreshCw,
    Send,
    Ticket,
    Trash2
  } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { workStore } from '../../stores/work.svelte';
  import type { WorkItem, WorkStatus } from '../../types';
  import { Badge, Button, EmptyState, IconButton } from '../ui';

  let scope = $state<'project' | 'all'>('all');
  let showAddForm = $state(false);
  let newTitle = $state('');
  let newSummary = $state('');
  let newLinearKeys = $state('');
  let savingNew = $state(false);

  let expandedNotesId = $state<string | null>(null);
  let noteDrafts = $state<Record<string, string>>({});
  let sendingNoteId = $state<string | null>(null);
  let showDone = $state(false);

  const activeProjectId = $derived(store.activeChat?.project_id ?? null);
  const activeProjectName = $derived(
    activeProjectId ? (store.projects.find((p) => p.id === activeProjectId)?.name ?? null) : null
  );

  onMount(() => {
    void workStore.refresh();
  });

  const filteredItems = $derived.by(() => {
    if (scope === 'project' && activeProjectId) {
      return workStore.items.filter((item) => item.project_id === activeProjectId);
    }
    return workStore.items;
  });

  const inFlightItems = $derived(filteredItems.filter((w) => w.status === 'in_flight'));
  const attentionItems = $derived(
    filteredItems.filter((w) => w.status === 'blocked' || w.status === 'review')
  );
  const doneItems = $derived(filteredItems.filter((w) => w.status === 'done'));

  const filteredActivity = $derived.by(() => {
    if (scope === 'project' && activeProjectId) {
      const visibleIds = new Set(filteredItems.map((i) => i.id));
      return workStore.recentNotes.filter((n) => visibleIds.has(n.work_item_id)).slice(0, 8);
    }
    return workStore.recentNotes.slice(0, 8);
  });

  function projectNameFor(projectId: string | null): string | null {
    if (!projectId) return null;
    return store.projects.find((p) => p.id === projectId)?.name ?? null;
  }

  function formatRelativeTime(iso: string): string {
    const ts = Date.parse(iso);
    if (!Number.isFinite(ts)) return '';
    const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
    if (diffSec < 60) return 'just now';
    if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
    if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
    return `${Math.floor(diffSec / 86400)}d ago`;
  }

  async function submitNewWork(e: SubmitEvent) {
    e.preventDefault();
    const title = newTitle.trim();
    if (!title || savingNew) return;
    savingNew = true;
    try {
      const keys = newLinearKeys
        .split(/[\s,]+/)
        .map((k) => k.trim())
        .filter(Boolean);
      await workStore.upsert({
        title,
        summary: newSummary.trim() || undefined,
        project_id: activeProjectId,
        linear_keys: keys.length > 0 ? keys : undefined,
        owner: 'user'
      });
      newTitle = '';
      newSummary = '';
      newLinearKeys = '';
      showAddForm = false;
    } catch (err: unknown) {
      store.showErrorToast(err instanceof Error ? err.message : 'Failed to create work item');
    } finally {
      savingNew = false;
    }
  }

  async function toggleNotes(item: WorkItem) {
    if (expandedNotesId === item.id) {
      expandedNotesId = null;
      return;
    }
    expandedNotesId = item.id;
    try {
      await workStore.loadNotes(item.id);
    } catch (err: unknown) {
      store.showErrorToast(err instanceof Error ? err.message : 'Failed to load notes');
    }
  }

  async function submitNote(itemId: string, e: SubmitEvent) {
    e.preventDefault();
    const text = (noteDrafts[itemId] ?? '').trim();
    if (!text || sendingNoteId === itemId) return;
    sendingNoteId = itemId;
    try {
      await workStore.addNote(itemId, text, 'user');
      noteDrafts = { ...noteDrafts, [itemId]: '' };
    } catch (err: unknown) {
      store.showErrorToast(err instanceof Error ? err.message : 'Failed to add note');
    } finally {
      sendingNoteId = null;
    }
  }

  async function changeStatus(item: WorkItem, nextStatus: WorkStatus) {
    if (item.status === nextStatus) return;
    try {
      await workStore.updateStatus(item.id, nextStatus);
    } catch (err: unknown) {
      store.showErrorToast(err instanceof Error ? err.message : 'Failed to update status');
    }
  }

  async function removeItem(item: WorkItem) {
    try {
      await workStore.remove(item.id);
      if (expandedNotesId === item.id) expandedNotesId = null;
    } catch (err: unknown) {
      store.showErrorToast(err instanceof Error ? err.message : 'Failed to delete work item');
    }
  }

  function openLinkedChat(chatId: string) {
    void store.selectChat(chatId);
  }
</script>

{#snippet workCard(item: WorkItem)}
  {@const isCurrentChat = Boolean(item.chat_id && item.chat_id === store.activeChatId)}
  {@const projName = projectNameFor(item.project_id)}
  {@const notesOpen = expandedNotesId === item.id}
  {@const itemNotes = workStore.notesByItem[item.id] ?? []}
  <article class="work-card" class:current-chat={isCurrentChat} class:done-card={item.status === 'done'}>
    <div class="work-card-head">
      <div class="work-card-title-row">
        <span class="work-status-dot status-{item.status}" aria-hidden="true"></span>
        <h4 class="work-title">{item.title}</h4>
      </div>
      <div class="work-card-actions">
        <select
          class="status-select"
          aria-label={`Status for ${item.title}`}
          value={item.status}
          onchange={(e) => void changeStatus(item, (e.currentTarget as HTMLSelectElement).value as WorkStatus)}
        >
          <option value="in_flight">In flight</option>
          <option value="blocked">Blocked</option>
          <option value="review">Review</option>
          <option value="done">Done</option>
        </select>
        <IconButton
          size="xs"
          ariaLabel={`Delete ${item.title}`}
          title="Remove from Work Board"
          onclick={() => void removeItem(item)}
        >
          <Trash2 size={12} />
        </IconButton>
      </div>
    </div>

    {#if item.summary}
      <p class="work-summary">{item.summary}</p>
    {/if}

    <div class="work-meta-row">
      {#if item.linear_keys.length > 0}
        {#each item.linear_keys as key (key)}
          <Badge size="xs" tone="accent">
            <Ticket size={10} aria-hidden="true" />
            {key}
          </Badge>
        {/each}
      {:else}
        <Badge size="xs">Ticketless</Badge>
      {/if}

      {#if projName && scope === 'all'}
        <span class="meta-chip">{projName}</span>
      {/if}

      {#if item.branch}
        <span class="meta-chip" title={`Branch: ${item.branch}`}>
          <GitBranch size={10} aria-hidden="true" />
          <span class="meta-truncate">{item.branch}</span>
        </span>
      {/if}

      {#if isCurrentChat}
        <Badge size="xs" tone="success">This chat</Badge>
      {:else if item.chat_id}
        <button
          type="button"
          class="jump-chat-btn"
          onclick={() => item.chat_id && openLinkedChat(item.chat_id)}
        >
          <span>Open chat</span>
          <ArrowUpRight size={11} aria-hidden="true" />
        </button>
      {/if}
    </div>

    {#if item.areas.length > 0}
      <div class="areas-row">
        {#each item.areas.slice(0, 4) as area (area)}
          <span class="area-pill">{area}</span>
        {/each}
      </div>
    {/if}

    <div class="work-card-foot">
      <button
        type="button"
        class="notes-toggle-btn"
        onclick={() => void toggleNotes(item)}
        aria-expanded={notesOpen}
      >
        <MessageSquareText size={11} aria-hidden="true" />
        <span>
          {item.notes_count === 0
            ? 'Add note'
            : `${item.notes_count} ${item.notes_count === 1 ? 'note' : 'notes'}`}
        </span>
      </button>
      <span class="work-time">{formatRelativeTime(item.updated_at)}</span>
    </div>

    {#if notesOpen}
      <div class="notes-box">
        {#if itemNotes.length > 0}
          <ul class="notes-list">
            {#each itemNotes as note (note.id)}
              <li class="note-item">
                <div class="note-head">
                  <span class="note-author">{note.author}</span>
                  <span class="note-time">{formatRelativeTime(note.created_at)}</span>
                </div>
                <p class="note-text">{note.text}</p>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="notes-empty">No coordination notes yet.</p>
        {/if}
        <form class="note-form" onsubmit={(e) => void submitNote(item.id, e)}>
          <input
            type="text"
            class="note-input"
            placeholder="Leave a coordination note for agents or yourself…"
            aria-label={`Add note to ${item.title}`}
            value={noteDrafts[item.id] ?? ''}
            oninput={(e) => {
              noteDrafts = { ...noteDrafts, [item.id]: (e.currentTarget as HTMLInputElement).value };
            }}
          />
          <IconButton
            type="submit"
            size="xs"
            ariaLabel="Send note"
            disabled={!(noteDrafts[item.id] ?? '').trim() || sendingNoteId === item.id}
          >
            <Send size={12} />
          </IconButton>
        </form>
      </div>
    {/if}
  </article>
{/snippet}

<div class="work-panel">
  <div class="work-toolbar">
    <div class="toolbar-left">
      {#if activeProjectId && activeProjectName}
        <div class="scope-pills" role="group" aria-label="Filter work scope">
          <button
            type="button"
            class="scope-pill"
            class:active={scope === 'all'}
            onclick={() => (scope = 'all')}
          >
            All
          </button>
          <button
            type="button"
            class="scope-pill"
            class:active={scope === 'project'}
            onclick={() => (scope = 'project')}
            title={`Only work in ${activeProjectName}`}
          >
            {activeProjectName}
          </button>
        </div>
      {:else}
        <span class="toolbar-title">Work in flight</span>
      {/if}
    </div>
    <div class="toolbar-right">
      <Button
        size="xs"
        variant={showAddForm ? 'secondary' : 'primary'}
        onclick={() => (showAddForm = !showAddForm)}
      >
        <Plus size={12} aria-hidden="true" />
        Track
      </Button>
      <IconButton
        size="xs"
        ariaLabel="Refresh Work Board"
        title="Refresh Work Board"
        onclick={() => void workStore.refresh()}
      >
        <RefreshCw size={12} class={workStore.loading ? 'spin' : ''} />
      </IconButton>
    </div>
  </div>

  {#if showAddForm}
    <form class="add-work-form" onsubmit={(e) => void submitNewWork(e)}>
      <input
        type="text"
        class="form-input"
        placeholder="What is in flight? (e.g. Refactor auth middleware)"
        aria-label="Work item title"
        bind:value={newTitle}
        required
      />
      <input
        type="text"
        class="form-input"
        placeholder="Linear keys (optional, e.g. ENG-123, ENG-124)"
        aria-label="Linear keys"
        bind:value={newLinearKeys}
      />
      <input
        type="text"
        class="form-input"
        placeholder="Short summary (optional)"
        aria-label="Work item summary"
        bind:value={newSummary}
      />
      <div class="form-actions">
        <Button size="xs" variant="ghost" onclick={() => (showAddForm = false)}>Cancel</Button>
        <Button size="xs" variant="primary" type="submit" disabled={!newTitle.trim() || savingNew}>
          Add to board
        </Button>
      </div>
    </form>
  {/if}

  {#if workStore.error}
    <div class="work-error" role="alert">{workStore.error}</div>
  {/if}

  <div class="work-scroll">
    {#if filteredItems.length === 0 && !workStore.loading}
      <EmptyState
        title="Nothing in flight yet"
        description="Active chats, clanks, and tracked workstreams appear here automatically so you and your bots can spot overlaps."
      >
        {#snippet icon()}
          <Layers size={22} />
        {/snippet}
      </EmptyState>
    {:else}
      <section class="work-section" aria-label="In flight work">
        <header class="section-header">
          <CircleDot size={12} aria-hidden="true" />
          <span>In flight</span>
          <Badge size="xs" pill>{inFlightItems.length}</Badge>
        </header>
        {#if inFlightItems.length === 0}
          <p class="section-empty">No active work items.</p>
        {:else}
          <div class="work-list">
            {#each inFlightItems as item (item.id)}
              {@render workCard(item)}
            {/each}
          </div>
        {/if}
      </section>

      {#if attentionItems.length > 0}
        <section class="work-section" aria-label="Blocked or in review">
          <header class="section-header">
            {#if attentionItems.some((w) => w.status === 'blocked')}
              <AlertTriangle size={12} aria-hidden="true" />
            {:else}
              <Eye size={12} aria-hidden="true" />
            {/if}
            <span>Blocked / Review</span>
            <Badge size="xs" pill>{attentionItems.length}</Badge>
          </header>
          <div class="work-list">
            {#each attentionItems as item (item.id)}
              {@render workCard(item)}
            {/each}
          </div>
        </section>
      {/if}

      {#if doneItems.length > 0}
        <section class="work-section" aria-label="Completed work">
          <button
            type="button"
            class="section-toggle"
            onclick={() => (showDone = !showDone)}
            aria-expanded={showDone}
          >
            {#if showDone}
              <ChevronDown size={12} aria-hidden="true" />
            {:else}
              <ChevronRight size={12} aria-hidden="true" />
            {/if}
            <CheckCircle2 size={12} aria-hidden="true" />
            <span>Done</span>
            <Badge size="xs" pill>{doneItems.length}</Badge>
          </button>
          {#if showDone}
            <div class="work-list">
              {#each doneItems as item (item.id)}
                {@render workCard(item)}
              {/each}
            </div>
          {/if}
        </section>
      {/if}

      {#if filteredActivity.length > 0}
        <section class="activity-strip" aria-label="Recent coordination notes">
          <header class="section-header">
            <MessageSquareText size={12} aria-hidden="true" />
            <span>Recent notes</span>
          </header>
          <ul class="activity-list">
            {#each filteredActivity as entry (entry.id)}
              <li class="activity-row">
                <div class="activity-head">
                  <span class="activity-author">{entry.author}</span>
                  <span class="activity-sep">on</span>
                  {#if entry.chat_id}
                    <button
                      type="button"
                      class="activity-link"
                      onclick={() => entry.chat_id && openLinkedChat(entry.chat_id)}
                    >
                      {entry.work_title}
                    </button>
                  {:else}
                    <span class="activity-title">{entry.work_title}</span>
                  {/if}
                  <span class="activity-time">{formatRelativeTime(entry.created_at)}</span>
                </div>
                <p class="activity-text">{entry.text}</p>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    {/if}
  </div>
</div>

<style>
  .work-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .work-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .toolbar-left,
  .toolbar-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .toolbar-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .scope-pills {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }

  .scope-pill {
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    padding: 3px 8px;
    border-radius: calc(var(--radius-sm) - 2px);
    cursor: pointer;
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .scope-pill.active {
    background: var(--bg-surface);
    color: var(--text-primary);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
  }

  .add-work-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }

  .form-input {
    width: 100%;
    padding: 6px 8px;
    font-size: 12px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-default);
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 2px;
  }

  .work-error {
    margin: 8px 12px 0;
    padding: 6px 8px;
    font-size: 12px;
    color: var(--danger);
    background: var(--danger-soft, rgba(239, 68, 68, 0.1));
    border-radius: var(--radius-sm);
  }

  .work-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .work-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .section-header,
  .section-toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-tertiary);
  }

  .section-toggle {
    background: transparent;
    border: none;
    padding: 0;
    cursor: pointer;
    text-align: left;
  }

  .section-toggle:hover {
    color: var(--text-primary);
  }

  .section-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-tertiary);
  }

  .work-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .work-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }

  .work-card.current-chat {
    border-color: var(--accent);
  }

  .work-card.done-card {
    opacity: 0.72;
  }

  .work-card-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .work-card-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .work-status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--accent);
  }

  .work-status-dot.status-blocked {
    background: var(--danger);
  }

  .work-status-dot.status-review {
    background: var(--warning, #f59e0b);
  }

  .work-status-dot.status-done {
    background: var(--success, #22c55e);
  }

  .work-title {
    margin: 0;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.3;
    word-break: break-word;
  }

  .work-card-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .status-select {
    font-size: 11px;
    padding: 2px 5px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    cursor: pointer;
  }

  .work-summary {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .work-meta-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
  }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    color: var(--text-tertiary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    padding: 1px 6px;
    border-radius: 999px;
    max-width: 140px;
  }

  .meta-truncate {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .jump-chat-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    font-weight: 500;
    color: var(--accent);
    background: transparent;
    border: none;
    padding: 1px 4px;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .jump-chat-btn:hover {
    text-decoration: underline;
  }

  .areas-row {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .area-pill {
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--text-tertiary);
    background: var(--bg-surface);
    padding: 1px 5px;
    border-radius: var(--radius-xs, 4px);
  }

  .work-card-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 2px;
    border-top: 1px solid var(--border-subtle);
  }

  .notes-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    padding: 2px 0;
    cursor: pointer;
  }

  .notes-toggle-btn:hover {
    color: var(--text-primary);
  }

  .work-time {
    font-size: 10.5px;
    color: var(--text-tertiary);
  }

  .notes-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px dashed var(--border-subtle);
  }

  .notes-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .note-item {
    padding: 5px 7px;
    border-radius: var(--radius-sm);
    background: var(--bg-surface);
  }

  .note-head {
    display: flex;
    justify-content: space-between;
    font-size: 10.5px;
    color: var(--text-tertiary);
    margin-bottom: 2px;
  }

  .note-author {
    font-weight: 600;
    color: var(--text-secondary);
  }

  .note-text {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-primary);
    line-height: 1.35;
  }

  .notes-empty {
    margin: 0;
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .note-form {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .note-input {
    flex: 1;
    min-width: 0;
    padding: 5px 7px;
    font-size: 11.5px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-default);
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .activity-strip {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .activity-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .activity-row {
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }

  .activity-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    font-size: 10.5px;
    color: var(--text-tertiary);
    margin-bottom: 2px;
  }

  .activity-author {
    font-weight: 600;
    color: var(--text-secondary);
  }

  .activity-link {
    border: none;
    background: transparent;
    padding: 0;
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .activity-link:hover {
    text-decoration: underline;
  }

  .activity-title {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .activity-time {
    margin-left: auto;
  }

  .activity-text {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-primary);
    line-height: 1.35;
  }

  :global(.spin) {
    animation: work-spin 0.9s linear infinite;
  }

  @keyframes work-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
