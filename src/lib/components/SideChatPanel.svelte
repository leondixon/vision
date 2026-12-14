<script lang="ts">
  import {
    ArrowUp,
    ChevronLeft,
    CornerUpLeft,
    Loader2,
    MessagesSquare,
    Quote,
    Square,
    Trash2,
    X
  } from 'lucide-svelte';
  import {
    handleMarkdownClickEvent,
    renderMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import { extractDefaultOutcome, formatQuotePreview } from '../sideChat';
  import { store } from '../stores/app.svelte';
  import type { Chat } from '../types';

  let draft = $state('');
  let inputEl = $state<HTMLTextAreaElement | null>(null);
  let messagesEl = $state<HTMLDivElement | null>(null);
  let outcomeEditorOpen = $state(false);
  let outcomeDraft = $state('');
  let outcomeEl = $state<HTMLTextAreaElement | null>(null);
  let sending = $state(false);

  const sideChats = $derived(store.activeChatSideChats);
  const activeSideChat = $derived(store.activeSideChat);
  const pendingDraft = $derived(store.pendingSideChat);
  const isInConversation = $derived(Boolean(activeSideChat || pendingDraft));
  const quotedText = $derived(store.activeSideChatQuotedText);
  const questionTarget = $derived(store.activeSideChatQuestionTarget);
  const stream = $derived(store.activeSideChatStream);
  const isStreaming = $derived(store.isActiveSideChatStreaming);
  const streamHtml = $derived(
    stream?.content ? renderMarkdown(stripAcpActivityMarkers(stream.content)) : ''
  );
  const defaultOutcome = $derived(extractDefaultOutcome(store.sideChatMessages));
  const canAddOutcome = $derived(
    isInConversation && (store.sideChatMessages.length > 0 || quotedText.length > 0)
  );

  // Focus input when starting a fresh side chat draft
  $effect(() => {
    if (pendingDraft && inputEl) {
      outcomeEditorOpen = false;
      requestAnimationFrame(() => inputEl?.focus());
    }
  });

  // Reset outcome editor when switching side chats
  $effect(() => {
    void store.activeSideChatId;
    outcomeEditorOpen = false;
  });

  // Auto-scroll side chat messages
  $effect(() => {
    void store.sideChatMessages.length;
    void stream?.content;
    if (messagesEl) {
      requestAnimationFrame(() => {
        if (messagesEl) messagesEl.scrollTop = messagesEl.scrollHeight;
      });
    }
  });

  function autoResize(el: HTMLTextAreaElement | null, maxH = 140) {
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, maxH)}px`;
  }

  async function handleSend() {
    const text = draft.trim();
    if (!text || sending || isStreaming) return;
    sending = true;
    try {
      const ok = await store.sendSideChatMessage(text);
      if (ok) {
        draft = '';
        if (inputEl) inputEl.style.height = 'auto';
      }
    } finally {
      sending = false;
    }
  }

  function handleInputKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void handleSend();
    }
  }

  function openOutcomeEditor(prefill?: string) {
    outcomeDraft = (prefill ?? defaultOutcome).trim();
    outcomeEditorOpen = true;
    requestAnimationFrame(() => {
      autoResize(outcomeEl, 160);
      outcomeEl?.focus();
    });
  }

  function commitOutcome() {
    const trimmed = outcomeDraft.trim();
    if (!trimmed) return;
    if (questionTarget) {
      store.applySideChatOutcomeToQuestion(trimmed, quotedText, store.activeSideChatId);
    } else {
      store.addSideChatOutcomeToMainChat(trimmed, quotedText, store.activeSideChatId);
    }
    outcomeEditorOpen = false;
    outcomeDraft = '';
  }

  function quickAddAssistantOutcome(rawContent: string) {
    const cleaned = stripAcpActivityMarkers(rawContent).trim();
    if (!cleaned) return;
    if (questionTarget) {
      store.applySideChatOutcomeToQuestion(cleaned, quotedText, store.activeSideChatId);
    } else {
      store.addSideChatOutcomeToMainChat(cleaned, quotedText, store.activeSideChatId);
    }
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: async (code) => {
        try {
          if (window.clankers?.copyText) {
            await window.clankers.copyText(code);
          } else {
            await navigator.clipboard.writeText(code);
          }
          store.showToast('Code copied');
        } catch {
          // ignore
        }
      },
      onOpenUrl: (url) => {
        if (window.clankers?.openExternal) {
          void window.clankers.openExternal(url);
        } else {
          window.open(url, '_blank', 'noopener,noreferrer');
        }
      }
    });
  }

  function sideChatPreview(chat: Chat): string {
    return formatQuotePreview(chat.quoted_text || chat.title, 72) || 'Side chat';
  }
</script>

<div class="sidechat-panel" role="region" aria-label="Side chat">
  {#if !store.activeChatId}
    <div class="sc-empty">
      <MessagesSquare size={22} aria-hidden="true" />
      <p class="sc-empty-title">No active chat</p>
      <p class="sc-empty-sub">Open a chat, highlight any text, and start a side chat to discuss it here.</p>
    </div>
  {:else if !isInConversation}
    <div class="sc-list-shell">
      <div class="sc-list-hdr">
        <span class="sc-list-title">Side chats</span>
        <span class="sc-list-count">{sideChats.length}</span>
      </div>

      {#if sideChats.length === 0}
        <div class="sc-empty">
          <Quote size={20} aria-hidden="true" />
          <p class="sc-empty-title">No side chats yet</p>
          <p class="sc-empty-sub">
            Highlight text in the main chat and click <strong>Side chat</strong> to discuss it here and add the outcome back as a quote.
          </p>
        </div>
      {:else}
        <ul class="sc-list" aria-label="Side chats for current conversation">
          {#each sideChats as sc (sc.id)}
            <li class="sc-list-item">
              <button
                type="button"
                class="sc-list-btn"
                onclick={() => void store.openSideChat(sc.id)}
              >
                <span class="sc-list-quote">"{sideChatPreview(sc)}"</span>
                {#if sc.last_message_preview}
                  <span class="sc-list-preview">{sc.last_message_preview}</span>
                {/if}
              </button>
              <button
                type="button"
                class="sc-icon-btn danger"
                onclick={() => void store.deleteSideChat(sc.id)}
                aria-label={`Delete side chat ${sc.title}`}
                title="Delete side chat"
              >
                <Trash2 size={12} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {:else}
    <div class="sc-conv-hdr">
      <div class="sc-conv-hdr-left">
        {#if sideChats.length > 0}
          <button
            type="button"
            class="sc-icon-btn"
            onclick={() => store.closeSideChat()}
            aria-label="All side chats"
            title="All side chats"
          >
            <ChevronLeft size={14} />
          </button>
        {/if}
        <span class="sc-conv-title">Side chat</span>
      </div>

      <div class="sc-conv-hdr-actions">
        {#if canAddOutcome}
          <button
            type="button"
            class="sc-outcome-btn"
            onclick={() => openOutcomeEditor()}
            disabled={isStreaming}
            title={questionTarget
              ? 'Send refined outcome back to the options card'
              : 'Add outcome as a quote in the main chat'}
            aria-label={questionTarget
              ? 'Use outcome as answer in options card'
              : 'Add outcome to main chat'}
          >
            <CornerUpLeft size={12} aria-hidden="true" />
            <span>{questionTarget ? 'Use as answer' : 'Add outcome'}</span>
          </button>
        {/if}
        {#if activeSideChat}
          <button
            type="button"
            class="sc-icon-btn danger"
            onclick={() => void store.deleteSideChat(activeSideChat.id)}
            aria-label="Delete this side chat"
            title="Delete side chat"
          >
            <Trash2 size={13} />
          </button>
        {/if}
      </div>
    </div>

    {#if quotedText}
      <div
        class="sc-quote-card"
        aria-label={questionTarget ? 'Refining option answer' : 'Highlighted passage'}
      >
        <div class="sc-quote-label">
          <Quote size={11} aria-hidden="true" />
          <span>{questionTarget ? 'Refining option answer' : 'Highlighted passage'}</span>
        </div>
        <blockquote class="sc-quote-body">{quotedText}</blockquote>
      </div>
    {/if}

    <div class="sc-messages" bind:this={messagesEl}>
      {#if store.sideChatLoading && store.sideChatMessages.length === 0}
        <div class="sc-loading" role="status" aria-live="polite">
          <Loader2 size={15} class="sc-spin" aria-hidden="true" />
          <span>Loading side chat…</span>
        </div>
      {:else if store.sideChatMessages.length === 0 && !isStreaming}
        <div class="sc-prompt-hint">
          {#if questionTarget}
            Discuss or refine your answer here. When you're ready, click
            <strong>Use as answer</strong> to send the outcome back to the options card.
          {:else}
            Ask a question or explore this passage. When you reach a conclusion, click
            <strong>Add outcome</strong> to quote it back into the main chat.
          {/if}
        </div>
      {:else}
        {#each store.sideChatMessages as msg (msg.id)}
          {#if msg.role === 'user'}
            <article class="sc-msg user" aria-label="Your side chat message">
              <div class="sc-user-bubble selectable">{msg.content}</div>
            </article>
          {:else}
            {@const cleaned = stripAcpActivityMarkers(msg.content)}
            <article class="sc-msg assistant" aria-label="Assistant side chat response">
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="md-content sc-md selectable" onclick={handleMarkdownClick}>
                {@html renderMarkdown(cleaned)}
              </div>
              {#if cleaned.trim()}
                <div class="sc-msg-actions">
                  <button
                    type="button"
                    class="sc-use-outcome-btn"
                    onclick={() => quickAddAssistantOutcome(msg.content)}
                    aria-label={questionTarget
                      ? 'Use this reply as your answer in the options card'
                      : 'Quote this reply as outcome in main chat'}
                    title={questionTarget
                      ? 'Send this reply back to the options card'
                      : 'Quote this reply as outcome in main chat'}
                  >
                    <CornerUpLeft size={11} aria-hidden="true" />
                    <span>{questionTarget ? 'Use as answer' : 'Quote as outcome'}</span>
                  </button>
                  <button
                    type="button"
                    class="sc-use-outcome-btn subtle"
                    onclick={() => openOutcomeEditor(cleaned)}
                    aria-label="Edit this reply before adding as outcome"
                    title="Edit outcome before adding"
                  >
                    <span>Edit outcome…</span>
                  </button>
                </div>
              {/if}
            </article>
          {/if}
        {/each}

        {#if isStreaming}
          <article class="sc-msg assistant" aria-label="Assistant responding" aria-busy="true">
            {#if streamHtml}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="md-content sc-md selectable" onclick={handleMarkdownClick}>
                {@html streamHtml}
              </div>
            {/if}
            <div class="sc-streaming-indicator">
              <Loader2 size={12} class="sc-spin" aria-hidden="true" />
              <span>Thinking…</span>
            </div>
          </article>
        {/if}
      {/if}
    </div>

    {#if outcomeEditorOpen}
      <div
        class="sc-outcome-editor"
        role="region"
        aria-label={questionTarget
          ? 'Refined answer for options card'
          : 'Outcome to quote in main chat'}
      >
        <div class="sc-outcome-editor-hdr">
          <span>
            {questionTarget ? 'Refined answer for options card' : 'Outcome to quote in main chat'}
          </span>
          <button
            type="button"
            class="sc-icon-btn"
            onclick={() => (outcomeEditorOpen = false)}
            aria-label="Cancel adding outcome"
          >
            <X size={13} />
          </button>
        </div>
        <textarea
          bind:this={outcomeEl}
          bind:value={outcomeDraft}
          class="sc-outcome-textarea"
          rows={3}
          placeholder={questionTarget
            ? 'Write or refine the answer to send back to the options card…'
            : 'Summarize the takeaway or decision to quote into the main chat…'}
          aria-label="Outcome text"
          oninput={() => autoResize(outcomeEl, 160)}
          onkeydown={(e) => {
            if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
              e.preventDefault();
              commitOutcome();
            } else if (e.key === 'Escape') {
              e.preventDefault();
              e.stopPropagation();
              outcomeEditorOpen = false;
            }
          }}
        ></textarea>
        <div class="sc-outcome-editor-actions">
          <button
            type="button"
            class="sc-btn-secondary"
            onclick={() => (outcomeEditorOpen = false)}
          >
            Cancel
          </button>
          <button
            type="button"
            class="sc-btn-primary"
            disabled={!outcomeDraft.trim()}
            onclick={commitOutcome}
          >
            <CornerUpLeft size={12} aria-hidden="true" />
            <span>{questionTarget ? 'Send to options' : 'Add quote to chat'}</span>
          </button>
        </div>
      </div>
    {/if}

    <div class="sc-composer">
      <textarea
        bind:this={inputEl}
        bind:value={draft}
        class="sc-input"
        rows={1}
        placeholder={questionTarget ? 'Discuss or refine this answer…' : 'Discuss this highlight…'}
        aria-label="Message in side chat"
        disabled={sending}
        oninput={() => autoResize(inputEl, 140)}
        onkeydown={handleInputKeydown}
      ></textarea>
      {#if isStreaming}
        <button
          type="button"
          class="sc-send-btn stop"
          onclick={() => void store.stopSideChatGeneration()}
          aria-label="Stop side chat response"
          title="Stop"
        >
          <Square size={12} />
        </button>
      {:else}
        <button
          type="button"
          class="sc-send-btn"
          disabled={!draft.trim() || sending}
          onclick={() => void handleSend()}
          aria-label="Send side chat message"
          title="Send (Enter)"
        >
          <ArrowUp size={14} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .sidechat-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .sc-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 28px 20px;
    gap: 8px;
    color: var(--text-secondary);
  }

  .sc-empty-title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .sc-empty-sub {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    max-width: 260px;
  }

  .sc-list-shell {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 12px;
    gap: 10px;
    overflow-y: auto;
  }

  .sc-list-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 2px;
  }

  .sc-list-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .sc-list-count {
    font-size: 11px;
    color: var(--text-muted);
  }

  .sc-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sc-list-item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .sc-list-btn {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 0;
  }

  .sc-list-quote {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sc-list-preview {
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sc-conv-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .sc-conv-hdr-left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .sc-conv-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .sc-conv-hdr-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .sc-outcome-btn {
    height: 26px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: filter 110ms ease;
  }

  .sc-outcome-btn:hover:not(:disabled) {
    filter: brightness(1.1);
  }

  .sc-outcome-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .sc-icon-btn {
    width: 24px;
    height: 24px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .sc-icon-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-strong);
  }

  .sc-icon-btn.danger:hover {
    color: var(--danger);
  }

  .sc-quote-card {
    margin: 10px 12px 0;
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--accent-color);
    flex-shrink: 0;
  }

  .sc-quote-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-color);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    margin-bottom: 4px;
  }

  .sc-quote-body {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-primary);
    max-height: 96px;
    overflow-y: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .sc-messages {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sc-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 20px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .sc-prompt-hint {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
    padding: 6px 2px;
  }

  .sc-msg {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .sc-msg.user {
    align-items: flex-end;
  }

  .sc-user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-strong);
    padding: 7px 11px;
    border-radius: 12px;
    font-size: 12.5px;
    line-height: 1.45;
    max-width: 90%;
    white-space: pre-wrap;
    word-break: break-word;
  }

  .sc-md {
    font-size: 12.5px;
    line-height: 1.5;
  }

  .sc-msg-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }

  .sc-use-outcome-btn {
    height: 22px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    transition: background-color 110ms ease, color 110ms ease, border-color 110ms ease;
  }

  .sc-use-outcome-btn:hover {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .sc-use-outcome-btn.subtle {
    border-color: transparent;
    background: transparent;
  }

  .sc-streaming-indicator {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    padding: 2px 0;
  }

  .sidechat-panel :global(.sc-spin) {
    animation: sc-spin 0.9s linear infinite;
  }

  @keyframes sc-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .sc-outcome-editor {
    margin: 0 12px 8px;
    padding: 9px 10px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--accent-border);
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex-shrink: 0;
  }

  .sc-outcome-editor-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .sc-outcome-textarea {
    width: 100%;
    resize: none;
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    background: var(--bg-surface);
    color: var(--text-strong);
    font-family: inherit;
    font-size: 12px;
    line-height: 1.45;
    padding: 7px 9px;
    outline: none;
  }

  .sc-outcome-textarea:focus {
    border-color: var(--accent-color);
  }

  .sc-outcome-editor-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .sc-btn-secondary {
    height: 26px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
  }

  .sc-btn-primary {
    height: 26px;
    padding: 0 10px;
    border-radius: 7px;
    border: none;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
  }

  .sc-btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .sc-composer {
    margin: 0 12px 12px;
    padding: 7px 8px 7px 11px;
    border-radius: 11px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    display: flex;
    align-items: flex-end;
    gap: 6px;
    flex-shrink: 0;
  }

  .sc-composer:focus-within {
    border-color: var(--accent-color);
  }

  .sc-input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--text-strong);
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.45;
    resize: none;
    outline: none;
    padding: 2px 0;
    max-height: 140px;
  }

  .sc-send-btn {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    border: none;
    background: var(--accent-color);
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .sc-send-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .sc-send-btn.stop {
    background: var(--danger);
  }

  .sc-outcome-btn:focus-visible,
  .sc-icon-btn:focus-visible,
  .sc-use-outcome-btn:focus-visible,
  .sc-send-btn:focus-visible,
  .sc-btn-primary:focus-visible,
  .sc-btn-secondary:focus-visible,
  .sc-list-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }
</style>
