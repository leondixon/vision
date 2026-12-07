<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { Paperclip, Mic, ArrowUp, Square, X, FileText, AtSign } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { appendQuoteToDraft, store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { resolveAttachmentUrl } from '../api';
  import type { Thread } from '../types';

  interface Props {
    thread?: Thread | null;
    mode?: 'main' | 'side' | 'decision';
  }

  let { thread: threadProp = undefined, mode = 'main' }: Props = $props();

  interface MentionCandidate {
    id: string;
    label: string;
    insert: string;
    shape?: string;
    color?: string;
    badge?: string;
    isAll?: boolean;
    inThread: boolean;
  }

  let text = $state('');
  let recording = $state(false);
  let textareaEl: HTMLTextAreaElement | undefined = $state();
  let mentionQuery = $state<string | null>(null);
  let mentionStart = $state<number>(-1);
  let mentionIndex = $state(0);

  let recognition: any = null;
  let dictationBaseText = '';
  let lastDictationTrigger = untrack(() => store.dictationTriggerCount);
  let loadedDraftKey: string | null = null;

  const isSide = $derived(mode === 'side');
  const isDecision = $derived(mode === 'decision');
  const isCompactPane = $derived(isSide || isDecision);
  const thread = $derived(
    isDecision
      ? (threadProp ?? store.activeDecisionThread)
      : isSide
        ? (threadProp ?? store.activeSideThread)
        : (threadProp ?? store.activeThread)
  );
  const threadSwatch = $derived.by(() => {
    const participants = thread?.participants ?? store.activeThread?.participants ?? [];
    const lead = participants.find((p) => p.is_lead) ?? participants[0];
    return getEffectiveSwatch(lead?.color || '#1884fc', store.settings.accent);
  });
  const replyTo = $derived(
    isDecision
      ? store.decisionReplyTo
      : isSide
        ? store.sideThreadReplyTo
        : store.threadReplyTo
  );
  const pendingAttachments = $derived(
    isDecision
      ? store.decisionPendingAttachments
      : isSide
        ? store.sideThreadPendingAttachments
        : store.threadPendingAttachments
  );
  const thinkingBot = $derived(
    isDecision
      ? store.activeDecisionThinkingBot
      : isSide
        ? store.activeSideThreadThinkingBot
        : store.activeThreadThinkingBot
  );
  const isBusy = $derived(
    thread !== null && (store.isThreadStreaming(thread.id) || thinkingBot !== null)
  );
  const hasContent = $derived(text.trim().length > 0 || pendingAttachments.length > 0);
  const draftPrefix = $derived(isDecision ? 'decision' : isSide ? 'side-thread' : 'thread');
  const quoteTarget = $derived<'thread' | 'side' | 'decision'>(
    isDecision ? 'decision' : isSide ? 'side' : 'thread'
  );

  // Restore per-thread draft when active thread changes
  $effect(() => {
    const key = thread ? `${draftPrefix}:${thread.id}` : null;
    if (key !== loadedDraftKey) {
      loadedDraftKey = key;
      text = key ? untrack(() => store.getDraft(key)) : '';
      mentionQuery = null;
      mentionStart = -1;
      requestAnimationFrame(autoResize);
    }
  });

  // Insert quoted selection into this thread/side/decision composer
  $effect(() => {
    const q = store.pendingChatQuote;
    if (!q || q.target !== quoteTarget) return;
    const next = appendQuoteToDraft(untrack(() => text), q.text);
    text = next;
    persistDraft(next);
    store.consumePendingChatQuote(q.id);
    requestAnimationFrame(() => {
      autoResize();
      textareaEl?.focus();
      textareaEl?.setSelectionRange(next.length, next.length);
    });
  });

  function persistDraft(nextText: string) {
    if (thread) {
      store.setDraft(`${draftPrefix}:${thread.id}`, nextText);
    }
  }

  const participantIds = $derived(
    new Set((thread?.participants ?? []).map((p) => p.bot_id))
  );

  const allCandidates = $derived.by((): MentionCandidate[] => {
    const list: MentionCandidate[] = [
      {
        id: 'all',
        label: 'all',
        insert: '@all ',
        badge: 'Everyone in thread',
        isAll: true,
        inThread: true
      }
    ];

    const participants = thread?.participants ?? [];
    for (const p of participants) {
      list.push({
        id: p.bot_id,
        label: p.name,
        insert: `@${p.name} `,
        shape: p.shape,
        color: p.color,
        badge: p.role === 'chief_of_staff' ? 'Lead' : providerLabel(p.provider),
        inThread: true
      });
    }

    for (const b of store.bots) {
      if (!participantIds.has(b.id)) {
        list.push({
          id: b.id,
          label: b.name,
          insert: `@${b.name} `,
          shape: b.shape,
          color: b.color,
          badge: 'Invite to thread',
          inThread: false
        });
      }
    }

    return list;
  });

  const filteredCandidates = $derived.by(() => {
    if (mentionQuery === null) return [];
    const q = mentionQuery.toLowerCase();
    if (!q) return allCandidates;
    return allCandidates.filter((c) => c.label.toLowerCase().includes(q));
  });

  function providerLabel(provider: string | null): string | undefined {
    if (provider === 'antigravity') return 'Antigravity';
    return undefined;
  }

  function autoResize() {
    if (!textareaEl) return;
    textareaEl.style.height = 'auto';
    const maxH = Math.max(260, Math.floor(window.innerHeight * 0.45));
    textareaEl.style.height = Math.min(textareaEl.scrollHeight, maxH) + 'px';
  }

  function escapeRegExp(str: string): string {
    return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  }

  function detectMention() {
    if (!textareaEl) return;
    const pos = textareaEl.selectionStart ?? text.length;
    const before = text.slice(0, pos);
    const match = before.match(/(^|[\s([{"'])@([^@\n]{0,40})$/);
    if (match) {
      const rawQuery = match[2] ?? '';
      const qLower = rawQuery.toLowerCase();
      const hasMatch =
        rawQuery === '' || allCandidates.some((c) => c.label.toLowerCase().includes(qLower));
      if (hasMatch) {
        mentionQuery = rawQuery;
        mentionStart = pos - rawQuery.length - 1;
        mentionIndex = 0;
        return;
      }
    }
    mentionQuery = null;
    mentionStart = -1;
  }

  function resolveTargetBotIds(content: string): string[] {
    const ids: string[] = [];
    const addId = (id: string) => {
      if (!ids.includes(id)) ids.push(id);
    };

    if (/(^|[\s([{"'])@(all|everyone|channel)(?=$|[\s.,!?:;)\]}"'])/i.test(content)) {
      for (const p of thread?.participants ?? []) {
        addId(p.bot_id);
      }
    }

    const sortedBots = [...store.bots].sort((a, b) => b.name.length - a.name.length);
    for (const bot of sortedBots) {
      const name = bot.name.trim();
      if (!name) continue;
      const re = new RegExp(
        `(^|[\\s([{"'])@${escapeRegExp(name)}(?=$|[\\s.,!?:;)\\]}"'])`,
        'i'
      );
      if (re.test(content)) {
        addId(bot.id);
      }
    }

    return ids;
  }

  function insertMention(candidate: MentionCandidate) {
    if (!textareaEl) return;
    const pos = textareaEl.selectionStart ?? text.length;
    const start = mentionStart >= 0 ? mentionStart : pos;
    const next = text.slice(0, start) + candidate.insert + text.slice(pos);
    text = next;
    persistDraft(text);
    mentionQuery = null;
    mentionStart = -1;
    requestAnimationFrame(() => {
      if (!textareaEl) return;
      const cursor = start + candidate.insert.length;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
      autoResize();
    });
  }

  function appendQuickMention(name: string) {
    const token = `@${name} `;
    if (text && !text.endsWith(' ') && !text.endsWith('\n')) {
      text = `${text} ${token}`;
    } else {
      text = `${text}${token}`;
    }
    persistDraft(text);
    requestAnimationFrame(() => {
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(text.length, text.length);
      autoResize();
    });
  }

  function resolveSpeechLang(lang?: string | null): string {
    const raw = (lang || '').trim();
    if (!raw || raw.toLowerCase() === 'follow system' || raw.toLowerCase() === 'auto') {
      return typeof navigator !== 'undefined' && navigator.language ? navigator.language : 'en-US';
    }
    const map: Record<string, string> = {
      english: 'en-US',
      'english (us)': 'en-US',
      'english (uk)': 'en-GB',
      spanish: 'es-ES',
      french: 'fr-FR',
      german: 'de-DE',
      italian: 'it-IT',
      portuguese: 'pt-BR',
      japanese: 'ja-JP',
      chinese: 'zh-CN',
      korean: 'ko-KR'
    };
    return map[raw.toLowerCase()] || raw;
  }

  function stopDictation() {
    if (recognition) {
      const rec = recognition;
      recognition = null;
      try {
        rec.onresult = null;
        rec.onerror = null;
        rec.onend = null;
        rec.stop();
      } catch {
        // ignore stop errors
      }
    }
    recording = false;
  }

  function startDictation() {
    const SpeechRec =
      (window as any).SpeechRecognition || (window as any).webkitSpeechRecognition;
    if (!SpeechRec) {
      store.showToast('Voice dictation requires SpeechRecognition support');
      return;
    }

    stopDictation();

    const rec = new SpeechRec();
    rec.continuous = false;
    rec.interimResults = true;
    rec.lang = resolveSpeechLang(store.settings.language);

    const existing = text;
    dictationBaseText =
      existing.length > 0 && !/\s$/.test(existing) ? `${existing} ` : existing;

    rec.onresult = (event: any) => {
      let transcript = '';
      for (let i = 0; i < event.results.length; i++) {
        const res = event.results[i];
        if (res && res[0]?.transcript) {
          transcript += res[0].transcript;
        }
      }
      text = dictationBaseText + transcript;
      persistDraft(text);
      requestAnimationFrame(() => {
        autoResize();
        detectMention();
      });
    };

    rec.onerror = (event: any) => {
      const code = event?.error;
      if (code && code !== 'aborted' && code !== 'no-speech') {
        store.showToast(`Dictation error: ${code}`);
      }
      recording = false;
      recognition = null;
    };

    rec.onend = () => {
      recording = false;
      recognition = null;
    };

    try {
      recognition = rec;
      recording = true;
      rec.start();
    } catch {
      recording = false;
      recognition = null;
      store.showToast('Could not start voice dictation');
    }
  }

  function toggleDictation() {
    if (recording) {
      stopDictation();
    } else {
      startDictation();
    }
  }

  $effect(() => {
    const count = store.dictationTriggerCount;
    if (count > 0 && count !== lastDictationTrigger) {
      lastDictationTrigger = count;
      if (store.activeView === 'thread') {
        const shouldHandle = isDecision
          ? store.activeDecisionThread !== null
          : isSide
            ? store.activeSideThreadId !== null && store.activeDecisionThread === null
            : store.activeSideThreadId === null && store.activeDecisionThread === null;
        if (shouldHandle) {
          untrack(() => toggleDictation());
        }
      }
    }
  });

  onDestroy(() => {
    stopDictation();
    if (loadedDraftKey) {
      store.setDraft(loadedDraftKey, text);
    }
  });

  async function submit() {
    if (!hasContent || isBusy) return;
    stopDictation();
    const targetThreadId = thread?.id ?? null;
    const keyPrefix = draftPrefix;
    const payload = text;
    const targetBotIds = resolveTargetBotIds(payload);
    text = '';
    if (targetThreadId) store.setDraft(`${keyPrefix}:${targetThreadId}`, '');
    mentionQuery = null;
    mentionStart = -1;
    if (textareaEl) textareaEl.style.height = 'auto';
    if (isDecision) {
      await store.sendDecisionMessage(payload, targetBotIds);
    } else if (isSide) {
      await store.sendSideThreadMessage(payload, targetBotIds);
    } else {
      await store.sendThreadMessage(payload, targetBotIds);
    }
    if (targetThreadId && thread?.id === targetThreadId && !text) {
      const restored = store.getDraft(`${keyPrefix}:${targetThreadId}`);
      if (restored) {
        text = restored;
        requestAnimationFrame(autoResize);
      }
    }
  }

  function handlePaste(e: ClipboardEvent) {
    const files = e.clipboardData?.files;
    if (files && files.length > 0) {
      e.preventDefault();
      store.uploadDroppedFiles(
        files,
        isDecision ? 'decision' : isSide ? 'side-thread' : 'thread'
      );
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (mentionQuery !== null && filteredCandidates.length > 0) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        mentionIndex = (mentionIndex + 1) % filteredCandidates.length;
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        mentionIndex = (mentionIndex - 1 + filteredCandidates.length) % filteredCandidates.length;
        return;
      }
      if (e.key === 'Enter' || e.key === 'Tab') {
        e.preventDefault();
        const picked = filteredCandidates[mentionIndex];
        if (picked) insertMention(picked);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        mentionQuery = null;
        mentionStart = -1;
        return;
      }
    }

    if (store.settings.send_with_cmd_enter) {
      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        submit();
      }
    } else {
      if (e.key === 'Enter' && !e.shiftKey) {
        e.preventDefault();
        submit();
      }
    }
  }
</script>

<div class="thread-composer-outer" class:side-mode={isCompactPane} data-no-selection-comment>
  <div class="thread-composer-inner">
  {#if mentionQuery !== null && filteredCandidates.length > 0}
    <div class="mention-popover" role="listbox">
      <div class="mp-header">Mention a bot</div>
      {#each filteredCandidates as cand, idx (cand.id)}
        <button
          class="mp-row"
          class:active={idx === mentionIndex}
          onmouseenter={() => (mentionIndex = idx)}
          onmousedown={(e) => {
            e.preventDefault();
            insertMention(cand);
          }}
        >
          {#if cand.isAll}
            <span class="mp-all-ico"><AtSign size={14} /></span>
          {:else}
            <BotAvatar shape={cand.shape || 'hexagon'} color={cand.color || '#4d9bff'} size={22} />
          {/if}
          <span class="mp-name">@{cand.label}</span>
          {#if cand.badge}
            <span class="mp-badge" class:invite={!cand.inThread}>{cand.badge}</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}

  {#if replyTo}
    <div class="reply-bar">
      <div class="reply-bar-text">
        <span class="reply-label">Replying to {replyTo.sender_name}</span>
        <span class="reply-snippet">{replyTo.content}</span>
      </div>
      <button
        class="reply-close"
        onclick={() => {
          if (isDecision) store.decisionReplyTo = null;
          else if (isSide) store.sideThreadReplyTo = null;
          else store.threadReplyTo = null;
        }}
        aria-label="Cancel reply"
      >
        <X size={14} />
      </button>
    </div>
  {/if}

  {#if pendingAttachments.length > 0}
    <div class="att-strip">
      {#each pendingAttachments as att (att.id)}
        <div class="att-chip">
          {#if att.is_image}
            <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} class="att-thumb" />
          {:else}
            <FileText size={14} />
          {/if}
          <span class="att-name">{att.original_name}</span>
          <button
            class="att-remove"
            onclick={() =>
              isDecision
                ? store.removeDecisionPendingAttachment(att)
                : isSide
                  ? store.removeSideThreadPendingAttachment(att)
                  : store.removePendingAttachment(att, 'thread')
            }
            aria-label="Remove attachment"
          >
            <X size={12} />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  {#if thread}
    <div class="quick-mentions">
      {#each thread.participants as p (p.bot_id)}
        <button
          class="qm-chip"
          onclick={() => appendQuickMention(p.name)}
          title="Mention @{p.name}"
        >
          <BotAvatar shape={p.shape} color={p.color} size={15} />
          <span>@{p.name}</span>
        </button>
      {/each}
      <button class="qm-chip all-chip" onclick={() => appendQuickMention('all')} title="Notify all bots in thread">
        <span>@all</span>
      </button>
    </div>
  {/if}

  <div class="composer-pill">
    <button
      class="composer-circle"
      title="Attach files"
      onclick={() =>
        isDecision
          ? store.addDecisionFilesFromDialog()
          : isSide
            ? store.addSideThreadFilesFromDialog()
            : store.addThreadFilesFromDialog()
      }
    >
      <Paperclip size={16} strokeWidth={1.9} />
    </button>

    <textarea
      bind:this={textareaEl}
      bind:value={text}
      class="composer-input selectable"
      rows="1"
      placeholder={isDecision
        ? 'Discuss this decision — type @ to tag a bot'
        : isSide
          ? 'Reply in side thread — type @ to tag a bot'
          : thread
            ? `Message #${thread.slug} — type @ to tag a bot`
            : 'Message thread'}
      spellcheck={store.settings.spellcheck}
      oninput={() => {
        autoResize();
        detectMention();
        persistDraft(text);
      }}
      onclick={detectMention}
      onkeydown={handleKeydown}
      onpaste={handlePaste}
    ></textarea>

    <div class="composer-right">
      <button
        class="mic-btn"
        class:recording
        title={recording ? 'Stop dictation (⌘D)' : 'Dictate (⌘D)'}
        aria-label={recording ? 'Stop dictation' : 'Dictate'}
        onclick={toggleDictation}
      >
        <Mic size={16} strokeWidth={1.9} />
      </button>

      {#if isBusy && thread}
        <button
          class="send-circle stop-btn"
          title="Stop generating"
          aria-label="Stop generating"
          onclick={() => store.stopStreaming(thread.id)}
        >
          <Square size={12} fill="currentColor" />
        </button>
      {:else}
        <button
          class="send-circle"
          class:ready={hasContent}
          style:background={hasContent ? threadSwatch.btnBg : undefined}
          style:color={hasContent ? threadSwatch.textOnAccent : undefined}
          disabled={!hasContent}
          title="Send message"
          onclick={submit}
        >
          <ArrowUp size={17} strokeWidth={2.3} />
        </button>
      {/if}
    </div>
  </div>
  </div>
</div>

<style>
  .thread-composer-outer {
    padding: 8px 16px 14px;
    background: linear-gradient(to top, var(--bg-chat) 72%, rgba(18, 18, 18, 0));
    position: relative;
    z-index: 10;
  }

  .thread-composer-inner {
    max-width: 780px;
    margin: 0 auto;
    position: relative;
  }

  .thread-composer-outer.side-mode {
    padding: 6px 14px 12px;
  }

  .thread-composer-outer.side-mode .thread-composer-inner {
    max-width: none;
  }

  .thread-composer-outer.side-mode .mention-popover {
    left: 0;
    width: min(300px, 100%);
  }

  .mention-popover {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 0;
    width: 320px;
    max-height: 240px;
    overflow-y: auto;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.65);
    animation: fade-in 0.1s ease-out;
    z-index: 50;
  }

  .mp-header {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
    padding: 4px 8px 6px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .mp-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 9px;
    border-radius: 9px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .mp-row.active,
  .mp-row:hover {
    background: rgba(255, 255, 255, 0.09);
  }

  .mp-all-ico {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(246, 148, 18, 0.2);
    color: #ffbd59;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .mp-name {
    font-weight: 500;
    color: var(--text-strong);
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mp-badge {
    font-size: 11px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.06);
    padding: 2px 7px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .mp-badge.invite {
    color: #7cc0ff;
    background: rgba(77, 155, 255, 0.14);
  }

  .reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: #1b1b1d;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 11px;
    padding: 7px 12px;
    margin-bottom: 8px;
  }

  .reply-bar-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .reply-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .reply-snippet {
    font-size: 12.5px;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .reply-close {
    color: var(--text-secondary);
    padding: 4px;
    border-radius: 6px;
  }

  .reply-close:hover {
    color: #fff;
    background: rgba(255, 255, 255, 0.08);
  }

  .att-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-bottom: 8px;
  }

  .att-chip {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 9px;
    border-radius: 10px;
    background: #1f1f21;
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 12.5px;
  }

  .att-thumb {
    width: 22px;
    height: 22px;
    object-fit: cover;
    border-radius: 4px;
  }

  .att-name {
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .att-remove {
    color: var(--text-secondary);
    display: flex;
  }

  .quick-mentions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin-bottom: 8px;
  }

  .thread-composer-outer.side-mode .quick-mentions {
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
    padding-bottom: 2px;
  }

  .thread-composer-outer.side-mode .quick-mentions::-webkit-scrollbar {
    display: none;
  }

  .qm-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 26px;
    padding: 2px 10px 2px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .qm-chip:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .qm-chip.all-chip {
    padding: 0 9px;
    color: #ffbd59;
    background: rgba(246, 148, 18, 0.1);
    border-color: rgba(246, 148, 18, 0.22);
  }

  .qm-chip.all-chip:hover {
    background: rgba(246, 148, 18, 0.18);
  }

  .composer-pill {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    background: var(--bg-composer);
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 26px;
    padding: 6px 7px;
    min-height: 46px;
    transition: border-color 0.15s ease;
  }

  .composer-pill:focus-within {
    border-color: rgba(255, 255, 255, 0.22);
  }

  .composer-circle {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: #252527;
    color: #b4b4ba;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .composer-circle:hover {
    background: #303034;
    color: #ffffff;
  }

  .composer-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    resize: none;
    font-family: inherit;
    font-size: 14px;
    line-height: 1.4;
    color: var(--text-strong);
    padding: 6px 0;
    max-height: 45vh;
    overflow-y: auto;
  }

  .composer-input::placeholder {
    color: var(--text-muted);
  }

  .composer-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .mic-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: #242426;
    color: #a4a4aa;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .mic-btn:hover {
    background: #2f2f32;
    color: #ffffff;
  }

  .mic-btn.recording {
    background: rgba(240, 77, 88, 0.24);
    color: #ff5b66;
    animation: mic-pulse 1.3s ease-in-out infinite;
  }

  @keyframes mic-pulse {
    0%, 100% {
      box-shadow: 0 0 0 0 rgba(240, 77, 88, 0.45);
    }
    50% {
      box-shadow: 0 0 0 6px rgba(240, 77, 88, 0);
    }
  }

  .send-circle {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: #2a2a2e;
    color: #707078;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease, transform 0.12s ease;
  }

  .send-circle.ready {
    background: #4d9bff;
    color: #0b0b0c;
  }

  .send-circle.ready:hover {
    filter: brightness(1.08);
  }

  .send-circle.ready:active {
    transform: scale(0.94);
  }

  .send-circle:disabled {
    cursor: default;
  }

  .send-circle.stop-btn {
    background: #e53945;
    color: #ffffff;
  }

  .send-circle.stop-btn:hover {
    filter: brightness(1.08);
  }
</style>
