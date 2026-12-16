<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import Button from '../ui/Button.svelte';

  interface Props {
    initialContent: string;
    onSave: (text: string) => void | Promise<void>;
    onCancel: () => void | Promise<void>;
  }

  let { initialContent, onSave, onCancel }: Props = $props();

  const uid = $props.id();
  const hintId = `msg-edit-hint-${uid}`;

  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  // Seeded once on open; later prop changes must not clobber an in-progress edit.
  let draft = $state(untrack(() => initialContent));

  onMount(() => {
    if (!textareaEl) return;
    textareaEl.focus();
    const end = textareaEl.value.length;
    textareaEl.setSelectionRange(end, end);
  });

  function save() {
    const trimmed = draft.trim();
    if (!trimmed) return;
    void onSave(trimmed);
  }
</script>

<div class="edit-box">
  <textarea
    bind:this={textareaEl}
    class="edit-textarea"
    bind:value={draft}
    rows={3}
    spellcheck="true"
    aria-label="Edit message"
    aria-describedby={hintId}
    onkeydown={(e) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
        e.preventDefault();
        save();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        void onCancel();
      }
    }}
  ></textarea>
  <div class="edit-footer">
    <span id={hintId} class="edit-hint">
      Updates history only, doesn't re-run · ⌘⏎ save · Esc cancel
    </span>
    <div class="edit-actions">
      <Button variant="secondary" onclick={() => void onCancel()}>Cancel</Button>
      <Button variant="primary" disabled={!draft.trim()} onclick={save}>Save</Button>
    </div>
  </div>
</div>

<style>
  .edit-box {
    width: 100%;
    max-width: 620px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .edit-textarea {
    width: 100%;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 14px;
    resize: vertical;
  }

  .edit-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .edit-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-left: auto;
  }
</style>
