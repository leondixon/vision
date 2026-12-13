<script lang="ts">
  import {
    Paperclip,
    ArrowUp,
    Square,
    X,
    Folder,
    Plus,
    Ticket,
    Hash,
    GitBranch,
    FileText
  } from 'lucide-svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Attachment } from '../types';

  interface Props {
    placeholder?: string;
    autofocus?: boolean;
  }

  let { placeholder = 'Reply...', autofocus = false }: Props = $props();

  let draft = $state('');
  let pendingAttachments = $state<Attachment[]>([]);
  let uploading = $state(false);
  let repoMenuOpen = $state(false);
  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);

  const isStreaming = $derived(store.isActiveChatStreaming);
  const canSend = $derived(
    !isStreaming &&
      !uploading &&
      (draft.trim().length > 0 ||
        pendingAttachments.length > 0 ||
        store.pendingContextItems.length > 0)
  );
  const activeProject = $derived(store.activeProject);

  // Subtle circular ring progress (uses remaining Antigravity quota when available, else a clean accent arc)
  const ringPct = $derived.by(() => {
    const groups = store.antigravityUsage?.groups ?? [];
    const firstBucket = groups[0]?.buckets?.[0];
    if (firstBucket && Number.isFinite(firstBucket.used_pct)) {
      return Math.max(8, Math.min(100, Math.round(firstBucket.used_pct)));
    }
    return 18;
  });

  const ringTitle = $derived.by(() => {
    const subName = store.activeAgent?.name ?? store.activeAgentId;
    const firstBucket = store.antigravityUsage?.groups?.[0]?.buckets?.[0];
    if (firstBucket && Number.isFinite(firstBucket.remaining_pct)) {
      return `${subName} · ${Math.round(firstBucket.remaining_pct)}% quota remaining`;
    }
    return `Subscription: ${subName}`;
  });

  const RING_CIRCUMFERENCE = 2 * Math.PI * 7;

  $effect(() => {
    if (autofocus && textareaEl) {
      requestAnimationFrame(() => textareaEl?.focus());
    }
  });

  function autoResize() {
    if (!textareaEl) return;
    textareaEl.style.height = 'auto';
    textareaEl.style.height = Math.min(textareaEl.scrollHeight, 220) + 'px';
  }

  function fileToBase64(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const result = String(reader.result || '');
        const comma = result.indexOf(',');
        resolve(comma >= 0 ? result.slice(comma + 1) : result);
      };
      reader.onerror = () => reject(new Error('Failed to read file'));
      reader.readAsDataURL(file);
    });
  }

  export async function addFiles(files: FileList | File[]) {
    const list = Array.from(files);
    if (list.length === 0) return;
    uploading = true;
    try {
      for (const file of list) {
        const base64 = await fileToBase64(file);
        const uploaded = await store.uploadAttachment({
          name: file.name || 'attachment',
          mime: file.type || 'application/octet-stream',
          base64
        });
        pendingAttachments = [...pendingAttachments, uploaded];
      }
    } catch (e: any) {
      store.showToast(e?.message || 'Upload failed');
    } finally {
      uploading = false;
    }
  }

  async function handleAttachClick() {
    if (window.clankers?.pickFiles) {
      uploading = true;
      try {
        const picked = await window.clankers.pickFiles();
        for (const f of picked) {
          const uploaded = await store.uploadAttachment({
            name: f.name,
            mime: f.mime,
            base64: f.base64
          });
          pendingAttachments = [...pendingAttachments, uploaded];
        }
      } catch (e: any) {
        store.showToast(e?.message || 'Upload failed');
      } finally {
        uploading = false;
      }
      return;
    }
    fileInputEl?.click();
  }

  function handleFileInputChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.files && input.files.length > 0) {
      void addFiles(input.files);
      input.value = '';
    }
  }

  function handlePaste(e: ClipboardEvent) {
    const items = e.clipboardData?.files;
    if (items && items.length > 0) {
      e.preventDefault();
      void addFiles(items);
    }
  }

  function removeAttachment(id: string) {
    pendingAttachments = pendingAttachments.filter((a) => a.id !== id);
  }

  async function submit() {
    if (!canSend) return;
    const text = draft;
    const atts = [...pendingAttachments];
    draft = '';
    pendingAttachments = [];
    if (textareaEl) {
      textareaEl.style.height = 'auto';
    }
    await store.sendMessage(text, atts);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    const useCmdEnter = store.settings.send_with_cmd_enter;
    if (useCmdEnter) {
      if (e.metaKey || e.ctrlKey) {
        e.preventDefault();
        void submit();
      }
    } else if (!e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void submit();
    }
  }
</script>

<svelte:window onclick={() => (repoMenuOpen = false)} />

<div class="composer-shell">
  {#if store.pendingContextItems.length > 0}
    <div class="ctx-strip" aria-label="Attached context items">
      {#each store.pendingContextItems as item (item.id)}
        <div class="ctx-card" title={item.snippet}>
          <span class="ctx-icon" aria-hidden="true">
            {#if item.kind === 'linear'}
              <Ticket size={12} />
            {:else if item.kind === 'slack'}
              <Hash size={12} />
            {:else if item.kind === 'diff'}
              <GitBranch size={12} />
            {:else}
              <FileText size={12} />
            {/if}
          </span>
          <span class="ctx-info">
            <span class="ctx-title">{item.title}</span>
            {#if item.subtitle}
              <span class="ctx-sub">{item.subtitle}</span>
            {/if}
          </span>
          <button
            type="button"
            class="att-remove"
            onclick={() => store.removeContextItem(item.id)}
            aria-label={`Remove context ${item.title}`}
          >
            <X size={12} />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  {#if pendingAttachments.length > 0}
    <div class="att-strip" aria-label="Pending attachments">
      {#each pendingAttachments as att (att.id)}
        <div class="att-chip">
          {#if att.is_image}
            <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} class="att-thumb" />
          {:else}
            <Paperclip size={12} />
          {/if}
          <span class="att-name">{att.original_name}</span>
          <button
            type="button"
            class="att-remove"
            onclick={() => removeAttachment(att.id)}
            aria-label={`Remove ${att.original_name}`}
          >
            <X size={12} />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <textarea
    bind:this={textareaEl}
    class="composer-input"
    bind:value={draft}
    rows={1}
    {placeholder}
    aria-label="Chat message"
    oninput={autoResize}
    onkeydown={handleKeydown}
    onpaste={handlePaste}
  ></textarea>

  <input
    bind:this={fileInputEl}
    type="file"
    multiple
    class="sr-file-input"
    onchange={handleFileInputChange}
    aria-hidden="true"
    tabindex="-1"
  />

  <div class="composer-bar">
    <div class="composer-left">
      <div class="repo-anchor">
        <button
          type="button"
          class="repo-trigger"
          aria-haspopup="menu"
          aria-expanded={repoMenuOpen}
          aria-label={activeProject ? `Workspace folder: ${activeProject.name}` : 'Select workspace folder'}
          onclick={(e) => {
            e.stopPropagation();
            repoMenuOpen = !repoMenuOpen;
          }}
        >
          <Folder size={15} class="repo-ico" />
          <span class="repo-label">{activeProject ? activeProject.name : 'No repo'}</span>
        </button>

        {#if repoMenuOpen}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            class="repo-menu"
            role="menu"
            aria-label="Select repository"
            tabindex="-1"
            onclick={(e) => e.stopPropagation()}
            onkeydown={(e) => {
              if (e.key === 'Escape') repoMenuOpen = false;
            }}
          >
            <button
              type="button"
              class="repo-item"
              class:active={!activeProject}
              role="menuitemradio"
              aria-checked={!activeProject}
              onclick={() => {
                void store.setProject(null);
                repoMenuOpen = false;
              }}
            >
              <span>No repo</span>
            </button>
            {#each store.projects as proj (proj.id)}
              <button
                type="button"
                class="repo-item"
                class:active={activeProject?.id === proj.id}
                role="menuitemradio"
                aria-checked={activeProject?.id === proj.id}
                onclick={() => {
                  void store.setProject(proj.id);
                  repoMenuOpen = false;
                }}
              >
                <span class="repo-dot" style:background={proj.color}></span>
                <span class="repo-item-name">{proj.name}</span>
              </button>
            {/each}
            <div class="repo-sep"></div>
            <button
              type="button"
              class="repo-item add"
              role="menuitem"
              onclick={() => {
                repoMenuOpen = false;
                store.openCreateProject();
              }}
            >
              <Plus size={12} />
              <span>Add repo folder…</span>
            </button>
          </div>
        {/if}
      </div>
    </div>

    <div class="composer-right">
      <span class="quota-ring" title={ringTitle} aria-label={ringTitle}>
        <svg viewBox="0 0 18 18" width="18" height="18" aria-hidden="true">
          <circle
            cx="9"
            cy="9"
            r="7"
            fill="none"
            stroke="var(--border-medium)"
            stroke-width="2"
          />
          <circle
            cx="9"
            cy="9"
            r="7"
            fill="none"
            stroke="var(--accent-color)"
            stroke-width="2"
            stroke-linecap="round"
            stroke-dasharray={RING_CIRCUMFERENCE}
            stroke-dashoffset={RING_CIRCUMFERENCE * (1 - ringPct / 100)}
            transform="rotate(-90 9 9)"
          />
        </svg>
      </span>

      <ModelPickerMenu />

      <button
        type="button"
        class="plus-btn"
        onclick={() => void handleAttachClick()}
        disabled={uploading}
        title="Attach files or images"
        aria-label="Attach files or images"
      >
        <Plus size={17} />
      </button>

      {#if isStreaming}
        <button
          type="button"
          class="stop-btn"
          onclick={() => void store.stopGeneration()}
          title="Stop generating"
          aria-label="Stop generating"
        >
          <Square size={11} fill="currentColor" />
        </button>
      {:else}
        <button
          type="button"
          class="send-btn"
          class:ready={canSend}
          disabled={!canSend}
          onclick={() => void submit()}
          title="Send message"
          aria-label="Send message"
        >
          <ArrowUp size={16} />
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .composer-shell {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 20px;
    padding: 14px 14px 10px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    transition: border-color 0.14s ease, box-shadow 0.14s ease;
  }

  .composer-shell:focus-within {
    border-color: var(--accent-border);
  }

  .ctx-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .ctx-card {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 9px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    font-size: 12px;
    color: var(--text-primary);
    max-width: 260px;
  }

  .ctx-icon {
    color: var(--accent-color);
    display: inline-flex;
    flex-shrink: 0;
  }

  .ctx-info {
    display: inline-flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
  }

  .ctx-title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-sub {
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .att-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .att-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 8px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-primary);
  }

  .att-thumb {
    width: 22px;
    height: 22px;
    border-radius: 4px;
    object-fit: cover;
  }

  .att-name {
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .att-remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
    display: inline-flex;
  }

  .att-remove:hover {
    color: var(--text-primary);
  }

  .composer-input {
    width: 100%;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 15px;
    line-height: 1.5;
    resize: none;
    min-height: 28px;
    max-height: 220px;
    padding: 0 2px;
  }

  .composer-input::placeholder {
    color: var(--text-muted);
  }

  .sr-file-input {
    display: none;
  }

  .composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .composer-left,
  .composer-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .composer-right {
    flex-shrink: 0;
  }

  .repo-anchor {
    position: relative;
  }

  .repo-trigger {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 8px;
    border-radius: 9px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 450;
    cursor: pointer;
    max-width: 220px;
    transition: background 0.12s ease;
  }

  .repo-trigger:hover {
    background: var(--bg-surface-hover);
  }

  .repo-trigger :global(.repo-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .repo-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .repo-label,
  .repo-item-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .repo-menu {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 0;
    min-width: 210px;
    max-height: 260px;
    overflow-y: auto;
    padding: 6px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.42);
    z-index: 220;
  }

  .repo-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 9px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    cursor: pointer;
    text-align: left;
  }

  .repo-item:hover {
    background: var(--bg-surface-hover);
  }

  .repo-item.active {
    background: var(--bg-surface-active);
  }

  .repo-item.add {
    color: var(--text-secondary);
  }

  .repo-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px;
  }

  .quota-ring {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    flex-shrink: 0;
  }

  .plus-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .plus-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .send-btn,
  .stop-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease, opacity 0.12s ease;
  }

  .send-btn {
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .send-btn.ready {
    background: var(--accent-color);
    color: #fff;
  }

  .send-btn:disabled {
    cursor: default;
    opacity: 0.7;
  }

  .stop-btn {
    background: var(--danger);
    color: #fff;
  }
</style>
