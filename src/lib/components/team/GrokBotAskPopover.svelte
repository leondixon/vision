<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { Send } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { grokBotStore } from '../../stores/grokBot.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { Banner, Button, Kbd, Popover } from '../ui';
  import { errorMessage } from './teamPanelFormat';

  interface Props {
    open: boolean;
    anchorEl: HTMLElement | null;
    onClose: (restoreFocus?: boolean) => void;
  }

  let { open, anchorEl, onClose }: Props = $props();

  const IS_MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

  let botId = $state('');
  let prompt = $state('');
  let target = $state('');
  let sending = $state(false);
  let error = $state<string | null>(null);
  let promptEl = $state<HTMLTextAreaElement | null>(null);

  const bot = $derived(grokBotStore.getBot(botId));
  const canSend = $derived(Boolean(bot) && prompt.trim().length > 0 && !sending);

  // Reset per open so the target defaults to the chosen Grok Bot's configured persona.
  $effect(() => {
    if (!open) return;
    untrack(() => {
      const first = grokBotStore.bots[0];
      botId = first?.id ?? '';
      target = first?.default_target_persona_id ?? '';
      error = null;
    });
    void tick().then(() => promptEl?.focus());
  });

  function selectBot(id: string) {
    botId = id;
    target = grokBotStore.getBot(id)?.default_target_persona_id ?? '';
  }

  async function submit() {
    if (!bot || !canSend) return;
    sending = true;
    error = null;
    const name = bot.name;
    try {
      await grokBotStore.ask(bot.id, { prompt: prompt.trim(), target_persona_id: target || null, wait: false });
      prompt = '';
      onClose(true);
      store.showToast(`Asked ${name} — waiting for reply…`);
    } catch (err) {
      error = errorMessage(err, `Failed to ask ${name}`);
    } finally {
      sending = false;
    }
  }

  function handlePromptKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void submit();
    }
  }
</script>

<Popover
  {open}
  {anchorEl}
  {onClose}
  id="grok-ask-popover"
  popoverKey="grok-ask"
  placement="bottom"
  align="end"
  ariaLabelledBy="grok-ask-title"
  minWidth="320px"
  maxWidth="min(400px, calc(100vw - 16px))"
>
  <form
    class="ask-form"
    onsubmit={(e) => {
      e.preventDefault();
      void submit();
    }}
  >
    <h2 id="grok-ask-title" class="ask-title">Ask Grok Bot</h2>

    {#if error}
      <Banner tone="error" compact>{error}</Banner>
    {/if}

    <label class="field">
      <span class="field-label">Grok Bot</span>
      <select class="ask-select" value={botId} onchange={(e) => selectBot(e.currentTarget.value)}>
        {#each grokBotStore.bots as option (option.id)}
          <option value={option.id}>{option.name}{option.role ? ` — ${option.role}` : ''}</option>
        {/each}
      </select>
    </label>

    <label class="field">
      <span class="field-label">Prompt</span>
      <textarea
        bind:this={promptEl}
        class="ask-textarea"
        rows="4"
        placeholder={bot ? `What should ${bot.name} do?` : 'What should Grok Bot do?'}
        aria-describedby="grok-ask-hint"
        bind:value={prompt}
        onkeydown={handlePromptKeydown}
      ></textarea>
    </label>

    <label class="field">
      <span class="field-label">Trigger internal bot on reply</span>
      <select class="ask-select" bind:value={target}>
        <option value="">None (reply only)</option>
        {#each teamStore.personas as persona (persona.id)}
          <option value={persona.id}>{persona.name}</option>
        {/each}
      </select>
    </label>

    <div class="ask-footer">
      <span id="grok-ask-hint" class="ask-hint"><Kbd>{IS_MAC ? '⌘' : 'Ctrl'}</Kbd><Kbd>Enter</Kbd> to send</span>
      <div class="ask-actions">
        <Button size="sm" variant="ghost" onclick={() => onClose(true)}>Cancel</Button>
        <Button type="submit" size="sm" variant="primary" loading={sending} disabled={!bot || !prompt.trim()}>
          {#if !sending}<Send size={11} aria-hidden="true" />{/if}
          <span>{sending ? 'Asking…' : 'Ask'}</span>
        </Button>
      </div>
    </div>
  </form>
</Popover>

<style>
  .ask-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 8px;
  }

  .ask-title {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .field-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .ask-select,
  .ask-textarea {
    width: 100%;
    box-sizing: border-box;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .ask-select {
    height: 30px;
    padding: 0 8px;
  }

  .ask-textarea {
    padding: 8px 10px;
    line-height: 1.45;
    resize: vertical;
    font-family: inherit;
  }

  .ask-textarea::placeholder {
    color: var(--text-muted);
  }

  .ask-select:focus-visible,
  .ask-textarea:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .ask-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ask-hint {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .ask-actions {
    display: flex;
    gap: 6px;
  }
</style>
