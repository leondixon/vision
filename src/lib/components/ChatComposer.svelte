<script lang="ts">
  import {
    Paperclip,
    ArrowUp,
    Square,
    X,
    Folder,
    Plus,
    ChevronDown,
    Ticket,
    Hash,
    GitBranch,
    FileText
  } from 'lucide-svelte';
  import AgentPickerMenu from './AgentPickerMenu.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Attachment } from '../types';

  interface Props {
    placeholder?: string;
    autofocus?: boolean;
  }

  let { placeholder = 'Message Clankers…', autofocus = false }: Props = $props();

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
      <button
        type="button"
        class="tool-btn"
        onclick={() => void handleAttachClick()}
        disabled={uploading}
        title="Attach files or images"
        aria-label="Attach files or images"
      >
        <Paperclip size={15} />
      </button>

      <AgentPickerMenu compact />

      <ModelPickerMenu compact />

      <div class="repo-anchor">
        <button
          type="button"
          class="repo-trigger"
          aria-haspopup="menu"
          aria-expanded={repoMenuOpen}
          aria-label={activeProject ? `Repo: ${activeProject.name}` : 'Select repo'}
          onclick={(e) => {
            e.stopPropagation();
            repoMenuOpen = !repoMenuOpen;
          }}
        >
          {#if activeProject}
            <span class="repo-dot" style:background={activeProject.color}></span>
            <span class="repo-label">{activeProject.name}</span>
          {:else}
            <Folder size={12} />
            <span class="repo-label">No repo</span>
          {/if}
          <ChevronDown size={11} />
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
      {#if isStreaming}
        <button
          type="button"
          class="stop-btn"
          onclick={() => void store.stopGeneration()}
          title="Stop generating"
          aria-label="Stop generating"
        >
          <Square size={12} fill="currentColor" />
        </button>
      {:else}
        <button
          type="button"
          class="send-btn"
          disabled={!canSend}
          onclick={() => void submit()}
          title="Send message"
          aria-label="Send message"
        >
          <ArrowUp size={15} />
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .composer-shell {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 10px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition: border-color 0.12s ease;
  }

  .composer-shell:focus-within {
    border-color: var(--accent-border);
  }

  .ctx-strip,
  .att-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .ctx-card {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 5px 8px;
    border-radius: 8px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--text-primary);
    max-width: 260px;
  }

  .ctx-icon {
    color: var(--accent-color);
    display: inline-flex;
    flex-shrink: 0;
  }

  .ctx-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .ctx-title {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-sub {
    font-size: 10.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    flex-shrink: 0;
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
    font-size: 14px;
    line-height: 1.5;
    resize: none;
    min-height: 24px;
    max-height: 220px;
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
    flex-wrap: wrap;
  }

  .tool-btn {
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

  .tool-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .repo-anchor {
    position: relative;
  }

  .repo-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 25px;
    padding: 0 8px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    max-width: 170px;
  }

  .repo-trigger:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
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
    bottom: calc(100% + 6px);
    left: 0;
    min-width: 200px;
    max-height: 260px;
    overflow-y: auto;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    z-index: 200;
  }

  .repo-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
  }

  .repo-item:hover {
    background: var(--bg-surface-hover);
  }

  .repo-item.active {
    background: var(--accent-soft);
  }

  .repo-item.add {
    color: var(--text-secondary);
  }

  .repo-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px;
  }

  .send-btn,
  .stop-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: opacity 0.12s ease;
  }

  .send-btn {
    background: var(--accent-color);
    color: #fff;
  }

  .send-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .stop-btn {
    background: var(--danger);
    color: #fff;
  }
</style>
