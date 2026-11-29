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
    if (!trimmedTitle || creating) return;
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
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.createThreadOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <header class="modal-head">
      <div class="head-left">
        <span class="head-ico"><Hash size={16} /></span>
        <h3>New Thread</h3>
      </div>
      <button
        class="close-btn"
        onclick={() => (store.createThreadOpen = false)}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </header>

    <div class="modal-body">
      <label class="field">
        <span class="lbl">Title</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="input selectable"
          autofocus
          placeholder="e.g. Launch Readiness, API Refactor"
          bind:value={title}
          onkeydown={(e) => e.key === 'Enter' && submit()}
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
      <button class="btn-cancel" onclick={() => (store.createThreadOpen = false)}>
        Cancel
      </button>
      <button
        class="btn-create"
        disabled={!title.trim() || creating}
        onclick={submit}
      >
        {creating ? 'Creating…' : `Create #${slugPreview}`}
      </button>
    </footer>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.62);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.1s ease-out;
  }

  .modal {
    width: 490px;
    max-width: calc(100vw - 32px);
    background: #1c1c1e;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 18px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.72);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .modal-head {
    padding: 16px 18px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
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
    background: rgba(77, 155, 255, 0.14);
    color: #7cc0ff;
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

  .close-btn:hover {
    background: rgba(255, 255, 255, 0.08);
    color: #ffffff;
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
    background: #141416;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 11px;
    padding: 9px 12px;
    font-size: 13.5px;
    color: var(--text-strong);
    outline: none;
    transition: border-color 0.12s ease;
  }

  .input:focus,
  .textarea:focus {
    border-color: rgba(77, 155, 255, 0.55);
  }

  .textarea {
    resize: vertical;
  }

  .slug-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .slug-hint strong {
    color: #7cc0ff;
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
    background: #151517;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: #d4d4d8;
    font-size: 12.5px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .bot-pill:hover {
    background: #222226;
  }

  .bot-pill.active {
    background: rgba(77, 155, 255, 0.14);
    border-color: rgba(77, 155, 255, 0.45);
    color: #ffffff;
  }

  .pill-name {
    font-weight: 500;
  }

  .pill-tag {
    font-size: 10.5px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.07);
    padding: 1px 6px;
    border-radius: 999px;
  }

  .pill-check {
    color: #7cc0ff;
    display: flex;
  }

  .modal-foot {
    padding: 12px 18px 16px;
    border-top: 1px solid rgba(255, 255, 255, 0.07);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn-cancel {
    height: 36px;
    padding: 0 16px;
    border-radius: 999px;
    background: #27272a;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #e4e4e7;
    font-size: 13px;
    font-weight: 500;
  }

  .btn-cancel:hover {
    background: #323236;
  }

  .btn-create {
    height: 36px;
    padding: 0 18px;
    border-radius: 999px;
    background: #4d9bff;
    color: #0b0b0c;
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
