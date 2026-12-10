<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { Plus, Mic, ArrowUp, Square, X, FileText, AtSign, Folder, Hash, Ticket, BookOpen, Slash } from 'lucide-svelte';
  import UniversalMentionPopover from './UniversalMentionPopover.svelte';
  import SlashSkillPopover, { type BuiltinSlashCommand } from './SlashSkillPopover.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { appendQuoteToDraft, store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { resolveAttachmentUrl } from '../api';
  import { parseTicketRefLabel } from '../markdown';
  import type { ContextRef, Skill, Thread } from '../types';

  interface Props {
    thread?: Thread | null;
    mode?: 'main' | 'side' | 'decision';
  }

  let { thread: threadProp = undefined, mode = 'main' }: Props = $props();

  let text = $state('');
  let recording = $state(false);
  let textareaEl: HTMLTextAreaElement | undefined = $state();
  let mentionPopover: ReturnType<typeof UniversalMentionPopover> | undefined = $state();
  let slashPopover: ReturnType<typeof SlashSkillPopover> | undefined = $state();
  let mentionQuery = $state<string | null>(null);
  let mentionStart = $state<number>(-1);
  let slashQuery = $state<string | null>(null);
  let slashStart = $state<number>(-1);
  let contextRefs = $state<ContextRef[]>([]);
  let selectedSkills = $state<Skill[]>([]);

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
  const threadSwatch = $derived(getEffectiveSwatch('#5e6ad2', store.settings.accent));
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
      contextRefs = [];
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
    const slashMatch = before.match(/(^|[\s([{"'])\/([A-Za-z0-9_-]{0,40})$/);
    if (slashMatch) {
      const rawQuery = slashMatch[2] ?? '';
      slashQuery = rawQuery;
      slashStart = pos - rawQuery.length - 1;
      mentionQuery = null;
      mentionStart = -1;
      return;
    }
    slashQuery = null;
    slashStart = -1;

    const match = before.match(/(^|[\s([{"'])@([^\s@\n]{0,40})$/);
    if (match) {
      const rawQuery = match[2] ?? '';
      mentionQuery = rawQuery;
      mentionStart = pos - rawQuery.length - 1;
      return;
    }
    mentionQuery = null;
    mentionStart = -1;
  }

  function clearSlashRange(replacement = '') {
    if (!textareaEl) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    const pos = textareaEl.selectionStart ?? text.length;
    const start = slashStart >= 0 ? slashStart : pos;
    const next = text.slice(0, start) + replacement + text.slice(pos);
    text = next;
    persistDraft(text);
    slashQuery = null;
    slashStart = -1;
    requestAnimationFrame(() => {
      if (!textareaEl) return;
      const cursor = start + replacement.length;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
      autoResize();
    });
  }

  function handleSelectSkill(skill: Skill) {
    if (!selectedSkills.some((s) => s.id === skill.id)) {
      selectedSkills = [...selectedSkills, skill];
    }
    clearSlashRange('');
  }

  function removeSelectedSkill(skillId: string) {
    selectedSkills = selectedSkills.filter((s) => s.id !== skillId);
  }

  function handleSelectCommand(cmd: BuiltinSlashCommand) {
    if (cmd.id === 'review') {
      clearSlashRange('');
      if (thread) store.openThreadPrGuide(thread.id);
      return;
    }
    if (cmd.id === 'ask-linear') {
      clearSlashRange('');
      if (thread?.linear_issue_id) {
        store.triggerAskTeamOnLinear();
      } else {
        store.showToast('Link a Linear ticket first to ask teammates on Linear');
      }
      return;
    }
    if (cmd.id === 'grill') {
      clearSlashRange('Grill me on edge cases, assumptions, and open decisions before implementing: ');
    } else if (cmd.id === 'plan') {
      clearSlashRange('Investigate read-only first and draft a concrete step-by-step plan before editing: ');
    } else if (cmd.id === 'swarm') {
      clearSlashRange('Decompose this into parallel tasks and execute autonomously as a swarm: ');
    }
  }

  function toggleSlashPicker() {
    if (slashQuery !== null) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    mentionQuery = null;
    mentionStart = -1;
    slashStart = textareaEl?.selectionStart ?? text.length;
    slashQuery = '';
    textareaEl?.focus();
  }

  function insertTokenAtMention(token: string) {
    if (!textareaEl) return;
    const pos = textareaEl.selectionStart ?? text.length;
    const start = mentionStart >= 0 ? mentionStart : pos;
    const next = text.slice(0, start) + token + text.slice(pos);
    text = next;
    persistDraft(text);
    mentionQuery = null;
    mentionStart = -1;
    requestAnimationFrame(() => {
      if (!textareaEl) return;
      const cursor = start + token.length;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
      autoResize();
    });
  }

  function handleSelectContextRef(ref: ContextRef) {
    if (!contextRefs.some((r) => r.kind === ref.kind && r.id === ref.id)) {
      contextRefs = [...contextRefs, ref];
    }
    insertTokenAtMention(`@${ref.label} `);
  }

  function removeContextRef(ref: ContextRef) {
    contextRefs = contextRefs.filter((r) => !(r.kind === ref.kind && r.id === ref.id));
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
    const refsToSend = [...contextRefs];
    const skillIdsToSend = selectedSkills.map((s) => s.id);
    const modelOverride = store.composerModelOverride || null;
    text = '';
    contextRefs = [];
    selectedSkills = [];
    if (targetThreadId) store.setDraft(`${keyPrefix}:${targetThreadId}`, '');
    mentionQuery = null;
    mentionStart = -1;
    slashQuery = null;
    slashStart = -1;
    if (textareaEl) textareaEl.style.height = 'auto';
    const turnOpts = { model_override: modelOverride, skill_ids: skillIdsToSend };
    if (isDecision) {
      await store.sendDecisionMessage(payload, [], refsToSend, turnOpts);
    } else if (isSide) {
      await store.sendSideThreadMessage(payload, [], refsToSend, turnOpts);
    } else {
      await store.sendThreadMessage(payload, [], refsToSend, turnOpts);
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
    if (slashQuery !== null && slashPopover?.handleKeydown(e)) {
      return;
    }
    if (mentionQuery !== null && mentionPopover?.handleKeydown(e)) {
      return;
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
  <UniversalMentionPopover
    bind:this={mentionPopover}
    open={mentionQuery !== null}
    query={mentionQuery ?? ''}
    {thread}
    onSelectRef={handleSelectContextRef}
    onClose={() => {
      mentionQuery = null;
      mentionStart = -1;
    }}
  />

  <SlashSkillPopover
    bind:this={slashPopover}
    open={slashQuery !== null}
    query={slashQuery ?? ''}
    hasLinkedLinearTicket={Boolean(thread?.linear_issue_id)}
    selectedSkillIds={selectedSkills.map((s) => s.id)}
    onSelectSkill={handleSelectSkill}
    onSelectCommand={handleSelectCommand}
    onClose={() => {
      slashQuery = null;
      slashStart = -1;
    }}
  />

  {#if selectedSkills.length > 0 || contextRefs.length > 0}
    <div class="ctx-refs-strip" role="list" aria-label="Attached skills and context references">
      {#each selectedSkills as sk (sk.id)}
        <span class="ctx-ref-chip kind-skill" role="listitem">
          <span class="ctx-skill-label" title={sk.description || sk.name}>
            <BookOpen size={11} class="ref-ico" />
            <span>/{sk.name}</span>
          </span>
          <button
            type="button"
            class="ctx-ref-remove"
            aria-label={`Remove /${sk.name} skill`}
            onclick={() => removeSelectedSkill(sk.id)}
          >
            <X size={10.5} />
          </button>
        </span>
      {/each}
      {#each contextRefs as ref (`${ref.kind}:${ref.id}`)}
        {@const ticket = ref.kind === 'ticket' ? parseTicketRefLabel(ref) : null}
        {@const chipTooltip =
          ticket
            ? `${ticket.code}${ticket.title ? ` — ${ticket.title}` : ''}`
            : ref.subtitle
              ? `${ref.label} — ${ref.subtitle}`
              : ref.label}
        <span class="ctx-ref-chip kind-{ref.kind}" role="listitem">
          <button
            type="button"
            class="ctx-ref-open"
            title={`Preview ${chipTooltip}`}
            onclick={() => store.openContextPreview(ref)}
          >
            {#if ref.kind === 'project'}
              <Folder size={11} class="ref-ico" />
              <span class="ref-name">{ref.label}</span>
            {:else if ticket}
              <Ticket size={11} class="ref-ico" />
              <span class="ref-id">{ticket.code}</span>
              {#if ticket.title}
                <span class="ref-sep" aria-hidden="true">·</span>
                <span class="ref-title">{ticket.title}</span>
              {/if}
            {:else if ref.kind === 'chat'}
              <Hash size={11} class="ref-ico" />
              <span class="ref-name">{ref.subtitle || ref.label}</span>
            {:else}
              <AtSign size={11} class="ref-ico" />
              <span class="ref-name">{ref.label}</span>
            {/if}
          </button>
          <button
            type="button"
            class="ctx-ref-remove"
            aria-label={`Remove ${ticket ? ticket.code : ref.label} context`}
            onclick={() => removeContextRef(ref)}
          >
            <X size={10.5} />
          </button>
        </span>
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

  <div class="composer-pill">
    <textarea
      bind:this={textareaEl}
      bind:value={text}
      class="composer-input selectable"
      rows="1"
      placeholder={isDecision
        ? 'Discuss this decision — type @ for context, / for skills'
        : isSide
          ? 'Reply in side thread — type @ for context, / for skills'
          : thread
            ? `Message #${thread.slug} — type @ for context, / for skills`
            : 'Message chat'}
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

    <div class="composer-bar">
      <div class="composer-left">
        <button
          type="button"
          class="composer-tool-btn"
          title="Attach files"
          aria-label="Attach files"
          onclick={() =>
            isDecision
              ? store.addDecisionFilesFromDialog()
              : isSide
                ? store.addSideThreadFilesFromDialog()
                : store.addThreadFilesFromDialog()
          }
        >
          <Plus size={14} strokeWidth={2} />
        </button>

        <button
          type="button"
          class="composer-tool-btn"
          class:active={slashQuery !== null}
          title="Slash skills & commands (/)"
          aria-label="Open slash skills and commands"
          aria-expanded={slashQuery !== null}
          onclick={toggleSlashPicker}
        >
          <Slash size={12.5} strokeWidth={2.2} />
        </button>

        <ModelPickerMenu compact={isCompactPane} />
      </div>

      <div class="composer-right">
        <button
          type="button"
          class="mic-btn"
          class:recording
          title={recording ? 'Stop dictation (⌘D)' : 'Dictate (⌘D)'}
          aria-label={recording ? 'Stop dictation' : 'Dictate'}
          onclick={toggleDictation}
        >
          <Mic size={15} strokeWidth={1.9} />
        </button>

        {#if isBusy && thread}
          <button
            type="button"
            class="send-circle stop-btn"
            title="Stop generating"
            aria-label="Stop generating"
            onclick={() => store.stopStreaming(thread.id)}
          >
            <Square size={11.5} fill="currentColor" />
          </button>
        {:else}
          <button
            type="button"
            class="send-circle"
            class:ready={hasContent}
            style:background={hasContent ? threadSwatch.btnBg : undefined}
            style:color={hasContent ? threadSwatch.textOnAccent : undefined}
            disabled={!hasContent}
            title="Send message"
            aria-label="Send message"
            onclick={submit}
          >
            <ArrowUp size={16} strokeWidth={2.3} />
          </button>
        {/if}
      </div>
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

  .ctx-refs-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 7px;
  }

  .ctx-ref-chip {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    height: 23px;
    padding: 0 4px 0 6px;
    border-radius: 5px;
    font-size: 11.5px;
    font-weight: 500;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .ctx-ref-open {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    height: 100%;
    padding: 0 2px 0 0;
    border: none;
    background: transparent;
    color: inherit;
    font-size: inherit;
    font-weight: inherit;
    cursor: pointer;
  }

  .ctx-ref-open:hover {
    text-decoration: underline;
  }

  .ctx-ref-open :global(.ref-ico) {
    flex-shrink: 0;
  }

  .ctx-ref-open .ref-id {
    flex-shrink: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    font-weight: 600;
  }

  .ctx-ref-open .ref-sep {
    flex-shrink: 0;
    opacity: 0.48;
  }

  .ctx-ref-open .ref-title {
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 450;
    opacity: 0.9;
  }

  .ctx-ref-open .ref-name {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-ref-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.14);
    border-color: rgba(94, 106, 210, 0.34);
    color: #a5aeff;
  }

  .ctx-ref-chip.kind-project {
    background: rgba(16, 185, 129, 0.12);
    border-color: rgba(16, 185, 129, 0.3);
    color: #34d399;
  }

  .ctx-ref-chip.kind-chat {
    background: rgba(56, 189, 248, 0.12);
    border-color: rgba(56, 189, 248, 0.3);
    color: #7dd3fc;
  }

  .ctx-ref-chip.kind-person {
    background: rgba(148, 163, 184, 0.14);
    border-color: rgba(148, 163, 184, 0.3);
    color: #cbd5e1;
  }

  .ctx-ref-chip.kind-skill {
    background: rgba(16, 185, 129, 0.13);
    border-color: rgba(16, 185, 129, 0.32);
    color: #34d399;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-skill {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  .ctx-skill-label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    font-weight: 600;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.1);
    border-color: rgba(94, 106, 210, 0.3);
    color: #4650b5;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-project {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-chat {
    background: rgba(14, 165, 233, 0.1);
    border-color: rgba(14, 165, 233, 0.3);
    color: #0369a1;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-person {
    background: rgba(100, 116, 139, 0.1);
    border-color: rgba(100, 116, 139, 0.28);
    color: #334155;
  }

  .ctx-ref-remove {
    flex-shrink: 0;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    border: none;
    background: transparent;
    color: inherit;
    opacity: 0.7;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .ctx-ref-remove:hover {
    opacity: 1;
    background: rgba(255, 255, 255, 0.12);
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

  .composer-pill {
    display: flex;
    flex-direction: column;
    gap: 6px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 10px 11px 8px;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
  }

  .composer-pill:focus-within {
    border-color: rgba(94, 106, 210, 0.5);
    box-shadow: 0 0 0 2px rgba(94, 106, 210, 0.12);
  }

  .composer-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .composer-left {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .composer-tool-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .composer-tool-btn:hover,
  .composer-tool-btn.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .composer-input {
    width: 100%;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    resize: none;
    font-family: inherit;
    font-size: 13.5px;
    line-height: 1.45;
    color: var(--text-strong);
    padding: 0 2px;
    min-height: 22px;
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
