<script lang="ts">
  import { Hash, X, Check } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';

  let title = $state('');
  let topic = $state('');
  let initialMessage = $state('');
  let creating = $state(false);

  // Pre-select Chief of Staff, Claude Code, and Antigravity when available
  function defaultParticipants(): string[] {
    const ids: string[] = [];
    for (const b of store.bots) {
      if (
        b.role === 'chief_of_staff' ||
        b.provider === 'claude_code' ||
        b.provider === 'antigravity'
      ) {
        ids.push(b.id);
      }
    }
    if (ids.length === 0 && store.bots[0]) {
      ids.push(store.bots[0].id);
    }
    return ids;
  }

  let selectedIds = $state<string[]>(defaultParticipants());

  const slugPreview = $derived.by(() => {
    const s = title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48);
    return s || 'new-thread';
  });

  const canSubmit = $derived(
    Boolean(title.trim() && selectedIds.length >= 1 && store.bots.length > 0 && !creating)
  );

  function closeModal() {
    if (creating) return;
    store.createThreadOpen = false;
  }

  function toggleBot(id: string) {
    if (selectedIds.includes(id)) {
      selectedIds = selectedIds.filter((x) => x !== id);
    } else {
      selectedIds = [...selectedIds, id];
    }
  }

  function providerTag(provider: string | null, role: string): string | null {
    if (role === 'chief_of_staff') return 'Lead';
    if (provider === 'claude_code') return 'Claude';
    if (provider === 'antigravity') return 'Antigravity';
    return null;
  }

  async function submit() {
    const trimmedTitle = title.trim();
    if (!trimmedTitle || selectedIds.length === 0 || creating) return;
    creating = true;
    try {
      await store.createThread({
        title: trimmedTitle,
        slug: slugPreview,
        topic: topic.trim(),
        participant_ids: selectedIds,
        created_by_bot_id: store.chiefOfStaffBot?.id ?? null,
        initial_message: initialMessage.trim() || undefined
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create thread');
    } finally {
      creating = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      closeModal();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={closeModal}>
  <div class="modal" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <header class="modal-head">
      <div class="head-left">
        <span class="head-ico"><Hash size={16} /></span>
        <h3>New Thread</h3>
      </div>
      <button
        class="close-btn"
        disabled={creating}
        onclick={closeModal}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </header>

    {#if store.bots.length === 0}
      <div class="empty-body">
        <p>You don't have any Bots yet. Create at least one Bot before starting a multi-bot Thread.</p>
      </div>
      <footer class="modal-foot">
        <button class="btn-cancel" onclick={closeModal}>Cancel</button>
        <button
          class="btn-create"
          onclick={() => {
            store.createThreadOpen = false;
            store.createBotOpen = true;
          }}
        >
          Create a Bot
        </button>
      </footer>
    {:else}
      <div class="modal-body">
        <label class="field">
          <span class="lbl">Title</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input selectable"
            autofocus
            placeholder="e.g. Launch Readiness, API Refactor"
            bind:value={title}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canSubmit) submit();
            }}
          />
          <span class="slug-hint">Channel: <strong>#{slugPreview}</strong></span>
        </label>

        <label class="field">
          <span class="lbl">Topic / Goal</span>
          <textarea
            class="textarea selectable"
            rows="2"
            placeholder="What should the bots collaborate on?"
            bind:value={topic}
          ></textarea>
        </label>

        <div class="field">
          <span class="lbl">Participants ({selectedIds.length} selected)</span>
          <div class="bot-pills">
            {#each store.bots as bot (bot.id)}
              {@const active = selectedIds.includes(bot.id)}
              {@const tag = providerTag(bot.provider, bot.role)}
              <button
                type="button"
                class="bot-pill"
                class:active
                onclick={() => toggleBot(bot.id)}
              >
                <BotAvatar shape={bot.shape} color={bot.color} size={20} />
                <span class="pill-name">{bot.name}</span>
                {#if tag}
                  <span class="pill-tag">{tag}</span>
                {/if}
                {#if active}
                  <span class="pill-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </button>
            {/each}
          </div>
          {#if selectedIds.length === 0}
            <span class="participant-warn">Select at least one Bot participant to create a Thread.</span>
          {/if}
        </div>

        <label class="field">
          <span class="lbl">Kickoff message <span class="opt">(optional)</span></span>
          <textarea
            class="textarea selectable"
            rows="2"
            placeholder="Post an opening prompt or context for the room..."
            bind:value={initialMessage}
          ></textarea>
        </label>
      </div>

      <footer class="modal-foot">
        <button class="btn-cancel" disabled={creating} onclick={closeModal}>
          Cancel
        </button>
        <button
          class="btn-create"
          disabled={!canSubmit}
          onclick={submit}
        >
          {creating ? 'Creating…' : `Create #${slugPreview}`}
        </button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.1s ease-out;
  }

  .modal {
    width: 490px;
    max-width: calc(100vw - 32px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .modal-head {
    padding: 16px 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .head-ico {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent-color);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  h3 {
    margin: 0;
    font-size: 15.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .close-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .empty-body {
    padding: 20px 18px;
  }

  .empty-body p {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .modal-body {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-height: 70vh;
    overflow-y: auto;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .lbl {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .opt {
    color: var(--text-muted);
    font-weight: 400;
  }

  .input,
  .textarea {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 11px;
    padding: 9px 12px;
    font-size: 13.5px;
    color: var(--text-strong);
    outline: none;
    transition: border-color 0.12s ease;
  }

  .input:focus,
  .textarea:focus {
    border-color: var(--accent-color);
  }

  .textarea {
    resize: vertical;
  }

  .slug-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .slug-hint strong {
    color: var(--accent-color);
    font-weight: 500;
  }

  .bot-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .bot-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 10px 6px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .bot-pill:hover {
    background: var(--bg-surface-hover);
  }

  .bot-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .pill-name {
    font-weight: 500;
  }

  .pill-tag {
    font-size: 10.5px;
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
    padding: 1px 6px;
    border-radius: 999px;
  }

  .pill-check {
    color: var(--accent-color);
    display: flex;
  }

  .participant-warn {
    font-size: 11.5px;
    color: var(--danger);
  }

  .modal-foot {
    padding: 12px 18px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn-cancel {
    height: 36px;
    padding: 0 16px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
  }

  .btn-cancel:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .btn-create {
    height: 36px;
    padding: 0 18px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 13px;
    font-weight: 600;
    transition: filter 0.12s ease;
  }

  .btn-create:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .btn-create:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
