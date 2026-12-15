<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { flip } from 'svelte/animate';
  import {
    Paperclip,
    ArrowUp,
    Square,
    X,
    Folder,
    Plus,
    Pencil,
    Ticket,
    Hash,
    GitBranch,
    FileText,
    Clock,
    Sparkles,
    Quote,
    MessagesSquare,
    MessageSquareText,
    RotateCcw,
    AlertCircle,
    Users,
    ImagePlus,
    SquareSlash,
    Shield,
    Zap,
    Check,
    ChevronRight,
    MessageSquarePlus
  } from 'lucide-svelte';
  import BranchPickerMenu from './BranchPickerMenu.svelte';
  import ContextWindowPopover from './ContextWindowPopover.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { api, resolveAttachmentUrl } from '../api';
  import { registerEscapeLayer } from '../escapeStack';
  import { computeFloatingPosition } from '../floating';
  import { summarizeQueuedMessage, type QueuedMessage } from '../messageQueue';
  import { listenOutsideClick } from '../outsideClick';
  import {
    applySlashSkillSelection,
    filterSlashSkills,
    matchSlashTrigger,
    tokenizeSlashSkills
  } from '../slashSkills';
  import RobotAvatar from './RobotAvatar.svelte';
  import { getPermissionModesForAgent, resolveActivePermissionMode } from '../permissions';
  import { prefersReducedMotion } from '../stickToBottom';
  import { store } from '../stores/app.svelte';
  import { clearComposerDraft, loadComposerDraft, saveComposerDraft } from '../uiState';
  import type { Attachment, SkillInfo } from '../types';

  interface ComposerAttachment {
    key: string;
    name: string;
    isImage: boolean;
    previewUrl?: string;
    uploading: boolean;
    attachment: Attachment | null;
    error?: string;
    upload?: () => Promise<Attachment>;
  }

  interface Props {
    placeholder?: string;
    autofocus?: boolean;
    /** Fired right after the user submits (send or queue) so the transcript can follow. */
    onSent?: () => void;
    /** Chat this composer targets; defaults to the active chat (split view mounts one per pane). */
    chatId?: string;
  }

  let { placeholder = 'Reply...', autofocus = false, onSent, chatId }: Props = $props();

  const targetChatId = $derived<string | null>(chatId ?? store.activeChatId);
  const isPaneComposer = $derived(Boolean(chatId) && chatId !== store.activeChatId);

  let draftChatId = $state<string | null>(untrack(() => chatId ?? store.activeChatId));
  let draft = $state(loadComposerDraft(untrack(() => chatId ?? store.activeChatId)));
  let pendingItems = $state<ComposerAttachment[]>([]);
  let picking = $state(false);
  let submitting = $state(false);
  let repoMenuOpen = $state(false);
  let repoTriggerEl = $state<HTMLButtonElement | null>(null);
  let repoMenuEl = $state<HTMLDivElement | null>(null);
  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let highlightBackdropEl = $state<HTMLDivElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);
  let slashMenuEl = $state<HTMLDivElement | null>(null);
  let slashCursorPos = $state(0);
  let slashSelectedIndex = $state(0);
  let slashDismissedKey = $state<string | null>(null);
  let wasSlashMenuOpen = false;
  let nextAttSeq = 0;
  let queueAnnouncement = $state('');
  let lastQueueCount: number | null = null;
  let flashCtxIds = $state<Record<string, boolean>>({});
  let knownCtxIds: Set<string> | null = null;
  const flashTimers = new Set<ReturnType<typeof setTimeout>>();
  let stopArmed = $state(false);
  let stopArmTimer: ReturnType<typeof setTimeout> | null = null;
  let repoMenuPos = $state<{ top: number; left: number; maxHeight: number } | null>(null);
  let plusMenuOpen = $state(false);
  let plusTriggerEl = $state<HTMLButtonElement | null>(null);
  let plusMenuEl = $state<HTMLDivElement | null>(null);
  let plusMenuPos = $state<{ top: number; left: number; maxHeight: number } | null>(null);
  let plusPermOpen = $state(false);

  // Two composers can be mounted at once (split view), so every id-referenced element is per-instance.
  const uid = Math.random().toString(36).slice(2, 8);
  const sendHintId = `composer-send-hint-${uid}`;
  const slashListboxId = `slash-skills-listbox-${uid}`;
  const slashOptionId = (idx: number) => `slash-skill-option-${uid}-${idx}`;
  const plusMenuId = `composer-plus-menu-${uid}`;
  const plusPermGroupId = `composer-plus-perm-${uid}`;
  const repoPickerKey = `repo-picker-${uid}`;
  const slashMenuKey = `slash-skills-${uid}`;
  const plusMenuKey = `composer-plus-menu-${uid}`;

  const STOP_CONFIRM_MS = 2000;
  const LARGE_PASTE_CHARS = 2000;
  const REPO_MENU_MAX_HEIGHT = 260;
  const PLUS_MENU_MAX_HEIGHT = 420;
  const reduceMotion = prefersReducedMotion();
  // In Electron the native menu owns ⌘. (Stop Generation); only the web build handles it here.
  const handlesStopShortcut = typeof window !== 'undefined' && !window.clankers?.onMenuCommand;
  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
  const stopShortcutLabel = isMac ? '⌘.' : 'Ctrl+.';
  const attachShortcutLabel = isMac ? '⌘U' : 'Ctrl+U';

  const uploading = $derived(pendingItems.some((item) => item.uploading));
  const readyAttachments = $derived(
    pendingItems
      .map((item) => item.attachment)
      .filter((a): a is Attachment => a !== null)
  );
  const isStreaming = $derived(store.isChatStreaming(targetChatId));
  const isCreating = $derived(!targetChatId && store.creatingChat);
  const isBusy = $derived(isCreating || submitting);
  // Pending context pills are global and only travel with the active chat's send path.
  const paneContextItems = $derived(isPaneComposer ? [] : store.pendingContextItems);
  const hasContent = $derived(
    draft.trim().length > 0 ||
      readyAttachments.length > 0 ||
      paneContextItems.length > 0
  );
  const canSend = $derived(!isBusy && !uploading && hasContent);
  const queuedMessages = $derived(store.getQueuedMessages(targetChatId));
  const effectivePlaceholder = $derived(isStreaming ? 'Queue a follow-up…' : placeholder);
  const activeProject = $derived(store.activeProject);
  const sendHint = $derived(
    store.settings.send_with_cmd_enter
      ? 'Command Enter sends, Enter adds a newline.'
      : 'Enter sends, Shift Enter adds a newline.'
  );
  const permissionModes = $derived(
    getPermissionModesForAgent(store.activeAgentId, store.providerModels, store.agents)
  );
  const activePermissionMode = $derived(
    resolveActivePermissionMode(store.activeAgentId, store.settings, store.providerModels, store.agents)
  );
  const canStartSideChat = $derived(Boolean(targetChatId));

  // Flash context pills added from elsewhere (e.g. side chat "Quote as outcome") so the user sees where it went.
  $effect(() => {
    const ids = store.pendingContextItems.map((item) => item.id);
    if (knownCtxIds) {
      const added = ids.filter((id) => !knownCtxIds!.has(id));
      if (added.length > 0) {
        flashCtxIds = { ...flashCtxIds, ...Object.fromEntries(added.map((id) => [id, true])) };
        const timer = setTimeout(() => {
          flashTimers.delete(timer);
          const next = { ...flashCtxIds };
          for (const id of added) delete next[id];
          flashCtxIds = next;
        }, 1000);
        flashTimers.add(timer);
      }
    }
    knownCtxIds = new Set(ids);
  });

  // Announce only queue growth; a live region on the whole list re-reads every item.
  $effect(() => {
    const count = queuedMessages.length;
    if (lastQueueCount !== null && count > lastQueueCount) {
      queueAnnouncement = `Message queued (${count})`;
    }
    lastQueueCount = count;
  });

  const slashMatch = $derived(matchSlashTrigger(draft, slashCursorPos));
  const slashMatchKey = $derived(slashMatch ? `${slashMatch.start}:${slashMatch.query}` : null);
  const slashMenuOpen = $derived(slashMatch !== null && slashMatchKey !== slashDismissedKey);
  const filteredSlashSkills = $derived(
    slashMatch ? filterSlashSkills(store.skills, slashMatch.query) : []
  );
  const activeSlashSkill = $derived(
    filteredSlashSkills[slashSelectedIndex] ?? filteredSlashSkills[0] ?? null
  );
  const draftSegments = $derived(tokenizeSlashSkills(draft, store.skills));
  const hasUsedSkills = $derived(draftSegments.some((seg) => Boolean(seg.skill)));

  onDestroy(() => {
    for (const item of pendingItems) {
      if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
    }
    for (const timer of flashTimers) clearTimeout(timer);
    flashTimers.clear();
    if (stopArmTimer) clearTimeout(stopArmTimer);
  });

  function disarmStop() {
    if (stopArmTimer) clearTimeout(stopArmTimer);
    stopArmTimer = null;
    stopArmed = false;
  }

  function requestStop() {
    disarmStop();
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

  $effect(() => {
    if (!slashMenuOpen) return;
    return untrack(() =>
      registerEscapeLayer(`composer-slash-menu-${uid}`, () => {
        slashDismissedKey = slashMatchKey;
      })
    );
  });

  $effect(() => {
    if (!repoMenuOpen) return;
    return untrack(() => registerEscapeLayer(`composer-repo-menu-${uid}`, () => closeRepoMenu(true)));
  });

  function positionRepoMenu() {
    if (!repoMenuEl || !repoTriggerEl) return;
    const pos = computeFloatingPosition(
      repoTriggerEl.getBoundingClientRect(),
      {
        width: repoMenuEl.offsetWidth,
        height: Math.min(repoMenuEl.scrollHeight, REPO_MENU_MAX_HEIGHT)
      },
      { placement: 'top', align: 'start', offset: 8 }
    );
    repoMenuPos = {
      top: pos.top,
      left: pos.left,
      maxHeight: Math.min(REPO_MENU_MAX_HEIGHT, pos.maxHeight)
    };
  }

  $effect(() => {
    const menu = repoMenuEl;
    if (!repoMenuOpen || !menu) {
      repoMenuPos = null;
      return;
    }
    untrack(positionRepoMenu);
    window.addEventListener('resize', positionRepoMenu);
    window.addEventListener('scroll', positionRepoMenu, true);
    return () => {
      window.removeEventListener('resize', positionRepoMenu);
      window.removeEventListener('scroll', positionRepoMenu, true);
    };
  });

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      const detail = (e as CustomEvent).detail;
      if (detail !== repoPickerKey && repoMenuOpen) {
        repoMenuOpen = false;
      }
      if (detail !== slashMenuKey && slashMatchKey) {
        slashDismissedKey = slashMatchKey;
      }
      if (detail !== plusMenuKey && plusMenuOpen) {
        closePlusMenu(false);
      }
    };
    const onFocusComposer = () => {
      if (isPaneComposer) return;
      requestAnimationFrame(() => textareaEl?.focus());
    };
    window.addEventListener('clankers:close-popovers', onClosePopovers);
    window.addEventListener('clankers:focus-composer', onFocusComposer);
    return () => {
      window.removeEventListener('clankers:close-popovers', onClosePopovers);
      window.removeEventListener('clankers:focus-composer', onFocusComposer);
    };
  });

  $effect(() => {
    if (slashMenuOpen && !wasSlashMenuOpen) {
      window.dispatchEvent(new CustomEvent('clankers:close-popovers', { detail: slashMenuKey }));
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
    if (!slashMenuOpen || !slashMenuEl) return;
    const activeBtn = slashMenuEl.querySelector<HTMLElement>(`#${slashOptionId(slashSelectedIndex)}`);
    activeBtn?.scrollIntoView({ block: 'nearest' });
  });

  $effect(() => {
    if (autofocus && textareaEl) {
      requestAnimationFrame(() => textareaEl?.focus());
    }
  });

  // Team card "Edit prompt" hands the composer a one-shot draft; consume it so remounts keep user edits.
  $effect(() => {
    const prefill = store.composerPrefill;
    if (!prefill) return;
    if (untrack(() => isPaneComposer)) return;
    const text = store.consumeComposerPrefill(prefill.version);
    if (text === null) return;
    draftChatId = untrack(() => targetChatId);
    draft = text;
    slashDismissedKey = null;
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(text.length, text.length);
    });
  });

  $effect(() => {
    const nextChatId = targetChatId;
    if (nextChatId !== draftChatId) {
      // The first send creates the chat mid-submit: keep whatever is in the box rather than
      // loading the (empty) stored draft for the brand-new chat id.
      const createdBySubmit = draftChatId === null && untrack(() => submitting);
      draftChatId = nextChatId;
      if (!createdBySubmit) draft = loadComposerDraft(nextChatId);
    }
    if (textareaEl) {
      requestAnimationFrame(() => autoResize());
    }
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

  function syncHighlightScroll() {
    if (!textareaEl || !highlightBackdropEl) return;
    highlightBackdropEl.scrollTop = textareaEl.scrollTop;
    highlightBackdropEl.scrollLeft = textareaEl.scrollLeft;
  }

  function autoResize() {
    if (!textareaEl) return;
    // Empty drafts must not measure scrollHeight: in Chromium a wrapped placeholder inflates scrollHeight when narrow.
    if (draft.length === 0) {
      textareaEl.style.height = '';
      syncHighlightScroll();
      return;
    }
    if (textareaEl.clientWidth === 0) return;
    textareaEl.style.height = 'auto';
    textareaEl.style.height = Math.min(textareaEl.scrollHeight, 220) + 'px';
    syncHighlightScroll();
  }

  function syncSlashCursor() {
    if (!textareaEl) return;
    slashCursorPos = textareaEl.selectionStart ?? draft.length;
  }

  function handleInput() {
    slashDismissedKey = null;
    syncSlashCursor();
    saveComposerDraft(targetChatId, draft);
    autoResize();
  }

  function selectSlashSkill(skill: SkillInfo) {
    if (!slashMatch) return;
    const applied = applySlashSkillSelection(draft, slashMatch, skill.name);
    draft = applied.text;
    slashCursorPos = applied.cursorPos;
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

  function nextAttachmentKey(): string {
    nextAttSeq += 1;
    return `att-pending-${Date.now()}-${nextAttSeq}`;
  }

  function finishPendingUpload(key: string, uploaded: Attachment) {
    const exists = pendingItems.some((item) => item.key === key);
    if (!exists) {
      void api.deleteAttachment(uploaded.filename).catch(() => {});
      return;
    }
    pendingItems = pendingItems.map((item) =>
      item.key === key
        ? {
            ...item,
            name: uploaded.original_name || item.name,
            isImage: uploaded.is_image,
            uploading: false,
            attachment: uploaded
          }
        : item
    );
  }

  function failPendingUpload(key: string, message: string) {
    pendingItems = pendingItems.map((item) =>
      item.key === key ? { ...item, uploading: false, error: message } : item
    );
    store.showToast(message, { variant: 'error' });
  }

  async function runUpload(key: string, upload: () => Promise<Attachment>) {
    try {
      finishPendingUpload(key, await upload());
    } catch (e: any) {
      failPendingUpload(key, e?.message || 'Upload failed');
    }
  }

  function retryAttachment(key: string) {
    const target = pendingItems.find((item) => item.key === key);
    if (!target?.upload || target.uploading) return;
    const upload = target.upload;
    pendingItems = pendingItems.map((item) =>
      item.key === key ? { ...item, uploading: true, error: undefined } : item
    );
    void runUpload(key, upload);
  }

  export async function addFiles(files: FileList | File[]) {
    const list = Array.from(files);
    if (list.length === 0) return;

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

    pendingItems = [...pendingItems, ...entries.map((e) => e.item)];

    await Promise.all(entries.map(({ item }) => runUpload(item.key, item.upload)));
  }

  async function handleAttachClick() {
    if (picking) return;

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

      pendingItems = [...pendingItems, ...entries.map((e) => e.item)];

      await Promise.all(entries.map(({ item }) => runUpload(item.key, item.upload)));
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
      pendingItems = [...pendingItems, ...entries.map((e) => e.item)];

      await Promise.all(entries.map(({ item }) => runUpload(item.key, item.upload)));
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
    }
  }

  function removeAttachment(key: string) {
    const target = pendingItems.find((item) => item.key === key);
    if (target?.previewUrl) URL.revokeObjectURL(target.previewUrl);
    pendingItems = pendingItems.filter((item) => item.key !== key);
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
      pendingItems = [...pendingItems, ...restored];
    }
    if (removed.contextItems.length > 0) {
      store.restoreContextItems(removed.contextItems);
    }
    requestAnimationFrame(() => {
      autoResize();
      textareaEl?.focus();
    });
  }

  function sendForTarget(text: string, atts: Attachment[]): Promise<unknown> {
    if (!isPaneComposer) return store.sendMessage(text, atts);
    // Split-view pane: must never fall back to sendMessage, which targets the active chat.
    const sendToChat = (store as any).sendMessageToChat as
      | ((chatId: string, content: string, attachments: Attachment[]) => Promise<unknown>)
      | undefined;
    if (typeof sendToChat !== 'function' || !chatId) {
      store.showToast('Sending from this pane is not available yet', { variant: 'error' });
      return Promise.resolve(null);
    }
    return sendToChat.call(store, chatId, text, atts);
  }

  async function submit() {
    if (!canSend || submitting) return;
    const submitChatId = targetChatId;
    const text = draft;
    const itemsSnapshot = [...pendingItems];
    const atts = [...readyAttachments];
    submitting = true;
    try {
      const started = await sendForTarget(text, atts);
      if (started) {
        onSent?.();
        const sentKeys = new Set(itemsSnapshot.map((item) => item.key));
        for (const item of itemsSnapshot) {
          if (item.previewUrl) URL.revokeObjectURL(item.previewUrl);
        }
        clearComposerDraft(submitChatId);
        draftChatId = targetChatId;
        // Slow createChat: keep anything typed after the snapshot instead of wiping it.
        const remaining =
          draft === text ? '' : draft.startsWith(text) ? draft.slice(text.length).trimStart() : draft;
        draft = remaining;
        if (remaining) saveComposerDraft(targetChatId, remaining);
        slashCursorPos = 0;
        slashDismissedKey = null;
        pendingItems = pendingItems.filter((item) => !sentKeys.has(item.key));
        requestAnimationFrame(() => autoResize());
      }
    } finally {
      submitting = false;
    }
  }

  function closeRepoMenu(restoreFocus = false) {
    repoMenuOpen = false;
    if (restoreFocus) {
      requestAnimationFrame(() => repoTriggerEl?.focus());
    }
  }

  function openProjectModalFromMenu(open: () => void) {
    // The menu item unmounts with the menu; park focus on the trigger so the modal's
    // focus trap restores to it on close instead of dropping focus to <body>.
    repoMenuOpen = false;
    repoTriggerEl?.focus();
    open();
  }

  function handleRepoMenuKeydown(e: KeyboardEvent) {
    const items = Array.from(
      repoMenuEl?.querySelectorAll<HTMLButtonElement>(
        'button[role="menuitemradio"], button[role="menuitem"]'
      ) ?? []
    );
    if (items.length === 0) return;
    const active = document.activeElement as HTMLElement | null;
    const idx = active ? items.indexOf(active as HTMLButtonElement) : -1;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      const next = idx < 0 ? 0 : (idx + 1) % items.length;
      items[next]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      const prev = idx <= 0 ? items.length - 1 : idx - 1;
      items[prev]?.focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      items[items.length - 1]?.focus();
    }
  }

  function positionPlusMenu() {
    if (!plusMenuEl || !plusTriggerEl) return;
    const pos = computeFloatingPosition(
      plusTriggerEl.getBoundingClientRect(),
      {
        width: plusMenuEl.offsetWidth,
        height: Math.min(plusMenuEl.scrollHeight, PLUS_MENU_MAX_HEIGHT)
      },
      { placement: 'top', align: 'start', offset: 8 }
    );
    plusMenuPos = {
      top: pos.top,
      left: pos.left,
      maxHeight: Math.min(PLUS_MENU_MAX_HEIGHT, pos.maxHeight)
    };
  }

  function plusMenuItems(): HTMLButtonElement[] {
    return Array.from(
      plusMenuEl?.querySelectorAll<HTMLButtonElement>(
        'button[role="menuitem"], button[role="menuitemradio"]'
      ) ?? []
    );
  }

  function openPlusMenu(focus: 'first' | 'last' = 'first') {
    plusMenuOpen = true;
    plusPermOpen = false;
    window.dispatchEvent(new CustomEvent('clankers:close-popovers', { detail: plusMenuKey }));
    requestAnimationFrame(() => {
      const items = plusMenuItems();
      (focus === 'last' ? items[items.length - 1] : items[0])?.focus();
    });
  }

  function closePlusMenu(restoreFocus: boolean) {
    plusMenuOpen = false;
    plusPermOpen = false;
    if (restoreFocus) requestAnimationFrame(() => plusTriggerEl?.focus());
  }

  function handlePlusTriggerKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      openPlusMenu(e.key === 'ArrowUp' ? 'last' : 'first');
    }
  }

  function handlePlusMenuKeydown(e: KeyboardEvent) {
    const items = plusMenuItems();
    if (items.length === 0) return;
    const active = document.activeElement as HTMLButtonElement | null;
    const idx = active ? items.indexOf(active) : -1;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      items[idx < 0 ? 0 : (idx + 1) % items.length]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      items[idx <= 0 ? items.length - 1 : idx - 1]?.focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      items[items.length - 1]?.focus();
    } else if (e.key === 'Tab') {
      e.preventDefault();
      closePlusMenu(true);
    } else if (e.key === 'ArrowRight' && active?.dataset.plusPerm !== undefined && !plusPermOpen) {
      e.preventDefault();
      togglePlusPerm(true);
    } else if (e.key === 'ArrowLeft' && plusPermOpen) {
      e.preventDefault();
      plusPermOpen = false;
      requestAnimationFrame(() =>
        plusMenuEl?.querySelector<HTMLButtonElement>('[data-plus-perm]')?.focus()
      );
    }
  }

  function togglePlusPerm(focusChecked: boolean) {
    plusPermOpen = !plusPermOpen;
    if (!plusPermOpen || !focusChecked) return;
    requestAnimationFrame(() => {
      const group = plusMenuEl?.querySelector<HTMLElement>(`#${plusPermGroupId}`);
      const radios = Array.from(
        group?.querySelectorAll<HTMLButtonElement>('button[role="menuitemradio"]') ?? []
      );
      (radios.find((r) => r.getAttribute('aria-checked') === 'true') ?? radios[0])?.focus();
    });
  }

  function plusAddFiles() {
    if (picking) return;
    closePlusMenu(false);
    textareaEl?.focus();
    void handleAttachClick();
  }

  function plusOpenDrawer(tab: 'linear' | 'slack') {
    closePlusMenu(false);
    store.openContextDrawer(tab);
  }

  function plusInsertSlash() {
    closePlusMenu(false);
    const el = textareaEl;
    const start = el?.selectionStart ?? draft.length;
    const end = el?.selectionEnd ?? start;
    const before = draft.slice(0, start);
    // matchSlashTrigger only fires at line start or after whitespace.
    const insert = before.length === 0 || /\s$/.test(before) ? '/' : ' /';
    draft = before + insert + draft.slice(end);
    const cursor = start + insert.length;
    slashCursorPos = cursor;
    slashDismissedKey = null;
    saveComposerDraft(targetChatId, draft);
    requestAnimationFrame(() => {
      autoResize();
      if (!textareaEl) return;
      textareaEl.focus();
      textareaEl.setSelectionRange(cursor, cursor);
    });
  }

  function plusPickPermission(modeId: string) {
    void store.setPermissionMode(modeId, store.activeAgentId);
    closePlusMenu(true);
  }

  function plusStartSideChat() {
    if (!canStartSideChat) return;
    closePlusMenu(false);
    const startEmpty = (store as any).startEmptySideChat as ((chatId?: string) => void) | undefined;
    if (typeof startEmpty === 'function') startEmpty.call(store, targetChatId ?? undefined);
    else store.openContextDrawer('sidechat');
  }

  $effect(() => {
    if (!plusMenuOpen) return;
    return untrack(() => registerEscapeLayer(`composer-plus-menu-${uid}`, () => closePlusMenu(true)));
  });

  $effect(() => {
    if (!plusMenuOpen) return;
    return listenOutsideClick(
      () => [plusMenuEl, plusTriggerEl],
      () => closePlusMenu(false)
    );
  });

  $effect(() => {
    const menu = plusMenuEl;
    void plusPermOpen;
    if (!plusMenuOpen || !menu) {
      plusMenuPos = null;
      return;
    }
    untrack(positionPlusMenu);
    window.addEventListener('resize', positionPlusMenu);
    window.addEventListener('scroll', positionPlusMenu, true);
    return () => {
      window.removeEventListener('resize', positionPlusMenu);
      window.removeEventListener('scroll', positionPlusMenu, true);
    };
  });

  function isAttachShortcut(e: KeyboardEvent) {
    return (
      (isMac ? e.metaKey : e.ctrlKey) &&
      !e.shiftKey &&
      !e.altKey &&
      e.key.toLowerCase() === 'u'
    );
  }

  function handleKeydown(e: KeyboardEvent) {
    if (isAttachShortcut(e) && !e.isComposing) {
      e.preventDefault();
      void handleAttachClick();
      return;
    }

    if (handlesStopShortcut && isStreaming && (e.metaKey || e.ctrlKey) && e.key === '.') {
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

    if (
      e.key === 'Escape' &&
      isStreaming &&
      !repoMenuOpen &&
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
  $effect(() => {
    if (!repoMenuOpen) return;
    return listenOutsideClick(
      () => [repoMenuEl, repoTriggerEl],
      () => {
        repoMenuOpen = false;
      }
    );
  });

  $effect(() => {
    if (!slashMenuOpen) return;
    return listenOutsideClick(
      () => [slashMenuEl, textareaEl],
      () => {
        if (slashMatchKey) {
          slashDismissedKey = slashMatchKey;
        }
      }
    );
  });
</script>

<div class="composer-wrap">
  <span class="sr-only" aria-live="polite" aria-atomic="true">{queueAnnouncement}</span>
  <span class="sr-only" aria-live="polite" aria-atomic="true">
    {stopArmed ? 'Press Escape again to stop the response' : ''}
  </span>
  {#if queuedMessages.length > 0 && targetChatId}
    {@const activeChatId = targetChatId}
    <div class="queue-tray" role="region" aria-label="Queued messages">
      <div class="queue-header">
        <span class="queue-title">
          <Clock size={12} aria-hidden="true" />
          <span>Queued ({queuedMessages.length})</span>
        </span>
        <div class="queue-header-actions">
          {#if !isStreaming}
            <button
              type="button"
              class="queue-hdr-btn send"
              onclick={() => store.sendQueuedMessageNow(activeChatId)}
              aria-label="Send next queued message"
            >
              Send next
            </button>
          {/if}
          {#if queuedMessages.length > 1}
            <button
              type="button"
              class="queue-hdr-btn"
              onclick={() => store.clearQueueWithUndo(activeChatId)}
              aria-label="Clear queued messages"
            >
              Clear
            </button>
          {/if}
        </div>
      </div>
      <div class="queue-list" role="list">
        {#each queuedMessages as item (item.id)}
          {@const preview = summarizeQueuedMessage(item)}
          {@const previewSegments = tokenizeSlashSkills(preview, store.skills)}
          {@const hasText = item.content.trim().length > 0}
          <div
            class="queue-item"
            role="listitem"
            animate:flip={{ duration: reduceMotion ? 0 : 180 }}
          >
            <div class="queue-item-body">
              <span class="queue-item-text" title={item.content || preview}>
                {#each previewSegments as seg}
                  {#if seg.skill && seg.skill.name.toLowerCase() === 'clank'}
                    <span class="skill-token clank-skill-pill">
                      <RobotAvatar avatar="roger" accent="#e5a928" size={14} rounded="rounded" />
                      <span>{seg.text}</span>
                    </span>
                  {:else if seg.skill}
                    <span class="skill-token">{seg.text}</span>
                  {:else}
                    {seg.text}
                  {/if}
                {/each}
              </span>
              {#if hasText && (item.attachments.length > 0 || item.contextItems.length > 0)}
                <span class="queue-item-meta">
                  {#if item.attachments.length > 0}
                    <span>
                      {item.attachments.length === 1
                        ? '1 file'
                        : `${item.attachments.length} files`}
                    </span>
                  {/if}
                  {#if item.contextItems.length > 0}
                    <span>{item.contextItems.length} ctx</span>
                  {/if}
                </span>
              {/if}
            </div>
            <div class="queue-item-actions">
              {#if !isStreaming}
                <button
                  type="button"
                  class="queue-action-btn"
                  onclick={() => store.sendQueuedMessageNow(item.chatId, item.id)}
                  title="Send now"
                  aria-label={`Send queued message: ${preview}`}
                >
                  <ArrowUp size={12} />
                </button>
              {/if}
              <button
                type="button"
                class="queue-action-btn"
                onclick={() => editQueuedMessage(item)}
                title="Edit queued message"
                aria-label={`Edit queued message: ${preview}`}
              >
                <Pencil size={12} />
              </button>
              <button
                type="button"
                class="queue-action-btn"
                onclick={() => store.removeQueuedMessage(item.chatId, item.id)}
                title="Remove queued message"
                aria-label={`Remove queued message: ${preview}`}
              >
                <X size={12} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#if store.pendingTeamCardLink && !targetChatId}
    {@const link = store.pendingTeamCardLink}
    <div class="team-draft-banner" role="status">
      <Users size={12} aria-hidden="true" />
      <span class="team-draft-text">
        Drafting from Team card: <strong>{link.title}</strong>
      </span>
      <span class="team-draft-hint">Sending marks the card started</span>
      <button
        type="button"
        class="team-draft-dismiss"
        onclick={() => store.dismissTeamCardLink()}
        aria-label={`Unlink draft from Team card ${link.title}`}
        title="Unlink from card (keeps your draft)"
      >
        <X size={12} aria-hidden="true" />
      </button>
    </div>
  {/if}

<div class="composer-shell" class:has-skill={hasUsedSkills}>
  {#if paneContextItems.length > 0}
    <div class="ctx-strip" role="group" aria-label="Attached context items">
      {#each paneContextItems as item (item.id)}
        <div
          class="ctx-card"
          class:ctx-quote={item.kind === 'quote'}
          class:ctx-side-chat={item.kind === 'side_chat'}
          class:ctx-doc-comments={item.kind === 'doc_comments'}
          class:ctx-flash={flashCtxIds[item.id]}
          title={item.snippet}
        >
          <span class="ctx-icon" aria-hidden="true">
            {#if item.kind === 'linear'}
              <Ticket size={12} />
            {:else if item.kind === 'slack'}
              <Hash size={12} />
            {:else if item.kind === 'diff'}
              <GitBranch size={12} />
            {:else if item.kind === 'quote'}
              <Quote size={12} />
            {:else if item.kind === 'side_chat'}
              <MessagesSquare size={12} />
            {:else if item.kind === 'doc_comments'}
              <MessageSquareText size={12} />
            {:else}
              <FileText size={12} />
            {/if}
          </span>
          {#if item.kind === 'doc_comments' && item.ref_id}
            <button
              type="button"
              class="ctx-info ctx-open"
              aria-label={`Open ${item.title} in document viewer`}
              title={item.snippet}
              onclick={() => void store.openDocFile(item.ref_id)}
            >
              <span class="ctx-title">{item.title}</span>
              {#if item.subtitle}
                <span class="ctx-sub">{item.subtitle}</span>
              {/if}
            </button>
          {:else}
            <span class="ctx-info">
              <span class="ctx-title">{item.title}</span>
              {#if item.subtitle}
                <span class="ctx-sub">{item.subtitle}</span>
              {/if}
            </span>
          {/if}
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

  {#if pendingItems.length > 0}
    <div class="att-strip" role="group" aria-label="Pending attachments">
      {#each pendingItems as item (item.key)}
        {@const thumbSrc =
          item.previewUrl ?? (item.attachment ? resolveAttachmentUrl(item.attachment.url) : null)}
        <div
          class="att-chip"
          class:uploading={item.uploading}
          class:failed={Boolean(item.error)}
          aria-busy={item.uploading ? 'true' : undefined}
          title={item.error ? `Upload failed: ${item.error}` : undefined}
        >
          {#if item.error}
            <AlertCircle size={12} class="att-fail-ico" aria-hidden="true" />
          {:else if item.isImage && thumbSrc}
            <img src={thumbSrc} alt={item.name} class="att-thumb" />
          {:else if item.uploading}
            <span class="att-spinner" aria-hidden="true"></span>
          {:else}
            <Paperclip size={12} />
          {/if}
          <span class="att-name">{item.name}</span>
          {#if item.error}
            <span class="sr-only">upload failed</span>
            {#if item.upload}
              <button
                type="button"
                class="att-retry"
                onclick={() => retryAttachment(item.key)}
                aria-label={`Retry uploading ${item.name}`}
                title="Retry upload"
              >
                <RotateCcw size={11} aria-hidden="true" />
                <span>Retry</span>
              </button>
            {/if}
          {/if}
          <button
            type="button"
            class="att-remove"
            onclick={() => removeAttachment(item.key)}
            aria-label={`Remove ${item.name}`}
          >
            <X size={12} />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  {#if slashMenuOpen}
    <!-- Keyboard stays in the textarea (combobox); this click guard only stops outside-click handling. -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      bind:this={slashMenuEl}
      id={slashListboxId}
      class="slash-menu"
      role="listbox"
      aria-label="Loaded skills"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onmousedown={(e) => e.preventDefault()}
    >
      <div class="slash-menu-header">
        <span class="slash-menu-title">
          <Sparkles size={12} aria-hidden="true" />
          <span>Skills</span>
        </span>
        <span class="slash-menu-count">
          {#if store.skillsLoading && store.skills.length === 0}
            Loading…
          {:else}
            {filteredSlashSkills.length} {filteredSlashSkills.length === 1 ? 'skill' : 'skills'}
          {/if}
        </span>
      </div>

      {#if filteredSlashSkills.length === 0}
        <div class="slash-menu-empty" role="status">
          {#if store.skillsLoading && store.skills.length === 0}
            Loading skills…
          {:else if slashMatch?.query}
            No matching skills for "/{slashMatch.query}"
          {:else}
            No skills loaded
          {/if}
        </div>
      {:else}
        <div class="slash-menu-list">
          {#each filteredSlashSkills as skill, idx (skill.name)}
            <button
              type="button"
              id={slashOptionId(idx)}
              class="slash-item"
              class:selected={idx === slashSelectedIndex}
              role="option"
              tabindex="-1"
              aria-selected={idx === slashSelectedIndex}
              onmouseenter={() => (slashSelectedIndex = idx)}
              onclick={() => selectSlashSkill(skill)}
            >
              <div class="slash-item-top">
                {#if skill.name.toLowerCase() === 'clank'}
                  <RobotAvatar avatar="roger" accent="#e5a928" size={16} rounded="rounded" />
                {/if}
                <span class="slash-item-name">/{skill.name}</span>
                {#if skill.argument_hint}
                  <span class="slash-item-hint">{skill.argument_hint}</span>
                {/if}
                {#if skill.source === 'project'}
                  <span class="slash-item-badge">project</span>
                {:else if skill.source === 'builtin'}
                  <span class="slash-item-badge">roger</span>
                {/if}
              </div>
              {#if skill.description}
                <span class="slash-item-desc">{skill.description}</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <div class="composer-input-wrap">
    {#if hasUsedSkills}
      <div
        bind:this={highlightBackdropEl}
        class="composer-highlight-backdrop"
        aria-hidden="true"
      >{#each draftSegments as seg}{#if seg.skill}<mark class="composer-skill-mark">{seg.text}</mark>{:else}{seg.text}{/if}{/each}{'\u200b'}</div>
    {/if}

    <textarea
      bind:this={textareaEl}
      class="composer-input"
      class:has-skill-highlight={hasUsedSkills}
      bind:value={draft}
      rows={1}
      placeholder={effectivePlaceholder}
      role="combobox"
      aria-label="Chat message"
      aria-autocomplete="list"
      aria-expanded={slashMenuOpen}
      aria-controls={slashMenuOpen ? slashListboxId : undefined}
      aria-activedescendant={slashMenuOpen && activeSlashSkill
        ? slashOptionId(slashSelectedIndex)
        : undefined}
      oninput={handleInput}
      onscroll={syncHighlightScroll}
      onclick={() => {
        syncSlashCursor();
      }}
      onkeyup={(e) => {
        if (
          e.key === 'ArrowLeft' ||
          e.key === 'ArrowRight' ||
          e.key === 'Home' ||
          e.key === 'End'
        ) {
          syncSlashCursor();
        }
      }}
      aria-describedby={sendHintId}
      aria-keyshortcuts={isMac ? 'Meta+U' : 'Control+U'}
      onkeydown={handleKeydown}
      onpaste={handlePaste}
    ></textarea>
  </div>
  <!-- Keyboard help is screen-reader only; the visible UI stays quiet. -->
  <span id={sendHintId} class="sr-only">
    {sendHint} {attachShortcutLabel} adds files.{#if isStreaming}
      Messages queue while a response runs; press Escape twice to stop.{/if}
  </span>
  {#if stopArmed}
    <p class="composer-hint" aria-hidden="true">
      Press Esc again to stop · {stopShortcutLabel} stops immediately
    </p>
  {/if}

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
    <div class="composer-left" role="group" aria-label="Attachments and workspace">
      <button
        bind:this={plusTriggerEl}
        type="button"
        class="plus-btn"
        class:picking
        class:open={plusMenuOpen}
        aria-haspopup="menu"
        aria-expanded={plusMenuOpen}
        aria-controls={plusMenuOpen ? plusMenuId : undefined}
        aria-busy={picking || uploading ? 'true' : undefined}
        aria-label="Add files, context, and more"
        title="Add files, context, and more"
        onclick={(e) => {
          e.stopPropagation();
          if (plusMenuOpen) closePlusMenu(false);
          else openPlusMenu();
        }}
        onkeydown={handlePlusTriggerKeydown}
      >
        <Plus size={16} aria-hidden="true" />
      </button>

      {#if plusMenuOpen}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <div
          bind:this={plusMenuEl}
          id={plusMenuId}
          class="plus-menu"
          class:positioned={plusMenuPos !== null}
          role="menu"
          aria-label="Add to message"
          tabindex="-1"
          style:top={plusMenuPos ? `${plusMenuPos.top}px` : undefined}
          style:left={plusMenuPos ? `${plusMenuPos.left}px` : undefined}
          style:max-height={plusMenuPos ? `${plusMenuPos.maxHeight}px` : undefined}
          onclick={(e) => e.stopPropagation()}
          onkeydown={handlePlusMenuKeydown}
        >
          <button
            type="button"
            class="plus-item"
            role="menuitem"
            tabindex="-1"
            aria-keyshortcuts={isMac ? 'Meta+U' : 'Control+U'}
            aria-disabled={picking ? 'true' : undefined}
            onclick={plusAddFiles}
          >
            <ImagePlus size={15} class="plus-item-ico" aria-hidden="true" />
            <span class="plus-item-label">Add files or photos</span>
            <kbd class="plus-kbd" aria-hidden="true">{attachShortcutLabel}</kbd>
          </button>
          <button
            type="button"
            class="plus-item"
            role="menuitem"
            tabindex="-1"
            onclick={() => plusOpenDrawer('linear')}
          >
            <Ticket size={15} class="plus-item-ico" aria-hidden="true" />
            <span class="plus-item-label">Attach Linear issue</span>
          </button>
          <button
            type="button"
            class="plus-item"
            role="menuitem"
            tabindex="-1"
            onclick={() => plusOpenDrawer('slack')}
          >
            <Hash size={15} class="plus-item-ico" aria-hidden="true" />
            <span class="plus-item-label">Attach Slack message</span>
          </button>

          <div class="plus-sep" role="separator"></div>

          <button
            type="button"
            class="plus-item"
            role="menuitem"
            tabindex="-1"
            onclick={plusInsertSlash}
          >
            <SquareSlash size={15} class="plus-item-ico" aria-hidden="true" />
            <span class="plus-item-label">Slash commands</span>
            <kbd class="plus-kbd" aria-hidden="true">/</kbd>
          </button>
          {#if permissionModes.length > 0}
            <button
              type="button"
              class="plus-item"
              class:expanded={plusPermOpen}
              role="menuitem"
              tabindex="-1"
              data-plus-perm
              aria-expanded={plusPermOpen}
              aria-controls={plusPermOpen ? plusPermGroupId : undefined}
              aria-label={`Permission mode: ${activePermissionMode.name}`}
              onclick={(e) => togglePlusPerm(e.detail === 0)}
            >
              {#if activePermissionMode.isBypass}
                <Zap size={15} class="plus-item-ico bypass" aria-hidden="true" />
              {:else}
                <Shield size={15} class="plus-item-ico" aria-hidden="true" />
              {/if}
              <span class="plus-item-label">Permission mode</span>
              <span class="plus-item-value" class:bypass={Boolean(activePermissionMode.isBypass)}>
                {activePermissionMode.shortLabel ?? activePermissionMode.name}
              </span>
              <ChevronRight size={13} class="plus-item-caret" aria-hidden="true" />
            </button>
            {#if plusPermOpen}
              <div
                id={plusPermGroupId}
                class="plus-sub"
                role="group"
                aria-label="Permission mode"
              >
                {#each permissionModes as mode (mode.id)}
                  {@const checked = mode.id === activePermissionMode.id}
                  <button
                    type="button"
                    class="plus-item plus-sub-item"
                    class:bypass={Boolean(mode.isBypass)}
                    role="menuitemradio"
                    tabindex="-1"
                    aria-checked={checked}
                    title={mode.description || undefined}
                    onclick={() => plusPickPermission(mode.id)}
                  >
                    <span class="plus-check-slot" aria-hidden="true">
                      {#if checked}<Check size={13} />{/if}
                    </span>
                    <span class="plus-item-label">{mode.name}</span>
                  </button>
                {/each}
              </div>
            {/if}
          {/if}

          <div class="plus-sep" role="separator"></div>

          <button
            type="button"
            class="plus-item"
            role="menuitem"
            tabindex="-1"
            aria-disabled={canStartSideChat ? undefined : 'true'}
            title={canStartSideChat ? undefined : 'Send a message first to start a side chat'}
            onclick={plusStartSideChat}
          >
            <MessageSquarePlus size={15} class="plus-item-ico" aria-hidden="true" />
            <span class="plus-item-label">Start side chat</span>
          </button>
        </div>
      {/if}

      <div class="repo-anchor">
        <button
          bind:this={repoTriggerEl}
          type="button"
          class="repo-trigger"
          aria-haspopup="menu"
          aria-expanded={repoMenuOpen}
          aria-label={activeProject ? `Workspace folder: ${activeProject.name}` : 'Select workspace folder'}
          onclick={(e) => {
            e.stopPropagation();
            repoMenuOpen = !repoMenuOpen;
            if (repoMenuOpen) {
              window.dispatchEvent(
                new CustomEvent('clankers:close-popovers', { detail: repoPickerKey })
              );
              requestAnimationFrame(() => {
                const first = repoMenuEl?.querySelector<HTMLButtonElement>(
                  'button[role="menuitemradio"][aria-checked="true"], button[role="menuitemradio"], button[role="menuitem"]'
                );
                (first ?? repoMenuEl)?.focus();
              });
            }
          }}
        >
          <Folder size={15} class="repo-ico" />
          <span class="repo-label">{activeProject ? activeProject.name : 'No repo'}</span>
        </button>

        {#if repoMenuOpen}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            bind:this={repoMenuEl}
            class="repo-menu"
            class:positioned={repoMenuPos !== null}
            role="menu"
            aria-label="Select repository"
            tabindex="-1"
            style:top={repoMenuPos ? `${repoMenuPos.top}px` : undefined}
            style:left={repoMenuPos ? `${repoMenuPos.left}px` : undefined}
            style:max-height={repoMenuPos ? `${repoMenuPos.maxHeight}px` : undefined}
            onclick={(e) => e.stopPropagation()}
            onkeydown={handleRepoMenuKeydown}
          >
            <button
              type="button"
              class="repo-item"
              class:active={!activeProject}
              role="menuitemradio"
              aria-checked={!activeProject}
              onclick={() => {
                void store.setProject(null);
                closeRepoMenu(true);
              }}
            >
              <span>No repo</span>
            </button>
            {#each store.projects as proj (proj.id)}
              <div class="repo-row" role="none" class:active={activeProject?.id === proj.id}>
                <button
                  type="button"
                  class="repo-item"
                  role="menuitemradio"
                  aria-checked={activeProject?.id === proj.id}
                  onclick={() => {
                    void store.setProject(proj.id);
                    closeRepoMenu(true);
                  }}
                >
                  <span class="repo-dot" style:background={proj.color}></span>
                  <span class="repo-item-name">{proj.name}</span>
                </button>
                <button
                  type="button"
                  class="repo-edit-btn"
                  role="menuitem"
                  title="Edit repo"
                  aria-label={`Edit ${proj.name}`}
                  onclick={(e) => {
                    e.stopPropagation();
                    openProjectModalFromMenu(() => store.openEditProject(proj));
                  }}
                >
                  <Pencil size={12} aria-hidden="true" />
                </button>
              </div>
            {/each}
            <div class="repo-sep" role="separator"></div>
            <button
              type="button"
              class="repo-item add"
              role="menuitem"
              onclick={() => openProjectModalFromMenu(() => store.openCreateProject())}
            >
              <Plus size={12} />
              <span>Add repo folder…</span>
            </button>
          </div>
        {/if}
      </div>

      <BranchPickerMenu />
    </div>

    <div class="composer-right" role="group" aria-label="Model and send controls">
      <ModelPickerMenu />

      <ContextWindowPopover />

      {#if isStreaming && !hasContent}
        <button
          type="button"
          class="send-btn stop"
          onclick={requestStop}
          title={`Stop generating (${stopShortcutLabel}, or Esc twice in an empty composer)`}
          aria-label="Stop generating"
          aria-keyshortcuts="Meta+Period Control+Period"
        >
          <Square size={12} fill="currentColor" aria-hidden="true" />
        </button>
      {:else if isStreaming}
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
          title={isBusy ? 'Creating chat…' : 'Send message'}
          aria-label={isBusy ? 'Creating chat…' : 'Send message'}
        >
          {#if isBusy}
            <span class="send-spinner" aria-hidden="true"></span>
          {:else}
            <ArrowUp size={16} />
          {/if}
        </button>
      {/if}
    </div>
  </div>
</div>
</div>

<style>
  .composer-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .queue-tray {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .queue-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 2px;
  }

  .queue-title {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .queue-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .queue-hdr-btn {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    padding: 2px 6px;
    border-radius: 6px;
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .queue-hdr-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .queue-hdr-btn.send {
    color: var(--accent-text);
  }

  .queue-hdr-btn.send:hover {
    background: var(--accent-soft);
  }

  .queue-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 150px;
    overflow-y: auto;
  }

  .queue-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 8px;
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .queue-item-body {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
  }

  .queue-item-text {
    font-size: 13px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .queue-item-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    font-size: 11px;
    color: var(--text-muted);
  }

  .queue-item-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .queue-action-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .queue-action-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .team-draft-banner {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 0 10px;
    padding: 5px 6px 5px 10px;
    border-radius: 10px;
    border: 1px solid var(--accent-border);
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

  .team-draft-dismiss {
    flex-shrink: 0;
    width: 22px;
    height: 22px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .team-draft-dismiss:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .team-draft-dismiss:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  /* Named size container so the toolbar and its child pickers can compact in narrow panes.
     Fixed-position popovers inside still resolve against the viewport (no layout containment). */
  .composer-shell {
    position: relative;
    container: composer / inline-size;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-xl, 18px);
    box-shadow: var(--shadow-composer, 0 1px 2px rgba(0, 0, 0, 0.04), 0 8px 24px rgba(0, 0, 0, 0.06));
    padding: 14px 12px 10px 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition:
      border-color var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      box-shadow var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .slash-menu {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 0;
    right: 0;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.42);
    z-index: 230;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .slash-menu-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 12px 6px;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .slash-menu-title {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .slash-menu-count {
    font-size: 11px;
    color: var(--text-muted);
  }

  .slash-menu-list {
    max-height: 280px;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .slash-menu-empty {
    padding: 14px 12px;
    font-size: 12.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .slash-item {
    width: 100%;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    padding: 7px 10px;
    border-radius: 9px;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 2px;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .slash-item:hover,
  .slash-item.selected {
    background: var(--bg-surface-hover);
  }

  .slash-item-top {
    display: flex;
    align-items: baseline;
    gap: 7px;
    min-width: 0;
  }

  .slash-item-name {
    font-size: 13px;
    font-weight: 550;
    color: var(--skill-blue);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .slash-item-hint {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
  }

  .slash-item-badge {
    margin-left: auto;
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    flex-shrink: 0;
  }

  .slash-item-desc {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .composer-shell:focus-within {
    border-color: var(--border-medium);
  }

  .composer-shell.has-skill {
    border-color: var(--skill-blue-border);
  }

  .skill-token {
    color: var(--skill-blue);
    font-weight: 500;
  }

  .clank-skill-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px 0 3px;
    margin: 0 1px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--skill-blue) 28%, var(--border-subtle));
    background: color-mix(in srgb, var(--bg-elevated) 85%, transparent);
    vertical-align: -2px;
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

  .ctx-card.ctx-quote,
  .ctx-card.ctx-side-chat,
  .ctx-card.ctx-doc-comments {
    max-width: 340px;
  }

  .ctx-open {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    border-radius: 4px;
  }

  .ctx-open:hover .ctx-title {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .ctx-open:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .ctx-icon {
    color: var(--accent-text);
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
    transition: opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .att-chip.uploading {
    opacity: 0.72;
  }

  .att-spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.5px solid var(--border-medium);
    border-top-color: var(--text-strong);
    animation: att-spin 0.65s linear infinite;
    flex-shrink: 0;
  }

  @keyframes att-spin {
    to {
      transform: rotate(360deg);
    }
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

  .composer-input {
    position: relative;
    display: block;
    width: 100%;
    outline: none;
    background: transparent;
    color: var(--text-primary);
    resize: none;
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

  .composer-input::placeholder {
    color: var(--text-muted);
    -webkit-text-fill-color: var(--text-muted);
  }

  .sr-file-input {
    display: none;
  }

  /* Wraps the send group onto its own row before any control can overlap or clip. */
  .composer-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 8px;
    min-width: 0;
  }

  .composer-left,
  .composer-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }

  .composer-left {
    flex: 0 1 auto;
  }

  .composer-right {
    flex: 0 1 auto;
    margin-left: auto;
  }

  .composer-left > :global(*),
  .composer-right > :global(*) {
    flex-shrink: 0;
  }

  .composer-left > .repo-anchor,
  .composer-left > :global(.bpm-anchor),
  .composer-right > :global(.mpm-anchor) {
    flex-shrink: 1;
    min-width: 0;
  }

  .repo-anchor {
    position: relative;
    display: inline-flex;
  }

  .repo-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 8px;
    border-radius: 9px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 450;
    font-family: inherit;
    cursor: pointer;
    min-width: 0;
    max-width: 220px;
    overflow: hidden;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .repo-trigger:hover,
  .repo-trigger[aria-expanded='true'] {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .repo-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .repo-trigger :global(.repo-ico) {
    color: var(--text-muted);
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

  /* Fixed + floating.ts so the menu flips/clamps instead of clipping in short windows. */
  .repo-menu {
    position: fixed;
    top: 0;
    left: 0;
    visibility: hidden;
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

  .repo-menu.positioned {
    visibility: visible;
  }

  .repo-row {
    display: flex;
    align-items: center;
    border-radius: 8px;
  }

  .repo-row:hover {
    background: var(--bg-surface-hover);
  }

  .repo-row.active {
    background: var(--bg-selected);
  }

  .repo-row .repo-item {
    flex: 1;
    min-width: 0;
  }

  .repo-row .repo-item:hover {
    background: transparent;
  }

  .repo-edit-btn {
    width: 24px;
    height: 24px;
    margin-right: 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    opacity: 0;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
  }

  .repo-row:hover .repo-edit-btn,
  .repo-row:focus-within .repo-edit-btn {
    opacity: 1;
  }

  .repo-edit-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -1px;
  }

  .repo-edit-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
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
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), transform var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-btn:hover,
  .plus-btn.open {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .plus-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .plus-btn :global(svg) {
    transition: transform var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-btn.open :global(svg) {
    transform: rotate(45deg);
  }

  /* Fixed + floating.ts like the repo menu so it flips/clamps in short windows. */
  .plus-menu {
    position: fixed;
    top: 0;
    left: 0;
    visibility: hidden;
    width: 260px;
    max-height: 420px;
    overflow-y: auto;
    padding: 5px;
    border-radius: var(--radius-lg, 12px);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-pop, 0 14px 36px rgba(0, 0, 0, 0.42));
    z-index: 220;
    outline: none;
  }

  .plus-menu.positioned {
    visibility: visible;
  }

  .plus-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: var(--row-h, 32px);
    padding: 0 8px 0 9px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-item:hover,
  .plus-item:focus-visible,
  .plus-item.expanded {
    background: var(--bg-surface-hover);
  }

  .plus-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .plus-item[aria-disabled='true'] {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .plus-item :global(.plus-item-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .plus-item :global(.plus-item-ico.bypass),
  .plus-item-value.bypass,
  .plus-sub-item.bypass .plus-item-label {
    color: var(--warning);
  }

  .plus-item-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plus-item-value {
    color: var(--text-muted);
    font-size: 12px;
    max-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plus-item :global(.plus-item-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-item.expanded :global(.plus-item-caret) {
    transform: rotate(90deg);
  }

  .plus-kbd {
    font-family: inherit;
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .plus-sub {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: 1px 0 2px 17px;
    padding-left: 6px;
    border-left: 1px solid var(--border-subtle);
  }

  .plus-sub-item {
    min-height: 28px;
    gap: 6px;
    padding-left: 4px;
  }

  .plus-sub-item[aria-checked='true'] {
    color: var(--text-strong);
    font-weight: 500;
  }

  .plus-check-slot {
    width: 15px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
  }

  .plus-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .plus-btn:active {
    transform: scale(0.92);
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .plus-btn.picking {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .send-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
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

  .send-spinner {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid var(--border-medium);
    border-top-color: var(--text-strong);
    animation: att-spin 0.65s linear infinite;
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

  @container composer (max-width: 520px) {
    .repo-trigger {
      max-width: 150px;
    }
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
    margin: 0 2px;
    font-size: 11px;
    line-height: 1.3;
    color: var(--warning);
    font-weight: 500;
  }

  .ctx-card.ctx-flash {
    animation: ctx-flash 1s ease-out;
  }

  @keyframes ctx-flash {
    0%,
    40% {
      box-shadow: 0 0 0 2px var(--accent-color);
    }
    100% {
      box-shadow: 0 0 0 0 transparent;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ctx-card.ctx-flash {
      animation: none;
      outline: 2px solid var(--focus-ring);
    }

    .composer-shell,
    .plus-item,
    .plus-btn,
    .plus-btn :global(svg),
    .plus-item :global(.plus-item-caret) {
      transition: none;
    }
  }

  .att-chip.failed {
    border-color: color-mix(in srgb, var(--danger) 60%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger);
  }

  .att-chip :global(.att-fail-ico) {
    color: var(--danger);
    flex-shrink: 0;
  }

  .att-retry {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
    background: transparent;
    color: var(--danger);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .att-retry:hover {
    background: color-mix(in srgb, var(--danger) 16%, transparent);
  }
</style>
