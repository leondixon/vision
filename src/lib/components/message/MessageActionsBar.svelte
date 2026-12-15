<script lang="ts">
  import { tick } from 'svelte';
  import { Check, Copy, Ellipsis, FileText, Hash, MessagesSquare, Pencil, RefreshCw, Trash2 } from 'lucide-svelte';
  import Button from '../ui/Button.svelte';
  import Popover from '../ui/Popover.svelte';
  import { stripMarkdownForPlainText } from '../../markdown';
  import { store } from '../../stores/app.svelte';
  import { writeClipboard } from './clipboard';

  interface Props {
    content: string;
    isUser: boolean;
    isLastAssistant: boolean;
    chatId: string;
    rawView: boolean;
    menuOpen?: boolean;
    onEdit: () => void | Promise<void>;
    onDelete: () => void | Promise<void>;
  }

  let {
    content,
    isUser,
    isLastAssistant,
    chatId,
    rawView = $bindable(),
    menuOpen = $bindable(false),
    onEdit,
    onDelete
  }: Props = $props();

  const uid = $props.id();
  const moreMenuId = `msg-more-${uid}`;

  let editBtnEl = $state<HTMLButtonElement | null>(null);
  let regenBtnEl = $state<HTMLButtonElement | null>(null);
  let regenConfirmBtnEl = $state<HTMLButtonElement | null>(null);
  let moreBtnEl = $state<HTMLButtonElement | null>(null);
  let moreMenuEl = $state<HTMLDivElement | null>(null);

  let copied = $state(false);
  let confirmingRegenerate = $state(false);

  export function focusEditTrigger() {
    (editBtnEl ?? moreBtnEl)?.focus();
  }

  async function copyContent() {
    if (!(await writeClipboard(content))) return;
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  async function copyPlainText() {
    if (!(await writeClipboard(stripMarkdownForPlainText(content)))) return;
    store.showToast('Copied as plain text', { variant: 'success' });
  }

  async function askRegenerate() {
    confirmingRegenerate = true;
    await tick();
    regenConfirmBtnEl?.focus();
  }

  async function cancelRegenerate() {
    confirmingRegenerate = false;
    await tick();
    regenBtnEl?.focus();
  }

  function confirmRegenerate() {
    confirmingRegenerate = false;
    // The row is replaced by the new answer, so park focus on the composer.
    window.dispatchEvent(new CustomEvent('clankers:focus-composer'));
    void store.regenerateChat(chatId);
  }

  function openSideChat() {
    void store.startEmptySideChat(chatId || undefined);
  }

  function menuItems(): HTMLElement[] {
    return Array.from(moreMenuEl?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  }

  async function openMore(focusIndex: number) {
    menuOpen = true;
    await tick();
    const items = menuItems();
    items[(focusIndex + items.length) % items.length]?.focus();
  }

  function closeMore(restoreFocus = false) {
    menuOpen = false;
    if (restoreFocus) moreBtnEl?.focus();
  }

  function handleMoreButtonKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      void openMore(e.key === 'ArrowDown' ? 0 : -1);
    }
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    const items = menuItems();
    const idx = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      items[(idx + step + items.length) % items.length]?.focus();
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      items[e.key === 'Home' ? 0 : items.length - 1]?.focus();
    } else if (e.key === 'Tab') {
      closeMore(false);
    }
  }

  function runMenuAction(action: () => void | Promise<void>) {
    closeMore(true);
    void action();
  }
</script>

{#if confirmingRegenerate}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="msg-confirm"
    role="group"
    aria-label="Confirm regenerate"
    onkeydown={(e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        void cancelRegenerate();
      }
    }}
  >
    <span>Replace this answer?</span>
    <Button bind:el={regenConfirmBtnEl} variant="primary" size="sm" onclick={confirmRegenerate}>
      Regenerate
    </Button>
    <Button variant="ghost" size="sm" onclick={() => void cancelRegenerate()}>Cancel</Button>
  </div>
{:else}
  <div class="msg-actions" role="group" aria-label="Message actions">
    <button
      type="button"
      class="act-btn"
      onclick={() => void copyContent()}
      title={copied ? 'Copied' : 'Copy'}
      aria-label={copied ? 'Message copied' : 'Copy message'}
    >
      {#if copied}
        <Check size={13} aria-hidden="true" />
      {:else}
        <Copy size={13} aria-hidden="true" />
      {/if}
    </button>

    {#if isUser}
      <button
        bind:this={editBtnEl}
        type="button"
        class="act-btn"
        onclick={() => void onEdit()}
        title="Edit"
        aria-label="Edit message"
      >
        <Pencil size={13} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="act-btn danger"
        onclick={() => void onDelete()}
        title="Delete (undo for 5s)"
        aria-label="Delete message"
      >
        <Trash2 size={13} aria-hidden="true" />
      </button>
    {:else}
      {#if isLastAssistant && !store.isChatStreaming(chatId)}
        <button
          bind:this={regenBtnEl}
          type="button"
          class="act-btn"
          onclick={() => void askRegenerate()}
          title="Regenerate"
          aria-label="Regenerate response"
        >
          <RefreshCw size={13} aria-hidden="true" />
        </button>
      {/if}

      <button
        type="button"
        class="act-btn"
        onclick={openSideChat}
        title="Side chat"
        aria-label="Open a side chat"
      >
        <MessagesSquare size={13} aria-hidden="true" />
      </button>

      <button
        bind:this={moreBtnEl}
        type="button"
        class="act-btn more-btn"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        aria-controls={menuOpen ? moreMenuId : undefined}
        title="More"
        aria-label="More message actions"
        onclick={() => (menuOpen ? closeMore(false) : void openMore(0))}
        onkeydown={handleMoreButtonKeydown}
      >
        <Ellipsis size={13} aria-hidden="true" />
      </button>
      <Popover
        open={menuOpen}
        anchorEl={moreBtnEl}
        onClose={closeMore}
        id={moreMenuId}
        popoverKey={moreMenuId}
        placement="top"
        offset={4}
        role="menu"
        ariaLabel="More message actions"
        minWidth="180px"
        bind:panelEl={moreMenuEl}
        onkeydown={handleMenuKeydown}
      >
        <button type="button" role="menuitem" tabindex="-1" class="more-item" onclick={() => runMenuAction(onEdit)}>
          <Pencil size={13} aria-hidden="true" />
          Edit
        </button>
        <button type="button" role="menuitem" tabindex="-1" class="more-item" onclick={() => runMenuAction(copyPlainText)}>
          <FileText size={13} aria-hidden="true" />
          Copy as plain text
        </button>
        <button
          type="button"
          role="menuitem"
          tabindex="-1"
          class="more-item"
          onclick={() =>
            runMenuAction(() => {
              rawView = !rawView;
            })}
        >
          <Hash size={13} aria-hidden="true" />
          {rawView ? 'Show formatted' : 'Show raw Markdown'}
        </button>
        <button
          type="button"
          role="menuitem"
          tabindex="-1"
          class="more-item danger"
          onclick={() => {
            closeMore(false);
            void onDelete();
          }}
        >
          <Trash2 size={13} aria-hidden="true" />
          Delete
        </button>
      </Popover>
    {/if}
  </div>
{/if}

<style>
  .msg-actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .act-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .act-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .act-btn:hover,
  .act-btn:focus-visible {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .act-btn.danger:hover,
  .act-btn.danger:focus-visible {
    color: var(--danger);
  }

  .more-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 4px 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .more-item :global(svg) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .more-item:hover,
  .more-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
  }

  .more-item.danger,
  .more-item.danger :global(svg) {
    color: var(--danger);
  }

  .msg-confirm {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }
</style>
