<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ArrowLeft,
    Check,
    ChevronRight,
    FileText,
    ListChecks,
    MessageSquare,
    Play,
    Plus,
    RotateCcw,
    Sparkles,
    X
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { formatClockTime, handleMarkdownClickEvent, renderThreadMarkdown } from '../markdown';
  import type { ThreadDecision } from '../types';

  const thread = $derived(store.activeThread);
  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const decisionSplit = $derived.by(() => {
    const open: ThreadDecision[] = [];
    const resolved: ThreadDecision[] = [];
    for (const d of store.threadDecisions) {
      if (d.status === 'resolved') resolved.push(d);
      else open.push(d);
    }
    return { open, resolved };
  });
  const openDecisions = $derived(decisionSplit.open);
  const resolvedDecisions = $derived(decisionSplit.resolved);
  const stage = $derived(thread?.workflow?.stage ?? 'intake');
  const isStreaming = $derived(thread ? store.isThreadStreaming(thread.id) : false);

  let showAddForm = $state(false);
  let newTitle = $state('');
  let newSummary = $state('');
  let newCategory = $state<'product' | 'technical'>('product');
  let newRefinesLayer = $state<'' | 'goal' | 'product' | 'technical'>('');
  let newRefinesSection = $state('');
  let creating = $state(false);
  let resolutionDrafts = $state<Record<string, string>>({});
  let busyDecisionId = $state<string | null>(null);
  let loadedThreadDraftId: string | null = null;

  $effect(() => {
    const tid = thread?.id ?? null;
    if (tid !== loadedThreadDraftId) {
      loadedThreadDraftId = tid;
      if (tid) {
        newTitle = untrack(() => store.getDraft(`dec-new-title:${tid}`));
        newSummary = untrack(() => store.getDraft(`dec-new-summary:${tid}`));
      } else {
        newTitle = '';
        newSummary = '';
      }
    }
  });

  $effect(() => {
    const open = openDecisions;
    untrack(() => {
      let changed = false;
      const next = { ...resolutionDrafts };
      for (const dec of open) {
        if (!(dec.id in next)) {
          const saved = store.getDraft(`dec-resolve:${dec.id}`);
          if (saved) {
            next[dec.id] = saved;
            changed = true;
          }
        }
      }
      if (changed) {
        resolutionDrafts = next;
      }
    });
  });

  function openFocus(dec: ThreadDecision, navMode: 'actions' | 'all') {
    if (!thread) return;
    void store.openCardFocus({
      kind: 'decision',
      id: dec.id,
      threadId: thread.id,
      scope: 'thread',
      returnView: 'decisions',
      navMode
    });
  }

  async function submitNewDecision(e?: SubmitEvent) {
    e?.preventDefault();
    const cleanTitle = newTitle.trim();
    if (!cleanTitle || creating) return;
    creating = true;
    try {
      await store.createDecision(cleanTitle, newSummary.trim(), null, null, {
        category: newCategory,
        refines_layer: newRefinesLayer || null,
        refines_section: newRefinesLayer ? newRefinesSection.trim() || null : null
      });
      newTitle = '';
      newSummary = '';
      if (thread?.id) {
        store.setDraft(`dec-new-title:${thread.id}`, '');
        store.setDraft(`dec-new-summary:${thread.id}`, '');
      }
      newCategory = 'product';
      newRefinesLayer = '';
      newRefinesSection = '';
      showAddForm = false;
    } finally {
      creating = false;
    }
  }

  async function submitResolve(dec: ThreadDecision, e?: SubmitEvent) {
    e?.preventDefault();
    if (busyDecisionId) return;
    const text = (resolutionDrafts[dec.id] ?? '').trim();
    busyDecisionId = dec.id;
    try {
      await store.resolveDecision(dec.id, text || 'Approved');
      store.setDraft(`dec-resolve:${dec.id}`, '');
      const next = { ...resolutionDrafts };
      delete next[dec.id];
      resolutionDrafts = next;
    } finally {
      busyDecisionId = null;
    }
  }

  async function handleReopen(dec: ThreadDecision) {
    if (busyDecisionId) return;
    busyDecisionId = dec.id;
    try {
      await store.reopenDecision(dec.id);
    } finally {
      busyDecisionId = null;
    }
  }

  function handleStartImplementing() {
    if (!thread || isStreaming) return;
    store.exitThreadSubView();
    void store.startImplementing(thread.id);
  }

  function handleDraftSpec() {
    if (!thread || isStreaming) return;
    store.exitThreadSubView();
    void store.draftThreadSpec(thread.id);
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }
</script>

<div class="decisions-view-shell">
  <header class="dv-hdr">
    <div class="dv-hdr-left">
      <button type="button" class="back-btn" onclick={() => store.exitThreadSubView()}>
        <ArrowLeft size={14} />
        <span>Back to #{thread?.slug ?? 'thread'}</span>
      </button>
      <span class="hdr-title-strong">
        <ListChecks size={15} />
        <span>Decisions</span>
      </span>
      {#if openDecisions.length > 0}
        <span class="dv-count-text">{openDecisions.length} open</span>
      {/if}
      {#if resolvedDecisions.length > 0}
        <span class="dv-count-text">{resolvedDecisions.length} resolved</span>
      {/if}
    </div>

    <div class="dv-hdr-right">
      {#if stage === 'grilling' && openDecisions.length === 0}
        <button
          type="button"
          class="dv-cta-btn is-primary"
          aria-label="Implement now without drafting a spec"
          disabled={isStreaming}
          onclick={handleStartImplementing}
        >
          <Play size={13} />
          <span>Implement Now</span>
        </button>
        <button
          type="button"
          class="dv-cta-btn is-secondary"
          aria-label="Draft spec before implementing"
          disabled={isStreaming}
          onclick={handleDraftSpec}
        >
          <Sparkles size={13} />
          <span>Draft Spec</span>
        </button>
      {:else if stage === 'spec_review'}
        <button
          type="button"
          class="dv-cta-btn"
          onclick={() => store.exitThreadSubView()}
        >
          <FileText size={13} />
          <span>View Spec</span>
        </button>
      {/if}
      <button
        type="button"
        class="dv-add-btn"
        onclick={() => (showAddForm = !showAddForm)}
      >
        {#if showAddForm}
          <X size={13} />
          <span>Cancel</span>
        {:else}
          <Plus size={13} />
          <span>Add decision</span>
        {/if}
      </button>
    </div>
  </header>

  <div class="dv-scroll">
    <div class="dv-stream">
      {#if showAddForm}
        <form class="dv-add-form" onsubmit={submitNewDecision}>
          <input
            type="text"
            class="dv-input selectable"
            placeholder="Decision or question title…"
            bind:value={newTitle}
            oninput={(e) => {
              if (thread?.id) store.setDraft(`dec-new-title:${thread.id}`, e.currentTarget.value);
            }}
            disabled={creating}
          />
          <textarea
            class="dv-textarea selectable"
            rows={2}
            placeholder="Context or options (optional)…"
            bind:value={newSummary}
            oninput={(e) => {
              if (thread?.id) store.setDraft(`dec-new-summary:${thread.id}`, e.currentTarget.value);
            }}
            disabled={creating}
          ></textarea>
          <div class="dv-form-meta">
            <div class="dv-cat-seg" role="group" aria-label="Decision category">
              <button
                type="button"
                class="dv-cat-btn"
                class:is-active={newCategory === 'product'}
                onclick={() => (newCategory = 'product')}
              >
                Product
              </button>
              <button
                type="button"
                class="dv-cat-btn"
                class:is-active={newCategory === 'technical'}
                onclick={() => (newCategory = 'technical')}
              >
                Technical
              </button>
            </div>
            <select
              class="dv-refine-select"
              bind:value={newRefinesLayer}
              disabled={creating}
              aria-label="Refines layer"
            >
              <option value="">Standalone decision</option>
              <option value="goal">Refines Goal</option>
              <option value="product">Refines Product</option>
              <option value="technical">Refines Technical</option>
            </select>
            {#if newRefinesLayer}
              <input
                type="text"
                class="dv-sec-input selectable"
                placeholder="Section (e.g. Scope)"
                bind:value={newRefinesSection}
                disabled={creating}
              />
            {/if}
          </div>
          <div class="dv-add-actions">
            <button
              type="button"
              class="dv-sec-btn"
              onclick={() => {
                showAddForm = false;
                newTitle = '';
                newSummary = '';
                if (thread?.id) {
                  store.setDraft(`dec-new-title:${thread.id}`, '');
                  store.setDraft(`dec-new-summary:${thread.id}`, '');
                }
                newCategory = 'product';
                newRefinesLayer = '';
                newRefinesSection = '';
              }}
              disabled={creating}
            >
              Cancel
            </button>
            <button
              type="submit"
              class="dv-primary-btn"
              disabled={creating || !newTitle.trim()}
            >
              {creating ? 'Adding…' : 'Create decision'}
            </button>
          </div>
        </form>
      {/if}

      {#if store.threadDecisions.length === 0}
        <div class="dv-empty">
          <ListChecks size={26} />
          <h3>No decisions in this thread</h3>
          <p>
            When your team hits a product choice, grill question, or blocker needing your input, it
            will appear here so Main Chat stays clean.
          </p>
        </div>
      {/if}

      {#if openDecisions.length > 0}
        <div class="dv-section-label">
          <span>Open ({openDecisions.length})</span>
        </div>

        {#each openDecisions as dec (dec.id)}
          <div class="dv-card is-open">
            <div class="dv-card-head">
              <div class="dv-title-row">
                <span class="dv-open-dot" aria-hidden="true"></span>
                <div class="dv-card-title">{dec.title}</div>
                <span
                  class="dv-layer-pill"
                  class:is-technical={dec.category === 'technical'}
                >
                  {dec.category === 'technical' ? 'Technical' : 'Product'}
                </span>
                {#if dec.refines_layer}
                  <span class="dv-refine-pill">
                    Refines {dec.refines_layer}{dec.refines_section ? `: ${dec.refines_section}` : ''}
                  </span>
                {/if}
              </div>
              <span class="dv-time">{formatClockTime(dec.updated_at || dec.created_at)}</span>
            </div>

            {#if dec.summary}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="dv-card-summary md-content selectable" onclick={handleMarkdownClick}>
                {@html renderThreadMarkdown(dec.summary, knownBotNames)}
              </div>
            {/if}

            <form class="dv-resolve-form" onsubmit={(e) => submitResolve(dec, e)}>
              <input
                type="text"
                class="dv-resolve-input selectable"
                placeholder="Type your decision or leave blank to approve…"
                value={resolutionDrafts[dec.id] ?? ''}
                oninput={(e) => {
                  const val = e.currentTarget.value;
                  resolutionDrafts = { ...resolutionDrafts, [dec.id]: val };
                  store.setDraft(`dec-resolve:${dec.id}`, val);
                }}
                disabled={busyDecisionId === dec.id}
              />
              <button
                type="submit"
                class="dv-resolve-btn"
                disabled={busyDecisionId === dec.id}
              >
                <Check size={13} />
                <span>{busyDecisionId === dec.id ? 'Saving…' : 'Resolve'}</span>
              </button>
              <button
                type="button"
                class="dv-discuss-btn"
                onclick={() => openFocus(dec, 'actions')}
              >
                <MessageSquare size={12} />
                <span>
                  {dec.message_count > 0 ? `Discuss (${dec.message_count})` : 'Discuss'}
                </span>
                <ChevronRight size={12} />
              </button>
            </form>
          </div>
        {/each}
      {/if}

      {#if resolvedDecisions.length > 0}
        <div class="dv-section-label">
          <span>Resolved ({resolvedDecisions.length})</span>
        </div>

        {#each resolvedDecisions as dec (dec.id)}
          <div class="dv-card is-resolved">
            <div class="dv-card-head">
              <div class="dv-title-row">
                <Check size={13} class="dv-resolved-check" />
                <div class="dv-card-title">{dec.title}</div>
                <span
                  class="dv-layer-pill"
                  class:is-technical={dec.category === 'technical'}
                >
                  {dec.category === 'technical' ? 'Technical' : 'Product'}
                </span>
                {#if dec.refines_layer}
                  <span class="dv-refine-pill">
                    Refined {dec.refines_layer}{dec.refines_section ? `: ${dec.refines_section}` : ''}
                  </span>
                {/if}
              </div>
              <span class="dv-time">
                {formatClockTime(dec.resolved_at || dec.updated_at || dec.created_at)}
              </span>
            </div>

            {#if dec.summary}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="dv-card-summary md-content selectable" onclick={handleMarkdownClick}>
                {@html renderThreadMarkdown(dec.summary, knownBotNames)}
              </div>
            {/if}

            {#if dec.resolution}
              <div class="dv-resolution-line">
                <span class="dv-res-label">Decision:</span>
                <span>{dec.resolution}</span>
              </div>
            {/if}

            <div class="dv-card-footer">
              <button
                type="button"
                class="dv-sec-btn"
                disabled={busyDecisionId === dec.id}
                onclick={() => handleReopen(dec)}
              >
                <RotateCcw size={12} />
                <span>Reopen</span>
              </button>
              <button
                type="button"
                class="dv-discuss-btn"
                onclick={() => openFocus(dec, 'all')}
              >
                <MessageSquare size={12} />
                <span>View chat{dec.message_count > 0 ? ` (${dec.message_count})` : ''}</span>
              </button>
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</div>

<style>
  .decisions-view-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  .dv-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px 10px;
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .dv-hdr-left,
  .dv-hdr-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .back-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .hdr-title-strong {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 13px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .dv-count-text {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-muted);
    padding: 0 4px;
  }

  .dv-add-btn,
  .dv-cta-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease, filter 0.14s ease;
  }

  .dv-add-btn {
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    color: var(--text-primary);
  }

  .dv-add-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .dv-cta-btn {
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    backdrop-filter: blur(14px);
    color: var(--accent-color);
  }

  .dv-cta-btn.is-primary {
    border-color: rgba(34, 197, 94, 0.36);
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .dv-cta-btn.is-secondary {
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(31, 31, 33, 0.88);
    color: var(--text-primary);
  }

  .dv-cta-btn.is-secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    filter: none;
  }

  .dv-cta-btn:focus-visible,
  .dv-add-btn:focus-visible,
  .back-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .dv-cta-btn:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .dv-cta-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .dv-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 24px 36px;
  }

  .dv-stream {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .dv-add-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .dv-input,
  .dv-textarea,
  .dv-resolve-input {
    width: 100%;
    padding: 9px 13px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    transition: border-color 0.14s ease;
  }

  .dv-resolve-input {
    flex: 1;
    min-width: 200px;
    border-radius: 999px;
    padding: 8px 14px;
  }

  .dv-input:focus,
  .dv-textarea:focus,
  .dv-resolve-input:focus {
    outline: none;
    border-color: var(--border-medium);
  }

  .dv-add-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .dv-form-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .dv-cat-seg {
    display: inline-flex;
    padding: 2px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .dv-cat-btn {
    padding: 4px 10px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .dv-cat-btn.is-active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
    font-weight: 600;
  }

  .dv-refine-select,
  .dv-sec-input {
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .dv-layer-pill,
  .dv-refine-pill {
    padding: 1.5px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .dv-layer-pill {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.12);
    border: 1px solid rgba(245, 158, 11, 0.28);
  }

  .dv-layer-pill.is-technical {
    color: #a78bfa;
    background: rgba(139, 92, 246, 0.14);
    border: 1px solid rgba(139, 92, 246, 0.3);
  }

  .dv-refine-pill {
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .dv-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
    margin-top: 24px;
    padding: 44px 24px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .dv-empty h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .dv-empty p {
    margin: 0;
    max-width: 420px;
    font-size: 13px;
    line-height: 1.5;
  }

  .dv-section-label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    margin: 12px 2px 0;
  }

  .dv-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 15px 4px;
    border-radius: 0;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
  }

  .dv-card-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
  }

  .dv-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .dv-open-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  :global(.dv-resolved-check) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .dv-time {
    font-size: 11.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .dv-card-title {
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .dv-card-summary {
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .dv-resolution-line {
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.45;
  }

  .dv-res-label {
    font-weight: 600;
    color: var(--text-muted);
    margin-right: 4px;
  }

  .dv-resolve-form {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin-top: 2px;
  }

  .dv-primary-btn,
  .dv-resolve-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .dv-resolve-btn:hover:not(:disabled),
  .dv-primary-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .dv-resolve-btn:disabled,
  .dv-primary-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .dv-sec-btn,
  .dv-discuss-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 34px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .dv-sec-btn:hover:not(:disabled),
  .dv-discuss-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .dv-card-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  :global(:root[data-theme="light"]) .back-btn,
  :global(:root[data-theme="light"]) .hdr-title-strong,
  :global(:root[data-theme="light"]) .dv-add-btn {
    background: rgba(244, 244, 245, 0.92);
    border-color: rgba(0, 0, 0, 0.09);
  }
</style>
