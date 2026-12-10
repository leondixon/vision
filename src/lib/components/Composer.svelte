<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { Plus, Paperclip, Disc, Mic, ArrowUp, Square, X, FileText, BookOpen, Slash } from 'lucide-svelte';
  import SlashSkillPopover, { type BuiltinSlashCommand } from './SlashSkillPopover.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { appendQuoteToDraft, store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { resolveAttachmentUrl } from '../api';
  import type { Skill } from '../types';

  let text = $state('');
  let plusOpen = $state(false);
  let recording = $state(false);
  let textareaEl: HTMLTextAreaElement | undefined = $state();
  let slashPopover: ReturnType<typeof SlashSkillPopover> | undefined = $state();
  let slashQuery = $state<string | null>(null);
  let slashStart = $state(-1);
  let selectedSkills = $state<Skill[]>([]);

  let recognition: any = null;
  let dictationBaseText = '';
  let lastDictationTrigger = untrack(() => store.dictationTriggerCount);
  let loadedDraftKey: string | null = null;

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#fc2c3e', store.settings.accent));
  const isStreaming = $derived(bot !== null && store.isBotStreaming(bot.id));
  const hasContent = $derived(text.trim().length > 0 || store.pendingAttachments.length > 0);
  const placeholder = $derived(
    store.hasOpenCard
      ? 'Type your answer, or talk about something else'
      : `Message ${bot?.name || 'Bot'}`
  );

  // Restore per-bot draft when active bot changes
  $effect(() => {
    const key = bot ? `bot:${bot.id}` : null;
    if (key !== loadedDraftKey) {
      loadedDraftKey = key;
      text = key ? untrack(() => store.getDraft(key)) : '';
      requestAnimationFrame(autoResize);
    }
  });

  // Insert quoted selection into the bot chat composer
  $effect(() => {
    const q = store.pendingChatQuote;
    if (!q || q.target !== 'bot') return;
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
    if (bot) {
      store.setDraft(`bot:${bot.id}`, nextText);
    }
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

  function autoResize() {
    if (!textareaEl) return;
    textareaEl.style.height = 'auto';
    const maxH = Math.max(260, Math.floor(window.innerHeight * 0.45));
    textareaEl.style.height = Math.min(textareaEl.scrollHeight, maxH) + 'px';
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
    const rawBotLang = (bot?.language || '').trim().toLowerCase();
    const preferredLang =
      rawBotLang && rawBotLang !== 'follow system' && rawBotLang !== 'auto-detect' && rawBotLang !== 'auto'
        ? bot!.language
        : store.settings.language;
    rec.lang = resolveSpeechLang(preferredLang);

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
      requestAnimationFrame(autoResize);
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
      if (store.activeView === 'bot') {
        untrack(() => toggleDictation());
      }
    }
  });

  onDestroy(() => {
    stopDictation();
    if (loadedDraftKey) {
      store.setDraft(loadedDraftKey, text);
    }
  });

  function detectSlash() {
    if (!textareaEl) return;
    const pos = textareaEl.selectionStart ?? text.length;
    const before = text.slice(0, pos);
    const slashMatch = before.match(/(^|[\s([{"'])\/([A-Za-z0-9_-]{0,40})$/);
    if (slashMatch) {
      slashQuery = slashMatch[2] ?? '';
      slashStart = pos - (slashMatch[2]?.length ?? 0) - 1;
      return;
    }
    slashQuery = null;
    slashStart = -1;
  }

  function clearSlashRange(replacement = '') {
    if (!textareaEl) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    const pos = textareaEl.selectionStart ?? text.length;
    const start = slashStart >= 0 ? slashStart : pos;
    text = text.slice(0, start) + replacement + text.slice(pos);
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
    if (cmd.id === 'grill') {
      clearSlashRange('Grill me on edge cases and open decisions before implementing: ');
    } else if (cmd.id === 'plan') {
      clearSlashRange('Investigate read-only first and draft a step-by-step plan: ');
    } else if (cmd.id === 'swarm') {
      clearSlashRange('Break this down into tasks and execute autonomously: ');
    } else if (cmd.id === 'review') {
      clearSlashRange('Review the current diff and summarize risks and test gaps: ');
    } else {
      clearSlashRange('');
      store.showToast('Use /ask-linear inside a Linear-linked chat');
    }
  }

  function toggleSlashPicker() {
    if (slashQuery !== null) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    plusOpen = false;
    slashStart = textareaEl?.selectionStart ?? text.length;
    slashQuery = '';
    textareaEl?.focus();
  }

  async function submit() {
    if (!hasContent || isStreaming) return;
    stopDictation();
    const targetBotId = bot?.id ?? null;
    const payload = text;
    const skillIdsToSend = selectedSkills.map((s) => s.id);
    const modelOverride = store.composerModelOverride || null;
    text = '';
    selectedSkills = [];
    slashQuery = null;
    slashStart = -1;
    if (targetBotId) store.setDraft(`bot:${targetBotId}`, '');
    if (textareaEl) textareaEl.style.height = 'auto';
    await store.sendMessage(payload, {
      model_override: modelOverride,
      skill_ids: skillIdsToSend
    });
    if (targetBotId && bot?.id === targetBotId && !text) {
      const restored = store.getDraft(`bot:${targetBotId}`);
      if (restored) {
        text = restored;
        requestAnimationFrame(autoResize);
      }
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (slashQuery !== null && slashPopover?.handleKeydown(e)) {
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

  function handlePaste(e: ClipboardEvent) {
    const files = e.clipboardData?.files;
    if (files && files.length > 0) {
      e.preventDefault();
      store.uploadDroppedFiles(files, 'bot');
    }
  }
</script>

<svelte:window onclick={() => (plusOpen = false)} />

<div class="composer-outer">
  <SlashSkillPopover
    bind:this={slashPopover}
    open={slashQuery !== null}
    query={slashQuery ?? ''}
    hasLinkedLinearTicket={false}
    selectedSkillIds={selectedSkills.map((s) => s.id)}
    onSelectSkill={handleSelectSkill}
    onSelectCommand={handleSelectCommand}
    onClose={() => {
      slashQuery = null;
      slashStart = -1;
    }}
  />

  {#if selectedSkills.length > 0}
    <div class="skill-strip" role="list" aria-label="Attached slash skills">
      {#each selectedSkills as sk (sk.id)}
        <span class="skill-chip" role="listitem" title={sk.description || sk.name}>
          <BookOpen size={11} />
          <span>/{sk.name}</span>
          <button
            type="button"
            class="skill-remove"
            aria-label={`Remove /${sk.name} skill`}
            onclick={() => removeSelectedSkill(sk.id)}
          >
            <X size={10.5} />
          </button>
        </span>
      {/each}
    </div>
  {/if}

  {#if store.replyTo}
    <div class="reply-bar">
      <div class="reply-bar-text">
        <span class="reply-label">Replying to {store.replyTo.role === 'user' ? 'yourself' : bot?.name}</span>
        <span class="reply-snippet">{store.replyTo.content}</span>
      </div>
      <button class="reply-close" onclick={() => (store.replyTo = null)} aria-label="Cancel reply">
        <X size={14} />
      </button>
    </div>
  {/if}

  {#if store.pendingAttachments.length > 0}
    <div class="att-strip">
      {#each store.pendingAttachments as att (att.id)}
        <div class="att-chip">
          {#if att.is_image}
            <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} class="att-thumb" />
          {:else}
            <FileText size={14} />
          {/if}
          <span class="att-name">{att.original_name}</span>
          <button
            class="att-remove"
            onclick={() => store.removePendingAttachment(att, 'bot')}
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
      placeholder={`${placeholder} — type / for skills`}
      spellcheck={store.settings.spellcheck}
      oninput={() => {
        autoResize();
        detectSlash();
        persistDraft(text);
      }}
      onclick={detectSlash}
      onkeydown={handleKeydown}
      onpaste={handlePaste}
    ></textarea>

    <div class="composer-bar">
      <div class="composer-left">
        <div class="plus-anchor">
          <button
            type="button"
            class="composer-circle"
            title="Add files or teach a task"
            aria-label="Add files or teach a task"
            onclick={(e) => {
              e.stopPropagation();
              plusOpen = !plusOpen;
            }}
          >
            <Plus size={14} strokeWidth={2} />
          </button>

          {#if plusOpen}
            <div
              class="composer-menu"
              role="menu"
              tabindex="-1"
              onclick={(e) => e.stopPropagation()}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  plusOpen = false;
                }
              }}
            >
              <button
                type="button"
                class="cmenu-item"
                onclick={() => {
                  plusOpen = false;
                  store.addFilesFromDialog();
                }}
              >
                <Paperclip size={15} />
                <span>Attach files</span>
              </button>
              <button
                type="button"
                class="cmenu-item"
                onclick={() => {
                  plusOpen = false;
                  store.teachTaskOpen = true;
                }}
              >
                <Disc size={15} color="#f04d58" />
                <span>Teach a task</span>
              </button>
            </div>
          {/if}
        </div>

        <button
          type="button"
          class="composer-circle"
          class:active={slashQuery !== null}
          title="Slash skills & commands (/)"
          aria-label="Open slash skills and commands"
          aria-expanded={slashQuery !== null}
          onclick={toggleSlashPicker}
        >
          <Slash size={12.5} strokeWidth={2.2} />
        </button>

        <ModelPickerMenu />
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

        {#if isStreaming && bot}
          <button
            type="button"
            class="action-circle stop-btn"
            title="Stop generating"
            aria-label="Stop generating"
            onclick={() => store.stopStreaming(bot.id)}
          >
            <Square size={13} fill="currentColor" />
          </button>
        {:else if hasContent}
          <button
            type="button"
            class="action-circle"
            style:background={swatch.btnBg}
            style:color={swatch.textOnAccent}
            title="Send message"
            aria-label="Send message"
            onclick={submit}
          >
            <ArrowUp size={17} strokeWidth={2.3} />
          </button>
        {:else}
          <button
            type="button"
            class="action-circle"
            style:background={swatch.btnBg}
            style:color={swatch.textOnAccent}
            title="Start voice chat"
            aria-label="Start voice chat"
            onclick={() => (store.voiceOverlayOpen = true)}
          >
          <!-- Authentic 5-bar waveform icon matching Grok Bot -->
          <svg width="18" height="18" viewBox="0 0 20 20" fill="none" aria-hidden="true">
            <rect x="3" y="8" width="2" height="4" rx="1" fill="currentColor" />
            <rect x="6.5" y="5" width="2" height="10" rx="1" fill="currentColor" />
            <rect x="10" y="3" width="2" height="14" rx="1" fill="currentColor" />
            <rect x="13.5" y="5.5" width="2" height="9" rx="1" fill="currentColor" />
            <rect x="17" y="8" width="2" height="4" rx="1" fill="currentColor" />
          </svg>
        </button>
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .composer-outer {
    padding: 8px 16px 14px;
    background: linear-gradient(to top, var(--bg-chat) 72%, rgba(18, 18, 18, 0));
    position: relative;
    z-index: 10;
  }

  .reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: #1b1b1c;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 12px;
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

  .skill-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 7px;
  }

  .skill-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 4px 0 7px;
    border-radius: 5px;
    border: 1px solid rgba(16, 185, 129, 0.32);
    background: rgba(16, 185, 129, 0.13);
    color: #34d399;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    font-weight: 600;
  }

  :global(:root[data-theme='light']) .skill-chip {
    color: #047857;
  }

  .skill-remove {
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

  .skill-remove:hover {
    opacity: 1;
    background: rgba(255, 255, 255, 0.12);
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

  .plus-anchor {
    position: relative;
    flex-shrink: 0;
  }

  .composer-circle {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .composer-circle:hover,
  .composer-circle.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .composer-menu {
    position: absolute;
    bottom: 44px;
    left: 0;
    width: 196px;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    animation: fade-in 0.12s ease-out;
  }

  .cmenu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 9px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .cmenu-item:hover {
    background: rgba(255, 255, 255, 0.08);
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

  .action-circle {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: transform 0.12s ease, filter 0.12s ease;
  }

  .action-circle:hover {
    filter: brightness(1.08);
  }

  .action-circle:active {
    transform: scale(0.94);
  }

  .action-circle.stop-btn {
    background: #e53945;
    color: #ffffff;
  }
</style>
