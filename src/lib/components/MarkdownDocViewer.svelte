<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import {
    ArrowLeft,
    Check,
    CircleAlert,
    Code,
    Copy,
    Download,
    ExternalLink,
    Eye,
    File,
    FileCode,
    FileImage,
    FileJson,
    FileSpreadsheet,
    FileText,
    Film,
    FolderOpen,
    LayoutGrid,
    List,
    ListTree,
    LoaderCircle,
    MessageSquarePlus,
    MessageSquareText,
    Music,
    Pencil,
    RefreshCw,
    RotateCcw,
    Send,
    Trash2,
    Type,
    WrapText,
    X
  } from 'lucide-svelte';
  import { api, resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
  import FileContentView from './FileContentView.svelte';
  import MarkdownCarousel from './MarkdownCarousel.svelte';
  import { SegmentedControl } from './ui';
  import type { SegmentedOption } from './ui';
  import {
    groupCommentsByBlock,
    matchCommentToBlock,
    splitMarkdownIntoBlocks,
    type MarkdownDocBlock
  } from '../docComments';
  import {
    formatFileSize,
    hasRichPreviewMode,
    richPreviewTabLabel,
    viewerKindLabel
  } from '../fileViewer';
  import { detectLanguageFromPath, highlightDiffLine } from '../highlight';
  import {
    extractMarkdownHeadings,
    handleMarkdownClickEvent,
    stripMarkdownForPlainText
  } from '../markdown';
  import { listenOutsideClick } from '../outsideClick';
  import { computeSelectionPopoverPosition } from '../sideChat';
  import type {
    Attachment,
    DocComment,
    DocCommentStatus,
    FileViewerKind,
    MarkdownFileSource
  } from '../types';

  type ViewMode = 'rendered' | 'source';
  type CommentFilter = 'all' | DocCommentStatus;

  interface CommentAnchor {
    quote: string;
    heading: string | null;
    block_index: number | null;
    line_start: number | null;
    line_end: number | null;
  }

  interface ComposerState {
    /** `block:<index>` in rendered view, `line:<n>` in source view: where the composer renders. */
    slot: string;
    anchor: CommentAnchor;
    body: string;
  }

  interface SelectionPopover {
    top: number;
    left: number;
    anchor: CommentAnchor;
    slot: string;
  }

  const QUOTE_MAX_CHARS = 240;
  const UPDATED_PILL_MS = 6000;
  const FLASH_MS = 2200;
  const FILTERS: { id: CommentFilter; label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'open', label: 'Open' },
    { id: 'sent', label: 'Sent' },
    { id: 'resolved', label: 'Resolved' }
  ];
  const SOURCE_LABELS: Record<MarkdownFileSource, string> = {
    generated: 'Generated',
    modified: 'Modified',
    referenced: 'Referenced'
  };
  const STATUS_LABELS: Record<DocCommentStatus, string> = {
    open: 'Draft',
    sent: 'Sent',
    resolved: 'Resolved'
  };

  const uid = Math.random().toString(36).slice(2, 9);
  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
  const modKey = isMac ? '⌘' : 'Ctrl+';
  const canShowInFolder = typeof window !== 'undefined' && Boolean(window.clankers?.showItemInFolder);
  const canOpenInApp = typeof window !== 'undefined' && Boolean(window.clankers?.openPath);

  let rootEl = $state<HTMLDivElement | null>(null);
  let stageEl = $state<HTMLDivElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let outlineBtnEl = $state<HTMLButtonElement | null>(null);
  let outlinePanelEl = $state<HTMLElement | null>(null);

  let view = $state<ViewMode>('rendered');
  let wrapLines = $state(false);
  let filter = $state<CommentFilter>('all');
  let outlineOpen = $state(false);
  let composer = $state<ComposerState | null>(null);
  let composerBusy = $state(false);
  let editingId = $state<string | null>(null);
  let editDraft = $state('');
  let confirmDeleteId = $state<string | null>(null);
  let busyCommentIds = $state<Record<string, boolean>>({});
  let footerBusy = $state<'send' | 'stage' | null>(null);
  let reloading = $state(false);
  let selectionPopover = $state<SelectionPopover | null>(null);
  let sourceAnchorLine = $state<number | null>(null);
  let focusedLine = $state(1);
  let flashBlocks = $state<number[]>([]);
  let flashSeq = 0;
  /** Bumped on every doc switch so in-flight saves can't touch state that belongs to the next doc. */
  let docEpoch = 0;
  let composerReturnFocus: HTMLElement | null = null;

  const timers = new Set<ReturnType<typeof setTimeout>>();
  function later(fn: () => void, ms: number): ReturnType<typeof setTimeout> {
    const id = setTimeout(() => {
      timers.delete(id);
      fn();
    }, ms);
    timers.add(id);
    return id;
  }
  onDestroy(() => {
    for (const id of timers) clearTimeout(id);
    timers.clear();
  });
  let flashLines = $state<{ start: number; end: number } | null>(null);
  let updatedVisible = $state(false);

  const file = $derived(store.activeDocFile);
  const viewerKind = $derived<FileViewerKind>(file?.viewer_kind ?? 'text');
  const isMarkdown = $derived(file?.is_markdown ?? false);
  const hasPreviewToggle = $derived(file ? hasRichPreviewMode(file.viewer_kind) : false);
  const isTextBacked = $derived(file !== null && file.content !== null);
  const isDirectMediaOrBinary = $derived(
    file !== null &&
      (file.viewer_kind === 'image' ||
        file.viewer_kind === 'pdf' ||
        file.viewer_kind === 'video' ||
        file.viewer_kind === 'audio' ||
        file.viewer_kind === 'font' ||
        file.viewer_kind === 'binary')
  );
  const showRichNonMarkdown = $derived(
    file !== null &&
      (isDirectMediaOrBinary || (hasPreviewToggle && !isMarkdown && view === 'rendered'))
  );
  const codeLang = $derived(file ? detectLanguageFromPath(file.name) : null);
  const kindBadge = $derived(file ? viewerKindLabel(file.viewer_kind, codeLang, file.extension) : '');
  const textContent = $derived(file?.content ?? '');
  const resolveDocImageUrl = $derived.by(() => {
    const chatId = store.activeChatId;
    const currentFile = file;
    if (!chatId || !currentFile) return undefined;
    return (rawSrc: string): string | null => {
      const target = resolveDocRelativePath(currentFile.resolved_path || currentFile.path, rawSrc);
      if (!target) return null;
      return api.getChatFileRawUrl(chatId, target, false, currentFile.path);
    };
  });
  const blocks = $derived(
    file && file.is_markdown
      ? splitMarkdownIntoBlocks(textContent, { resolveImageUrl: resolveDocImageUrl })
      : []
  );
  const docImageGallery = $derived.by((): Attachment[] => {
    const items: Attachment[] = [];
    const seen = new Set<string>();
    const pushImg = (src: string, alt: string) => {
      if (!src || seen.has(src)) return;
      seen.add(src);
      const label = alt.trim() || basenameFromUrl(src);
      items.push({
        id: `doc-img:${items.length}:${src}`,
        filename: basenameFromUrl(src),
        original_name: label,
        mime: 'image/png',
        size: 0,
        url: src,
        is_image: true,
        created_at: file?.modified_at ?? new Date().toISOString()
      });
    };
    for (const block of blocks) {
      if (block.kind === 'carousel' && block.slides) {
        for (const slide of block.slides) {
          if (slide.image) pushImg(slide.image.src, slide.image.alt);
        }
        continue;
      }
      if (!block.html.includes('data-md-img="true"')) continue;
      const imgRe = /<img\b[^>]*\bsrc="([^"]+)"[^>]*\balt="([^"]*)"[^>]*>/gi;
      let m: RegExpExecArray | null;
      while ((m = imgRe.exec(block.html)) !== null) {
        pushImg(decodeHtmlAttr(m[1]), decodeHtmlAttr(m[2]));
      }
    }
    return items;
  });
  const headings = $derived(file && file.is_markdown ? extractMarkdownHeadings(textContent) : []);
  const sourceLines = $derived(isTextBacked ? textContent.replace(/\r\n/g, '\n').split('\n') : []);
  const highlightedSourceLines = $derived.by(() => {
    if (!isTextBacked) return [];
    // Highlight lines cleanly; for huge files (> 4000 lines), fall back to plain escaped text for snappy rendering.
    const lang = sourceLines.length <= 4000 ? codeLang : null;
    return sourceLines.map((line) => highlightDiffLine(line, lang));
  });
  // A reload can shrink the file; keep exactly one line button in the tab order.
  const tabbableLine = $derived(Math.min(Math.max(1, focusedLine), Math.max(1, sourceLines.length)));
  const comments = $derived(store.activeDocComments);
  const filteredComments = $derived(
    filter === 'all' ? comments : comments.filter((c) => c.status === filter)
  );
  const filterCounts = $derived({
    all: comments.length,
    open: comments.filter((c) => c.status === 'open').length,
    sent: comments.filter((c) => c.status === 'sent').length,
    resolved: comments.filter((c) => c.status === 'resolved').length
  });
  const grouped = $derived(groupCommentsByBlock(filteredComments, blocks));
  const openCount = $derived(store.activeDocOpenCommentCount);
  const fileOptions = $derived.by(() => {
    const seen = new Set<string>();
    const options: Array<{ path: string; label: string }> = [];
    const push = (path: string, label: string) => {
      if (seen.has(path)) return;
      seen.add(path);
      options.push({ path, label });
    };
    if (file) push(file.path, file.display_path || file.name);
    for (const r of store.recentViewerFiles) push(r.path, r.display_path || r.name);
    for (const f of store.chatMarkdownFiles) push(f.path, f.display_path || f.name);
    return options;
  });
  const recentNonMarkdownFiles = $derived.by(() => {
    const mdPaths = new Set(store.chatMarkdownFiles.map((f) => f.path));
    return store.recentViewerFiles.filter((f) => !mdPaths.has(f.path));
  });

  type BrowserLayout = 'grid' | 'list';
  const LAYOUT_STORAGE_KEY = 'clankers.docs.browserLayout';
  let browserLayout = $state<BrowserLayout>(readStoredLayout());

  // The layout is a cosmetic preference: restricted or full storage must never break mount or toggling.
  function readStoredLayout(): BrowserLayout {
    try {
      return localStorage.getItem(LAYOUT_STORAGE_KEY) === 'list' ? 'list' : 'grid';
    } catch {
      return 'grid';
    }
  }

  function setBrowserLayout(next: BrowserLayout) {
    browserLayout = next;
    try {
      localStorage.setItem(LAYOUT_STORAGE_KEY, next);
    } catch {
      // Preference just won't persist this session.
    }
  }

  interface BrowserEntry {
    path: string;
    name: string;
    displayPath: string;
    folder: string;
    title: string;
    kind: FileViewerKind;
    kindLabel: string;
    source: MarkdownFileSource | null;
    missing: boolean;
    openComments: number;
    modifiedAt: string | null;
    byteSize: number | null;
  }

  const recentEntries = $derived<BrowserEntry[]>(
    recentNonMarkdownFiles.map((r) => ({
      path: r.path,
      name: r.name,
      displayPath: r.display_path,
      folder: folderOf(r.display_path),
      title: r.display_path,
      kind: r.viewer_kind,
      kindLabel: viewerKindLabel(r.viewer_kind, detectLanguageFromPath(r.name), extensionOf(r.name)),
      source: null,
      missing: false,
      openComments: 0,
      modifiedAt: null,
      byteSize: null
    }))
  );

  const markdownEntries = $derived<BrowserEntry[]>(
    store.chatMarkdownFiles.map((f) => ({
      path: f.path,
      name: f.name,
      displayPath: f.display_path,
      folder: folderOf(f.display_path),
      title: f.resolved_path,
      kind: 'markdown',
      kindLabel: 'Markdown',
      source: f.source,
      missing: !f.exists,
      openComments: f.open_comment_count,
      modifiedAt: f.modified_at,
      byteSize: f.byte_size
    }))
  );

  function folderOf(displayPath: string): string {
    const idx = displayPath.lastIndexOf('/');
    return idx > 0 ? displayPath.slice(0, idx) : './';
  }

  function extensionOf(name: string): string | null {
    return name.includes('.') ? (name.split('.').pop() ?? null) : null;
  }

  /**
   * Thumbnails are decorative miniatures, not real content: fetching every file just to draw a
   * preview would hammer the backend, so line widths are seeded from the path to stay stable per file.
   */
  function thumbLines(seed: string, count: number): number[] {
    let h = 2166136261;
    for (let i = 0; i < seed.length; i++) h = Math.imul(h ^ seed.charCodeAt(i), 16777619);
    const widths: number[] = [];
    for (let i = 0; i < count; i++) {
      h = Math.imul(h ^ (h >>> 13), 0x5bd1e995);
      widths.push(38 + (Math.abs(h) % 58));
    }
    return widths;
  }

  /** Source view: comments sit under the line they anchor to (line_end, else line_start). */
  const sourceGrouping = $derived.by(() => {
    const byLine = new Map<number, DocComment[]>();
    const unanchored: DocComment[] = [];
    const lineCount = sourceLines.length;
    for (const comment of filteredComments) {
      let line = comment.line_end ?? comment.line_start;
      if (line === null && blocks.length > 0) {
        const blockIndex = matchCommentToBlock(comment, blocks);
        line = blockIndex === null ? null : blocks[blockIndex].lineEnd;
      }
      if (line === null || line < 1 || line > lineCount) {
        unanchored.push(comment);
        continue;
      }
      const bucket = byLine.get(line);
      if (bucket) bucket.push(comment);
      else byLine.set(line, [comment]);
    }
    return { byLine, unanchored };
  });

  const unanchoredComments = $derived(
    view === 'rendered' && isMarkdown ? grouped.unanchored : sourceGrouping.unanchored
  );

  const sourceSelection = $derived.by(() => {
    if (!composer || !composer.slot.startsWith('line:')) return null;
    const start = composer.anchor.line_start;
    const end = composer.anchor.line_end;
    if (start === null || end === null) return null;
    return { start, end };
  });

  // Reset per-document UI state whenever a different file is opened.
  let lastDocPath: string | null = null;
  $effect(() => {
    const path = file?.path ?? null;
    const kind = file?.viewer_kind ?? null;
    const hasHighlight = store.activeDocHighlightRange !== null;
    if (path === lastDocPath) return;
    lastDocPath = path;
    untrack(() => {
      docEpoch++;
      flashSeq++;
      for (const id of timers) clearTimeout(id);
      timers.clear();
      const canPreview = kind !== null && hasRichPreviewMode(kind);
      // If a `#L10` line link was clicked on a JSON/CSV/HTML/SVG file, open directly in Source view so the line flashes.
      view = canPreview && !(hasHighlight && kind !== 'markdown') ? 'rendered' : 'source';
      composer = null;
      composerBusy = false;
      composerReturnFocus = null;
      editingId = null;
      editDraft = '';
      busyCommentIds = {};
      confirmDeleteId = null;
      flashBlocks = [];
      flashLines = null;
      selectionPopover = null;
      sourceAnchorLine = null;
      outlineOpen = false;
      focusedLine = 1;
      scrollEl?.scrollTo({ top: 0 });
    });
  });

  $effect(() => {
    if (!store.activeDocUpdatedAt) {
      updatedVisible = false;
      return;
    }
    updatedVisible = true;
    const timer = setTimeout(() => (updatedVisible = false), UPDATED_PILL_MS);
    return () => clearTimeout(timer);
  });

  function prefersReducedMotion(): boolean {
    return (
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches === true
    );
  }

  function scrollIntoViewEl(el: Element | null | undefined, block: ScrollLogicalPosition = 'center') {
    el?.scrollIntoView({ behavior: prefersReducedMotion() ? 'auto' : 'smooth', block });
  }

  // `#L10-L20` links: scroll to and briefly flash the matching block or source lines.
  let lastHighlight: object | null = null;
  $effect(() => {
    const range = store.activeDocHighlightRange;
    const loaded = file;
    if (!range || !loaded || range === lastHighlight) return;
    lastHighlight = range;
    const start = range.start;
    const end = Math.max(range.end ?? start, start);
    untrack(() => {
      void flashRange(start, end);
    });
  });

  async function flashRange(start: number, end: number) {
    if (!file || !isTextBacked || sourceLines.length === 0) return;
    // Non-markdown rich previews (JSON/CSV/HTML/SVG) don't have source line gutters; switch to source so the target line is visible.
    if (!isMarkdown && view !== 'source') {
      view = 'source';
    }
    await tick();
    if (view === 'rendered' && isMarkdown) {
      let targets = blocks.filter((b) => b.lineStart <= end && b.lineEnd >= start);
      if (targets.length === 0) {
        const next = blocks.find((b) => b.lineStart >= start);
        targets = next ? [next] : [];
      }
      if (targets.length === 0) return;
      const indices = targets.map((b) => b.blockIndex);
      const seq = ++flashSeq;
      flashBlocks = indices;
      scrollIntoViewEl(
        scrollEl?.querySelector(`[data-block-index="${indices[0]}"]`),
        indices.length > 1 ? 'start' : 'center'
      );
      later(() => {
        if (seq === flashSeq) flashBlocks = [];
      }, FLASH_MS);
      return;
    }
    const clampedStart = Math.min(Math.max(1, start), sourceLines.length);
    const clampedEnd = Math.min(Math.max(clampedStart, end), sourceLines.length);
    const seq = ++flashSeq;
    flashLines = { start: clampedStart, end: clampedEnd };
    focusedLine = clampedStart;
    scrollIntoViewEl(scrollEl?.querySelector(`[data-line="${clampedStart}"]`));
    later(() => {
      if (seq === flashSeq) flashLines = null;
    }, FLASH_MS);
  }

  // ---------------------------------------------------------------------------
  // Anchors & quotes
  // ---------------------------------------------------------------------------

  /** Truncated without an ellipsis so the quote stays a substring of the block for re-anchoring. */
  function clipQuote(text: string): string {
    const clean = text.replace(/[ \t]+\n/g, '\n').trim();
    if (clean.length <= QUOTE_MAX_CHARS) return clean;
    const cut = clean.slice(0, QUOTE_MAX_CHARS);
    const lastSpace = cut.lastIndexOf(' ');
    return (lastSpace > QUOTE_MAX_CHARS * 0.6 ? cut.slice(0, lastSpace) : cut).trim();
  }

  function blockQuote(block: MarkdownDocBlock): string {
    if (block.kind === 'hr') return '';
    if (block.kind === 'carousel') {
      const captions = (block.slides ?? [])
        .map((s) => s.image?.alt?.trim() || stripMarkdownForPlainText(s.raw))
        .filter(Boolean);
      return clipQuote(captions[0] ?? 'Visual gallery');
    }
    if (block.kind === 'code') {
      return clipQuote(block.raw.split('\n').slice(1, -1).join('\n') || block.raw);
    }
    return clipQuote(stripMarkdownForPlainText(block.raw));
  }

  function blockAnchor(block: MarkdownDocBlock): CommentAnchor {
    return {
      quote: blockQuote(block),
      heading: block.heading,
      block_index: block.blockIndex,
      line_start: block.lineStart,
      line_end: block.lineEnd
    };
  }

  function lineAnchor(start: number, end: number): CommentAnchor {
    const lo = Math.min(start, end);
    const hi = Math.max(start, end);
    const block = blocks.find((b) => b.lineStart <= lo && b.lineEnd >= lo) ?? null;
    return {
      quote: clipQuote(sourceLines.slice(lo - 1, hi).join('\n')),
      heading: block?.heading ?? null,
      block_index: block?.blockIndex ?? null,
      line_start: lo,
      line_end: hi
    };
  }

  function formatLines(start: number | null, end: number | null): string {
    if (start === null) return '';
    if (end === null || end === start) return `L${start}`;
    return `L${start}–${end}`;
  }

  function locationLabel(a: { heading: string | null; line_start: number | null; line_end: number | null }): string {
    return [a.heading ? `§ ${a.heading}` : '', formatLines(a.line_start, a.line_end)]
      .filter(Boolean)
      .join(' · ');
  }

  function blockAriaLabel(block: MarkdownDocBlock): string {
    const where = locationLabel({
      heading: block.heading,
      line_start: block.lineStart,
      line_end: block.lineEnd
    })
      .replace('§ ', 'section ')
      .replace(' · ', ', ')
      .replace(/L(\d+)–(\d+)/, 'lines $1 to $2')
      .replace(/L(\d+)/, 'line $1');
    return `Add comment on ${block.kind}${where ? `, ${where}` : ''}`;
  }

  // ---------------------------------------------------------------------------
  // Composer
  // ---------------------------------------------------------------------------

  async function openComposer(slot: string, anchor: CommentAnchor, returnFocus?: HTMLElement | null) {
    const active = document.activeElement;
    composerReturnFocus =
      returnFocus ??
      (active instanceof HTMLElement && rootEl?.contains(active) && !active.closest('.composer')
        ? active
        : composerReturnFocus);
    selectionPopover = null;
    outlineOpen = false;
    const keepBody = composer?.body ?? '';
    composer = { slot, anchor, body: keepBody };
    await tick();
    const textarea = rootEl?.querySelector<HTMLTextAreaElement>('.composer textarea');
    textarea?.focus();
    scrollIntoViewEl(textarea?.closest('.composer'), 'nearest');
  }

  function slotFocusTarget(slot: string): HTMLElement | null {
    const [kind, value] = slot.split(':');
    const selector =
      kind === 'block'
        ? `[data-block-index="${value}"] .block-comment-btn`
        : `[data-line="${value}"] .ln`;
    return rootEl?.querySelector<HTMLElement>(selector) ?? null;
  }

  function closeComposer(restoreFocus = true) {
    const slot = composer?.slot ?? null;
    const target = composerReturnFocus;
    composer = null;
    composerReturnFocus = null;
    sourceAnchorLine = null;
    if (!restoreFocus || !slot) return;
    void tick().then(() => {
      const el = target?.isConnected ? target : slotFocusTarget(slot);
      el?.focus({ preventScroll: true });
    });
  }

  async function submitComposer() {
    if (!composer || !file || composerBusy) return;
    const body = composer.body.trim();
    if (!body) return;
    composerBusy = true;
    const epoch = docEpoch;
    const { anchor } = composer;
    const created = await store.addDocComment({
      file_path: file.path,
      quote: anchor.quote,
      heading: anchor.heading,
      block_index: anchor.block_index,
      line_start: anchor.line_start,
      line_end: anchor.line_end,
      body
    });
    if (epoch !== docEpoch) return;
    composerBusy = false;
    if (!created) return;
    closeComposer();
    if (filter !== 'all' && filter !== 'open') filter = 'all';
  }

  function handleComposerKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void submitComposer();
    } else if (e.key === 'Escape') {
      // Keep Escape from also closing the drawer.
      e.preventDefault();
      e.stopPropagation();
      closeComposer();
    }
  }

  // ---------------------------------------------------------------------------
  // Text selection → "Add comment"
  // ---------------------------------------------------------------------------

  function closestBlockEl(node: Node | null): HTMLElement | null {
    const el = node instanceof HTMLElement ? node : node?.parentElement;
    return el?.closest<HTMLElement>('[data-block-index]') ?? null;
  }

  function updateSelectionPopover() {
    if (!stageEl || !scrollEl || view !== 'rendered' || !isMarkdown) {
      selectionPopover = null;
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      selectionPopover = null;
      return;
    }
    const range = sel.getRangeAt(0);
    // Both ends must sit in document prose; a drag into a comment card would quote its UI labels.
    const ends = [range.startContainer, range.endContainer].map((node) =>
      node instanceof Element ? node : node.parentElement
    );
    if (
      ends.some(
        (el) =>
          !el ||
          !el.closest('.block-body') ||
          !scrollEl!.contains(el) ||
          el.closest('textarea, input, button, .comment-card, .composer')
      )
    ) {
      selectionPopover = null;
      return;
    }
    const startBlockEl = closestBlockEl(range.startContainer);
    const endBlockEl = closestBlockEl(range.endContainer) ?? startBlockEl;
    if (!startBlockEl) {
      selectionPopover = null;
      return;
    }
    const text = sel.toString().trim();
    if (!text) {
      selectionPopover = null;
      return;
    }
    const startBlock = blocks[Number(startBlockEl.dataset.blockIndex)];
    const endBlock = blocks[Number(endBlockEl?.dataset.blockIndex)] ?? startBlock;
    if (!startBlock) {
      selectionPopover = null;
      return;
    }
    const rect = range.getBoundingClientRect();
    const stageRect = stageEl.getBoundingClientRect();
    if (rect.bottom < stageRect.top || rect.top > stageRect.bottom) {
      selectionPopover = null;
      return;
    }
    const pos = computeSelectionPopoverPosition(rect, stageRect, { width: 136, height: 30 });
    selectionPopover = {
      top: pos.top,
      left: pos.left,
      slot: `block:${endBlock.blockIndex}`,
      anchor: {
        quote: clipQuote(text),
        heading: startBlock.heading,
        block_index: startBlock.blockIndex,
        line_start: startBlock.lineStart,
        line_end: Math.max(endBlock.lineEnd, startBlock.lineEnd)
      }
    };
  }

  function commentOnSelection() {
    const pending = selectionPopover;
    if (!pending) return;
    window.getSelection()?.removeAllRanges();
    void openComposer(pending.slot, pending.anchor, slotFocusTarget(pending.slot));
  }

  /** App-level modals own Escape and shortcuts while open; the viewer's capture listeners stand down. */
  const appModalOpen = $derived(
    store.settingsOpen ||
      store.searchOpen ||
      store.projectModalOpen ||
      store.handoffModalOpen ||
      store.lightboxAttachment !== null
  );

  $effect(() => {
    if (!appModalOpen) return;
    untrack(() => {
      selectionPopover = null;
      outlineOpen = false;
    });
  });

  $effect(() => {
    if (!file) return;
    const onSelectionChange = () => updateSelectionPopover();
    document.addEventListener('selectionchange', onSelectionChange);
    return () => document.removeEventListener('selectionchange', onSelectionChange);
  });

  // Capture phase so the shortcut and Escape win over the app-level drawer toggle.
  $effect(() => {
    if (!selectionPopover) return;
    const onKeydown = (e: KeyboardEvent) => {
      if (appModalOpen) return;
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && e.code === 'KeyC') {
        e.preventDefault();
        e.stopPropagation();
        commentOnSelection();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        selectionPopover = null;
        window.getSelection()?.removeAllRanges();
      }
    };
    window.addEventListener('keydown', onKeydown, true);
    return () => window.removeEventListener('keydown', onKeydown, true);
  });

  // ---------------------------------------------------------------------------
  // Outline popover
  // ---------------------------------------------------------------------------

  $effect(() => {
    if (!outlineOpen) return;
    const stopOutside = listenOutsideClick(
      () => [outlinePanelEl, outlineBtnEl],
      () => (outlineOpen = false)
    );
    const onKeydown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || appModalOpen) return;
      e.preventDefault();
      e.stopPropagation();
      outlineOpen = false;
      outlineBtnEl?.focus();
    };
    window.addEventListener('keydown', onKeydown, true);
    void tick().then(() => outlinePanelEl?.querySelector<HTMLButtonElement>('button')?.focus());
    return () => {
      stopOutside();
      window.removeEventListener('keydown', onKeydown, true);
    };
  });

  function jumpToHeading(id: string) {
    outlineOpen = false;
    if (view !== 'rendered') view = 'rendered';
    void tick().then(() => {
      const target = scrollEl?.querySelector<HTMLElement>(`#${CSS.escape(id)}`);
      if (!target) return;
      scrollIntoViewEl(target, 'start');
      // The outline item that had focus is gone; land keyboard users on the heading itself.
      target.setAttribute('tabindex', '-1');
      target.focus({ preventScroll: true });
      const blockEl = target.closest<HTMLElement>('[data-block-index]');
      if (blockEl) {
        const seq = ++flashSeq;
        flashBlocks = [Number(blockEl.dataset.blockIndex)];
        later(() => {
          if (seq === flashSeq) flashBlocks = [];
        }, FLASH_MS);
      }
    });
  }

  function handleOutlineKeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
    const items = Array.from(outlinePanelEl?.querySelectorAll<HTMLButtonElement>('button') ?? []);
    if (items.length === 0) return;
    e.preventDefault();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = 0;
    if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'ArrowDown') next = Math.min(items.length - 1, current + 1);
    else if (e.key === 'ArrowUp') next = Math.max(0, current - 1);
    items[next].focus();
  }

  // ---------------------------------------------------------------------------
  // Rendered content clicks (links, anchors, copy buttons)
  // ---------------------------------------------------------------------------

  function decodeHtmlAttr(raw: string): string {
    return raw
      .replace(/&#39;/g, "'")
      .replace(/&quot;/g, '"')
      .replace(/&gt;/g, '>')
      .replace(/&lt;/g, '<')
      .replace(/&amp;/g, '&');
  }

  function basenameFromUrl(url: string): string {
    try {
      const parsed = new URL(url, 'http://localhost');
      const pathParam = parsed.searchParams.get('path');
      const target = pathParam || parsed.pathname;
      const segs = target.split(/[\\/]/).filter(Boolean);
      return segs[segs.length - 1] || 'image';
    } catch {
      const segs = url.split(/[\\/]/).filter(Boolean);
      return segs[segs.length - 1] || 'image';
    }
  }

  function resolveDocRelativePath(baseDocPath: string, target: string): string {
    const trimmed = target.trim();
    if (!trimmed) return '';
    if (trimmed.startsWith('/') || trimmed.startsWith('~/') || /^[A-Za-z]:[\\/]/.test(trimmed)) {
      return trimmed;
    }
    const base = baseDocPath.replace(/\\/g, '/');
    const isAbsolute = base.startsWith('/');
    const segments = base.split('/').filter(Boolean);
    segments.pop();
    // `..` never climbs above `/` or a Windows drive root.
    const drive = !isAbsolute && /^[A-Za-z]:$/.test(segments[0] ?? '') ? segments.shift()! : null;
    const rooted = isAbsolute || drive !== null;
    for (const part of trimmed.replace(/\\/g, '/').split('/')) {
      if (!part || part === '.') continue;
      if (part !== '..') segments.push(part);
      else if (segments.length > 0 && segments[segments.length - 1] !== '..') segments.pop();
      else if (!rooted) segments.push('..');
    }
    const joined = [drive, ...segments].filter(Boolean).join('/');
    return isAbsolute ? `/${joined}` : joined;
  }

  /** `./x.md` / `../x.md` inside a doc are relative to that doc, not the workspace root. */
  function resolveDocRelative(target: string): string {
    if (!file || !/^\.\.?[\\/]/.test(target)) return target;
    return resolveDocRelativePath(file.path, target);
  }

  function openDocImageInLightbox(src: string, alt: string) {
    const gallery = docImageGallery;
    const match = gallery.find((item) => item.url === src);
    if (match) {
      store.openLightbox(match, gallery);
      return;
    }
    const single: Attachment = {
      id: `doc-img:${src}`,
      filename: basenameFromUrl(src),
      original_name: alt.trim() || basenameFromUrl(src),
      mime: 'image/png',
      size: 0,
      url: src,
      is_image: true,
      created_at: file?.modified_at ?? new Date().toISOString()
    };
    store.openLightbox(single, gallery.length > 0 ? [...gallery, single] : [single]);
  }

  async function copyCode(code: string, label = 'Code copied'): Promise<boolean> {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(code);
      else await navigator.clipboard.writeText(code);
      store.showToast(label, { variant: 'success' });
      return true;
    } catch (err) {
      const reason = err instanceof Error && err.message ? `: ${err.message}` : '';
      store.showToast(`Couldn't copy${reason}`, { variant: 'error' });
      return false;
    }
  }

  let savingFile = $state(false);
  async function downloadCurrentFile() {
    if (!file || savingFile) return;
    const rawDownloadUrl = resolveAttachmentUrl(`${file.raw_url}&download=1`);
    const electronApi = window.clankers;
    if (!electronApi?.saveAttachment) {
      const a = document.createElement('a');
      a.href = rawDownloadUrl;
      a.download = file.name;
      document.body.appendChild(a);
      a.click();
      a.remove();
      return;
    }
    savingFile = true;
    try {
      const res = await electronApi.saveAttachment({
        url: resolveAttachmentUrl(file.raw_url),
        filename: file.name
      });
      if (res.saved && res.path) {
        const savedPath = res.path;
        const showItem = electronApi.showItemInFolder;
        store.showToast(`Saved ${file.name}`, {
          variant: 'success',
          ...(showItem
            ? {
                actionLabel: isMac ? 'Show in Finder' : 'Show in folder',
                onAction: () => void showItem(savedPath)
              }
            : {})
        });
      } else if (res.error) {
        store.showToast(`Couldn't save file: ${res.error}`, { variant: 'error' });
      }
    } catch (e: any) {
      store.showToast(`Couldn't save file: ${e?.message || 'unknown error'}`, { variant: 'error' });
    } finally {
      savingFile = false;
    }
  }

  function showCurrentFileInFolder() {
    if (!file || !window.clankers?.showItemInFolder) return;
    void window.clankers.showItemInFolder(file.resolved_path);
  }

  async function openCurrentFileInApp() {
    if (!file || !window.clankers?.openPath) return;
    try {
      const res = await window.clankers.openPath(file.resolved_path);
      if (!res.opened && res.error) {
        store.showToast(`Couldn't open file: ${res.error}`, { variant: 'error' });
      }
    } catch (e: any) {
      store.showToast(`Couldn't open file: ${e?.message || 'unknown error'}`, { variant: 'error' });
    }
  }

  function handleRenderedClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: copyCode,
      onOpenFile: (filePath, lineStart, lineEnd) =>
        void store.openDocFile(resolveDocRelative(filePath), lineStart, lineEnd),
      onOpenImage: (imgEl) => {
        const src = imgEl.getAttribute('src') || imgEl.currentSrc || imgEl.src;
        if (src) openDocImageInLightbox(src, imgEl.alt || '');
      },
      onOpenUrl: (url) => {
        if (window.clankers?.openExternal) void window.clankers.openExternal(url);
        else window.open(url, '_blank', 'noopener,noreferrer');
      },
      onAnchor: (id) => jumpToHeading(id)
    });
  }

  // ---------------------------------------------------------------------------
  // Source view line selection
  // ---------------------------------------------------------------------------

  function handleLineClick(e: MouseEvent, line: number) {
    focusedLine = line;
    if (e.shiftKey && sourceAnchorLine !== null) {
      const lo = Math.min(sourceAnchorLine, line);
      const hi = Math.max(sourceAnchorLine, line);
      void openComposer(`line:${hi}`, lineAnchor(lo, hi));
      return;
    }
    sourceAnchorLine = line;
    void openComposer(`line:${line}`, lineAnchor(line, line));
  }

  function handleLineKeydown(e: KeyboardEvent, line: number) {
    let next = line;
    if (e.key === 'ArrowDown') next = Math.min(sourceLines.length, line + 1);
    else if (e.key === 'ArrowUp') next = Math.max(1, line - 1);
    else if (e.key === 'Home') next = 1;
    else if (e.key === 'End') next = sourceLines.length;
    else if (e.key === 'PageDown') next = Math.min(sourceLines.length, line + 20);
    else if (e.key === 'PageUp') next = Math.max(1, line - 20);
    else return;
    e.preventDefault();
    focusedLine = next;
    const btn = scrollEl?.querySelector<HTMLButtonElement>(`[data-line="${next}"] .ln`);
    btn?.focus();
    btn?.scrollIntoView({ block: 'nearest' });
  }

  function lineInRange(line: number, range: { start: number; end: number } | null): boolean {
    return range !== null && line >= range.start && line <= range.end;
  }

  // ---------------------------------------------------------------------------
  // Comment actions
  // ---------------------------------------------------------------------------

  function setBusy(id: string, busy: boolean) {
    busyCommentIds = { ...busyCommentIds, [id]: busy };
  }

  async function startEdit(comment: DocComment) {
    editingId = comment.id;
    editDraft = comment.body;
    confirmDeleteId = null;
    await tick();
    rootEl?.querySelector<HTMLTextAreaElement>(`#edit-${uid}-${comment.id}`)?.focus();
  }

  function stopEdit(commentId: string) {
    if (editingId !== commentId) return;
    editingId = null;
    editDraft = '';
    void tick().then(() =>
      rootEl
        ?.querySelector<HTMLElement>(`[data-comment-id="${CSS.escape(commentId)}"] .c-act-edit`)
        ?.focus({ preventScroll: true })
    );
  }

  async function saveEdit(comment: DocComment) {
    const body = editDraft.trim();
    if (!body) return;
    if (body === comment.body.trim()) {
      stopEdit(comment.id);
      return;
    }
    const epoch = docEpoch;
    setBusy(comment.id, true);
    const updated = await store.updateDocComment(comment.id, { body });
    if (epoch !== docEpoch) return;
    setBusy(comment.id, false);
    if (updated) stopEdit(comment.id);
  }

  function handleEditKeydown(e: KeyboardEvent, comment: DocComment) {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      void saveEdit(comment);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      stopEdit(comment.id);
    }
  }

  async function withCommentBusy(commentId: string, work: () => Promise<unknown>) {
    const epoch = docEpoch;
    setBusy(commentId, true);
    try {
      await work();
    } finally {
      if (epoch === docEpoch) setBusy(commentId, false);
    }
  }

  function setStatus(comment: DocComment, status: DocCommentStatus) {
    return withCommentBusy(comment.id, () => store.updateDocComment(comment.id, { status }));
  }

  function sendOne(comment: DocComment) {
    return withCommentBusy(comment.id, () => store.sendDocCommentsToChat([comment]));
  }

  let deleteConfirmTimer: ReturnType<typeof setTimeout> | null = null;
  async function requestDelete(comment: DocComment) {
    if (deleteConfirmTimer) clearTimeout(deleteConfirmTimer);
    if (confirmDeleteId !== comment.id) {
      confirmDeleteId = comment.id;
      deleteConfirmTimer = later(() => {
        if (confirmDeleteId === comment.id) confirmDeleteId = null;
      }, 4000);
      return;
    }
    confirmDeleteId = null;
    await withCommentBusy(comment.id, () => store.deleteDocComment(comment.id));
  }

  async function sendAll() {
    footerBusy = 'send';
    await store.sendDocCommentsToChat();
    footerBusy = null;
  }

  function stageAll() {
    footerBusy = 'stage';
    store.stageDocCommentsInComposer();
    footerBusy = null;
  }

  async function reload() {
    if (reloading) return;
    reloading = true;
    try {
      // Lists first (comments + counts), then a non-silent read so a deleted/unreadable file surfaces its error.
      if (store.activeDocFile) await store.refreshChatMarkdownFiles();
      await store.reloadActiveDoc();
    } finally {
      reloading = false;
    }
  }

  function switchFile(path: string) {
    if (!path || path === file?.path) return;
    void store.openDocFile(path);
  }

  function formatBytes(bytes: number | null): string {
    return formatFileSize(bytes);
  }

  function relativeTime(iso: string | null): string {
    if (!iso) return '';
    const ms = Date.now() - new Date(iso).getTime();
    if (!Number.isFinite(ms)) return '';
    const min = Math.round(ms / 60000);
    if (min < 1) return 'just now';
    if (min < 60) return `${min}m ago`;
    const hr = Math.round(min / 60);
    if (hr < 24) return `${hr}h ago`;
    return new Date(iso).toLocaleDateString();
  }

  const readyLabel = $derived(
    openCount === 1 ? '1 inline comment ready' : `${openCount} inline comments ready`
  );
  const commentFilterOptions = $derived<SegmentedOption<CommentFilter>[]>(
    FILTERS.map((f) => ({
      value: f.id,
      label: f.label,
      ariaLabel: `${f.label} comments (${filterCounts[f.id]})`,
      badge: filterCounts[f.id] > 0 ? filterCounts[f.id] : undefined
    }))
  );

  function setViewMode(next: ViewMode) {
    view = next;
    if (next === 'source') selectionPopover = null;
    closeComposer(false);
  }
</script>

{#snippet previewViewIcon()}<Eye size={12} aria-hidden="true" />{/snippet}
{#snippet sourceViewIcon()}<Code size={12} aria-hidden="true" />{/snippet}

{#snippet commentComposer(state: ComposerState)}
  {@const textareaId = `doc-composer-${uid}`}
  {@const location = locationLabel(state.anchor)}
  <form
    class="composer"
    aria-label="New inline comment"
    onsubmit={(e) => {
      e.preventDefault();
      void submitComposer();
    }}
  >
    <div class="composer-head">
      <MessageSquarePlus size={13} aria-hidden="true" />
      <label for={textareaId}>New comment</label>
      {#if location}
        <span class="loc-badge">{location}</span>
      {/if}
    </div>
    {#if state.anchor.quote}
      <blockquote class="comment-quote">{state.anchor.quote}</blockquote>
    {/if}
    <textarea
      id={textareaId}
      rows="3"
      placeholder="What should change here?"
      bind:value={state.body}
      onkeydown={handleComposerKeydown}
      disabled={composerBusy}
      aria-describedby={`${textareaId}-hint`}
    ></textarea>
    <div class="composer-actions">
      <span id={`${textareaId}-hint`} class="kbd-hint">{modKey}↵ to add · Esc to cancel</span>
      <button type="button" class="btn btn-ghost btn-sm" onclick={() => closeComposer()}>
        Cancel
      </button>
      <button
        type="submit"
        class="btn btn-primary btn-sm"
        disabled={composerBusy || !state.body.trim()}
      >
        {#if composerBusy}<LoaderCircle size={12} class="spin" aria-hidden="true" />{/if}
        Comment
      </button>
    </div>
  </form>
{/snippet}

{#snippet commentCard(comment: DocComment)}
  {@const busy = busyCommentIds[comment.id] ?? false}
  {@const location = locationLabel(comment)}
  {@const editing = editingId === comment.id}
  <article
    data-comment-id={comment.id}
    class="comment-card status-{comment.status}"
    aria-label={`${STATUS_LABELS[comment.status]} comment${location ? ` on ${location}` : ''}`}
    aria-busy={busy}
  >
    <header class="comment-head">
      <span class="status-pill status-{comment.status}">{STATUS_LABELS[comment.status]}</span>
      {#if location}
        <span class="loc-badge" title={location}>{location}</span>
      {/if}
      <time class="comment-time" datetime={comment.updated_at} title={new Date(comment.updated_at).toLocaleString()}>
        {relativeTime(comment.updated_at)}
      </time>
    </header>
    {#if comment.quote.trim()}
      <blockquote class="comment-quote">{comment.quote}</blockquote>
    {/if}
    {#if editing}
      <div class="edit-box">
        <label for={`edit-${uid}-${comment.id}`} class="sr-only">Edit comment</label>
        <textarea
          id={`edit-${uid}-${comment.id}`}
          rows="3"
          bind:value={editDraft}
          onkeydown={(e) => handleEditKeydown(e, comment)}
          disabled={busy}
        ></textarea>
        <div class="composer-actions">
          <span class="kbd-hint">{modKey}↵ to save · Esc to cancel</span>
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => stopEdit(comment.id)}>
            Cancel
          </button>
          <button
            type="button"
            class="btn btn-primary btn-sm"
            disabled={busy || !editDraft.trim()}
            onclick={() => void saveEdit(comment)}
          >
            Save
          </button>
        </div>
      </div>
    {:else}
      <p class="comment-body selectable">{comment.body}</p>
      <div class="comment-actions" role="group" aria-label="Comment actions">
        {#if comment.status === 'open'}
          <button
            type="button"
            class="c-act primary"
            disabled={busy}
            onclick={() => void sendOne(comment)}
            title="Send this comment to the chat"
          >
            <Send size={12} aria-hidden="true" /> Send
          </button>
        {/if}
        <button type="button" class="c-act c-act-edit" disabled={busy} onclick={() => void startEdit(comment)}>
          <Pencil size={12} aria-hidden="true" /> Edit
        </button>
        {#if comment.status === 'resolved'}
          <button
            type="button"
            class="c-act"
            disabled={busy}
            onclick={() => void setStatus(comment, 'open')}
          >
            <RotateCcw size={12} aria-hidden="true" /> Reopen
          </button>
        {:else}
          <button
            type="button"
            class="c-act"
            disabled={busy}
            onclick={() => void setStatus(comment, 'resolved')}
          >
            <Check size={12} aria-hidden="true" /> Resolve
          </button>
        {/if}
        <button
          type="button"
          class="c-act danger"
          class:confirming={confirmDeleteId === comment.id}
          disabled={busy}
          aria-label={confirmDeleteId === comment.id ? 'Confirm delete comment' : 'Delete comment'}
          onclick={() => void requestDelete(comment)}
        >
          <Trash2 size={12} aria-hidden="true" />
          {confirmDeleteId === comment.id ? 'Confirm' : 'Delete'}
        </button>
      </div>
    {/if}
  </article>
{/snippet}

{#snippet docThumb(entry: BrowserEntry)}
  {@const widths = thumbLines(entry.path, 6)}
  <span class="thumb thumb-{entry.kind}" aria-hidden="true">
    {#if entry.kind === 'markdown' || entry.kind === 'text' || entry.kind === 'pdf'}
      <span class="thumb-line heading" style:width="{Math.min(widths[0], 62)}%"></span>
      {#each widths.slice(1) as w, i (i)}
        <span class="thumb-line" style:width="{w}%"></span>
      {/each}
    {:else if entry.kind === 'code' || entry.kind === 'html' || entry.kind === 'json'}
      {#each widths as w, i (i)}
        <span
          class="thumb-line code"
          class:accent={i % 3 === 0}
          style:width="{Math.max(w - 20, 22)}%"
          style:margin-left="{entry.kind === 'json' ? (i === 0 || i === widths.length - 1 ? 0 : 10) : (i % 4) * 6}%"
        ></span>
      {/each}
    {:else if entry.kind === 'csv'}
      <span class="thumb-grid">
        {#each Array(12) as _, i (i)}
          <span class="thumb-cell" class:head={i < 3}></span>
        {/each}
      </span>
    {:else}
      <span class="thumb-glyph">{@render fileKindIcon(entry.kind, 22)}</span>
    {/if}
    <span class="thumb-kind">{entry.kindLabel}</span>
  </span>
{/snippet}

{#snippet browserItem(entry: BrowserEntry)}
  <button
    type="button"
    class="doc-card"
    class:missing={entry.missing}
    onclick={() => void store.openDocFile(entry.path)}
    title={entry.title}
  >
    {#if browserLayout === 'grid'}
      {@render docThumb(entry)}
    {:else}
      <span class="doc-item-icon" aria-hidden="true">{@render fileKindIcon(entry.kind, 15)}</span>
    {/if}
    <span class="doc-card-body">
      <span class="doc-item-name">{entry.name}</span>
      <span class="doc-item-path">{entry.folder}</span>
      <span class="doc-card-meta">
        {#if entry.missing}
          <span class="source-badge missing-badge">Missing</span>
        {:else if entry.source}
          <span class="source-badge source-{entry.source}">{SOURCE_LABELS[entry.source]}</span>
        {:else if browserLayout === 'list'}
          <span class="source-badge">{entry.kindLabel}</span>
        {/if}
        {#if entry.openComments > 0}
          <span
            class="count-badge"
            title={`${entry.openComments} draft ${entry.openComments === 1 ? 'comment' : 'comments'}`}
          >
            <MessageSquareText size={11} aria-hidden="true" />
            {entry.openComments}
            <span class="sr-only">draft {entry.openComments === 1 ? 'comment' : 'comments'}</span>
          </span>
        {/if}
        {#if entry.modifiedAt}
          <span class="doc-item-time">{relativeTime(entry.modifiedAt)}</span>
        {:else if entry.byteSize !== null}
          <span class="doc-item-time">{formatBytes(entry.byteSize)}</span>
        {/if}
      </span>
    </span>
  </button>
{/snippet}

{#snippet fileKindIcon(kind: FileViewerKind, size = 13)}
  {#if kind === 'code' || kind === 'html'}
    <FileCode {size} aria-hidden="true" />
  {:else if kind === 'image' || kind === 'svg'}
    <FileImage {size} aria-hidden="true" />
  {:else if kind === 'json'}
    <FileJson {size} aria-hidden="true" />
  {:else if kind === 'csv'}
    <FileSpreadsheet {size} aria-hidden="true" />
  {:else if kind === 'video'}
    <Film {size} aria-hidden="true" />
  {:else if kind === 'audio'}
    <Music {size} aria-hidden="true" />
  {:else if kind === 'font'}
    <Type {size} aria-hidden="true" />
  {:else if kind === 'binary'}
    <File {size} aria-hidden="true" />
  {:else}
    <FileText {size} aria-hidden="true" />
  {/if}
{/snippet}

<div class="doc-viewer" bind:this={rootEl}>
  {#if store.activeDocError && !file}
    <div class="doc-state" role="alert">
      <CircleAlert size={20} aria-hidden="true" />
      <p class="state-title">Couldn't open file</p>
      <p class="state-desc selectable">{store.activeDocError}</p>
      {#if store.activeDocPath}
        <code class="state-path selectable">{store.activeDocPath}</code>
      {/if}
      <div class="state-actions">
        <button type="button" class="btn btn-secondary" onclick={() => store.closeActiveDoc()}>
          <ArrowLeft size={13} aria-hidden="true" /> All files
        </button>
        <button type="button" class="btn btn-primary" onclick={() => void reload()} disabled={reloading}>
          <RefreshCw size={13} aria-hidden="true" /> Retry
        </button>
      </div>
    </div>
  {:else if store.activeDocLoading && !file}
    <div class="doc-loading" role="status" aria-live="polite" aria-busy="true">
      <span class="sr-only">Loading file…</span>
      <div class="skeleton bar w40" aria-hidden="true"></div>
      <div class="skeleton bar w90" aria-hidden="true"></div>
      <div class="skeleton bar w75" aria-hidden="true"></div>
      <div class="skeleton bar w85" aria-hidden="true"></div>
      <div class="skeleton bar w60" aria-hidden="true"></div>
    </div>
  {:else if file}
    <div class="doc-topbar">
      <div class="topbar-row">
        <button
          type="button"
          class="icon-btn"
          onclick={() => store.closeActiveDoc()}
          aria-label="Back to file list"
          title="All files"
        >
          <ArrowLeft size={14} />
        </button>
        {#if fileOptions.length > 1}
          <label for={`doc-switch-${uid}`} class="sr-only">Switch file</label>
          <select
            id={`doc-switch-${uid}`}
            class="file-switch"
            value={file.path}
            title={file.display_path}
            onchange={(e) => switchFile((e.currentTarget as HTMLSelectElement).value)}
          >
            {#each fileOptions as option (option.path)}
              <option value={option.path}>{option.label}</option>
            {/each}
          </select>
        {:else}
          <span class="file-title" title={file.display_path}>
            {@render fileKindIcon(viewerKind, 13)}
            <span class="file-name">{file.name}</span>
          </span>
        {/if}
        {#if updatedVisible}
          <span class="updated-pill" role="status">
            Updated
            <button
              type="button"
              class="updated-dismiss"
              aria-label="Dismiss updated notice"
              onclick={() => (updatedVisible = false)}
            >
              <X size={10} />
            </button>
          </span>
        {/if}
        <span class="topbar-spacer"></span>
        {#if isTextBacked && textContent.length > 0}
          <button
            type="button"
            class="icon-btn"
            onclick={() => void copyCode(textContent, 'File contents copied')}
            aria-label="Copy file contents"
            title="Copy contents"
          >
            <Copy size={13} />
          </button>
        {/if}
        {#if canShowInFolder}
          <button
            type="button"
            class="icon-btn"
            onclick={showCurrentFileInFolder}
            aria-label={isMac ? 'Show in Finder' : 'Show in folder'}
            title={isMac ? 'Show in Finder' : 'Show in folder'}
          >
            <FolderOpen size={13} />
          </button>
        {/if}
        {#if canOpenInApp}
          <button
            type="button"
            class="icon-btn"
            onclick={() => void openCurrentFileInApp()}
            aria-label="Open in default app"
            title="Open in default app"
          >
            <ExternalLink size={13} />
          </button>
        {/if}
        <button
          type="button"
          class="icon-btn"
          onclick={() => void downloadCurrentFile()}
          disabled={savingFile}
          aria-label="Download file"
          title="Download"
        >
          <Download size={13} />
        </button>
        <button
          type="button"
          class="icon-btn"
          onclick={() => void reload()}
          disabled={reloading || store.activeDocLoading}
          aria-label="Reload file"
          title="Reload"
        >
          <RefreshCw size={13} class={reloading || store.activeDocLoading ? 'spin' : ''} />
        </button>
      </div>

      {#if hasPreviewToggle || file.supports_comments || kindBadge}
        <div class="topbar-row tools">
          {#if hasPreviewToggle}
            <SegmentedControl
              options={[
                { value: 'rendered', label: richPreviewTabLabel(viewerKind), icon: previewViewIcon },
                { value: 'source', label: 'Source', icon: sourceViewIcon }
              ]}
              value={view}
              onChange={setViewMode}
              ariaLabel="File view mode"
              role="group"
              size="xs"
            />
          {:else if kindBadge}
            <span class="kind-pill">{kindBadge}</span>
          {/if}

          {#if isTextBacked && (!hasPreviewToggle || view === 'source')}
            <button
              type="button"
              class="tool-btn"
              class:active={wrapLines}
              aria-pressed={wrapLines}
              onclick={() => (wrapLines = !wrapLines)}
              title={wrapLines ? 'Disable line wrapping' : 'Wrap long lines'}
            >
              <WrapText size={12} aria-hidden="true" /> Wrap
            </button>
          {/if}

          {#if headings.length > 0 && isMarkdown}
            <div class="outline-wrap">
              <button
                bind:this={outlineBtnEl}
                type="button"
                class="tool-btn"
                class:active={outlineOpen}
                aria-expanded={outlineOpen}
                aria-controls={`doc-outline-${uid}`}
                onclick={() => (outlineOpen = !outlineOpen)}
              >
                <ListTree size={12} aria-hidden="true" /> Outline
              </button>
              {#if outlineOpen}
                <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                <nav
                  bind:this={outlinePanelEl}
                  id={`doc-outline-${uid}`}
                  class="outline-pop"
                  aria-label="Document outline"
                  onkeydown={handleOutlineKeydown}
                >
                  <ul>
                    {#each headings as h (h.id)}
                      <li>
                        <button
                          type="button"
                          class="outline-item lvl-{Math.min(h.level, 4)}"
                          onclick={() => jumpToHeading(h.id)}
                        >
                          {h.text}
                        </button>
                      </li>
                    {/each}
                  </ul>
                </nav>
              {/if}
            </div>
          {/if}

          {#if file.supports_comments && (isMarkdown || view === 'source' || comments.length > 0)}
            <div class="filters">
              <SegmentedControl
                options={commentFilterOptions}
                value={filter}
                onChange={(next) => (filter = next)}
                ariaLabel="Filter comments"
                role="group"
                size="xs"
              />
            </div>
          {/if}
        </div>
      {/if}
    </div>

    <div class="doc-stage" bind:this={stageEl}>
      {#if showRichNonMarkdown}
        <div class="rich-file-pane">
          <p class="doc-path rich-path selectable" title={file.resolved_path}>
            {file.display_path}
            {#if file.outside_workspace}<span class="meta-tag">outside workspace</span>{/if}
            {#if kindBadge}<span class="meta-dim">· {kindBadge}</span>{/if}
            <span class="meta-dim">· {formatBytes(file.byte_size)}</span>
          </p>
          {#if file.truncated}
            <div class="truncated-banner" role="status">
              <span>Showing preview of a large file ({formatBytes(file.byte_size)}).</span>
              <button type="button" class="link-btn" onclick={() => void downloadCurrentFile()}>
                Download full file
              </button>
            </div>
          {/if}
          <FileContentView
            {file}
            onDownload={() => void downloadCurrentFile()}
            onShowInFolder={showCurrentFileInFolder}
            onOpenInApp={() => void openCurrentFileInApp()}
            onCopyText={(text, label) => void copyCode(text, label)}
          />
        </div>
      {:else}
        <div
          class="doc-scroll"
          bind:this={scrollEl}
          onscroll={() => {
            if (selectionPopover) updateSelectionPopover();
          }}
        >
          <p class="doc-path selectable" title={file.resolved_path}>
            {file.display_path}
            {#if file.outside_workspace}<span class="meta-tag">outside workspace</span>{/if}
            {#if kindBadge && hasPreviewToggle}<span class="meta-dim">· {kindBadge}</span>{/if}
            <span class="meta-dim">· {file.line_count} lines · {formatBytes(file.byte_size)}</span>
          </p>

          {#if file.truncated}
            <div class="truncated-banner rounded" role="status">
              <span>Showing first {formatBytes(textContent.length)} of {formatBytes(file.byte_size)}.</span>
              <button type="button" class="link-btn" onclick={() => void downloadCurrentFile()}>
                Download full file
              </button>
            </div>
          {/if}

          {#if view === 'rendered' && isMarkdown}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="doc-rendered" onclick={handleRenderedClick}>
              {#each blocks as block (block.blockIndex)}
                {@const blockComments = grouped.byBlock.get(block.blockIndex) ?? []}
                {@const slot = `block:${block.blockIndex}`}
                <div
                  class="doc-block kind-{block.kind}"
                  class:flash={flashBlocks.includes(block.blockIndex)}
                  class:targeted={composer?.slot === slot}
                  data-block-index={block.blockIndex}
                >
                  {#if block.kind === 'carousel' && block.slides && block.slides.length > 0}
                    <div class="block-body">
                      <MarkdownCarousel
                        slides={block.slides}
                        onOpenImage={openDocImageInLightbox}
                        onMarkdownClick={handleRenderedClick}
                      />
                    </div>
                  {:else}
                    <div class="md-content block-body selectable">{@html block.html}</div>
                  {/if}
                  <button
                    type="button"
                    class="block-comment-btn"
                    aria-label={blockAriaLabel(block)}
                    title="Comment on this block"
                    onclick={() => void openComposer(slot, blockAnchor(block))}
                  >
                    <MessageSquarePlus size={12} aria-hidden="true" />
                    <span>Comment</span>
                  </button>
                </div>
                {#if blockComments.length > 0 || composer?.slot === slot}
                  <div class="inline-thread">
                    {#each blockComments as comment (comment.id)}
                      {@render commentCard(comment)}
                    {/each}
                    {#if composer && composer.slot === slot}
                      {@render commentComposer(composer)}
                    {/if}
                  </div>
                {/if}
              {:else}
                <p class="empty-doc">This document is empty.</p>
              {/each}
            </div>
          {:else}
            <div
              class="doc-source"
              class:wrap={wrapLines}
              role="group"
              aria-label={`Source of ${file.name}`}
            >
              <p class="src-hint">Click a line number to comment · Shift+click to select a range</p>
              {#each sourceLines as _text, i (i)}
                {@const line = i + 1}
                {@const lineComments = sourceGrouping.byLine.get(line) ?? []}
                {@const lineHtml = highlightedSourceLines[i] ?? ''}
                <div
                  class="src-row"
                  class:selected={lineInRange(line, sourceSelection)}
                  class:flash={lineInRange(line, flashLines)}
                  data-line={line}
                >
                  <button
                    type="button"
                    class="ln"
                    tabindex={line === tabbableLine ? 0 : -1}
                    aria-label={`Comment on line ${line}`}
                    onclick={(e) => handleLineClick(e, line)}
                    onkeydown={(e) => handleLineKeydown(e, line)}
                  >
                    {line}
                  </button>
                  <code class="src-text selectable">{@html lineHtml || '&nbsp;'}</code>
                </div>
                {#if lineComments.length > 0 || composer?.slot === `line:${line}`}
                  <div class="inline-thread source-thread">
                    {#each lineComments as comment (comment.id)}
                      {@render commentCard(comment)}
                    {/each}
                    {#if composer && composer.slot === `line:${line}`}
                      {@render commentComposer(composer)}
                    {/if}
                  </div>
                {/if}
              {/each}
            </div>
          {/if}

          {#if unanchoredComments.length > 0}
            <section class="unanchored" aria-labelledby={`unanchored-${uid}`}>
              <h3 id={`unanchored-${uid}`} class="section-title">
                General & unanchored comments
                <span class="section-count">{unanchoredComments.length}</span>
              </h3>
              <p class="section-desc">
                These comments no longer match a spot in the current version of the file.
              </p>
              <div class="inline-thread">
                {#each unanchoredComments as comment (comment.id)}
                  {@render commentCard(comment)}
                {/each}
              </div>
            </section>
          {/if}

          {#if filter !== 'all' && filteredComments.length === 0 && comments.length > 0}
            <p class="filter-empty" role="status">
              No {filter === 'open' ? 'draft' : filter} comments.
              <button type="button" class="link-btn" onclick={() => (filter = 'all')}>Show all</button>
            </p>
          {/if}
        </div>
      {/if}

      {#if selectionPopover}
        <button
          type="button"
          class="selection-pop"
          style:top={`${selectionPopover.top}px`}
          style:left={`${selectionPopover.left}px`}
          aria-keyshortcuts="Meta+Shift+C Control+Shift+C"
          title={`Add comment (${isMac ? '⌘⇧' : 'Ctrl+Shift+'}C)`}
          onmousedown={(e) => e.preventDefault()}
          onclick={commentOnSelection}
        >
          <MessageSquarePlus size={13} aria-hidden="true" />
          Add comment
        </button>
      {/if}
    </div>

    {#if openCount > 0}
      <div class="refine-bar" role="region" aria-label="Draft comments">
        <span class="refine-count" aria-live="polite">
          <MessageSquareText size={13} aria-hidden="true" />
          {readyLabel}
        </span>
        <span class="topbar-spacer"></span>
        <button
          type="button"
          class="btn btn-secondary btn-sm"
          disabled={footerBusy !== null}
          onclick={stageAll}
          title="Attach comments to the chat composer so you can add instructions"
        >
          Add to composer
        </button>
        <button
          type="button"
          class="btn btn-primary btn-sm"
          disabled={footerBusy !== null || store.isActiveChatStreaming}
          onclick={() => void sendAll()}
          title={store.isActiveChatStreaming ? 'Wait for the current reply to finish' : 'Ask the agent to refine this file'}
        >
          {#if footerBusy === 'send'}
            <LoaderCircle size={12} class="spin" aria-hidden="true" />
          {:else}
            <Send size={12} aria-hidden="true" />
          {/if}
          Send to chat
        </button>
      </div>
    {/if}
  {:else}
    <div class="doc-list-wrap">
      <div class="list-head">
        <h2 class="list-title">Documents & Files</h2>
        <div class="list-head-actions">
          <div class="layout-toggle" role="group" aria-label="Layout">
            <button
              type="button"
              class="layout-btn"
              class:active={browserLayout === 'grid'}
              aria-pressed={browserLayout === 'grid'}
              aria-label="Card grid"
              title="Card grid"
              onclick={() => setBrowserLayout('grid')}
            >
              <LayoutGrid size={13} aria-hidden="true" />
            </button>
            <button
              type="button"
              class="layout-btn"
              class:active={browserLayout === 'list'}
              aria-pressed={browserLayout === 'list'}
              aria-label="Compact list"
              title="Compact list"
              onclick={() => setBrowserLayout('list')}
            >
              <List size={13} aria-hidden="true" />
            </button>
          </div>
        <button
          type="button"
          class="icon-btn"
          onclick={() => {
            reloading = true;
            void store.refreshChatMarkdownFiles().finally(() => (reloading = false));
          }}
          disabled={reloading}
          aria-label="Refresh document list"
          title="Refresh"
        >
          <RefreshCw size={13} class={reloading ? 'spin' : ''} />
        </button>
        </div>
      </div>

      {#if store.chatMarkdownFilesLoading && store.chatMarkdownFiles.length === 0 && recentNonMarkdownFiles.length === 0}
        <div
          class="doc-browser layout-{browserLayout}"
          role="status"
          aria-live="polite"
          aria-busy="true"
        >
          <span class="sr-only">Loading documents…</span>
          {#each [0, 1, 2, 3] as i (i)}
            <div class="skeleton-card" aria-hidden="true">
              {#if browserLayout === 'grid'}
                <div class="skeleton skel-thumb"></div>
              {:else}
                <div class="skeleton skel-icon"></div>
              {/if}
              <div class="skel-text">
                <div class="skeleton bar w75"></div>
                <div class="skeleton bar thin w60"></div>
              </div>
            </div>
          {/each}
        </div>
      {:else if store.chatMarkdownFiles.length === 0 && recentNonMarkdownFiles.length === 0}
        <div class="doc-state">
          <span class="state-icon" aria-hidden="true"><FileText size={20} /></span>
          <p class="state-title">No files opened yet</p>
          <p class="state-desc">
            Click any file link in the chat to preview code, markdown, JSON, CSV, images, PDFs,
            HTML, SVG, audio, or video side by side.
          </p>
        </div>
      {:else}
        {#if recentEntries.length > 0}
          <h3 class="list-subhead" id="{uid}-recent-head">Recently opened</h3>
          <ul class="doc-browser layout-{browserLayout}" aria-labelledby="{uid}-recent-head">
            {#each recentEntries as entry (entry.path)}
              <li>{@render browserItem(entry)}</li>
            {/each}
          </ul>
        {/if}

        {#if markdownEntries.length > 0}
          {#if recentEntries.length > 0}
            <h3 class="list-subhead">Markdown documents</h3>
          {/if}
          <ul class="doc-browser layout-{browserLayout}" aria-label="Markdown documents in this chat">
            {#each markdownEntries as entry (entry.path)}
              <li>{@render browserItem(entry)}</li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .doc-viewer {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-surface);
  }

  /* ---------- Top bar ---------- */
  .doc-topbar {
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    position: relative;
    z-index: 3;
  }

  .topbar-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .topbar-row.tools {
    flex-wrap: wrap;
    row-gap: 6px;
  }

  .topbar-spacer {
    flex: 1;
  }

  .icon-btn {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .icon-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .icon-btn:focus-visible,
  .tool-btn:focus-visible,
  .file-switch:focus-visible,
  .doc-card:focus-visible,
  .layout-btn:focus-visible,
  .c-act:focus-visible,
  .outline-item:focus-visible,
  .updated-dismiss:focus-visible,
  .link-btn:focus-visible,
  .selection-pop:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .file-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 600;
  }

  .file-title :global(svg) {
    color: var(--accent-text);
    flex-shrink: 0;
  }

  .file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .file-switch {
    min-width: 0;
    max-width: 100%;
    flex: 0 1 auto;
    height: 26px;
    padding: 0 26px 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-elevated);
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
    font-weight: 600;
    text-overflow: ellipsis;
    cursor: pointer;
  }

  .file-switch:hover {
    border-color: var(--border-medium);
  }

  .updated-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 20px;
    padding: 0 3px 0 8px;
    border-radius: 999px;
    background: var(--success-soft);
    border: 1px solid var(--success-border);
    color: var(--success);
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
    animation: pill-in 180ms ease-out;
  }

  .updated-dismiss {
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .updated-dismiss:hover {
    background: var(--success-soft);
  }

  @keyframes pill-in {
    from {
      opacity: 0;
      transform: translateY(-2px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .filters {
    margin-left: auto;
  }

  .tool-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font: inherit;
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: background-color var(--dur-fast) ease, border-color var(--dur-fast) ease, color var(--dur-fast) ease;
  }

  .tool-btn:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .tool-btn.active {
    background: var(--bg-surface-active);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .outline-wrap {
    position: relative;
  }

  .outline-pop {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: var(--z-popover);
    width: 280px;
    max-height: min(420px, 60vh);
    overflow-y: auto;
    padding: 6px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.32);
  }

  .outline-pop ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .outline-item {
    display: block;
    width: 100%;
    padding: 5px 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }

  .outline-item:hover,
  .outline-item:focus-visible {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .outline-item.lvl-1 {
    font-weight: 600;
    color: var(--text-primary);
  }

  .outline-item.lvl-2 {
    padding-left: 18px;
  }

  .outline-item.lvl-3 {
    padding-left: 28px;
    font-size: 12px;
  }

  .outline-item.lvl-4 {
    padding-left: 38px;
    font-size: 12px;
  }

  /* ---------- Body ---------- */
  .doc-stage {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .doc-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 14px 18px 28px;
    scroll-padding: 16px;
  }

  .doc-path {
    margin: 0 0 14px;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }

  .meta-dim {
    color: var(--text-muted);
    opacity: 0.8;
  }

  .meta-tag {
    margin-left: 4px;
    padding: 0 5px;
    border-radius: 4px;
    background: var(--warning-soft);
    color: var(--warning);
    font-family: var(--font-sans);
    font-size: 10px;
  }

  .doc-rendered {
    max-width: 760px;
    margin: 0 auto;
  }

  .doc-block {
    position: relative;
    margin: 0 -10px;
    padding: 3px 10px;
    border-radius: 8px;
    transition: background-color 160ms ease;
  }

  .doc-block:hover {
    background: var(--glass-card-bg);
  }

  .doc-block.targeted {
    background: var(--accent-soft);
  }

  .doc-block.flash {
    animation: block-flash 2.2s ease-out;
  }

  @keyframes block-flash {
    0%,
    35% {
      background: color-mix(in srgb, var(--warning) 22%, transparent);
    }
    100% {
      background: transparent;
    }
  }

  .block-body {
    font-size: 13.5px;
    line-height: 1.65;
    color: var(--text-primary);
  }

  .doc-block.kind-heading {
    padding-top: 14px;
  }

  .doc-block.kind-heading:first-child {
    padding-top: 3px;
  }

  .doc-block.kind-heading .block-body :global(h1) {
    font-size: 1.55em;
    letter-spacing: -0.02em;
  }

  .doc-block.kind-heading .block-body :global(h2) {
    font-size: 1.3em;
    letter-spacing: -0.01em;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .doc-block.kind-heading .block-body :global(h3) {
    font-size: 1.12em;
  }

  .doc-block .block-body :global(h1),
  .doc-block .block-body :global(h2),
  .doc-block .block-body :global(h3),
  .doc-block .block-body :global(h4) {
    margin: 0;
    scroll-margin-top: 16px;
  }

  .doc-block .block-body :global(p),
  .doc-block .block-body :global(ul),
  .doc-block .block-body :global(ol),
  .doc-block .block-body :global(pre),
  .doc-block .block-body :global(table),
  .doc-block .block-body :global(blockquote) {
    margin-top: 4px;
    margin-bottom: 4px;
  }

  .block-comment-btn {
    position: absolute;
    top: 4px;
    right: 4px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 6px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font: inherit;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    opacity: 0;
    transform: translateY(1px);
    transition: opacity 120ms ease, transform 120ms ease, color 120ms ease, border-color 120ms ease;
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.2);
  }

  .doc-block:hover .block-comment-btn,
  .doc-block:focus-within .block-comment-btn,
  .block-comment-btn:focus-visible {
    opacity: 1;
    transform: none;
  }

  .block-comment-btn:hover {
    color: var(--accent-text);
    border-color: var(--accent-border);
  }

  .block-comment-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .doc-block.kind-carousel .block-comment-btn {
    top: -10px;
    right: 10px;
    z-index: 2;
    border: 1px solid var(--border-subtle);
  }

  @media (hover: none) {
    .block-comment-btn {
      opacity: 0.75;
    }
  }

  .empty-doc,
  .filter-empty {
    margin: 24px 0;
    color: var(--text-muted);
    font-size: 12.5px;
    text-align: center;
  }

  .link-btn {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent-text);
    font: inherit;
    cursor: pointer;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  /* ---------- Source view ---------- */
  .kind-pill {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
  }

  .rich-file-pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .rich-path {
    margin: 0 !important;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .truncated-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 12px;
    font-size: 11.5px;
    color: var(--text-secondary);
    background: color-mix(in srgb, var(--warning) 10%, var(--bg-elevated));
    border-bottom: 1px solid var(--border-subtle);
  }

  .truncated-banner.rounded {
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    margin-bottom: 10px;
  }

  .list-subhead {
    margin: 12px 2px 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .doc-source {
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.6;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-elevated);
    padding: 6px 0;
    overflow-x: auto;
    --tok-kw: #569cd6;
    --tok-meta: #c586c0;
    --tok-fn: #dcdcaa;
    --tok-type: #4ec9b0;
    --tok-str: #ce9178;
    --tok-num: #b5cea8;
    --tok-attr: #9cdcfe;
    --tok-tag: #569cd6;
    --tok-comment: #6a9955;
    --tok-punct: #d4d8e0;
  }

  :global(:root[data-theme='light']) .doc-source {
    --tok-kw: #cf222e;
    --tok-meta: #8250df;
    --tok-fn: #8250df;
    --tok-type: #953800;
    --tok-str: #0a3069;
    --tok-num: #0550ae;
    --tok-attr: #0550ae;
    --tok-tag: #116329;
    --tok-comment: #6e7781;
    --tok-punct: #1f2328;
  }

  .doc-source :global(.hljs-keyword),
  .doc-source :global(.hljs-selector-tag),
  .doc-source :global(.hljs-literal) {
    color: var(--tok-kw);
  }

  .doc-source :global(.hljs-meta),
  .doc-source :global(.hljs-doctag) {
    color: var(--tok-meta);
  }

  .doc-source :global(.hljs-title),
  .doc-source :global(.hljs-section) {
    color: var(--tok-fn);
  }

  .doc-source :global(.hljs-type),
  .doc-source :global(.hljs-built_in),
  .doc-source :global(.hljs-class) {
    color: var(--tok-type);
  }

  .doc-source :global(.hljs-string),
  .doc-source :global(.hljs-regexp),
  .doc-source :global(.hljs-addition) {
    color: var(--tok-str);
  }

  .doc-source :global(.hljs-number),
  .doc-source :global(.hljs-symbol),
  .doc-source :global(.hljs-bullet) {
    color: var(--tok-num);
  }

  .doc-source :global(.hljs-attr),
  .doc-source :global(.hljs-attribute),
  .doc-source :global(.hljs-variable),
  .doc-source :global(.hljs-property) {
    color: var(--tok-attr);
  }

  .doc-source :global(.hljs-name),
  .doc-source :global(.hljs-tag) {
    color: var(--tok-tag);
  }

  .doc-source :global(.hljs-comment),
  .doc-source :global(.hljs-quote) {
    color: var(--tok-comment);
    font-style: italic;
  }

  .doc-source :global(.hljs-deletion) {
    color: var(--danger, #ef4444);
  }

  .src-hint {
    margin: 0 0 4px;
    padding: 0 12px 6px;
    border-bottom: 1px solid var(--border-subtle);
    font-family: var(--font-sans);
    font-size: 11px;
    color: var(--text-muted);
  }

  .src-row {
    display: flex;
    align-items: flex-start;
    min-width: 100%;
  }

  .src-row.selected {
    background: var(--accent-soft);
  }

  .src-row.flash {
    animation: line-flash 2.2s ease-out;
  }

  @keyframes line-flash {
    0%,
    35% {
      background: color-mix(in srgb, var(--warning) 24%, transparent);
    }
    100% {
      background: transparent;
    }
  }

  .ln {
    position: sticky;
    left: 0;
    flex-shrink: 0;
    width: 48px;
    padding: 0 10px 0 0;
    border: none;
    background: var(--bg-elevated);
    color: var(--text-muted);
    font: inherit;
    font-size: 11px;
    line-height: inherit;
    text-align: right;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
    user-select: none;
  }

  .src-row.selected .ln {
    color: var(--accent-text);
    background: color-mix(in srgb, var(--accent-color) 14%, var(--bg-elevated));
  }

  .ln:hover {
    color: var(--accent-text);
  }

  .ln:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
    border-radius: 3px;
  }

  .src-text {
    flex: 1;
    padding: 0 14px 0 8px;
    white-space: pre;
    color: var(--text-primary);
    font: inherit;
    background: none;
  }

  .doc-source.wrap .src-text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .source-thread {
    margin: 4px 10px 6px 48px;
    font-family: var(--font-sans);
  }

  /* ---------- Comments ---------- */
  .inline-thread {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 6px 0 12px;
  }

  .comment-card,
  .composer {
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-elevated);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 7px;
    font-size: 12.5px;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.12);
  }

  .comment-card.status-resolved {
    opacity: 0.78;
  }

  .comment-card[aria-busy='true'] {
    opacity: 0.6;
  }

  .comment-head,
  .composer-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .composer-head {
    color: var(--accent-text);
    font-weight: 600;
    font-size: 12px;
  }

  .composer-head label {
    cursor: pointer;
  }

  .status-pill {
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.01em;
    flex-shrink: 0;
  }

  .status-pill.status-open {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .status-pill.status-sent {
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .status-pill.status-resolved {
    background: var(--success-soft);
    color: var(--success);
  }

  .loc-badge {
    min-width: 0;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .comment-time {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .comment-quote {
    margin: 0;
    padding: 4px 9px;
    border-left: 2px solid var(--border-medium);
    border-radius: 0 6px 6px 0;
    background: var(--glass-card-bg);
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 7.5em;
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 75%, transparent);
    mask-image: linear-gradient(to bottom, #000 75%, transparent);
  }

  .comment-body {
    margin: 0;
    color: var(--text-primary);
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .comment-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .c-act {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .c-act:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .c-act.primary {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .c-act.primary:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--accent-text);
    filter: brightness(1.12);
  }

  .c-act.danger:hover:not(:disabled),
  .c-act.danger.confirming {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .c-act:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .composer {
    border-color: var(--accent-border);
    border-left-color: var(--accent-color);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .composer textarea,
  .edit-box textarea {
    width: 100%;
    min-height: 64px;
    resize: vertical;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font: inherit;
    font-size: 13px;
    line-height: 1.5;
    box-sizing: border-box;
  }

  .composer textarea:focus,
  .edit-box textarea:focus {
    outline: none;
    border-color: var(--accent-color);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .edit-box {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .composer-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }

  .kbd-hint {
    margin-right: auto;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .btn-sm {
    padding: 4px 10px;
    font-size: 12px;
  }

  .unanchored {
    max-width: 760px;
    margin: 28px auto 0;
    padding-top: 14px;
    border-top: 1px dashed var(--border-medium);
  }

  .section-title {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .section-count {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    font-size: 10.5px;
    letter-spacing: 0;
  }

  .section-desc {
    margin: 4px 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  /* ---------- Selection popover ---------- */
  .selection-pop {
    position: absolute;
    z-index: 5;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 8px;
    border: 1px solid var(--accent-border);
    background: var(--bg-elevated);
    color: var(--accent-text);
    font: inherit;
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.3);
    animation: pill-in 120ms ease-out;
  }

  .selection-pop:hover {
    background: var(--accent-soft);
  }

  /* ---------- Refinement bar ---------- */
  .refine-bar {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border-top: 1px solid var(--accent-border);
    background: linear-gradient(0deg, var(--accent-soft), var(--accent-soft)), var(--bg-surface);
    animation: bar-in 180ms ease-out;
  }

  .refine-count {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .refine-count :global(svg) {
    color: var(--accent-text);
  }

  @keyframes bar-in {
    from {
      transform: translateY(6px);
      opacity: 0;
    }
    to {
      transform: none;
      opacity: 1;
    }
  }

  /* ---------- List ---------- */
  .doc-list-wrap {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px;
  }

  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 2px 2px 10px;
  }

  .list-title {
    margin: 0;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .list-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .layout-toggle {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: 7px;
    border: none;
    background: var(--bg-track);
  }

  .layout-btn {
    width: 24px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out);
  }

  .layout-btn:hover {
    color: var(--text-primary);
  }

  .layout-btn.active {
    background: var(--bg-track-active);
    color: var(--text-strong);
    box-shadow: var(--shadow-track-active);
  }

  .doc-browser {
    list-style: none;
    margin: 0 0 8px;
    padding: 0;
    display: grid;
    gap: 6px;
  }

  .doc-browser.layout-grid {
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 10px;
  }

  .doc-browser > li {
    min-width: 0;
  }

  .doc-card {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease, transform 120ms ease;
  }

  .layout-grid .doc-card {
    flex-direction: column;
    align-items: stretch;
    gap: 0;
    padding: 0;
    overflow: hidden;
  }

  .doc-card:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .layout-grid .doc-card:hover {
    transform: translateY(-1px);
  }

  .doc-card.missing {
    opacity: 0.6;
  }

  .doc-item-icon {
    width: 30px;
    height: 30px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .doc-card-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .doc-item-name {
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .doc-item-path {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .layout-grid .doc-card-body {
    padding: 9px 11px 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .doc-card-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
    min-height: 16px;
  }

  .layout-list .doc-card-meta {
    margin-top: 2px;
  }

  /* ---------- Card thumbnails (decorative) ---------- */
  .thumb {
    position: relative;
    height: 84px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 5px;
    background: var(--bg-surface);
    overflow: hidden;
  }

  .thumb-line {
    display: block;
    height: 4px;
    border-radius: 2px;
    background: var(--border-medium);
    flex-shrink: 0;
  }

  .thumb-line.heading {
    height: 7px;
    margin-bottom: 2px;
    background: var(--text-muted);
    opacity: 0.55;
  }

  .thumb-line.code {
    height: 3px;
  }

  .thumb-line.code.accent {
    background: var(--accent-soft);
  }

  .thumb-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 3px;
  }

  .thumb-cell {
    height: 11px;
    border-radius: 2px;
    background: var(--border-subtle);
    border: 1px solid var(--border-medium);
  }

  .thumb-cell.head {
    background: var(--border-medium);
  }

  .thumb-glyph {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .thumb-kind {
    position: absolute;
    right: 8px;
    bottom: 7px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    color: var(--text-secondary);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
  }

  .source-badge {
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
  }

  .source-badge.source-generated {
    color: var(--success);
    background: var(--success-soft);
    border-color: var(--success-border);
  }

  .source-badge.source-modified {
    color: var(--warning);
    background: var(--warning-soft);
    border-color: var(--warning-border);
  }

  .source-badge.missing-badge {
    color: var(--danger);
    background: var(--danger-soft);
    border-color: var(--danger-border);
  }

  .count-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-color);
    color: var(--text-on-accent);
    font-size: 10px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .doc-item-time {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  /* ---------- States ---------- */
  .doc-state {
    margin: auto;
    max-width: 320px;
    padding: 36px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    text-align: center;
    color: var(--text-secondary);
  }

  .state-icon {
    width: 40px;
    height: 40px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 4px;
    border-radius: 12px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .doc-state > :global(svg) {
    color: var(--danger);
  }

  .state-title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .state-desc {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.55;
  }

  .state-path {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }

  .state-actions {
    display: flex;
    gap: 8px;
    margin-top: 10px;
  }

  .doc-loading {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .skeleton {
    border-radius: 6px;
    background: linear-gradient(
      90deg,
      var(--bg-surface-hover) 0%,
      var(--bg-surface-active) 50%,
      var(--bg-surface-hover) 100%
    );
    background-size: 200% 100%;
    animation: shimmer 1.3s ease-in-out infinite;
  }

  .skeleton.bar {
    height: 12px;
  }

  .skeleton.bar.thin {
    height: 9px;
  }

  .skeleton-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }

  .layout-grid .skeleton-card {
    flex-direction: column;
    align-items: stretch;
    gap: 0;
    padding: 0;
    overflow: hidden;
  }

  .skel-thumb {
    height: 84px;
    border-radius: 0;
  }

  .skel-icon {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    flex-shrink: 0;
  }

  .skel-text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .layout-grid .skel-text {
    padding: 10px 11px 12px;
  }

  .skeleton.bar.w40 {
    width: 40%;
    height: 18px;
  }
  .w60 {
    width: 60%;
  }
  .w75 {
    width: 75%;
  }
  .w85 {
    width: 85%;
  }
  .w90 {
    width: 90%;
  }

  @keyframes shimmer {
    from {
      background-position: 200% 0;
    }
    to {
      background-position: -200% 0;
    }
  }

  .doc-viewer :global(.spin) {
    animation: doc-spin 0.9s linear infinite;
  }

  @keyframes doc-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .doc-block.flash,
    .src-row.flash,
    .skeleton,
    .refine-bar,
    .updated-pill,
    .selection-pop {
      animation: none;
    }
    .doc-card,
    .layout-grid .doc-card:hover {
      transition: none;
      transform: none;
    }
    .doc-block.flash,
    .src-row.flash {
      background: color-mix(in srgb, var(--warning) 18%, transparent);
    }
  }

  :global(:root[data-theme='light']) .outline-pop,
  :global(:root[data-theme='light']) .selection-pop {
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.12);
  }

  :global(:root[data-theme='light']) .seg.active {
    background: var(--bg-surface);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
  }
</style>
