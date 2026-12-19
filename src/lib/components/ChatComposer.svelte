<script lang="ts">
  import { onDestroy, untrack, type Snippet } from 'svelte';
  import { ArrowUp, ExternalLink, Plus, Sparkles, Square, X, Clock, Users } from 'lucide-svelte';
  import BranchPickerMenu from './BranchPickerMenu.svelte';
  import ContextWindowPopover from './ContextWindowPopover.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import ClankLogoBackdrop from './composer/ClankLogoBackdrop.svelte';
  import ComposerPlusMenu from './composer/ComposerPlusMenu.svelte';
  import ContextAttachmentStrip from './composer/ContextAttachmentStrip.svelte';
  import LinearMentionMenu from './composer/LinearMentionMenu.svelte';
  import QueuedMessagesTray from './composer/QueuedMessagesTray.svelte';
  import RepoPickerMenu from './composer/RepoPickerMenu.svelte';
  import SlashCommandMenu from './composer/SlashCommandMenu.svelte';
  import type { ComposerAttachment } from './composer/types';
  import { IconButton, Spinner } from './ui';
  import { api } from '../api';
  import {
    buildTicketClaudeDesktopPrompt,
    detectContextArtifactRequirement
  } from '../claudeDesktop';
  import {
    applyLinearMentionSelection,
    buildLinearContextItem,
    buildPendingLinearContextItem,
    extractLinearPreviewFromContextItem,
    filterLinearIssues,
    findRichUrlAtOffset,
    issueCode,
    issueToPreviewData,
    matchAtTrigger,
    mergeAndRankLinearIssues,
    replaceLinearIssueUrlsInText,
    tokenizeComposerRichText,
    type LinearIssuePreviewData
  } from '../linearMentions';
  import type { QueuedMessage } from '../messageQueue';
  import {
    applySlashSkillSelection,
    filterSlashSkills,
    hasClankSkillSegment,
    isClankSkillName,
    matchSlashTrigger
  } from '../slashSkills';
  import { getSideChatDraftKey, insertInlineQuote } from '../sideChat';
  import { store } from '../stores/app.svelte';
  import {
    clearComposerDraft,
    getComposerDraftKey,
    loadComposerDraft,
    saveComposerDraft
  } from '../uiState';
  import type { AttachedContextItem, Attachment, LinearIssue, SkillInfo } from '../types';

  interface Props {
    placeholder?: string;
    autofocus?: boolean;
    /** Fired right after the user submits (send or queue) so the transcript can follow. */
    onSent?: () => void;
    /** Chat this composer targets; defaults to the active chat (split view mounts one per pane). */
    chatId?: string;
    /**
     * `'sidechat'` keeps the exact main composer chrome without workspace/model/queue extras.
     * `'bot'` keeps the same shell, input and send button but is driven entirely by props:
     * no chat store, attachments, menus, pickers or global composer events.
     */
    mode?: 'chat' | 'sidechat' | 'bot';
    /** Bot mode: localStorage draft slot (e.g. `team:all`); omitted means the draft is not persisted. */
    draftKey?: string | null;
    /** Bot mode: return `false` (or throw) to keep the draft; anything else clears it and fires `onSent`. */
    onSubmit?: (text: string) => Promise<boolean | void> | boolean | void;
    /** Bot mode: external sending state; blocks submit and shows the spinner. */
    busy?: boolean;
    /** Bot mode: external running state; with `onStop` shows the stop button and arms Esc-Esc to stop. */
    streaming?: boolean;
    onStop?: () => void;
    /** Bot mode: disables the textarea and submit. */
    disabled?: boolean;
    /** Bot mode: textarea label; defaults to the placeholder. */
    ariaLabel?: string;
    /** Bot mode: optional controls rendered on the left of the composer bar. */
    leftContent?: Snippet;
  }

  let {
    placeholder = 'Reply...',
    autofocus = false,
    onSent,
    chatId,
    mode = 'chat',
    draftKey: botDraftKey = null,
    onSubmit,
    busy = false,
    streaming = false,
    onStop,
    disabled = false,
    ariaLabel,
    leftContent
  }: Props = $props();

  const isSideChat = $derived(mode === 'sidechat');
  const isBot = $derived(mode === 'bot');
  const isMainChat = $derived(mode === 'chat');
  const isInlineBot = $derived(isBot && !leftContent);
  // Side chats have no queue, and a stoppable bot behaves the same: while running, stop replaces send.
  const blocksWhileStreaming = $derived(isSideChat || (isBot && Boolean(onStop)));
  const targetChatId = $derived<string | null>(
    isBot ? null : isSideChat ? store.activeSideChatId : (chatId ?? store.activeChatId)
  );
  const draftKey = $derived<string | null>(
    isBot
      ? botDraftKey || null
      : isSideChat
        ? (store.activeSideChatId ?? getSideChatDraftKey(store.pendingSideChat?.parentChatId))
        : targetChatId
  );
  const isPaneComposer = $derived(isMainChat && Boolean(chatId) && chatId !== store.activeChatId);

  function initialDraftKey(): string | null {
    if (mode === 'bot') return botDraftKey || null;
    return mode === 'sidechat'
      ? (store.activeSideChatId ?? getSideChatDraftKey(store.pendingSideChat?.parentChatId))
      : (chatId ?? store.activeChatId);
  }

  // A null key maps to the new-chat draft slot, which a bot composer must never read or write.
  function persistsDraft(key: string | null): boolean {
    return mode !== 'bot' || Boolean(key);
  }

  function loadDraftFor(key: string | null): string {
    return persistsDraft(key) ? loadComposerDraft(key) : '';
  }

  function saveDraftFor(key: string | null, text: string) {
    if (persistsDraft(key)) saveComposerDraft(key, text);
  }

  let draftChatId = $state<string | null>(untrack(initialDraftKey));
  let lastNewChatVersion = $state(untrack(() => store.newChatSessionVersion));
  let lastPendingSideChat = $state(
    untrack(() => (mode === 'sidechat' ? store.pendingSideChat : null))
  );
  let draft = $state(loadDraftFor(untrack(initialDraftKey)));
  let picking = $state(false);
  let submitting = $state(false);
  let shellEl = $state<HTMLDivElement | null>(null);
  let shellWidth = $state(0);
  let isMultiline = $state(false);
  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let highlightBackdropEl = $state<HTMLDivElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);
  let slashCursorPos = $state(0);
  let composerSelection: { start: number; end: number } | null = null;
  let slashSelectedIndex = $state(0);
  let slashDismissedKey = $state<string | null>(null);
  let wasSlashMenuOpen = false;
  let atSelectedIndex = $state(0);
  let atDismissedKey = $state<string | null>(null);
  let wasAtMenuOpen = false;
  let nextAttSeq = 0;
  let queueAnnouncement = $state('');
  let lastQueueCount: number | null = null;
  let stopArmed = $state(false);
  let stopArmTimer: ReturnType<typeof setTimeout> | null = null;

  // Two composers can be mounted at once (split view), so every id-referenced element is per-instance.
  const uid = $props.id();
  const sendHintId = `composer-send-hint-${uid}`;
  const streamingHintId = `composer-streaming-hint-${uid}`;
  const slashListboxId = `slash-skills-listbox-${uid}`;
  const slashOptionId = (idx: number) => `slash-skill-option-${uid}-${idx}`;
  const slashMenuKey = `slash-skills-${uid}`;
  const atListboxId = `linear-mentions-listbox-${uid}`;
  const atOptionId = (idx: number) => `linear-mention-option-${uid}-${idx}`;
  const atMenuKey = `linear-mentions-${uid}`;

  const STOP_CONFIRM_MS = 2000;
  const LARGE_PASTE_CHARS = 2000;
  const LINEAR_SEARCH_DEBOUNCE_MS = 220;

  let linearSearchQuery = $state('');
  let linearSearchIssues = $state<LinearIssue[]>([]);
  let linearSearchPool = $state<LinearIssue[]>([]);
  let linearSearchPending = $state(false);
  let linearSearchLoading = $state(false);
  let linearSearchError = $state<string | null>(null);
  let linearSearchSeq = 0;
  // In Electron the native menu owns ⌘. (Stop Generation); only the web build handles it here.
  const handlesStopShortcut = typeof window !== 'undefined' && !window.clankers?.onMenuCommand;
  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
  const stopShortcutLabel = isMac ? '⌘.' : 'Ctrl+.';
  const attachShortcutLabel = isMac ? '⌘U' : 'Ctrl+U';
  const attachKeyShortcuts = isMac ? 'Meta+U' : 'Control+U';

  const pendingItems = $derived(isBot ? [] : store.getPendingAttachments(draftKey));
  const uploading = $derived(pendingItems.some((item) => item.uploading));
  const readyAttachments = $derived(
    pendingItems
      .map((item) => item.attachment)
      .filter((a): a is Attachment => a !== null)
  );
  const isStreaming = $derived(
    isBot
      ? streaming
      : isSideChat
        ? store.isActiveSideChatStreaming
        : store.isChatStreaming(targetChatId)
  );
  const isCreating = $derived(
    isBot
      ? false
      : isSideChat
        ? !targetChatId && store.creatingSideChat
        : !targetChatId && store.creatingChat
  );
  const isBusy = $derived(isCreating || submitting || (isBot && busy));
  const isDisabled = $derived(isBot && disabled);
  const paneContextItems = $derived(!isMainChat ? [] : store.getPendingContextItems(targetChatId));
  const hasContent = $derived(
    draft.trim().length > 0 ||
      readyAttachments.length > 0 ||
      paneContextItems.length > 0
  );
  const canSend = $derived(
    !isDisabled && !isBusy && !uploading && hasContent && (!blocksWhileStreaming || !isStreaming)
  );
  const queuedMessages = $derived(!isMainChat ? [] : store.getQueuedMessages(targetChatId));
  const effectivePlaceholder = $derived(
    isMainChat && isStreaming ? 'Queue a follow-up…' : placeholder
  );
  const canStop = $derived(!isBot || Boolean(onStop));
  const sendLabel = $derived(
    isBusy
      ? isBot
        ? 'Sending…'
        : isSideChat
          ? 'Starting side chat…'
          : 'Creating chat…'
      : isSideChat
        ? 'Send side chat message'
        : 'Send message'
  );
  const sendHint = $derived(
    store.settings.send_with_cmd_enter
      ? 'Command Enter sends, Enter adds a newline.'
      : 'Enter sends, Shift Enter adds a newline.'
  );
  const canStartSideChat = $derived(Boolean(targetChatId));

  // Announce only queue growth; a live region on the whole list re-reads every item.
  $effect(() => {
    const count = queuedMessages.length;
    if (lastQueueCount !== null && count > lastQueueCount) {
      queueAnnouncement = `Message queued (${count})`;
    }
    lastQueueCount = count;
  });

  const slashMatch = $derived(!isMainChat ? null : matchSlashTrigger(draft, slashCursorPos));
  const slashMatchKey = $derived(slashMatch ? `${slashMatch.start}:${slashMatch.query}` : null);
  const slashMenuOpen = $derived(slashMatch !== null && slashMatchKey !== slashDismissedKey);
  const filteredSlashSkills = $derived(
    slashMatch ? filterSlashSkills(store.skills, slashMatch.query) : []
  );
  const activeSlashSkill = $derived(
    filteredSlashSkills[slashSelectedIndex] ?? filteredSlashSkills[0] ?? null
  );

  const atMatch = $derived(!isMainChat ? null : matchAtTrigger(draft, slashCursorPos));
  const atMatchKey = $derived(atMatch ? `${atMatch.start}:${atMatch.query}` : null);
  const atMenuOpen = $derived(!slashMenuOpen && atMatch !== null && atMatchKey !== atDismissedKey);
  const linearNeedsSetup = $derived(
    Boolean(
      (store.externalStatus && !store.externalStatus.linear.configured) ||
        (store.linearIssuesError && /not configured|LINEAR_API_KEY/i.test(store.linearIssuesError)) ||
        (linearSearchError && /not configured|LINEAR_API_KEY/i.test(linearSearchError))
    )
  );
  const atQueryTrimmed = $derived(atMatch?.query.trim() ?? '');
  const filteredLinearIssues = $derived.by(() => {
    if (!atMatch) return [];
    if (!atQueryTrimmed) return store.linearIssues;
    if (linearSearchQuery === atQueryTrimmed.toLowerCase()) {
      return mergeAndRankLinearIssues(store.linearIssues, linearSearchIssues, atQueryTrimmed);
    }
    if (linearSearchPool.length > 0) {
      return filterLinearIssues([...linearSearchPool, ...store.linearIssues], atQueryTrimmed);
    }
    return filterLinearIssues(store.linearIssues, atQueryTrimmed);
  });
  const linearMentionSearching = $derived(
    Boolean(atQueryTrimmed && (linearSearchPending || linearSearchLoading))
  );
  const linearMentionError = $derived(
    atQueryTrimmed ? (linearSearchError ?? store.linearIssuesError) : store.linearIssuesError
  );
  const activeLinearIssue = $derived(
    filteredLinearIssues[atSelectedIndex] ?? filteredLinearIssues[0] ?? null
  );

  const knownLinearPreviews = $derived.by(() => {
    const map = new Map<string, LinearIssuePreviewData>();
    if (!isMainChat) return map;
    for (const item of paneContextItems) {
      if (item.kind !== 'linear') continue;
      const preview = extractLinearPreviewFromContextItem(item);
      if (preview.code) map.set(preview.code, preview);
    }
    for (const issue of store.linearIssues) {
      const code = issueCode(issue);
      if (code && !map.has(code)) {
        map.set(code, issueToPreviewData(issue));
      }
    }
    return map;
  });

  const draftSegments = $derived(
    tokenizeComposerRichText(
      draft,
      isMainChat ? store.skills : [],
      isMainChat ? knownLinearPreviews : new Map()
    )
  );
  const hasUsedSkills = $derived(isMainChat && draftSegments.some((seg) => Boolean(seg.skill)));
  const hasClankSkill = $derived(isMainChat && hasClankSkillSegment(draftSegments));
  const hasRichHighlights = $derived(
    draftSegments.some((seg) => Boolean(seg.skill || seg.linear || seg.quote || seg.link))
  );

  const composerProjectId = $derived(
    isMainChat ? (store.activeChat?.project_id ?? store.pendingProjectId ?? null) : null
  );

  $effect(() => {
    if (composerProjectId) {
      void store.refreshProjectArtifactHint(composerProjectId);
    }
  });

  const artifactContextMatch = $derived(
    isMainChat
      ? detectContextArtifactRequirement(paneContextItems, {
          projectUsesClaudeArtifacts: store.projectUsesClaudeArtifacts(composerProjectId)
        })
      : null
  );

  async function sendArtifactContextToClaudeDesktop() {
    if (!artifactContextMatch) return;
    const { preview, detection } = artifactContextMatch;
    const project = composerProjectId
      ? store.projects.find((p) => p.id === composerProjectId) ?? null
      : null;
    const prompt = buildTicketClaudeDesktopPrompt(preview, {
      project,
      extraInstructions: draft.trim() || undefined
    });
    const created = await store.sendToClaudeDesktop({
      title: `${preview.code}: ${preview.title}`,
      prompt,
      ticket_code: preview.code,
      ticket_url: preview.url ?? null,
      project_id: composerProjectId,
      source_chat_id: store.activeChatId ?? null,
      artifact_url: detection.artifactUrl
    });
    if (created) {
      draft = '';
      store.clearContextItems(draftKey);
    }
  }

  onDestroy(() => {
    if (stopArmTimer) clearTimeout(stopArmTimer);
  });

  function disarmStop() {
    if (stopArmTimer) clearTimeout(stopArmTimer);
    stopArmTimer = null;
    stopArmed = false;
  }

  function requestStop() {
    disarmStop();
    if (isBot) {
      onStop?.();
      return;
    }
    if (isSideChat) {
      void store.stopSideChatGeneration();
      return;
    }
    const stopChatId = targetChatId ?? undefined;
    window.dispatchEvent(new CustomEvent('clankers:stop-requested', { detail: stopChatId }));
    void store.stopGeneration(stopChatId);
  }

  // A single stray Esc must not kill a long run: the first press arms, a second within 2s stops.
  function armStop() {
    if (stopArmTimer) clearTimeout(stopArmTimer);
    stopArmed = true;
    stopArmTimer = setTimeout(() => {
      stopArmTimer = null;
      stopArmed = false;
    }, STOP_CONFIRM_MS);
  }

  $effect(() => {
    if (!isStreaming) untrack(disarmStop);
  });

  function dismissSlashMenu() {
    if (slashMatchKey) slashDismissedKey = slashMatchKey;
  }

  function dismissAtMenu() {
    if (atMatchKey) atDismissedKey = atMatchKey;
  }

  $effect(() => {
    if (!isMainChat) return;
    const onFocusComposer = () => {
      if (isPaneComposer) return;
      requestAnimationFrame(() => textareaEl?.focus());
    };
    const onInsertQuote = (e: Event) => {
      const detail = (e as CustomEvent<{ text?: string; chatId?: string | null }>).detail;
      if (!detail?.text) return;
      if (getComposerDraftKey(detail.chatId) !== getComposerDraftKey(targetChatId)) return;
      insertQuote(detail.text);
    };
    window.addEventListener('clankers:focus-composer', onFocusComposer);
    window.addEventListener('clankers:insert-quote', onInsertQuote);
    return () => {
      window.removeEventListener('clankers:focus-composer', onFocusComposer);
      window.removeEventListener('clankers:insert-quote', onInsertQuote);
    };
  });

  $effect(() => {
    if (slashMenuOpen && !wasSlashMenuOpen) {
      if (store.skills.length === 0 && !store.skillsLoading) {
        void store.refreshSkills();
      }
    }
    wasSlashMenuOpen = slashMenuOpen;
  });

  $effect(() => {
    // Reset selection when query changes and keep index in bounds
    void slashMatch?.query;
    slashSelectedIndex = 0;
  });

  $effect(() => {
    if (slashSelectedIndex >= filteredSlashSkills.length && filteredSlashSkills.length > 0) {
      slashSelectedIndex = filteredSlashSkills.length - 1;
    }
  });

  $effect(() => {
    if (atMenuOpen && !wasAtMenuOpen) {
      void store.refreshLinearIssues();
    }
    wasAtMenuOpen = atMenuOpen;
  });

  $effect(() => {
    void store.externalConfigVersion;
    const active = atMenuOpen && !linearNeedsSetup;
    const query = atQueryTrimmed;
    const key = query.toLowerCase();

    if (!active || !key) {
      linearSearchSeq += 1;
      linearSearchPending = false;
      linearSearchLoading = false;
      linearSearchError = null;
      linearSearchQuery = '';
      linearSearchIssues = [];
      if (!active) {
        linearSearchPool = [];
      }
      return;
    }

    const cached = store.getCachedLinearSearch(key);
    if (cached) {
      linearSearchSeq += 1;
      linearSearchPending = false;
      linearSearchLoading = false;
      linearSearchError = null;
      linearSearchQuery = key;
      linearSearchIssues = cached;
      linearSearchPool = cached;
      return;
    }

    const seq = ++linearSearchSeq;
    linearSearchPending = true;
    linearSearchLoading = false;
    linearSearchError = null;

    const timer = setTimeout(() => {
      if (seq !== linearSearchSeq) return;
      linearSearchPending = false;
      linearSearchLoading = true;
      void store.searchLinearIssues(query).then((res) => {
        if (seq !== linearSearchSeq) return;
        linearSearchLoading = false;
        linearSearchError = res.error;
        if (!res.error) {
          linearSearchQuery = key;
          linearSearchIssues = res.issues;
          linearSearchPool = res.issues;
        }
      });
    }, LINEAR_SEARCH_DEBOUNCE_MS);

    return () => {
      clearTimeout(timer);
    };
  });

  function refreshActiveLinearMentions() {
    void store.refreshLinearIssues({ force: true });
    const query = atQueryTrimmed;
    const key = query.toLowerCase();
    if (!atMenuOpen || linearNeedsSetup || !key) return;
    const seq = ++linearSearchSeq;
    linearSearchPending = false;
    linearSearchLoading = true;
    linearSearchError = null;
    void store.searchLinearIssues(query, { force: true }).then((res) => {
      if (seq !== linearSearchSeq) return;
      linearSearchLoading = false;
      linearSearchError = res.error;
      if (!res.error) {
        linearSearchQuery = key;
        linearSearchIssues = res.issues;
        linearSearchPool = res.issues;
      }
    });
  }

  $effect(() => {
    void atMatch?.query;
    atSelectedIndex = 0;
  });

  $effect(() => {
    if (atSelectedIndex >= filteredLinearIssues.length && filteredLinearIssues.length > 0) {
      atSelectedIndex = filteredLinearIssues.length - 1;
    }
  });

  $effect(() => {
    if (autofocus && textareaEl) {
      requestAnimationFrame(() => textareaEl?.focus());
    }
  });

  // Team card "Edit prompt" hands the composer a one-shot draft; consume it so remounts keep user edits.
  $effect(() => {
    if (!isMainChat) return;
    const prefill = store.composerPrefill;
    if (!prefill) return;
    if (untrack(() => isPaneComposer)) return;
    const text = store.consumeComposerPrefill(prefill.version);
    if (text === null) return;
    draftChatId = untrack(() => draftKey);
    draft = text;
    slashCursorPos = text.length;
    composerSelection = { start: text.length, end: text.length };
    slashDismissedKey = null;
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(text.length, text.length);
    });
  });

  $effect(() => {
    const nextDraftKey = draftKey;
    const nextNewChatVersion = store.newChatSessionVersion;
    const nextPendingSideChat = isSideChat ? store.pendingSideChat : null;
    const resetNewChat =
      isMainChat &&
      nextDraftKey === null &&
      draftChatId === null &&
      nextNewChatVersion !== lastNewChatVersion;
    const resetPendingSideChat =
      isSideChat && nextPendingSideChat !== null && nextPendingSideChat !== lastPendingSideChat;
    lastNewChatVersion = nextNewChatVersion;
    lastPendingSideChat = nextPendingSideChat;
    if (nextDraftKey !== draftChatId || resetNewChat || resetPendingSideChat) {
      // The first send creates the chat mid-submit: keep whatever is in the box rather than
      // loading the (empty) stored draft for the brand-new chat id.
      const createdBySubmit =
        (isSideChat
          ? Boolean(
              draftChatId?.startsWith('sidechat:') &&
                nextDraftKey &&
                !nextDraftKey.startsWith('sidechat:')
            )
          : draftChatId === null && nextDraftKey !== null) &&
        !isBot &&
        untrack(() => submitting);
      draftChatId = nextDraftKey;
      if (!createdBySubmit) {
        draft = loadDraftFor(nextDraftKey);
        composerSelection = null;
        slashCursorPos = draft.length;
        slashDismissedKey = null;
        atDismissedKey = null;
      }
    }
    if (textareaEl) {
      requestAnimationFrame(() => autoResize());
    }
  });

  function syncHighlightScroll() {
    if (!textareaEl || !highlightBackdropEl) return;
    // Match the textarea's inner text width when its vertical scrollbar appears (6px custom scrollbar),
    // otherwise wrapped lines and max scrollHeight diverge between the backdrop and invisible textarea.
    const scrollbarWidth = Math.max(0, textareaEl.offsetWidth - textareaEl.clientWidth);
    highlightBackdropEl.style.right = `${scrollbarWidth}px`;
    highlightBackdropEl.scrollTop = textareaEl.scrollTop;
    highlightBackdropEl.scrollLeft = textareaEl.scrollLeft;
  }

  $effect(() => {
    if (!hasRichHighlights || !highlightBackdropEl || !textareaEl) return;
    // Re-sync after Svelte flushes updated segments or mounts the backdrop;
    // the next frame catches browser auto-scrolling to reveal the caret after paste/input.
    void draft;
    syncHighlightScroll();
    const raf = requestAnimationFrame(syncHighlightScroll);
    return () => cancelAnimationFrame(raf);
  });

  $effect(() => {
    const el = textareaEl;
    if (!el || typeof ResizeObserver === 'undefined') return;
    let lastWidth = el.clientWidth;
    const ro = new ResizeObserver(() => {
      const width = el.clientWidth;
      if (width === lastWidth) return;
      lastWidth = width;
      autoResize();
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  function autoResize() {
    if (!textareaEl) return;
    // Empty drafts must not measure scrollHeight: in Chromium a wrapped placeholder inflates scrollHeight when narrow.
    if (draft.length === 0) {
      textareaEl.style.height = '';
      isMultiline = false;
      syncHighlightScroll();
      return;
    }
    if (textareaEl.clientWidth === 0) return;
    const prevScrollTop = textareaEl.scrollTop;
    textareaEl.style.height = 'auto';
    const nextHeight = Math.min(textareaEl.scrollHeight, 220);
    textareaEl.style.height = nextHeight + 'px';
    if (prevScrollTop > 0) {
      textareaEl.scrollTop = prevScrollTop;
    }
    isMultiline = draft.includes('\n') || nextHeight > 40;
    syncHighlightScroll();
  }

  function syncSlashCursor() {
    if (!textareaEl) return;
    const start = textareaEl.selectionStart ?? draft.length;
    const end = textareaEl.selectionEnd ?? start;
    slashCursorPos = start;
    composerSelection = { start, end };
  }

  export function focus() {
    textareaEl?.focus();
  }

  export function clearDraft() {
    draft = '';
    composerSelection = null;
    slashCursorPos = 0;
    slashDismissedKey = null;
    atDismissedKey = null;
    saveDraftFor(draftKey, '');
    requestAnimationFrame(() => autoResize());
  }

  export function insertQuote(quotedText: string) {
    const sel = composerSelection;
    const applied = insertInlineQuote(draft, quotedText, sel?.start, sel?.end);
    if (!applied.inserted) return;
    draft = applied.text;
    slashCursorPos = applied.cursorPos;
    composerSelection = { start: applied.cursorPos, end: applied.cursorPos };
    slashDismissedKey = null;
    atDismissedKey = null;
    saveDraftFor(draftKey, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(applied.cursorPos, applied.cursorPos);
    });
  }

  export function prefillSlashPrefix(prefix: string) {
    const token = prefix.trim();
    if (!token) return;
    const normalized = `${token} `;
    const trimmedDraft = draft.trimStart();
    if (trimmedDraft.toLowerCase().startsWith(token.toLowerCase())) {
      const pos = draft.length;
      requestAnimationFrame(() => {
        autoResize();
        if (!textareaEl) return;
        textareaEl.focus();
        textareaEl.setSelectionRange(pos, pos);
      });
      return;
    }
    draft = trimmedDraft.length > 0 ? `${normalized}${trimmedDraft}` : normalized;
    const pos = draft.length;
    slashCursorPos = pos;
    composerSelection = { start: pos, end: pos };
    slashDismissedKey = null;
    atDismissedKey = null;
    saveDraftFor(draftKey, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(pos, pos);
    });
  }

  function handleInput() {
    slashDismissedKey = null;
    atDismissedKey = null;
    syncSlashCursor();
    saveDraftFor(draftKey, draft);
    autoResize();
  }

  function selectSlashSkill(skill: SkillInfo) {
    if (!slashMatch) return;
    const applied = applySlashSkillSelection(draft, slashMatch, skill.name);
    draft = applied.text;
    slashCursorPos = applied.cursorPos;
    composerSelection = { start: applied.cursorPos, end: applied.cursorPos };
    slashDismissedKey = null;
    saveComposerDraft(targetChatId, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (textareaEl) {
        textareaEl.focus();
        textareaEl.setSelectionRange(applied.cursorPos, applied.cursorPos);
      }
    });
  }

  function selectLinearIssue(issue: LinearIssue) {
    if (!atMatch) return;
    const code = issueCode(issue);
    const applied = applyLinearMentionSelection(draft, atMatch, code);
    draft = applied.text;
    slashCursorPos = applied.cursorPos;
    composerSelection = { start: applied.cursorPos, end: applied.cursorPos };
    atDismissedKey = null;
    saveComposerDraft(targetChatId, draft);

    const ctxItem = buildLinearContextItem(issue);
    store.cacheLinearIssue(issue);
    store.attachContextItem(ctxItem, { silent: true, chatId: targetChatId });

    requestAnimationFrame(() => {
      autoResize();
      if (textareaEl) {
        textareaEl.focus();
        textareaEl.setSelectionRange(applied.cursorPos, applied.cursorPos);
      }
    });
  }

  function removeContextItem(id: string) {
    store.removeContextItem(id, targetChatId);
  }

  function nextAttachmentKey(): string {
    nextAttSeq += 1;
    return `att-pending-${Date.now()}-${nextAttSeq}`;
  }

  function finishPendingUpload(uploadChatId: string | null, key: string, uploaded: Attachment) {
    if (!store.hasPendingAttachment(uploadChatId, key)) {
      void api.deleteAttachment(uploaded.filename).catch(() => {});
      return;
    }
    store.updatePendingAttachment(uploadChatId, key, (item) => ({
      ...item,
      name: uploaded.original_name || item.name,
      isImage: uploaded.is_image,
      uploading: false,
      attachment: uploaded
    }));
  }

  function failPendingUpload(uploadChatId: string | null, key: string, message: string) {
    store.updatePendingAttachment(uploadChatId, key, (item) => ({
      ...item,
      uploading: false,
      error: message
    }));
    store.showToast(message, { variant: 'error' });
  }

  async function runUpload(
    uploadChatId: string | null,
    key: string,
    upload: () => Promise<Attachment>
  ) {
    try {
      finishPendingUpload(uploadChatId, key, await upload());
    } catch (e: any) {
      failPendingUpload(uploadChatId, key, e?.message || 'Upload failed');
    }
  }

  function retryAttachment(key: string) {
    const uploadChatId = draftKey;
    const target = store.getPendingAttachments(uploadChatId).find((item) => item.key === key);
    if (!target?.upload || target.uploading) return;
    const upload = target.upload;
    store.updatePendingAttachment(uploadChatId, key, (item) => ({
      ...item,
      uploading: true,
      error: undefined
    }));
    void runUpload(uploadChatId, key, upload);
  }

  export async function addFiles(files: FileList | File[]) {
    const list = Array.from(files);
    if (list.length === 0) return;
    const uploadChatId = draftKey;

    const entries = list.map((file) => {
      const isImage = file.type.startsWith('image/');
      const key = nextAttachmentKey();
      const previewUrl = isImage ? URL.createObjectURL(file) : undefined;
      return {
        file,
        item: {
          key,
          name: file.name || 'attachment',
          isImage,
          previewUrl,
          uploading: true,
          attachment: null,
          upload: () => store.uploadAttachmentRaw(file)
        } satisfies ComposerAttachment
      };
    });

    store.addPendingAttachments(
      uploadChatId,
      entries.map((e) => e.item)
    );

    await Promise.all(entries.map(({ item }) => runUpload(uploadChatId, item.key, item.upload)));
  }

  async function handleAttachClick() {
    if (picking) return;
    const uploadChatId = draftKey;

    if (window.clankers?.pickFileRefs && window.clankers?.uploadPickedFile) {
      picking = true;
      let refs;
      try {
        refs = await window.clankers.pickFileRefs();
      } catch (e: any) {
        store.showToast(e?.message || 'Failed to select files');
        return;
      } finally {
        picking = false;
      }
      if (!refs || refs.length === 0) return;

      const entries = refs.map((ref) => ({
        ref,
        item: {
          key: nextAttachmentKey(),
          name: ref.name,
          isImage: ref.isImage,
          uploading: true,
          attachment: null,
          upload: () => window.clankers!.uploadPickedFile!(ref.token)
        } satisfies ComposerAttachment
      }));

      store.addPendingAttachments(
        uploadChatId,
        entries.map((e) => e.item)
      );

      await Promise.all(entries.map(({ item }) => runUpload(uploadChatId, item.key, item.upload)));
      return;
    }

    if (window.clankers?.pickFiles) {
      picking = true;
      let picked;
      try {
        picked = await window.clankers.pickFiles();
      } catch (e: any) {
        store.showToast(e?.message || 'Upload failed');
        return;
      } finally {
        picking = false;
      }
      if (!picked || picked.length === 0) return;

      const entries = picked.map((f) => ({
        file: f,
        item: {
          key: nextAttachmentKey(),
          name: f.name,
          isImage: f.mime.startsWith('image/'),
          uploading: true,
          attachment: null,
          upload: () => store.uploadAttachment({ name: f.name, mime: f.mime, base64: f.base64 })
        } satisfies ComposerAttachment
      }));
      store.addPendingAttachments(
        uploadChatId,
        entries.map((e) => e.item)
      );

      await Promise.all(entries.map(({ item }) => runUpload(uploadChatId, item.key, item.upload)));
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

  async function resolvePastedLinearIssue(code: string, url: string, pasteChatId: string | null) {
    try {
      const res = await api.getLinearIssue(code);
      if (res?.issue) {
        store.cacheLinearIssue(res.issue);
        store.replaceContextItem(buildLinearContextItem(res.issue), pasteChatId);
        return;
      }
    } catch {
      // Fall back to keeping the link-only context card below.
    }
    store.replaceContextItem(buildPendingLinearContextItem(code, url, false), pasteChatId);
  }

  function handlePaste(e: ClipboardEvent) {
    if (isBot) return;
    const items = e.clipboardData?.files;
    if (items && items.length > 0) {
      e.preventDefault();
      void addFiles(items);
      return;
    }
    // Huge pastes (logs, files) become a text attachment instead of ballooning the textarea.
    const text = e.clipboardData?.getData('text/plain') ?? '';
    if (text.length > LARGE_PASTE_CHARS) {
      e.preventDefault();
      const lines = text.split('\n').length;
      const file = new File([text], `pasted-text-${lines}-lines.txt`, { type: 'text/plain' });
      void addFiles([file]);
      store.showToast(`Large paste attached as a text file (${lines} lines)`);
      return;
    }

    if (isMainChat && !linearNeedsSetup && text) {
      const linearPaste = replaceLinearIssueUrlsInText(text);
      if (linearPaste.matches.length > 0) {
        e.preventDefault();
        const start = textareaEl?.selectionStart ?? draft.length;
        const end = textareaEl?.selectionEnd ?? start;
        const before = draft.slice(0, start);
        const after = draft.slice(end);

        let inserted = linearPaste.text;
        if (linearPaste.isStandaloneUrl) {
          const code = linearPaste.matches[0].code;
          const needsLeadingSpace = before.length > 0 && !/[\s(\[{]$/.test(before);
          const needsTrailingSpace = after.length === 0 || !/^[\s.,;:!?)\]}]/.test(after);
          inserted = `${needsLeadingSpace ? ' ' : ''}@${code}${needsTrailingSpace ? ' ' : ''}`;
        }

        const nextCursor = before.length + inserted.length;
        draft = `${before}${inserted}${after}`;
        slashCursorPos = nextCursor;
        composerSelection = { start: nextCursor, end: nextCursor };
        atDismissedKey = null;
        saveComposerDraft(targetChatId, draft);

        const pasteChatId = targetChatId;
        const existingIds = new Set(paneContextItems.map((item) => item.id.toLowerCase()));
        for (const match of linearPaste.matches) {
          const cached = store.linearIssues.find(
            (issue) => issueCode(issue).toLowerCase() === match.code.toLowerCase()
          );
          if (cached) {
            store.attachContextItem(buildLinearContextItem(cached), {
              silent: true,
              chatId: pasteChatId
            });
            continue;
          }
          if (existingIds.has(`linear:${match.code.toLowerCase()}`)) continue;
          store.attachContextItem(buildPendingLinearContextItem(match.code, match.url, true), {
            silent: true,
            chatId: pasteChatId
          });
          void resolvePastedLinearIssue(match.code, match.url, pasteChatId);
        }

        requestAnimationFrame(() => {
          autoResize();
          if (textareaEl) {
            textareaEl.focus();
            textareaEl.setSelectionRange(nextCursor, nextCursor);
          }
        });
      }
    }
  }

  function handleTextareaClick(e: MouseEvent) {
    if (isMainChat) syncSlashCursor();
    const modPressed = isMac ? e.metaKey : e.ctrlKey;
    if (!modPressed || !textareaEl) return;
    const start = textareaEl.selectionStart ?? -1;
    const end = textareaEl.selectionEnd ?? -1;
    if (start < 0 || start !== end) return;
    const url = findRichUrlAtOffset(draftSegments, start);
    if (!url) return;
    e.preventDefault();
    store.openExternalUrl(url);
  }

  function removeAttachment(key: string) {
    store.removePendingAttachment(draftKey, key);
  }

  function editQueuedMessage(item: QueuedMessage) {
    const removed = store.removeQueuedMessage(item.chatId, item.id);
    if (!removed) return;
    if (removed.content) {
      draft = draft.trim().length > 0 ? `${draft}\n\n${removed.content}` : removed.content;
      saveComposerDraft(targetChatId, draft);
    }
    if (removed.attachments.length > 0) {
      const restored: ComposerAttachment[] = removed.attachments.map((att) => ({
        key: nextAttachmentKey(),
        name: att.original_name || att.filename,
        isImage: att.is_image,
        uploading: false,
        attachment: att
      }));
      store.addPendingAttachments(targetChatId, restored);
    }
    if (removed.contextItems.length > 0) {
      store.restoreContextItems(removed.contextItems, targetChatId);
    }
    requestAnimationFrame(() => {
      autoResize();
      textareaEl?.focus();
    });
  }

  function sendForTarget(text: string, atts: Attachment[]): Promise<unknown> {
    if (isSideChat) return store.sendSideChatMessage(text, atts);
    if (!isPaneComposer) return store.sendMessage(text, atts);
    // Split-view pane: must never fall back to sendMessage, which targets the active chat.
    const sendToChat = (store as any).sendMessageToChat as
      | ((
          chatId: string,
          content: string,
          attachments: Attachment[],
          contextItems?: AttachedContextItem[]
        ) => Promise<unknown>)
      | undefined;
    if (typeof sendToChat !== 'function' || !chatId) {
      store.showToast('Sending from this pane is not available yet', { variant: 'error' });
      return Promise.resolve(null);
    }
    return sendToChat.call(store, chatId, text, atts);
  }

  async function submitBot() {
    const submitDraftKey = draftKey;
    const text = draft;
    submitting = true;
    try {
      const result = await onSubmit?.(text);
      if (result === false) return;
      saveDraftFor(submitDraftKey, '');
      // The draft key may have switched mid-send; only clear the box if it still shows the sent draft.
      if (draftKey === submitDraftKey) {
        const remaining =
          draft === text ? '' : draft.startsWith(text) ? draft.slice(text.length).trimStart() : draft;
        draft = remaining;
        if (remaining) saveDraftFor(draftKey, remaining);
        composerSelection = null;
        slashCursorPos = 0;
      }
      requestAnimationFrame(() => autoResize());
      onSent?.();
    } finally {
      submitting = false;
    }
  }

  async function submit() {
    if (!canSend || submitting) return;
    if (isBot) return submitBot();
    const submitDraftKey = draftKey;
    const text = draft;
    const itemsSnapshot = [...pendingItems];
    const atts = [...readyAttachments];
    submitting = true;
    try {
      const started = await sendForTarget(text, atts);
      if (started) {
        onSent?.();
        const sentKeys = new Set(itemsSnapshot.map((item) => item.key));
        clearComposerDraft(submitDraftKey);
        draftChatId = draftKey;
        // Slow createChat: keep anything typed after the snapshot instead of wiping it.
        const remaining =
          draft === text ? '' : draft.startsWith(text) ? draft.slice(text.length).trimStart() : draft;
        draft = remaining;
        if (remaining) saveComposerDraft(draftKey, remaining);
        composerSelection = null;
        slashCursorPos = 0;
        slashDismissedKey = null;
        atDismissedKey = null;
        store.clearPendingAttachments(submitDraftKey, sentKeys);
        requestAnimationFrame(() => autoResize());
      }
    } finally {
      submitting = false;
    }
  }

  function addFilesFromMenu() {
    textareaEl?.focus();
    void handleAttachClick();
  }

  function insertSlashTrigger() {
    const el = textareaEl;
    const start = el?.selectionStart ?? draft.length;
    const end = el?.selectionEnd ?? start;
    const before = draft.slice(0, start);
    // matchSlashTrigger only fires at line start or after whitespace.
    const insert = before.length === 0 || /\s$/.test(before) ? '/' : ' /';
    draft = before + insert + draft.slice(end);
    const cursor = start + insert.length;
    slashCursorPos = cursor;
    composerSelection = { start: cursor, end: cursor };
    slashDismissedKey = null;
    saveComposerDraft(targetChatId, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
    });
  }

  function insertAtTrigger() {
    const el = textareaEl;
    const start = el?.selectionStart ?? draft.length;
    const end = el?.selectionEnd ?? start;
    const before = draft.slice(0, start);
    // matchAtTrigger only fires at line start or after whitespace.
    const insert = before.length === 0 || /\s$/.test(before) ? '@' : ' @';
    draft = before + insert + draft.slice(end);
    const cursor = start + insert.length;
    slashCursorPos = cursor;
    composerSelection = { start: cursor, end: cursor };
    atDismissedKey = null;
    saveComposerDraft(targetChatId, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
    });
  }

  function startSideChat() {
    const startEmpty = (store as any).startEmptySideChat as ((chatId?: string) => void) | undefined;
    if (typeof startEmpty === 'function') startEmpty.call(store, targetChatId ?? undefined);
    else store.openContextDrawer('sidechat');
  }

  function isAttachShortcut(e: KeyboardEvent) {
    return (
      (isMac ? e.metaKey : e.ctrlKey) &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.toLowerCase() === 'u'
    );
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!isBot && isAttachShortcut(e) && !e.isComposing) {
      e.preventDefault();
      void handleAttachClick();
      return;
    }

    if (handlesStopShortcut && isStreaming && canStop && (e.metaKey || e.ctrlKey) && e.key === '.') {
      e.preventDefault();
      e.stopPropagation();
      requestStop();
      return;
    }

    if (slashMenuOpen && !e.isComposing) {
      if (filteredSlashSkills.length > 0) {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          slashSelectedIndex = (slashSelectedIndex + 1) % filteredSlashSkills.length;
          return;
        }
        if (e.key === 'ArrowUp') {
          e.preventDefault();
          slashSelectedIndex =
            (slashSelectedIndex - 1 + filteredSlashSkills.length) % filteredSlashSkills.length;
          return;
        }
        if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey && !e.metaKey && !e.ctrlKey)) {
          if (activeSlashSkill) {
            e.preventDefault();
            selectSlashSkill(activeSlashSkill);
            return;
          }
        }
      }
    }

    if (atMenuOpen && !e.isComposing) {
      if (filteredLinearIssues.length > 0) {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          atSelectedIndex = (atSelectedIndex + 1) % filteredLinearIssues.length;
          return;
        }
        if (e.key === 'ArrowUp') {
          e.preventDefault();
          atSelectedIndex =
            (atSelectedIndex - 1 + filteredLinearIssues.length) % filteredLinearIssues.length;
          return;
        }
        if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey && !e.metaKey && !e.ctrlKey)) {
          if (activeLinearIssue) {
            e.preventDefault();
            selectLinearIssue(activeLinearIssue);
            return;
          }
        }
      }
    }

    // Open menus own Escape via the capture-phase escape stack, so it never reaches here while one is up.
    if (
      e.key === 'Escape' &&
      isStreaming &&
      canStop &&
      !e.isComposing &&
      draft.trim().length === 0 &&
      !e.defaultPrevented
    ) {
      // preventDefault keeps App from also closing the drawer on either press.
      e.preventDefault();
      if (stopArmed) requestStop();
      else armStop();
      return;
    }
    if (stopArmed && e.key !== 'Escape') disarmStop();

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

{#snippet submitButton()}
  {#if isStreaming && canStop && (blocksWhileStreaming || !hasContent)}
    <button
      type="button"
      class="send-btn stop"
      onclick={requestStop}
      title={isBot
        ? handlesStopShortcut
          ? `Stop (${stopShortcutLabel}, or Esc twice in an empty composer)`
          : 'Stop (Esc twice in an empty composer)'
        : isSideChat
          ? `Stop side chat response (${stopShortcutLabel}, or Esc twice in an empty composer)`
          : `Stop generating (${stopShortcutLabel}, or Esc twice in an empty composer)`}
      aria-label={isBot ? 'Stop' : isSideChat ? 'Stop side chat response' : 'Stop generating'}
      aria-keyshortcuts={isBot && !handlesStopShortcut
        ? undefined
        : 'Meta+Period Control+Period'}
    >
      <Square size={12} fill="currentColor" aria-hidden="true" />
    </button>
  {:else if isStreaming && isMainChat}
    <button
      type="button"
      class="send-btn queue"
      class:ready={canSend}
      disabled={!canSend}
      onclick={() => void submit()}
      title="Queue message"
      aria-label={queuedMessages.length > 0
        ? `Queue message (${queuedMessages.length} queued)`
        : 'Queue message'}
    >
      <Clock size={14} aria-hidden="true" />
      {#if queuedMessages.length > 0}
        <span class="queue-badge" aria-hidden="true">{queuedMessages.length}</span>
      {/if}
    </button>
  {:else}
    <button
      type="button"
      class="send-btn"
      class:ready={canSend}
      disabled={!canSend}
      aria-busy={isBusy ? 'true' : undefined}
      onclick={() => void submit()}
      title={sendLabel}
      aria-label={sendLabel}
    >
      {#if isBusy}
        <Spinner size={14} />
      {:else}
        <ArrowUp size={16} />
      {/if}
    </button>
  {/if}
{/snippet}

<div class="composer-wrap">
  <span class="sr-only" aria-live="polite" aria-atomic="true">{queueAnnouncement}</span>
  <span class="sr-only" aria-live="polite" aria-atomic="true">
    {stopArmed ? 'Press Escape again to stop the response' : ''}
  </span>
  {#if isMainChat && queuedMessages.length > 0 && targetChatId}
    <QueuedMessagesTray
      chatId={targetChatId}
      messages={queuedMessages}
      {isStreaming}
      onEdit={editQueuedMessage}
    />
  {/if}

  {#if isMainChat && store.pendingTeamCardLink && !targetChatId}
    {@const link = store.pendingTeamCardLink}
    <div class="team-draft-banner" role="status">
      <Users size={12} aria-hidden="true" />
      <span class="team-draft-text">
        Drafting from Team card: <strong>{link.title}</strong>
      </span>
      <span class="team-draft-hint">Sending marks the card started</span>
      <IconButton
        size="xs"
        ariaLabel={`Unlink draft from Team card ${link.title}`}
        title="Unlink from card (keeps your draft)"
        onclick={() => store.dismissTeamCardLink()}
      >
        <X size={12} aria-hidden="true" />
      </IconButton>
    </div>
  {/if}

<div
  bind:this={shellEl}
  bind:offsetWidth={shellWidth}
  class="composer-shell"
  class:inline-bot={isInlineBot}
  class:expanded={isInlineBot && (isMultiline || stopArmed || (blocksWhileStreaming && isStreaming))}
  class:has-skill={hasUsedSkills && !hasClankSkill}
  class:has-clank={hasClankSkill}
>
  {#if hasClankSkill}
    <ClankLogoBackdrop />
  {/if}

  {#if !isBot}
    <ContextAttachmentStrip
      chatId={draftKey}
      contextItems={paneContextItems}
      attachments={pendingItems}
      onRemoveContextItem={removeContextItem}
      onRetryAttachment={retryAttachment}
      onRemoveAttachment={removeAttachment}
    />
  {/if}

  {#if artifactContextMatch}
    <div class="composer-artifact-banner" role="status">
      <Sparkles size={13} class="artifact-banner-icon" aria-hidden="true" />
      <span class="artifact-banner-text">
        <strong>{artifactContextMatch.preview.code}</strong>: {artifactContextMatch.detection.reason}
      </span>
      <button
        type="button"
        class="artifact-banner-btn"
        onclick={() => void sendArtifactContextToClaudeDesktop()}
      >
        <span>Open in Claude Desktop</span>
        <ExternalLink size={11} aria-hidden="true" />
      </button>
    </div>
  {/if}

  {#if isMainChat}
    <SlashCommandMenu
      open={slashMenuOpen}
      anchorEl={shellEl}
      width={shellWidth}
      id={slashListboxId}
      popoverKey={slashMenuKey}
      skills={filteredSlashSkills}
      query={slashMatch?.query ?? ''}
      loading={store.skillsLoading && store.skills.length === 0}
      selectedIndex={slashSelectedIndex}
      optionId={slashOptionId}
      onSelect={selectSlashSkill}
      onHighlight={(idx) => (slashSelectedIndex = idx)}
      onDismiss={dismissSlashMenu}
    />

    <LinearMentionMenu
      open={atMenuOpen}
      anchorEl={shellEl}
      width={shellWidth}
      id={atListboxId}
      popoverKey={atMenuKey}
      issues={filteredLinearIssues}
      query={atMatch?.query ?? ''}
      loading={store.linearIssuesLoading}
      searching={linearMentionSearching}
      error={linearMentionError}
      needsSetup={linearNeedsSetup}
      selectedIndex={atSelectedIndex}
      optionId={atOptionId}
      onSelect={selectLinearIssue}
      onHighlight={(idx) => (atSelectedIndex = idx)}
      onRefresh={refreshActiveLinearMentions}
      onDismiss={dismissAtMenu}
    />
  {/if}

  <div class="composer-main" class:inline={isInlineBot}>
    <div class="composer-input-wrap">
      {#if hasRichHighlights}
        <div
          bind:this={highlightBackdropEl}
          class="composer-highlight-backdrop"
          aria-hidden="true"
        >{#each draftSegments as seg}{#if seg.skill}<mark
              class="composer-skill-mark"
              class:is-clank={isClankSkillName(seg.skill.name)}
            >{seg.text}</mark>{:else if seg.linear}<mark class="composer-linear-mark">{seg.text}</mark>{:else if seg.quote}<mark class="composer-quote-mark">{seg.text}</mark>{:else if seg.link}<mark class="composer-link-mark">{seg.text}</mark>{:else}{seg.text}{/if}{/each}{'​'}</div>
      {/if}

      <textarea
        bind:this={textareaEl}
        class="composer-input"
        class:has-skill-highlight={hasRichHighlights}
        bind:value={draft}
        rows={1}
        spellcheck="true"
        placeholder={effectivePlaceholder}
        disabled={isDisabled}
        role={!isMainChat ? undefined : 'combobox'}
        aria-label={isBot
          ? ariaLabel || placeholder || 'Message'
          : isSideChat
            ? 'Message in side chat'
            : 'Chat message'}
        aria-autocomplete={!isMainChat ? undefined : 'list'}
        aria-expanded={!isMainChat ? undefined : slashMenuOpen || atMenuOpen}
        aria-controls={!isMainChat
          ? undefined
          : slashMenuOpen
            ? slashListboxId
            : atMenuOpen
              ? atListboxId
              : undefined}
        aria-activedescendant={!isMainChat
          ? undefined
          : slashMenuOpen && activeSlashSkill
            ? slashOptionId(slashSelectedIndex)
            : atMenuOpen && activeLinearIssue
              ? atOptionId(atSelectedIndex)
              : undefined}
        oninput={handleInput}
        onscroll={syncHighlightScroll}
        onclick={handleTextareaClick}
        onselect={() => {
          if (isMainChat) syncSlashCursor();
        }}
        onkeyup={(e) => {
          if (
            isMainChat &&
            (e.key === 'ArrowLeft' ||
              e.key === 'ArrowRight' ||
              e.key === 'ArrowUp' ||
              e.key === 'ArrowDown' ||
              e.key === 'Home' ||
              e.key === 'End')
          ) {
            syncSlashCursor();
          }
        }}
        aria-describedby={blocksWhileStreaming && isStreaming && !stopArmed
          ? `${sendHintId} ${streamingHintId}`
          : sendHintId}
        aria-keyshortcuts={isBot ? undefined : attachKeyShortcuts}
        onkeydown={handleKeydown}
        onpaste={handlePaste}
      ></textarea>
    </div>

    {#if isInlineBot}
      <div class="composer-right composer-inline-right" role="group" aria-label="Send controls">
        {@render submitButton()}
      </div>
    {/if}
  </div>
  <!-- Keyboard help is screen-reader only; the visible UI stays quiet. -->
  <span id={sendHintId} class="sr-only">
    {sendHint}{#if !isBot}{' '}{attachShortcutLabel} adds files.{/if}{#if isStreaming && canStop}
      {#if blocksWhileStreaming}
        You can send once this reply finishes, or press Escape twice to stop.
      {:else}
        Messages queue while a response runs; press Escape twice to stop.
      {/if}{/if}
  </span>
  {#if stopArmed}
    <p class="composer-hint" aria-hidden="true">
      Press Esc again to stop{#if !isBot || handlesStopShortcut}{' '}· {stopShortcutLabel} stops immediately{/if}
    </p>
  {:else if blocksWhileStreaming && isStreaming}
    <!-- Side chats have no queue: say why Enter won't send instead of silently ignoring it. -->
    <p id={streamingHintId} class="composer-streaming-hint">
      You can send once this reply finishes, or stop it.
    </p>
  {/if}

  {#if !isBot}
    <input
      bind:this={fileInputEl}
      type="file"
      multiple
      class="sr-file-input"
      onchange={handleFileInputChange}
      aria-hidden="true"
      tabindex="-1"
    />
  {/if}

  {#if !isInlineBot}
    <div class="composer-bar">
      {#if isBot}
        {#if leftContent}
          <div class="composer-left">{@render leftContent()}</div>
        {/if}
      {:else}
      <div
        class="composer-left"
        role="group"
        aria-label={isSideChat ? 'Attachments' : 'Attachments and workspace'}
      >
        {#if isSideChat}
          <button
            type="button"
            class="attach-btn"
            class:picking
            aria-busy={picking || uploading ? 'true' : undefined}
            aria-label="Add files or photos"
            aria-keyshortcuts={attachKeyShortcuts}
            title={`Add files or photos (${attachShortcutLabel})`}
            onclick={addFilesFromMenu}
          >
            <Plus size={16} aria-hidden="true" />
          </button>
        {:else}
          <ComposerPlusMenu
            {picking}
            busy={picking || uploading}
            {canStartSideChat}
            {attachShortcutLabel}
            {attachKeyShortcuts}
            onAddFiles={addFilesFromMenu}
            onInsertSlash={insertSlashTrigger}
            onInsertAt={insertAtTrigger}
            onStartSideChat={startSideChat}
          />

          <RepoPickerMenu />

          <BranchPickerMenu />
        {/if}
      </div>
      {/if}

      <div
        class="composer-right"
        role="group"
        aria-label={isBot
          ? 'Send controls'
          : isSideChat
            ? 'Context and send controls'
            : 'Model and send controls'}
      >
        {#if isMainChat}
          <ModelPickerMenu />
        {/if}

        {#if !isBot}
          <ContextWindowPopover mode={isSideChat ? 'sidechat' : 'chat'} />
        {/if}

        {@render submitButton()}
      </div>
    </div>
  {/if}
</div>
</div>

<style>
  .composer-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .team-draft-banner {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 10px;
    padding: 5px 6px 5px 10px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.3;
  }

  .team-draft-banner :global(svg) {
    flex-shrink: 0;
    color: var(--accent-text);
  }

  .team-draft-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team-draft-text strong {
    color: var(--text-strong);
    font-weight: 600;
  }

  .team-draft-hint {
    margin-left: auto;
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  /* Named size container so the toolbar and its child pickers can compact in narrow panes.
     Fixed-position popovers inside still resolve against the viewport (no layout containment). */
  .composer-shell {
    position: relative;
    container: composer / inline-size;
    background: var(--bg-composer);
    border: none;
    border-radius: var(--radius-xl, 18px);
    box-shadow: var(--shadow-composer, none);
    padding: 14px 12px 10px 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition:
      background-color var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      box-shadow var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      border-radius var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  /* Bot composers have no bottom toolbar: stay a compact single-line pill until the input expands. */
  .composer-shell.inline-bot {
    padding: 8px 8px 8px 14px;
    border-radius: 24px;
    gap: 4px;
  }

  .composer-shell.inline-bot.expanded {
    padding: 10px 8px 10px 14px;
    border-radius: var(--radius-xl, 18px);
  }

  .composer-main {
    width: 100%;
    min-width: 0;
  }

  .composer-main.inline {
    display: flex;
    align-items: flex-end;
    gap: 8px;
  }

  .composer-main.inline .composer-input-wrap {
    flex: 1 1 auto;
    min-width: 0;
    width: auto;
  }

  .composer-inline-right {
    flex: none;
    margin-left: 0;
  }

  .composer-shell.inline-bot .composer-input {
    min-height: 30px;
  }

  .composer-shell.inline-bot .composer-hint,
  .composer-shell.inline-bot .composer-streaming-hint {
    padding-left: 6px;
  }

  .composer-shell.has-skill {
    background: color-mix(in srgb, var(--skill-blue-bg) 35%, var(--bg-composer));
  }

  .composer-shell.has-clank {
    background: var(--clank-composer-bg);
    box-shadow: var(--clank-composer-glow);
  }

  .composer-input-wrap {
    position: relative;
    width: 100%;
  }

  .composer-highlight-backdrop,
  .composer-input {
    font-family: inherit;
    font-size: 15px;
    font-weight: 400;
    font-style: normal;
    line-height: 1.5;
    letter-spacing: normal;
    word-spacing: normal;
    font-kerning: auto;
    font-variant-ligatures: normal;
    text-align: left;
    text-indent: 0;
    text-transform: none;
    white-space: pre-wrap;
    word-wrap: break-word;
    overflow-wrap: break-word;
    tab-size: 4;
    margin: 0;
    padding: 4px 6px;
    box-sizing: border-box;
    border: none;
  }

  .composer-highlight-backdrop {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: hidden;
    color: var(--text-primary);
  }

  .composer-skill-mark {
    background: transparent;
    color: var(--skill-blue);
  }

  .composer-skill-mark.is-clank {
    color: var(--clank-skill-text);
  }

  .composer-linear-mark {
    background: transparent;
    color: var(--accent-text);
  }

  .composer-quote-mark {
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    border-radius: 3px;
  }

  .composer-link-mark {
    background: transparent;
    color: var(--accent-text);
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, var(--accent-text) 55%, transparent);
    text-underline-offset: 2px;
  }

  .composer-input {
    position: relative;
    display: block;
    width: 100%;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    resize: none;
    overflow-y: auto;
    overflow-x: hidden;
    min-height: 36px;
    max-height: 220px;
  }

  .composer-input.has-skill-highlight {
    color: transparent;
    -webkit-text-fill-color: transparent;
    caret-color: var(--text-primary);
  }

  .composer-input.has-skill-highlight::selection {
    background: rgba(59, 130, 246, 0.32);
  }

  .composer-shell.has-clank .composer-input.has-skill-highlight::selection {
    background: rgba(217, 155, 82, 0.34);
  }

  .composer-input::placeholder {
    color: var(--text-muted);
    -webkit-text-fill-color: var(--text-muted);
  }

  .sr-file-input {
    display: none;
  }

  /* Always single-row: child pickers compact via @container composer and ellipsize before overflowing. */
  .composer-bar {
    position: relative;
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
  }

  .composer-left,
  .composer-right {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }

  .composer-left {
    flex: 0 2 auto;
  }

  .composer-right {
    flex: 0 1 auto;
    margin-left: auto;
  }

  .composer-left > :global(*),
  .composer-right > :global(*) {
    flex-shrink: 0;
  }

  .composer-left > :global(.repo-anchor),
  .composer-right > :global(.mpm-anchor) {
    flex: 0 1 auto;
    min-width: 0;
  }

  .composer-left > :global(.bpm-anchor) {
    flex: 0 2 auto;
    min-width: 0;
  }

  .attach-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      transform var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .attach-btn:hover,
  .attach-btn.picking {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .attach-btn:active {
    transform: scale(0.92);
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .attach-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .send-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    border: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  @container composer (max-width: 620px) {
    .composer-bar {
      gap: 4px;
    }

    .composer-left,
    .composer-right {
      gap: 2px;
    }
  }

  @container composer (max-width: 380px) {
    .composer-left > :global(.repo-anchor) {
      flex-shrink: 0;
    }

    .attach-btn {
      width: 26px;
      height: 26px;
    }

    .send-btn {
      width: 28px;
      height: 28px;
    }
  }

  .send-btn.ready {
    background: var(--accent-color);
    color: #fff;
  }

  .composer-shell.has-clank .send-btn.ready {
    background: var(--clank-send-bg);
    color: var(--clank-send-ink);
  }

  .composer-shell.has-clank .send-btn.ready:hover:not(:disabled) {
    background: var(--clank-send-hover);
  }

  .composer-shell.has-clank .send-btn:focus-visible {
    outline-color: var(--roger-amber);
  }

  .composer-shell.has-clank .queue-badge {
    background: var(--clank-send-bg);
    color: var(--clank-send-ink);
  }

  .send-btn:disabled {
    cursor: default;
    opacity: 0.7;
  }

  .send-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .send-btn.stop {
    background: var(--danger);
    color: #fff;
  }

  .send-btn.stop:hover {
    filter: brightness(1.08);
  }

  .send-btn.queue {
    position: relative;
  }

  .queue-badge {
    position: absolute;
    top: -4px;
    right: -4px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #fff;
    font-size: 10px;
    font-weight: 700;
    line-height: 16px;
    text-align: center;
    box-shadow: 0 0 0 2px var(--bg-surface);
  }

  .composer-hint {
    position: relative;
    margin: 0 2px;
    font-size: 11px;
    line-height: 1.3;
    color: var(--warning);
    font-weight: 500;
  }

  .composer-streaming-hint {
    position: relative;
    margin: 0 2px;
    font-size: 11px;
    line-height: 1.3;
    color: var(--text-muted);
  }

  .composer-artifact-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-surface);
    font-size: 12px;
    color: var(--text-secondary);
  }

  .composer-artifact-banner :global(.artifact-banner-icon) {
    flex-shrink: 0;
    color: var(--accent-text);
  }

  .artifact-banner-text {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .artifact-banner-btn {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: 6px;
    border: 1px solid var(--accent);
    background: var(--accent-soft, var(--bg-surface-hover));
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .artifact-banner-btn:hover {
    filter: brightness(1.06);
  }

  @media (prefers-reduced-motion: reduce) {
    .composer-shell,
    .attach-btn {
      transition: none;
    }
  }
</style>
