<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    ArrowLeft,
    Check,
    ChevronDown,
    ChevronRight,
    ChevronsUpDown,
    Copy,
    ExternalLink,
    FileCode2,
    FileText,
    FolderPlus,
    GitBranch,
    GitPullRequest,
    HelpCircle,
    MessageSquare,
    MoreHorizontal,
    Plus,
    RefreshCw,
    Send,
    SlidersHorizontal
  } from 'lucide-svelte';
  import { api } from '../api';
  import { parseUnifiedDiff, toSplitRows, type DiffHunk } from '../diff';
  import { detectLanguageFromPath, highlightDiffLine } from '../highlight';
  import { formatMessageTimestamp, renderMarkdown } from '../markdown';
  import { store } from '../stores/app.svelte';
  import type {
    GuideUpdateEntry,
    PrGuideDiffResponse,
    PrGuideFeatureGroup,
    PrGuideFileCommit,
    PrGuideFileItem,
    PrGuideFileRole,
    PrGuideHunkItem,
    PrGuideMode,
    PrGuideResponse
  } from '../types';

  type ActiveTab = 'guide' | 'diff' | 'doc';
  type DiffLayout = 'unified' | 'split';
  type ReviewScope = 'focused' | 'all';
  type FileCommitMode = 'key_commits' | 'all_commits' | 'combined';

  interface VisibleChapter {
    group: PrGuideFeatureGroup;
    files: PrGuideFileItem[];
    supportingFiles: PrGuideFileItem[];
    index: number;
  }

  interface DisplayHunk extends DiffHunk {
    meta?: PrGuideHunkItem;
  }

  interface PrGuideFollowUp {
    id: string;
    question: string;
    answer?: string | null;
    error?: string | null;
  }

  interface PrGuideComment {
    id: string;
    kind?: 'comment' | 'question';
    path: string;
    side: 'old' | 'new';
    line: number;
    codeSnippet: string;
    body: string;
    createdAt: string;
    resolved: boolean;
    sentToThread: boolean;
    answer?: string | null;
    answerError?: string | null;
    followUps?: PrGuideFollowUp[];
  }

  interface CommentAnchor {
    path: string;
    side: 'old' | 'new';
    line: number;
    codeSnippet: string;
  }

  const thread = $derived(store.activeThread);

  let mode = $state<PrGuideMode>('auto');
  let activeTab = $state<ActiveTab>('guide');
  let reviewScope = $state<ReviewScope>('focused');
  let diffLayout = $state<DiffLayout>('unified');
  let hideTestDiffs = $state(true);
  let hideGenerated = $state(true);
  let hideReviewed = $state(false);
  let displayMenuOpen = $state(false);
  let openCardMenuPath = $state<string | null>(null);
  let copiedPath = $state<string | null>(null);
  let expandedChapterSupporting = $state<Record<string, boolean>>({});
  let expandedAllHunks = $state<Record<string, boolean>>({});
  let fileCommitMode = $state<Record<string, FileCommitMode>>({});
  let selectedFileCommitSha = $state<Record<string, string | null>>({});

  let data = $state<PrGuideResponse | null>(null);
  let loading = $state(false);
  let errorMsg = $state<string | null>(null);
  let copiedGuide = $state(false);
  let copiedDocPath = $state(false);
  let copiedDocMarkdown = $state(false);
  let guideRenderKey = $state(0);

  // Living Guide doc incremental updates expand/busy state
  let manualUpdateExpand = $state<Record<string, boolean>>({});
  let reviewBusyIds = $state<Record<string, boolean>>({});

  // Viewed file paths persisted per thread + repo root + effective mode (synced with ~/.clankers/guides/)
  let viewedPaths = $state<Record<string, boolean>>({});

  // Review feedback comments persisted per thread + repo root + effective mode
  let comments = $state<PrGuideComment[]>([]);
  let activeComposer = $state<CommentAnchor | null>(null);
  let composerDraft = $state('');
  let editingCommentId = $state<string | null>(null);
  let editDraft = $state('');
  let sendingFeedback = $state(false);
  let expandedResolvedComments = $state<Record<string, boolean>>({});
  let askingIds = $state<Record<string, boolean>>({});
  let followUpTargetId = $state<string | null>(null);
  let followUpDraft = $state('');

  // Explicit per-file expand/collapse overrides
  let manualExpand = $state<Record<string, boolean>>({});

  // Currently focused/highlighted card path (for j/k/v navigation and file-link jump)
  let activeFilePath = $state<string | null>(null);

  // Active chapter ID for far-left minimap tick rail
  let activeChapterId = $state<string | null>(null);

  const MAX_INITIAL_DIFF_LINES = 400;

  // On-demand diff cache
  let diffCache = $state<Record<string, PrGuideDiffResponse>>({});
  let diffLoading = $state<Record<string, boolean>>({});
  let diffError = $state<Record<string, string>>({});
  let expandedFullDiffs = $state<Record<string, boolean>>({});
  const parsedHunksCache = new Map<string, ReturnType<typeof parseUnifiedDiff>>();

  let canvasEl: HTMLDivElement | undefined = $state();
  let canvasWidth = $state(0);
  let loadSeq = 0;
  let diffLoadEpoch = 0;
  let reviewSyncSeq = 0;
  let copiedGuideTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedPathTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedDocPathTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedDocMarkdownTimer: ReturnType<typeof setTimeout> | null = null;

  const isNarrow = $derived(canvasWidth > 0 && canvasWidth < 960);
  const gitRoots = $derived((data?.roots ?? []).filter((r) => r.is_git_repo));
  const guideDoc = $derived(data?.guide_doc ?? null);
  const orderedGuideUpdates = $derived.by((): GuideUpdateEntry[] => {
    const list = guideDoc?.updates ?? [];
    return [...list].reverse();
  });
  const renderedGuideDocHtml = $derived(
    guideDoc?.markdown ? renderMarkdown(guideDoc.markdown) : ''
  );

  function isTestFile(file: PrGuideFileItem): boolean {
    if (file.is_test === true) return true;
    if (file.role === 'test') return true;
    return /(?:^|\/)(?:__tests__|tests)\/|(?:_test|\.test|\.spec)\.[^/]+$/i.test(file.path);
  }

  function isGeneratedFile(file: PrGuideFileItem): boolean {
    if (file.is_generated === true) return true;
    return /(?:^|\/)(?:package-lock\.json|Cargo\.lock|bun\.lock|yarn\.lock|pnpm-lock\.yaml)$|\.(?:lock|min\.js|min\.css|generated\.[^/]+|pb\.[^/]+)$/i.test(
      file.path
    );
  }

  function isKeyFile(file: PrGuideFileItem): boolean {
    if (file.focus_tier === 'key') return true;
    if (file.focus_tier === 'supporting') return false;
    return file.importance === 'critical' || file.importance === 'high';
  }

  function isFileVisible(file: PrGuideFileItem): boolean {
    if (hideGenerated && isGeneratedFile(file)) return false;
    if (hideReviewed && viewedPaths[file.path]) return false;
    return true;
  }

  function fileHasActiveComments(filePath: string): boolean {
    if (activeComposer?.path === filePath) return true;
    return (commentIndex.openCountByFile.get(filePath) ?? 0) > 0;
  }

  const visibleChapters = $derived.by((): VisibleChapter[] => {
    const groups = data?.groups ?? [];
    const out: VisibleChapter[] = [];
    for (const group of groups) {
      const allVisible = group.files.filter(isFileVisible);
      if (allVisible.length === 0) continue;

      if (reviewScope === 'all') {
        out.push({ group, files: allVisible, supportingFiles: [], index: out.length });
        continue;
      }

      const keyFiles: PrGuideFileItem[] = [];
      const supportingFiles: PrGuideFileItem[] = [];
      for (const f of allVisible) {
        if (isKeyFile(f) || fileHasActiveComments(f.path)) {
          keyFiles.push(f);
        } else {
          supportingFiles.push(f);
        }
      }

      if (keyFiles.length === 0) {
        continue;
      }

      const showSupporting = !!expandedChapterSupporting[group.id];
      const files = showSupporting ? [...keyFiles, ...supportingFiles] : keyFiles;
      out.push({ group, files, supportingFiles, index: out.length });
    }
    return out;
  });

  const hiddenSupportingChapters = $derived.by(() => {
    if (reviewScope === 'all') return { chapterCount: 0, fileCount: 0 };
    let chapterCount = 0;
    let fileCount = 0;
    for (const group of data?.groups ?? []) {
      const allVisible = group.files.filter(isFileVisible);
      if (allVisible.length === 0) continue;
      const hasKey = allVisible.some((f) => isKeyFile(f) || fileHasActiveComments(f.path));
      if (!hasKey) {
        chapterCount += 1;
        fileCount += allVisible.length;
      }
    }
    return { chapterCount, fileCount };
  });

  const visibleFiles = $derived.by((): PrGuideFileItem[] => {
    const out: PrGuideFileItem[] = [];
    if (activeTab === 'diff') {
      for (const grp of data?.groups ?? []) {
        for (const f of grp.files) {
          if (isFileVisible(f)) out.push(f);
        }
      }
      return out;
    }
    for (const ch of visibleChapters) {
      for (const f of ch.files) {
        out.push(f);
      }
    }
    return out;
  });

  const allUnfilteredFiles = $derived.by((): PrGuideFileItem[] => {
    const out: PrGuideFileItem[] = [];
    for (const grp of data?.groups ?? []) {
      for (const f of grp.files) {
        if (hideGenerated && isGeneratedFile(f)) continue;
        out.push(f);
      }
    }
    return out;
  });

  const keyScopeFiles = $derived.by((): PrGuideFileItem[] => {
    return allUnfilteredFiles.filter((f) => isKeyFile(f));
  });

  const keyFileCount = $derived(data?.summary.key_files ?? keyScopeFiles.length);
  const totalCommitCount = $derived(data?.commits?.length ?? 0);
  const keyCommitCount = $derived(
    (data?.commits ?? []).filter((c) => c.importance === 'key').length
  );

  const focusedReviewMinutes = $derived(
    data?.summary.focused_review_minutes ?? data?.summary.review_minutes ?? 0
  );

  const reviewedVisibleCount = $derived.by(() => {
    const pool =
      activeTab === 'guide' && reviewScope === 'focused' && keyScopeFiles.length > 0
        ? keyScopeFiles
        : allUnfilteredFiles;
    let count = 0;
    for (const f of pool) {
      if (viewedPaths[f.path]) count++;
    }
    return count;
  });

  const reviewProgressTotal = $derived(
    activeTab === 'guide' && reviewScope === 'focused' && keyScopeFiles.length > 0
      ? keyScopeFiles.length
      : allUnfilteredFiles.length
  );

  const implAdditions = $derived(
    data ? (data.summary.implementation_additions ?? data.summary.total_additions) : 0
  );
  const implDeletions = $derived(
    data ? (data.summary.implementation_deletions ?? data.summary.total_deletions) : 0
  );
  const totalStatsTooltip = $derived.by(() => {
    if (!data) return '';
    const totalA = data.summary.total_additions;
    const totalD = data.summary.total_deletions;
    if (totalA !== implAdditions || totalD !== implDeletions) {
      return `Implementation lines (+${implAdditions} / -${implDeletions}) · Total including tests/docs/generated: +${totalA} / -${totalD}`;
    }
    return `Total lines changed: +${totalA} / -${totalD}`;
  });

  const threadSlug = $derived(data?.thread_context?.slug || thread?.slug || 'thread');
  const breadcrumbTitle = $derived(
    data?.thread_context?.title || thread?.title || data?.repo_name || 'Guide'
  );
  const headerTitle = $derived(
    data?.thread_context?.goal ||
      data?.thread_context?.title ||
      thread?.workflow?.goal ||
      thread?.topic ||
      thread?.title ||
      data?.repo_name ||
      'Guide'
  );

  const branchMetaLabel = $derived.by(() => {
    if (!data || !data.is_git_repo) return null;
    if (data.effective_mode === 'working_tree') {
      const base = data.branch ? `${data.branch} (working tree)` : 'working tree';
      return data.dirty_count > 0 ? `${base} · ${data.dirty_count} dirty` : base;
    }
    if (data.base_ref && data.branch) {
      return `${data.base_ref} ← ${data.branch}`;
    }
    if (data.branch) return data.branch;
    return 'branch diff';
  });

  function isCardExpanded(file: PrGuideFileItem): boolean {
    if (file.path in manualExpand) {
      return manualExpand[file.path];
    }
    if (viewedPaths[file.path]) return false;
    if (hideTestDiffs && isTestFile(file)) return false;
    if (
      activeTab === 'guide' &&
      reviewScope === 'focused' &&
      !isKeyFile(file) &&
      !fileHasActiveComments(file.path)
    ) {
      return false;
    }
    return true;
  }

  function padChapter(num: number): string {
    return String(num).padStart(2, '0');
  }

  function splitPath(filePath: string): { dir: string; name: string } {
    const idx = filePath.lastIndexOf('/');
    if (idx < 0) return { dir: '', name: filePath };
    return {
      dir: filePath.slice(0, idx + 1),
      name: filePath.slice(idx + 1)
    };
  }

  function statusLetter(status: PrGuideFileItem['status']): string | null {
    if (status === 'added' || status === 'untracked') return 'A';
    if (status === 'deleted') return 'D';
    if (status === 'renamed') return 'R';
    return null;
  }

  function roleLabel(role: PrGuideFileRole): string {
    switch (role) {
      case 'api':
        return 'API';
      case 'database':
        return 'DB';
      case 'security':
        return 'Security';
      case 'integration':
        return 'Integration';
      case 'logic':
        return 'Logic';
      case 'ui':
        return 'UI';
      case 'test':
        return 'Test';
      case 'docs':
        return 'Docs';
      case 'config':
        return 'Config';
    }
  }

  function viewedStorageKey(
    threadId: string | null,
    root: string | null,
    effectiveMode: 'working_tree' | 'branch'
  ): string {
    return `clankers.pr_guide.viewed:thread:${threadId ?? 'none'}:${root ?? 'default'}:${effectiveMode}`;
  }

  function commentsStorageKey(
    threadId: string | null,
    root: string | null,
    effectiveMode: 'working_tree' | 'branch'
  ): string {
    return `clankers.pr_guide.comments:thread:${threadId ?? 'none'}:${root ?? 'default'}:${effectiveMode}`;
  }

  function loadCommentsState(
    threadId: string | null,
    root: string | null,
    effectiveMode: 'working_tree' | 'branch'
  ) {
    try {
      const raw = localStorage.getItem(commentsStorageKey(threadId, root, effectiveMode));
      if (!raw) {
        comments = [];
        return;
      }
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        comments = parsed.filter(
          (c): c is PrGuideComment =>
            c &&
            typeof c.id === 'string' &&
            typeof c.path === 'string' &&
            (c.side === 'old' || c.side === 'new') &&
            typeof c.line === 'number' &&
            typeof c.body === 'string'
        );
      } else {
        comments = [];
      }
    } catch {
      comments = [];
    }
  }

  function persistCommentsState(next: PrGuideComment[]) {
    if (!data) return;
    try {
      localStorage.setItem(
        commentsStorageKey(store.activeThreadId ?? null, data.active_root, data.effective_mode),
        JSON.stringify(next)
      );
    } catch {
      // ignore storage quota errors
    }
  }

  const EMPTY_COMMENTS: PrGuideComment[] = [];

  const commentIndex = $derived.by(() => {
    const byAnchor = new Map<string, PrGuideComment[]>();
    const byFile = new Map<string, PrGuideComment[]>();
    const openCountByFile = new Map<string, number>();
    const pendingFeedback: PrGuideComment[] = [];
    for (const c of comments) {
      const anchorKey = `${c.path}:${c.side}:${c.line}`;
      let anchorList = byAnchor.get(anchorKey);
      if (!anchorList) {
        anchorList = [];
        byAnchor.set(anchorKey, anchorList);
      }
      anchorList.push(c);

      let fileList = byFile.get(c.path);
      if (!fileList) {
        fileList = [];
        byFile.set(c.path, fileList);
      }
      fileList.push(c);

      if (!c.resolved) {
        openCountByFile.set(c.path, (openCountByFile.get(c.path) ?? 0) + 1);
        if (c.kind !== 'question' && !c.sentToThread) {
          pendingFeedback.push(c);
        }
      }
    }
    return { byAnchor, byFile, openCountByFile, pendingFeedback };
  });

  const pendingFeedbackComments = $derived(commentIndex.pendingFeedback);

  function openCommentCountForFile(filePath: string): number {
    return commentIndex.openCountByFile.get(filePath) ?? 0;
  }

  function commentsForAnchor(filePath: string, side: 'old' | 'new', line: number): PrGuideComment[] {
    return commentIndex.byAnchor.get(`${filePath}:${side}:${line}`) ?? EMPTY_COMMENTS;
  }

  function isComposerAt(filePath: string, side: 'old' | 'new', line: number): boolean {
    return (
      activeComposer !== null &&
      activeComposer.path === filePath &&
      activeComposer.side === side &&
      activeComposer.line === line
    );
  }

  function composerDraftKey(anchor: CommentAnchor): string {
    return `guide-comment:${store.activeThreadId ?? 'global'}:${anchor.path}:${anchor.side}:${anchor.line ?? 'file'}`;
  }

  function followUpDraftKey(commentId: string): string {
    return `guide-followup:${commentId}`;
  }

  async function openCommentComposer(
    file: PrGuideFileItem,
    side: 'old' | 'new',
    line: number,
    codeSnippet = ''
  ) {
    openCardMenuPath = null;
    if (!isCardExpanded(file)) {
      manualExpand = { ...manualExpand, [file.path]: true };
      void ensureDiffLoaded(file.path);
    }
    const anchor: CommentAnchor = { path: file.path, side, line, codeSnippet };
    activeComposer = anchor;
    composerDraft = store.getDraft(composerDraftKey(anchor));
    editingCommentId = null;
    await tick();
  }

  function submitComment() {
    if (!activeComposer) return;
    const body = composerDraft.trim();
    if (!body) return;
    const id =
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `c-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const nextItem: PrGuideComment = {
      id,
      kind: 'comment',
      path: activeComposer.path,
      side: activeComposer.side,
      line: activeComposer.line,
      codeSnippet: activeComposer.codeSnippet,
      body,
      createdAt: new Date().toISOString(),
      resolved: false,
      sentToThread: false
    };
    const next = [...comments, nextItem];
    comments = next;
    persistCommentsState(next);
    store.setDraft(composerDraftKey(activeComposer), '');
    activeComposer = null;
    composerDraft = '';
  }

  function findHunkDiffForAnchor(filePath: string, side: 'old' | 'new', line: number): string | undefined {
    const cacheKey = diffCacheKey(filePath);
    const resp = diffCache[cacheKey];
    if (!resp) return undefined;

    const matchInHunks = (hunks: PrGuideHunkItem[] | undefined) => {
      if (!hunks || hunks.length === 0 || line <= 0) return undefined;
      const matched = hunks.find((h) => {
        const start = side === 'old' ? h.old_start : h.new_start;
        const end = start + Math.max(h.line_count, 1);
        return line >= start && line <= end;
      });
      return matched?.diff;
    };

    if (resp.commits && resp.commits.length > 0) {
      const selectedSha = selectedFileCommitSha[filePath];
      if (selectedSha) {
        const selectedCommit = resp.commits.find((c) => c.sha === selectedSha);
        if (selectedCommit) {
          return matchInHunks(selectedCommit.hunks) ?? selectedCommit.diff.slice(0, 8000);
        }
      }
      const commitView = buildFileCommitView(cacheKey, resp, filePath);
      if (commitView.useCommitView) {
        for (const sec of commitView.sections) {
          const matched = matchInHunks(sec.commit.hunks);
          if (matched) return matched;
        }
      }
    }

    const matchedTop = matchInHunks(resp.hunks);
    if (matchedTop) return matchedTop;
    return resp.diff ? resp.diff.slice(0, 8000) : undefined;
  }

  function makeLocalId(prefix: string): string {
    return typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
  }

  async function runPrGuideQuestion(
    itemId: string,
    questionText: string,
    filePath: string,
    side: 'old' | 'new',
    line: number,
    codeSnippet: string,
    history: Array<{ question: string; answer: string }>,
    followUpId?: string
  ) {
    const busyKey = followUpId ?? itemId;
    askingIds = { ...askingIds, [busyKey]: true };
    try {
      const res = await api.askPrGuideQuestion({
        scope_type: 'thread',
        scope_id: store.activeThreadId ?? null,
        root: data?.active_root ?? store.prGuideRoot,
        mode: data?.effective_mode ?? mode,
        path: filePath,
        side,
        line,
        code_snippet: codeSnippet || undefined,
        hunk_diff: findHunkDiffForAnchor(filePath, side, line),
        question: questionText,
        history: history.length > 0 ? history : undefined
      });
      const updated = comments.map((c) => {
        if (c.id !== itemId) return c;
        if (followUpId) {
          return {
            ...c,
            followUps: (c.followUps ?? []).map((fu) =>
              fu.id === followUpId ? { ...fu, answer: res.answer, error: null } : fu
            )
          };
        }
        return { ...c, answer: res.answer, answerError: null };
      });
      comments = updated;
      persistCommentsState(updated);
    } catch (e: any) {
      const errText = e?.message || 'Unable to answer question right now';
      const updated = comments.map((c) => {
        if (c.id !== itemId) return c;
        if (followUpId) {
          return {
            ...c,
            followUps: (c.followUps ?? []).map((fu) =>
              fu.id === followUpId ? { ...fu, error: errText } : fu
            )
          };
        }
        return { ...c, answerError: errText };
      });
      comments = updated;
      persistCommentsState(updated);
    } finally {
      const nextBusy = { ...askingIds };
      delete nextBusy[busyKey];
      askingIds = nextBusy;
    }
  }

  async function submitQuestion() {
    if (!activeComposer) return;
    const questionText = composerDraft.trim();
    if (!questionText) return;
    const anchor = { ...activeComposer };
    const id = makeLocalId('q');
    const nextItem: PrGuideComment = {
      id,
      kind: 'question',
      path: anchor.path,
      side: anchor.side,
      line: anchor.line,
      codeSnippet: anchor.codeSnippet,
      body: questionText,
      createdAt: new Date().toISOString(),
      resolved: false,
      sentToThread: false,
      answer: null,
      answerError: null,
      followUps: []
    };
    const next = [...comments, nextItem];
    comments = next;
    persistCommentsState(next);
    store.setDraft(composerDraftKey(anchor), '');
    activeComposer = null;
    composerDraft = '';

    await runPrGuideQuestion(
      id,
      questionText,
      anchor.path,
      anchor.side,
      anchor.line,
      anchor.codeSnippet,
      []
    );
  }

  async function retryQuestion(commentId: string) {
    const target = comments.find((c) => c.id === commentId);
    if (!target || askingIds[commentId]) return;
    const cleared = comments.map((c) =>
      c.id === commentId ? { ...c, answerError: null } : c
    );
    comments = cleared;
    persistCommentsState(cleared);
    await runPrGuideQuestion(
      target.id,
      target.body,
      target.path,
      target.side,
      target.line,
      target.codeSnippet,
      []
    );
  }

  async function submitFollowUp(commentId: string) {
    const target = comments.find((c) => c.id === commentId);
    const questionText = followUpDraft.trim();
    if (!target || !questionText) return;
    const history: Array<{ question: string; answer: string }> = [];
    if (target.answer) {
      history.push({ question: target.body, answer: target.answer });
    }
    for (const fu of target.followUps ?? []) {
      if (fu.answer) {
        history.push({ question: fu.question, answer: fu.answer });
      }
    }
    const followUpId = makeLocalId('fu');
    const nextFollowUp: PrGuideFollowUp = {
      id: followUpId,
      question: questionText,
      answer: null,
      error: null
    };
    const next = comments.map((c) =>
      c.id === commentId ? { ...c, followUps: [...(c.followUps ?? []), nextFollowUp] } : c
    );
    comments = next;
    persistCommentsState(next);
    store.setDraft(followUpDraftKey(commentId), '');
    followUpTargetId = null;
    followUpDraft = '';

    await runPrGuideQuestion(
      target.id,
      questionText,
      target.path,
      target.side,
      target.line,
      target.codeSnippet,
      history,
      followUpId
    );
  }

  function turnQuestionIntoComment(file: PrGuideFileItem, q: PrGuideComment) {
    followUpTargetId = null;
    followUpDraft = '';
    void openCommentComposer(file, q.side, q.line, q.codeSnippet);
  }

  function startEditComment(comment: PrGuideComment) {
    activeComposer = null;
    editingCommentId = comment.id;
    editDraft = comment.body;
  }

  function saveEditComment(commentId: string) {
    const trimmed = editDraft.trim();
    if (!trimmed) return;
    const next = comments.map((c) => (c.id === commentId ? { ...c, body: trimmed } : c));
    comments = next;
    persistCommentsState(next);
    editingCommentId = null;
    editDraft = '';
  }

  function toggleResolveComment(commentId: string) {
    const next = comments.map((c) => (c.id === commentId ? { ...c, resolved: !c.resolved } : c));
    comments = next;
    persistCommentsState(next);
    if (expandedResolvedComments[commentId]) {
      const nextExp = { ...expandedResolvedComments };
      delete nextExp[commentId];
      expandedResolvedComments = nextExp;
    }
  }

  function deleteComment(commentId: string) {
    const next = comments.filter((c) => c.id !== commentId);
    comments = next;
    persistCommentsState(next);
    if (editingCommentId === commentId) {
      editingCommentId = null;
      editDraft = '';
    }
  }

  function formatFeedbackMarkdown(list: PrGuideComment[]): string {
    if (!data || list.length === 0) return '';
    const ctxParts: string[] = [];
    if (data.repo_name) ctxParts.push(data.repo_name);
    if (data.branch) ctxParts.push(data.branch);
    const headerCtx = ctxParts.length > 0 ? ` (\`${ctxParts.join(' · ')}\`)` : '';
    const lines: string[] = [`**PR Review Feedback**${headerCtx}`, ''];
    for (const c of list) {
      const loc = c.line > 0 ? `${c.path}:${c.line}` : c.path;
      const snippet = c.codeSnippet ? ` (\`${c.codeSnippet.replace(/`/g, "'")}\`)` : '';
      const cleanBody = c.body.replace(/\s*\n+\s*/g, ' ').trim();
      lines.push(`- **\`${loc}\`**${snippet}: ${cleanBody}`);
    }
    return lines.join('\n');
  }

  async function sendFeedbackToThread() {
    if (!thread || sendingFeedback || pendingFeedbackComments.length === 0) return;
    if (store.isThreadStreaming(thread.id)) {
      store.showToast('Agents are currently replying in this thread — send feedback once they finish.');
      return;
    }
    const toSend = [...pendingFeedbackComments];
    const markdown = formatFeedbackMarkdown(toSend);
    if (!markdown) return;
    sendingFeedback = true;
    try {
      const sentIds = new Set(toSend.map((c) => c.id));
      const next = comments.map((c) => (sentIds.has(c.id) ? { ...c, sentToThread: true } : c));
      comments = next;
      persistCommentsState(next);
      activeComposer = null;
      store.exitThreadSubView();
      void store.sendThreadMessage(markdown);
      store.showToast(
        `Sent ${toSend.length} review ${toSend.length === 1 ? 'comment' : 'comments'} to thread`
      );
    } finally {
      sendingFeedback = false;
    }
  }

  function loadViewedState(
    threadId: string | null,
    root: string | null,
    effectiveMode: 'working_tree' | 'branch'
  ) {
    try {
      const raw = localStorage.getItem(viewedStorageKey(threadId, root, effectiveMode));
      if (!raw) {
        viewedPaths = {};
        return;
      }
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        const next: Record<string, boolean> = {};
        for (const p of parsed) {
          if (typeof p === 'string') next[p] = true;
        }
        viewedPaths = next;
      } else {
        viewedPaths = {};
      }
    } catch {
      viewedPaths = {};
    }
  }

  function persistViewedState(next: Record<string, boolean>) {
    if (!data) return;
    try {
      const list = Object.keys(next).filter((k) => next[k]);
      localStorage.setItem(
        viewedStorageKey(store.activeThreadId ?? null, data.active_root, data.effective_mode),
        JSON.stringify(list)
      );
    } catch {
      // ignore storage quota errors
    }
  }

  function applyGuideDocViewedPaths(reviewedPaths: string[]) {
    const next: Record<string, boolean> = {};
    for (const p of reviewedPaths) {
      if (typeof p === 'string' && p) next[p] = true;
    }
    viewedPaths = next;
    persistViewedState(next);
  }

  function setFileViewed(filePath: string, value: boolean) {
    const next = { ...viewedPaths };
    if (value) next[filePath] = true;
    else delete next[filePath];
    viewedPaths = next;
    persistViewedState(next);
  }

  function toggleReviewed(file: PrGuideFileItem) {
    const nextVal = !viewedPaths[file.path];
    setFileViewed(file.path, nextVal);
    // Checking Reviewed immediately collapses card; unchecking expands it
    manualExpand = {
      ...manualExpand,
      [file.path]: !nextVal
    };
    if (!nextVal) {
      void ensureDiffLoaded(file.path);
    }

    if (data?.is_git_repo) {
      const seq = ++reviewSyncSeq;
      const scopeType = store.activeThreadId ? 'thread' : 'global';
      const scopeId = store.activeThreadId ?? null;
      const repoRoot = data.active_root ?? store.prGuideRoot;
      void api
        .updateGuideReview({
          scope_type: scopeType,
          scope_id: scopeId,
          repo_root: repoRoot,
          path: file.path,
          reviewed: nextVal
        })
        .then((res) => {
          if (seq !== reviewSyncSeq || !data || !res.guide_doc) return;
          data = { ...data, guide_doc: res.guide_doc };
        })
        .catch(() => {
          // Keep optimistic local checkmark if background sync fails
        });
    }
  }

  function isUpdateExpanded(update: GuideUpdateEntry): boolean {
    if (update.id in manualUpdateExpand) {
      return manualUpdateExpand[update.id];
    }
    return !update.reviewed;
  }

  function toggleUpdateExpand(update: GuideUpdateEntry) {
    manualUpdateExpand = {
      ...manualUpdateExpand,
      [update.id]: !isUpdateExpanded(update)
    };
  }

  async function toggleUpdateReviewed(update: GuideUpdateEntry) {
    if (!data || reviewBusyIds[update.id]) return;
    const nextReviewed = !update.reviewed;
    const seq = ++reviewSyncSeq;
    reviewBusyIds = { ...reviewBusyIds, [update.id]: true };

    const optimisticViewed = { ...viewedPaths };
    for (const f of update.files) {
      if (nextReviewed) optimisticViewed[f.path] = true;
      else delete optimisticViewed[f.path];
    }
    viewedPaths = optimisticViewed;
    persistViewedState(optimisticViewed);

    if (update.id in manualUpdateExpand) {
      const nextExp = { ...manualUpdateExpand };
      delete nextExp[update.id];
      manualUpdateExpand = nextExp;
    }

    try {
      const res = await api.updateGuideReview({
        scope_type: store.activeThreadId ? 'thread' : 'global',
        scope_id: store.activeThreadId ?? null,
        repo_root: data.active_root ?? store.prGuideRoot,
        update_id: update.id,
        reviewed: nextReviewed
      });
      if (seq === reviewSyncSeq && data && res.guide_doc) {
        data = { ...data, guide_doc: res.guide_doc };
        applyGuideDocViewedPaths(res.guide_doc.reviewed_paths);
      }
    } catch (e: any) {
      store.showToast(e?.message || 'Unable to update review state');
      if (seq === reviewSyncSeq && data?.guide_doc) {
        applyGuideDocViewedPaths(data.guide_doc.reviewed_paths);
      }
    } finally {
      const nextBusy = { ...reviewBusyIds };
      delete nextBusy[update.id];
      reviewBusyIds = nextBusy;
    }
  }

  async function jumpToUpdateFile(filePath: string) {
    if (!data) return;
    let matched: PrGuideFileItem | null = null;
    for (const grp of data.groups) {
      const found = grp.files.find((f) => f.path === filePath);
      if (found) {
        matched = found;
        break;
      }
    }
    if (!matched) {
      store.showToast(`${filePath} is not in the current diff view`);
      return;
    }
    if (hideGenerated && isGeneratedFile(matched)) {
      hideGenerated = false;
    }
    if (hideReviewed && viewedPaths[matched.path]) {
      hideReviewed = false;
    }
    const chapterVisible = visibleChapters.some((ch) => ch.group.id === matched!.group_id);
    if (activeTab === 'doc' || (activeTab === 'guide' && reviewScope === 'focused' && !chapterVisible)) {
      activeTab = 'diff';
    }
    await tick();
    await jumpToFileCard(matched);
  }

  function toggleCardExpand(file: PrGuideFileItem) {
    const nextExpanded = !isCardExpanded(file);
    manualExpand = {
      ...manualExpand,
      [file.path]: nextExpanded
    };
    activeFilePath = file.path;
    if (nextExpanded) {
      void ensureDiffLoaded(file.path);
    }
  }

  function collapseAllCards() {
    const next: Record<string, boolean> = { ...manualExpand };
    for (const f of visibleFiles) {
      next[f.path] = false;
    }
    manualExpand = next;
    displayMenuOpen = false;
  }

  function expandUnreviewedCards() {
    const next: Record<string, boolean> = { ...manualExpand };
    for (const f of visibleFiles) {
      next[f.path] = !viewedPaths[f.path];
    }
    manualExpand = next;
    displayMenuOpen = false;
  }

  function toggleHideTestDiffs() {
    hideTestDiffs = !hideTestDiffs;
    const next = { ...manualExpand };
    for (const grp of data?.groups ?? []) {
      for (const f of grp.files) {
        if (isTestFile(f)) {
          delete next[f.path];
        }
      }
    }
    manualExpand = next;
  }

  function diffCacheKey(filePath: string): string {
    return `${store.activeThreadId ?? ''}|${data?.active_root ?? ''}|${data?.effective_mode ?? mode}|${filePath}`;
  }

  async function ensureDiffLoaded(filePath: string, force = false) {
    if (!data) return;
    const epoch = diffLoadEpoch;
    const key = diffCacheKey(filePath);
    if (!force && (diffCache[key] || diffLoading[key])) return;

    diffLoading = { ...diffLoading, [key]: true };
    const nextErr = { ...diffError };
    delete nextErr[key];
    diffError = nextErr;

    try {
      const res = await api.getPrGuideDiff({
        scope_type: 'thread',
        scope_id: store.activeThreadId ?? null,
        root: data.active_root ?? store.prGuideRoot,
        mode: data.effective_mode,
        path: filePath
      });
      if (epoch !== diffLoadEpoch) return;
      diffCache = { ...diffCache, [key]: res };
    } catch (e: any) {
      if (epoch !== diffLoadEpoch) return;
      diffError = {
        ...diffError,
        [key]: e?.message || 'Failed to load diff'
      };
    } finally {
      if (epoch === diffLoadEpoch) {
        diffLoading = { ...diffLoading, [key]: false };
      }
    }
  }

  // Shared IntersectionObserver for lazy diff loading (no mount storm)
  let cardObserver: IntersectionObserver | null = null;
  const observedCardEls = new Map<Element, string>();

  $effect(() => {
    const rootEl = canvasEl;
    if (!rootEl || typeof IntersectionObserver === 'undefined') return;
    const obs = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const filePath = observedCardEls.get(entry.target);
          if (filePath) {
            obs.unobserve(entry.target);
            void ensureDiffLoaded(filePath);
          }
        }
      },
      {
        root: rootEl,
        rootMargin: '250px 0px'
      }
    );
    cardObserver = obs;
    for (const el of observedCardEls.keys()) {
      obs.observe(el);
    }
    return () => {
      obs.disconnect();
      if (cardObserver === obs) cardObserver = null;
    };
  });

  function observeCard(node: HTMLElement, filePath: string) {
    let currentPath = filePath;
    observedCardEls.set(node, currentPath);
    cardObserver?.observe(node);

    return {
      update(nextPath: string) {
        if (nextPath !== currentPath) {
          currentPath = nextPath;
          observedCardEls.set(node, currentPath);
          cardObserver?.observe(node);
        }
      },
      destroy() {
        cardObserver?.unobserve(node);
        observedCardEls.delete(node);
      }
    };
  }

  // Shared IntersectionObserver for far-left chapter minimap rail
  let chapterObserver: IntersectionObserver | null = null;
  const observedChapterEls = new Map<Element, string>();
  const chapterElById = new Map<string, HTMLElement>();
  const cardElByPath = new Map<string, HTMLElement>();

  $effect(() => {
    const rootEl = canvasEl;
    if (!rootEl || typeof IntersectionObserver === 'undefined') return;
    const obs = new IntersectionObserver(
      (entries) => {
        let bestId: string | null = null;
        let bestRatio = -1;
        for (const entry of entries) {
          if (!entry.isIntersecting) continue;
          const id = observedChapterEls.get(entry.target);
          if (id && entry.intersectionRatio > bestRatio) {
            bestRatio = entry.intersectionRatio;
            bestId = id;
          }
        }
        if (bestId) {
          activeChapterId = bestId;
        }
      },
      {
        root: rootEl,
        rootMargin: '-12% 0px -65% 0px',
        threshold: [0, 0.1, 0.25, 0.5]
      }
    );
    chapterObserver = obs;
    for (const el of observedChapterEls.keys()) {
      obs.observe(el);
    }
    return () => {
      obs.disconnect();
      if (chapterObserver === obs) chapterObserver = null;
    };
  });

  function registerChapter(node: HTMLElement, chapterId: string) {
    let currentId = chapterId;
    observedChapterEls.set(node, currentId);
    chapterElById.set(currentId, node);
    chapterObserver?.observe(node);

    return {
      update(nextId: string) {
        if (nextId !== currentId) {
          chapterElById.delete(currentId);
          currentId = nextId;
          observedChapterEls.set(node, currentId);
          chapterElById.set(currentId, node);
          chapterObserver?.observe(node);
        }
      },
      destroy() {
        chapterObserver?.unobserve(node);
        observedChapterEls.delete(node);
        if (chapterElById.get(currentId) === node) {
          chapterElById.delete(currentId);
        }
      }
    };
  }

  function registerCardEl(node: HTMLElement, filePath: string) {
    let currentPath = filePath;
    cardElByPath.set(currentPath, node);
    return {
      update(nextPath: string) {
        if (nextPath !== currentPath) {
          if (cardElByPath.get(currentPath) === node) {
            cardElByPath.delete(currentPath);
          }
          currentPath = nextPath;
          cardElByPath.set(currentPath, node);
        }
      },
      destroy() {
        if (cardElByPath.get(currentPath) === node) {
          cardElByPath.delete(currentPath);
        }
      }
    };
  }

  function scrollToChapter(chapterId: string) {
    activeChapterId = chapterId;
    const el = chapterElById.get(chapterId);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }

  async function jumpToFileCard(file: PrGuideFileItem) {
    activeFilePath = file.path;
    if (reviewScope === 'focused' && !isKeyFile(file) && file.group_id) {
      expandedChapterSupporting = {
        ...expandedChapterSupporting,
        [file.group_id]: true
      };
    }
    manualExpand = {
      ...manualExpand,
      [file.path]: true
    };
    void ensureDiffLoaded(file.path);
    await tick();
    const el = cardElByPath.get(file.path);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }

  async function loadGuide(
    threadId: string | null = store.activeThreadId ?? null,
    nextRoot: string | null = store.prGuideRoot,
    nextMode: PrGuideMode = mode
  ) {
    const seq = ++loadSeq;
    loading = true;
    errorMsg = null;
    try {
      const res = await api.getPrGuide({
        scope_type: 'thread',
        scope_id: threadId,
        root: nextRoot,
        mode: nextMode
      });
      if (seq !== loadSeq) return;
      data = res;
      diffLoadEpoch += 1;
      reviewSyncSeq += 1;

      loadViewedState(threadId, res.active_root, res.effective_mode);
      if (res.guide_doc) {
        applyGuideDocViewedPaths(res.guide_doc.reviewed_paths);
      }
      loadCommentsState(threadId, res.active_root, res.effective_mode);
      activeComposer = null;
      composerDraft = '';
      editingCommentId = null;
      editDraft = '';
      followUpTargetId = null;
      followUpDraft = '';
      askingIds = {};
      manualExpand = {};
      manualUpdateExpand = {};
      reviewBusyIds = {};
      expandedFullDiffs = {};
      expandedChapterSupporting = {};
      expandedAllHunks = {};
      fileCommitMode = {};
      selectedFileCommitSha = {};
      diffCache = {};
      diffLoading = {};
      diffError = {};
      parsedHunksCache.clear();
      activeFilePath = null;
      activeChapterId = res.groups[0]?.id ?? null;
      guideRenderKey += 1;

      await tick();
      if (seq !== loadSeq) return;
      if (cardObserver) {
        for (const el of observedCardEls.keys()) {
          cardObserver.observe(el);
        }
      }
      for (const f of visibleFiles.filter(isCardExpanded).slice(0, 3)) {
        void ensureDiffLoaded(f.path);
      }
    } catch (e: any) {
      if (seq !== loadSeq) return;
      errorMsg = e?.message || 'Unable to load Guide';
    } finally {
      if (seq === loadSeq) {
        loading = false;
      }
    }
  }

  $effect(() => {
    const targetThreadId = store.activeThreadId;
    const targetRoot = store.prGuideRoot;
    const targetMode = mode;
    untrack(() => {
      void loadGuide(targetThreadId, targetRoot, targetMode);
    });
  });

  // Keep activeChapterId pointing at a valid visible chapter
  $effect(() => {
    if (visibleChapters.length === 0) {
      activeChapterId = null;
      return;
    }
    if (!activeChapterId || !visibleChapters.some((c) => c.group.id === activeChapterId)) {
      activeChapterId = visibleChapters[0].group.id;
    }
  });

  // Fall back to Guide tab if Doc becomes unavailable
  $effect(() => {
    if (activeTab === 'doc' && !guideDoc) {
      activeTab = 'guide';
    }
  });

  function selectRoot(nextPath: string) {
    store.prGuideRoot = nextPath || null;
  }

  function setMode(nextMode: PrGuideMode) {
    if (mode === nextMode) return;
    mode = nextMode;
  }

  function openInViewer(file: PrGuideFileItem) {
    openCardMenuPath = null;
    if (file.status === 'deleted') return;
    const root = (data?.active_root ?? '').replace(/\/+$/, '');
    const fullPath = root ? `${root}/${file.path}` : file.path;
    const title = file.path.split('/').pop() || file.path;
    void store.openWorkspaceFileInViewer(fullPath, title, false);
  }

  async function copyTextToClipboard(text: string): Promise<boolean> {
    try {
      if (window.clankers?.copyText) {
        await window.clankers.copyText(text);
        return true;
      }
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      // ignore clipboard errors
    }
    return false;
  }

  async function copyFilePath(filePath: string) {
    openCardMenuPath = null;
    if (!(await copyTextToClipboard(filePath))) return;
    copiedPath = filePath;
    if (copiedPathTimer) clearTimeout(copiedPathTimer);
    copiedPathTimer = setTimeout(() => {
      copiedPath = null;
    }, 1500);
  }

  async function copyDocPath() {
    if (!guideDoc) return;
    if (!(await copyTextToClipboard(guideDoc.display_path))) return;
    copiedDocPath = true;
    if (copiedDocPathTimer) clearTimeout(copiedDocPathTimer);
    copiedDocPathTimer = setTimeout(() => {
      copiedDocPath = false;
    }, 1600);
  }

  async function copyDocMarkdown() {
    if (!guideDoc?.markdown) return;
    if (!(await copyTextToClipboard(guideDoc.markdown))) return;
    copiedDocMarkdown = true;
    if (copiedDocMarkdownTimer) clearTimeout(copiedDocMarkdownTimer);
    copiedDocMarkdownTimer = setTimeout(() => {
      copiedDocMarkdown = false;
    }, 1800);
  }

  function handleTabKeydown(e: KeyboardEvent) {
    const tabs: ActiveTab[] = guideDoc ? ['guide', 'diff', 'doc'] : ['guide', 'diff'];
    const idx = tabs.indexOf(activeTab);
    if (e.key === 'ArrowRight') {
      e.preventDefault();
      activeTab = tabs[(idx + 1) % tabs.length];
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      activeTab = tabs[(idx - 1 + tabs.length) % tabs.length];
    } else if (e.key === 'Home') {
      e.preventDefault();
      activeTab = tabs[0];
    } else if (e.key === 'End') {
      e.preventDefault();
      activeTab = tabs[tabs.length - 1];
    }
  }

  function buildMarkdownGuide(): string {
    if (!data) return '';
    const lines: string[] = [];
    lines.push(`# Guide — #${threadSlug}${data.branch ? ` (${data.branch})` : ''}`);
    if (headerTitle) {
      lines.push(`> ${headerTitle}`);
    }
    if (data.overview && data.overview.trim()) {
      lines.push('');
      lines.push(data.overview.trim());
    }
    lines.push('');
    lines.push(
      `_${data.summary.total_files} files · +${implAdditions} / -${implDeletions} impl (+${data.summary.total_additions} / -${data.summary.total_deletions} total) · ~${data.summary.review_minutes} min_`
    );
    lines.push('');

    for (let i = 0; i < data.groups.length; i++) {
      const grp = data.groups[i];
      lines.push(
        `## ${padChapter(i + 1)} / ${padChapter(data.groups.length)} · ${grp.title} (${grp.file_count} files, +${grp.additions}/-${grp.deletions})`
      );
      const narrative = grp.explanation?.trim() || grp.summary?.trim();
      if (narrative) {
        lines.push('');
        lines.push(narrative);
      }
      lines.push('');
      for (const f of grp.files) {
        const mark = viewedPaths[f.path] ? '[x]' : '[ ]';
        const tierTag = f.focus_tier === 'key' ? 'KEY · ' : '';
        const hunkInfo =
          f.key_hunk_count && f.total_hunk_count && f.key_hunk_count < f.total_hunk_count
            ? ` (${f.key_hunk_count}/${f.total_hunk_count} key hunks)`
            : '';
        const changeHint =
          f.key_changes && f.key_changes.length > 0 ? ` — ${f.key_changes.join('; ')}` : ` — ${f.reason}`;
        lines.push(
          `- ${mark} ${tierTag}\`${f.path}\` [${roleLabel(f.role)}] (+${f.additions}/-${f.deletions})${hunkInfo}${changeHint}`
        );
      }
      lines.push('');
    }
    const openComments = comments.filter((c) => !c.resolved);
    if (openComments.length > 0) {
      lines.push(`## Open Review Feedback (${openComments.length})`);
      lines.push('');
      for (const c of openComments) {
        const loc = c.line > 0 ? `${c.path}:${c.line}` : c.path;
        lines.push(`- **\`${loc}\`**: ${c.body.replace(/\s*\n+\s*/g, ' ').trim()}`);
      }
      lines.push('');
    }
    return lines.join('\n').trim() + '\n';
  }

  async function copyGuide() {
    const md = buildMarkdownGuide();
    if (!md) return;
    try {
      if (window.clankers?.copyText) {
        await window.clankers.copyText(md);
      } else if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(md);
      }
      copiedGuide = true;
      if (copiedGuideTimer) clearTimeout(copiedGuideTimer);
      copiedGuideTimer = setTimeout(() => {
        copiedGuide = false;
      }, 1800);
    } catch {
      // ignore clipboard errors
    }
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
    return target.isContentEditable;
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (store.activeView !== 'thread' || store.threadSubView !== 'pr_guide') return;
    if (e.key === 'Escape') {
      if (activeComposer || editingCommentId || displayMenuOpen || openCardMenuPath) {
        activeComposer = null;
        composerDraft = '';
        editingCommentId = null;
        editDraft = '';
        displayMenuOpen = false;
        openCardMenuPath = null;
        e.preventDefault();
        e.stopPropagation();
      }
      return;
    }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (isEditableTarget(e.target)) return;
    if (activeTab === 'doc') return;
    if (visibleFiles.length === 0) return;

    if (e.key === 'j' || e.key === 'k') {
      e.preventDefault();
      const idx = activeFilePath
        ? visibleFiles.findIndex((f) => f.path === activeFilePath)
        : -1;
      const nextIdx =
        e.key === 'j'
          ? idx < 0
            ? 0
            : Math.min(visibleFiles.length - 1, idx + 1)
          : idx <= 0
            ? 0
            : idx - 1;
      const target = visibleFiles[nextIdx];
      if (target) {
        activeFilePath = target.path;
        const el = cardElByPath.get(target.path);
        el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
      }
    } else if (e.key === 'v' && activeFilePath) {
      const target = visibleFiles.find((f) => f.path === activeFilePath);
      if (target) {
        e.preventDefault();
        toggleReviewed(target);
      }
    }
  }

  function handleWindowClick(e: MouseEvent) {
    if (!displayMenuOpen && !openCardMenuPath) return;
    const target = e.target as HTMLElement | null;
    if (displayMenuOpen && !target?.closest('.pg-display-wrap')) {
      displayMenuOpen = false;
    }
    if (openCardMenuPath && !target?.closest('.pg-card-menu-wrap')) {
      openCardMenuPath = null;
    }
  }

  function renderParsedHunks(cacheKey: string, resp: PrGuideDiffResponse | null) {
    if (!resp || !resp.diff) return [];
    const cached = parsedHunksCache.get(cacheKey);
    if (cached) return cached;
    const parsed = parseUnifiedDiff(resp.diff);
    parsedHunksCache.set(cacheKey, parsed);
    return parsed;
  }

  function sliceHunksForDisplay(
    hunks: DisplayHunk[],
    showFull: boolean
  ): { hunks: DisplayHunk[]; totalLines: number; shownLines: number; truncatedByCap: boolean } {
    let totalLines = 0;
    for (const h of hunks) totalLines += h.lines.length;
    if (showFull || totalLines <= MAX_INITIAL_DIFF_LINES) {
      return { hunks, totalLines, shownLines: totalLines, truncatedByCap: false };
    }
    const out: DisplayHunk[] = [];
    let remaining = MAX_INITIAL_DIFF_LINES;
    let shownLines = 0;
    for (const h of hunks) {
      if (remaining <= 0) break;
      if (h.lines.length <= remaining) {
        out.push(h);
        remaining -= h.lines.length;
        shownLines += h.lines.length;
      } else {
        out.push({
          ...h,
          lines: h.lines.slice(0, remaining)
        });
        shownLines += remaining;
        remaining = 0;
      }
    }
    return { hunks: out, totalLines, shownLines, truncatedByCap: true };
  }

  function hunkHasAnchor(filePath: string, h: PrGuideHunkItem): boolean {
    const newStart = h.new_start;
    const newEnd = h.new_start + Math.max(h.line_count, 1);
    const oldStart = h.old_start;
    const oldEnd = h.old_start + Math.max(h.line_count, 1);
    const matchesRange = (side: 'old' | 'new', line: number) => {
      if (line <= 0) return false;
      if (side === 'old') return line >= oldStart && line <= oldEnd;
      return line >= newStart && line <= newEnd;
    };
    if (activeComposer?.path === filePath && matchesRange(activeComposer.side, activeComposer.line)) {
      return true;
    }
    const fileComments = commentIndex.byFile.get(filePath);
    return fileComments ? fileComments.some((c) => matchesRange(c.side, c.line)) : false;
  }

  function formatHunkCategoryLabel(cat: string): string {
    switch (cat) {
      case 'imports':
        return 'imports';
      case 'style':
        return 'styles';
      case 'test':
        return 'tests';
      case 'boilerplate':
        return 'boilerplate';
      case 'ui':
        return 'markup';
      default:
        return cat;
    }
  }

  function buildDisplayHunks(
    file: PrGuideFileItem,
    cacheKey: string,
    resp: PrGuideDiffResponse | null
  ): {
    hunks: DisplayHunk[];
    totalHunkCount: number;
    hiddenHunkCount: number;
    hiddenSummary: string;
    canToggleHunks: boolean;
    showingAllHunks: boolean;
  } {
    if (!resp) {
      return {
        hunks: [],
        totalHunkCount: 0,
        hiddenHunkCount: 0,
        hiddenSummary: '',
        canToggleHunks: false,
        showingAllHunks: false
      };
    }

    const structured = resp.hunks;
    if (!structured || structured.length === 0) {
      return {
        hunks: renderParsedHunks(cacheKey, resp),
        totalHunkCount: 0,
        hiddenHunkCount: 0,
        hiddenSummary: '',
        canToggleHunks: false,
        showingAllHunks: false
      };
    }

    const keyCount = structured.filter((h) => h.importance === 'key').length;
    const supportingHunks = structured.filter((h) => h.importance !== 'key');
    const canScopeDown =
      activeTab === 'guide' &&
      reviewScope === 'focused' &&
      keyCount > 0 &&
      supportingHunks.length > 0;
    const showAll = !canScopeDown || !!expandedAllHunks[file.path];

    const selected = showAll
      ? structured
      : structured.filter((h) => h.importance === 'key' || hunkHasAnchor(file.path, h));

    const hiddenItems = showAll
      ? []
      : structured.filter((h) => h.importance !== 'key' && !hunkHasAnchor(file.path, h));

    const hiddenCats: string[] = [];
    for (const h of hiddenItems) {
      const lbl = formatHunkCategoryLabel(h.category);
      if (!hiddenCats.includes(lbl)) hiddenCats.push(lbl);
    }

    const out: DisplayHunk[] = [];
    for (const item of selected) {
      const hunkCacheKey = `${cacheKey}#h${item.index}`;
      const parsed = renderParsedHunks(hunkCacheKey, {
        ...resp,
        diff: item.diff
      });
      for (const ph of parsed) {
        out.push({
          ...ph,
          meta: item
        });
      }
    }

    return {
      hunks: out,
      totalHunkCount: structured.length,
      hiddenHunkCount: hiddenItems.length,
      hiddenSummary: hiddenCats.slice(0, 3).join(', '),
      canToggleHunks: canScopeDown,
      showingAllHunks: showAll
    };
  }

  function buildFileCommitView(
    cacheKey: string,
    resp: PrGuideDiffResponse | null,
    filePath: string
  ): {
    hasMultipleCommits: boolean;
    commits: PrGuideFileCommit[];
    keyCommits: PrGuideFileCommit[];
    supportingCommits: PrGuideFileCommit[];
    effectiveMode: FileCommitMode;
    selectedSha: string | null;
    useCommitView: boolean;
    sections: Array<{ commit: PrGuideFileCommit; hunks: DisplayHunk[] }>;
    hiddenCommits: PrGuideFileCommit[];
    hiddenCommitSummary: string;
  } {
    const commits = resp?.commits ?? [];
    if (!resp || commits.length <= 1) {
      return {
        hasMultipleCommits: false,
        commits,
        keyCommits: commits.filter((c) => c.importance === 'key'),
        supportingCommits: commits.filter((c) => c.importance !== 'key'),
        effectiveMode: 'combined',
        selectedSha: null,
        useCommitView: false,
        sections: [],
        hiddenCommits: [],
        hiddenCommitSummary: ''
      };
    }

    const keyCommits = commits.filter((c) => c.importance === 'key');
    const supportingCommits = commits.filter((c) => c.importance !== 'key');
    const defaultMode: FileCommitMode =
      activeTab === 'guide' &&
      reviewScope === 'focused' &&
      keyCommits.length > 0 &&
      supportingCommits.length > 0
        ? 'key_commits'
        : 'combined';

    const selectedSha = selectedFileCommitSha[filePath] ?? null;
    const effectiveMode = selectedSha
      ? 'all_commits'
      : (fileCommitMode[filePath] ?? defaultMode);
    const useCommitView = selectedSha !== null || effectiveMode !== 'combined';

    if (!useCommitView) {
      return {
        hasMultipleCommits: true,
        commits,
        keyCommits,
        supportingCommits,
        effectiveMode,
        selectedSha: null,
        useCommitView: false,
        sections: [],
        hiddenCommits: [],
        hiddenCommitSummary: ''
      };
    }

    const activeCommits = selectedSha
      ? commits.filter((c) => c.sha === selectedSha)
      : effectiveMode === 'key_commits' && keyCommits.length > 0
        ? keyCommits
        : commits;

    const visibleShas = new Set(activeCommits.map((c) => c.sha));
    const hiddenCommits = commits.filter((c) => !visibleShas.has(c.sha));
    const hiddenCats: string[] = [];
    for (const c of hiddenCommits) {
      const lbl = formatHunkCategoryLabel(c.category);
      if (!hiddenCats.includes(lbl)) hiddenCats.push(lbl);
    }

    const sections: Array<{ commit: PrGuideFileCommit; hunks: DisplayHunk[] }> = [];
    for (const commit of activeCommits) {
      const hunksOut: DisplayHunk[] = [];
      if (commit.hunks && commit.hunks.length > 0) {
        for (const item of commit.hunks) {
          const hunkCacheKey = `${cacheKey}#c:${commit.sha}#h${item.index}`;
          const parsed = renderParsedHunks(hunkCacheKey, {
            ...resp,
            diff: item.diff
          });
          for (const ph of parsed) {
            hunksOut.push({ ...ph, meta: item });
          }
        }
      } else if (commit.diff) {
        const parsed = renderParsedHunks(`${cacheKey}#c:${commit.sha}`, {
          ...resp,
          diff: commit.diff
        });
        for (const ph of parsed) {
          hunksOut.push(ph);
        }
      }
      sections.push({ commit, hunks: hunksOut });
    }

    return {
      hasMultipleCommits: true,
      commits,
      keyCommits,
      supportingCommits,
      effectiveMode,
      selectedSha,
      useCommitView: true,
      sections,
      hiddenCommits,
      hiddenCommitSummary: hiddenCats.slice(0, 3).join(', ')
    };
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} onclick={handleWindowClick} />

{#snippet commentThreadBox(file: PrGuideFileItem, side: 'old' | 'new', line: number)}
  {@const threadComments = commentsForAnchor(file.path, side, line)}
  {@const showComposer = isComposerAt(file.path, side, line)}
  {#if threadComments.length > 0 || showComposer}
    <div class="pg-comment-stack">
      {#each threadComments as c (c.id)}
        {@const isExpandedResolved = !!expandedResolvedComments[c.id]}
        {#if c.resolved && !isExpandedResolved}
          <div class="pg-comment-resolved-bar">
            <span class="pg-crb-text">
              <Check size={12} strokeWidth={2.3} />
              <span>
                Resolved {c.kind === 'question' ? 'question' : 'feedback'}{c.line > 0
                  ? ` on L${c.line}`
                  : ''}
              </span>
            </span>
            <span class="pg-crb-actions">
              <button
                type="button"
                class="pg-cm-link"
                onclick={() =>
                  (expandedResolvedComments = { ...expandedResolvedComments, [c.id]: true })}
              >
                Show
              </button>
              <button
                type="button"
                class="pg-cm-link"
                onclick={() => toggleResolveComment(c.id)}
              >
                Reopen
              </button>
            </span>
          </div>
        {:else}
          <div
            class="pg-comment-card"
            class:is-resolved={c.resolved}
            class:is-question={c.kind === 'question'}
          >
            <div class="pg-comment-head">
              <div class="pg-comment-who">
                <span class="pg-comment-author">You</span>
                <span class="pg-comment-loc">
                  {c.line > 0
                    ? `L${c.line}`
                    : c.kind === 'question'
                      ? 'File question'
                      : 'File comment'}
                </span>
                {#if c.kind === 'question'}
                  <span class="pg-comment-tag is-question">Question</span>
                {:else if c.sentToThread}
                  <span class="pg-comment-tag">Sent</span>
                {/if}
                {#if c.resolved}
                  <span class="pg-comment-tag">Resolved</span>
                {/if}
              </div>
              <div class="pg-comment-actions">
                {#if c.kind === 'question'}
                  <button
                    type="button"
                    class="pg-cm-btn"
                    onclick={() => {
                      const nextId = followUpTargetId === c.id ? null : c.id;
                      followUpTargetId = nextId;
                      followUpDraft = nextId ? store.getDraft(followUpDraftKey(nextId)) : '';
                    }}
                  >
                    Follow up
                  </button>
                  <button
                    type="button"
                    class="pg-cm-btn"
                    onclick={() => turnQuestionIntoComment(file, c)}
                  >
                    Turn into comment
                  </button>
                {:else}
                  <button
                    type="button"
                    class="pg-cm-btn"
                    onclick={() => startEditComment(c)}
                  >
                    Edit
                  </button>
                {/if}
                <button
                  type="button"
                  class="pg-cm-btn"
                  onclick={() => toggleResolveComment(c.id)}
                >
                  {c.resolved ? 'Reopen' : 'Resolve'}
                </button>
                <button
                  type="button"
                  class="pg-cm-btn is-del"
                  onclick={() => deleteComment(c.id)}
                >
                  Delete
                </button>
              </div>
            </div>

            {#if editingCommentId === c.id && c.kind !== 'question'}
              <div class="pg-composer-box is-inline-edit">
                <!-- svelte-ignore a11y_autofocus -->
                <textarea
                  class="pg-composer-input selectable"
                  rows="2"
                  autofocus
                  bind:value={editDraft}
                  onkeydown={(e) => {
                    if (e.key === 'Escape') {
                      e.preventDefault();
                      e.stopPropagation();
                      editingCommentId = null;
                      editDraft = '';
                    } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                      e.preventDefault();
                      saveEditComment(c.id);
                    }
                  }}
                ></textarea>
                <div class="pg-composer-foot">
                  <button
                    type="button"
                    class="pg-cm-cancel"
                    onclick={() => {
                      editingCommentId = null;
                      editDraft = '';
                    }}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    class="pg-cm-submit"
                    disabled={!editDraft.trim()}
                    onclick={() => saveEditComment(c.id)}
                  >
                    Save
                  </button>
                </div>
              </div>
            {:else}
              <p class="pg-comment-body selectable">{c.body}</p>
            {/if}

            {#if c.kind === 'question'}
              <div class="pg-qa-answer">
                {#if askingIds[c.id]}
                  <div class="pg-qa-status">
                    <span class="pg-spin-wrap spinning"><RefreshCw size={12} strokeWidth={2} /></span>
                    <span>Explaining change…</span>
                  </div>
                {:else if c.answerError}
                  <div class="pg-qa-error">
                    <span>{c.answerError}</span>
                    <button
                      type="button"
                      class="pg-inline-btn"
                      onclick={() => void retryQuestion(c.id)}
                    >
                      Retry
                    </button>
                  </div>
                {:else if c.answer}
                  <div class="pg-qa-md selectable">{@html renderMarkdown(c.answer)}</div>
                {/if}
              </div>

              {#if c.followUps && c.followUps.length > 0}
                <div class="pg-qa-followups">
                  {#each c.followUps as fu (fu.id)}
                    <div class="pg-qa-followup-item">
                      <p class="pg-qa-followup-q selectable">{fu.question}</p>
                      {#if askingIds[fu.id]}
                        <div class="pg-qa-status">
                          <span class="pg-spin-wrap spinning"
                            ><RefreshCw size={12} strokeWidth={2} /></span
                          >
                          <span>Explaining…</span>
                        </div>
                      {:else if fu.error}
                        <div class="pg-qa-error"><span>{fu.error}</span></div>
                      {:else if fu.answer}
                        <div class="pg-qa-md selectable">{@html renderMarkdown(fu.answer)}</div>
                      {/if}
                    </div>
                  {/each}
                </div>
              {/if}

              {#if followUpTargetId === c.id}
                <div class="pg-composer-box is-inline-edit">
                  <!-- svelte-ignore a11y_autofocus -->
                  <textarea
                    class="pg-composer-input selectable"
                    rows="2"
                    autofocus
                    placeholder="Ask a follow-up question… (⌘↵ to ask)"
                    bind:value={followUpDraft}
                    oninput={(e) => {
                      if (followUpTargetId) {
                        store.setDraft(followUpDraftKey(followUpTargetId), e.currentTarget.value);
                      }
                    }}
                    onkeydown={(e) => {
                      if (e.key === 'Escape') {
                        e.preventDefault();
                        e.stopPropagation();
                        if (followUpTargetId) store.setDraft(followUpDraftKey(followUpTargetId), '');
                        followUpTargetId = null;
                        followUpDraft = '';
                      } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                        e.preventDefault();
                        void submitFollowUp(c.id);
                      }
                    }}
                  ></textarea>
                  <div class="pg-composer-foot">
                    <div class="pg-composer-btns">
                      <button
                        type="button"
                        class="pg-cm-cancel"
                        onclick={() => {
                          if (followUpTargetId) store.setDraft(followUpDraftKey(followUpTargetId), '');
                          followUpTargetId = null;
                          followUpDraft = '';
                        }}
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        class="pg-cm-ask"
                        disabled={!followUpDraft.trim() || !!askingIds[c.id]}
                        onclick={() => void submitFollowUp(c.id)}
                      >
                        <HelpCircle size={12} strokeWidth={2.2} />
                        <span>Ask follow-up</span>
                      </button>
                    </div>
                  </div>
                </div>
              {/if}
            {/if}
          </div>
        {/if}
      {/each}

      {#if showComposer}
        <div class="pg-composer-box">
          <!-- svelte-ignore a11y_autofocus -->
          <textarea
            class="pg-composer-input selectable"
            rows="2"
            autofocus
            placeholder={line > 0
              ? `Comment or ask a question about line ${line}…`
              : `Comment or ask a question about ${file.path}…`}
            bind:value={composerDraft}
            oninput={(e) => {
              if (activeComposer) {
                store.setDraft(composerDraftKey(activeComposer), e.currentTarget.value);
              }
            }}
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                if (activeComposer) store.setDraft(composerDraftKey(activeComposer), '');
                activeComposer = null;
                composerDraft = '';
              } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                e.preventDefault();
                submitComment();
              }
            }}
          ></textarea>
          <div class="pg-composer-foot">
            <span class="pg-composer-hint">
              {line > 0 ? `Line ${line} (${side})` : 'File-level'}
            </span>
            <div class="pg-composer-btns">
              <button
                type="button"
                class="pg-cm-cancel"
                onclick={() => {
                  if (activeComposer) store.setDraft(composerDraftKey(activeComposer), '');
                  activeComposer = null;
                  composerDraft = '';
                }}
              >
                Cancel
              </button>
              <button
                type="button"
                class="pg-cm-ask"
                disabled={!composerDraft.trim()}
                onclick={() => void submitQuestion()}
                title="Ask a question about this change without sending feedback"
              >
                <HelpCircle size={12} strokeWidth={2.2} />
                <span>Ask question</span>
              </button>
              <button
                type="button"
                class="pg-cm-submit"
                disabled={!composerDraft.trim()}
                onclick={submitComment}
              >
                Add comment
              </button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet renderDiffTable(file: PrGuideFileItem, displayHunks: DisplayHunk[], lang: string | null)}
  {#if diffLayout === 'unified'}
    <div class="diff-scroll">
      <table class="diff-table">
        <colgroup>
          <col class="col-ln" />
          <col class="col-ln" />
          <col class="col-code" />
        </colgroup>
        <tbody>
          {#each displayHunks as hunk, hi (`${hunk.meta?.index ?? hi}:${hunk.header}`)}
            <tr class="hunk-row">
              <td class="hunk-icon" colspan="2">
                <ChevronsUpDown size={11} strokeWidth={2} />
              </td>
              <td class="hunk-text">
                <div class="hunk-text-inner">
                  <span class="hunk-range">{hunk.header}</span>
                  {#if hunk.context}
                    <span class="hunk-ctx">{hunk.context}</span>
                  {/if}
                  {#if hunk.meta?.reason}
                    <span class="hunk-reason">{hunk.meta.reason}</span>
                  {/if}
                </div>
              </td>
            </tr>
            {#each hunk.lines as line, li (`${line.kind}:${line.oldLine ?? ''}:${line.newLine ?? ''}:${li}`)}
              {@const targetSide = line.kind === 'del' ? 'old' : 'new'}
              {@const targetLine =
                line.kind === 'del' ? (line.oldLine ?? 0) : (line.newLine ?? 0)}
              {@const hasComments =
                targetLine > 0 &&
                (commentsForAnchor(file.path, targetSide, targetLine).length > 0 ||
                  isComposerAt(file.path, targetSide, targetLine))}
              <tr class="diff-row is-{line.kind}">
                <td class="diff-ln">{line.oldLine ?? ''}</td>
                <td class="diff-ln has-add-btn">
                  <span class="ln-num">{line.newLine ?? ''}</span>
                  {#if targetLine > 0}
                    <button
                      type="button"
                      class="diff-add-comment-btn"
                      aria-label="Comment on line {targetLine}"
                      title="Comment on line {targetLine}"
                      onclick={() =>
                        void openCommentComposer(
                          file,
                          targetSide,
                          targetLine,
                          line.text.trim().slice(0, 140)
                        )}
                    >
                      <Plus size={11} strokeWidth={2.6} />
                    </button>
                  {/if}
                </td>
                <td class="diff-code">
                  <span class="diff-sigil"
                    >{line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' '}</span
                  >{@html highlightDiffLine(line.text, lang)}
                </td>
              </tr>
              {#if hasComments}
                <tr class="diff-comment-row">
                  <td colspan="3">
                    {@render commentThreadBox(file, targetSide, targetLine)}
                  </td>
                </tr>
              {/if}
            {/each}
          {/each}
        </tbody>
      </table>
    </div>
  {:else}
    <div class="diff-scroll">
      <table class="diff-table is-split">
        <colgroup>
          <col class="col-ln" />
          <col class="col-split-code" />
          <col class="col-ln" />
          <col class="col-split-code" />
        </colgroup>
        <tbody>
          {#each displayHunks as hunk, hi (`${hunk.meta?.index ?? hi}:${hunk.header}`)}
            {@const splitRows = toSplitRows(hunk)}
            <tr class="hunk-row">
              <td class="hunk-icon">
                <ChevronsUpDown size={11} strokeWidth={2} />
              </td>
              <td class="hunk-text" colspan="3">
                <div class="hunk-text-inner">
                  <span class="hunk-range">{hunk.header}</span>
                  {#if hunk.context}
                    <span class="hunk-ctx">{hunk.context}</span>
                  {/if}
                  {#if hunk.meta?.reason}
                    <span class="hunk-reason">{hunk.meta.reason}</span>
                  {/if}
                </div>
              </td>
            </tr>
            {#each splitRows as row, ri (`${row.left?.oldLine ?? ''}:${row.right?.newLine ?? ''}:${ri}`)}
              {@const leftTargetSide = row.left?.kind === 'del' ? 'old' : 'new'}
              {@const leftTargetLine =
                row.left?.kind === 'del'
                  ? (row.left?.oldLine ?? 0)
                  : (row.left?.newLine ?? 0)}
              {@const rightTargetLine = row.right?.newLine ?? 0}
              {@const hasLeftAnchor =
                leftTargetSide === 'old' &&
                leftTargetLine > 0 &&
                (commentsForAnchor(file.path, 'old', leftTargetLine).length > 0 ||
                  isComposerAt(file.path, 'old', leftTargetLine))}
              {@const hasRightAnchor =
                rightTargetLine > 0 &&
                (commentsForAnchor(file.path, 'new', rightTargetLine).length > 0 ||
                  isComposerAt(file.path, 'new', rightTargetLine))}
              <tr class="diff-split-row">
                <td
                  class="diff-ln has-add-btn {row.left ? `is-${row.left.kind}` : 'is-empty'}"
                >
                  <span class="ln-num">{row.left?.oldLine ?? ''}</span>
                  {#if row.left && leftTargetLine > 0}
                    <button
                      type="button"
                      class="diff-add-comment-btn"
                      aria-label="Comment on line {leftTargetLine}"
                      title="Comment on line {leftTargetLine}"
                      onclick={() =>
                        void openCommentComposer(
                          file,
                          leftTargetSide,
                          leftTargetLine,
                          row.left?.text.trim().slice(0, 140) ?? ''
                        )}
                    >
                      <Plus size={11} strokeWidth={2.6} />
                    </button>
                  {/if}
                </td>
                <td
                  class="diff-code is-split-left {row.left
                    ? `is-${row.left.kind}`
                    : 'is-empty'}"
                >
                  {#if row.left}
                    <span class="diff-sigil"
                      >{row.left.kind === 'del' ? '-' : ' '}</span
                    >{@html highlightDiffLine(row.left.text, lang)}
                  {/if}
                </td>
                <td
                  class="diff-ln has-add-btn {row.right ? `is-${row.right.kind}` : 'is-empty'}"
                >
                  <span class="ln-num">{row.right?.newLine ?? ''}</span>
                  {#if row.right && rightTargetLine > 0}
                    <button
                      type="button"
                      class="diff-add-comment-btn"
                      aria-label="Comment on line {rightTargetLine}"
                      title="Comment on line {rightTargetLine}"
                      onclick={() =>
                        void openCommentComposer(
                          file,
                          'new',
                          rightTargetLine,
                          row.right?.text.trim().slice(0, 140) ?? ''
                        )}
                    >
                      <Plus size={11} strokeWidth={2.6} />
                    </button>
                  {/if}
                </td>
                <td
                  class="diff-code {row.right ? `is-${row.right.kind}` : 'is-empty'}"
                >
                  {#if row.right}
                    <span class="diff-sigil"
                      >{row.right.kind === 'add' ? '+' : ' '}</span
                    >{@html highlightDiffLine(row.right.text, lang)}
                  {/if}
                </td>
              </tr>
              {#if hasLeftAnchor || hasRightAnchor}
                <tr class="diff-comment-row">
                  <td colspan="4">
                    {#if hasLeftAnchor}
                      {@render commentThreadBox(file, 'old', leftTargetLine)}
                    {/if}
                    {#if hasRightAnchor}
                      {@render commentThreadBox(file, 'new', rightTargetLine)}
                    {/if}
                  </td>
                </tr>
              {/if}
            {/each}
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
{/snippet}

{#snippet diffCard(file: PrGuideFileItem)}
  {@const parts = splitPath(file.path)}
  {@const statusTag = statusLetter(file.status)}
  {@const reviewed = !!viewedPaths[file.path]}
  {@const expanded = isCardExpanded(file)}
  {@const cacheKey = diffCacheKey(file.path)}
  {@const resp = diffCache[cacheKey] ?? null}
  {@const isLoadingDiff = !!diffLoading[cacheKey]}
  {@const errText = diffError[cacheKey] ?? null}
  {@const hunkView = expanded
    ? buildDisplayHunks(file, cacheKey, resp)
    : {
        hunks: [] as DisplayHunk[],
        totalHunkCount: 0,
        hiddenHunkCount: 0,
        hiddenSummary: '',
        canToggleHunks: false,
        showingAllHunks: false
      }}
  {@const commitView = expanded
    ? buildFileCommitView(cacheKey, resp, file.path)
    : {
        hasMultipleCommits: false,
        commits: [] as PrGuideFileCommit[],
        keyCommits: [] as PrGuideFileCommit[],
        supportingCommits: [] as PrGuideFileCommit[],
        effectiveMode: 'combined' as FileCommitMode,
        selectedSha: null as string | null,
        useCommitView: false,
        sections: [] as Array<{ commit: PrGuideFileCommit; hunks: DisplayHunk[] }>,
        hiddenCommits: [] as PrGuideFileCommit[],
        hiddenCommitSummary: ''
      }}
  {@const slicedDiff = sliceHunksForDisplay(
    hunkView.hunks,
    !!expandedFullDiffs[file.path] || (hunkView.canToggleHunks && !hunkView.showingAllHunks)
  )}
  {@const displayHunks = slicedDiff.hunks}
  {@const isTest = isTestFile(file)}
  {@const lang = detectLanguageFromPath(file.path)}
  {@const openFileComments = openCommentCountForFile(file.path)}
  {@const hasFileLevelAnchor =
    commentsForAnchor(file.path, 'new', 0).length > 0 || isComposerAt(file.path, 'new', 0)}

  <article
    class="pg-diff-card"
    class:is-collapsed={!expanded}
    class:is-reviewed={reviewed}
    class:is-focused={activeFilePath === file.path}
    use:registerCardEl={file.path}
  >
    <header class="pg-card-hdr">
      <button
        type="button"
        class="pg-card-toggle"
        aria-expanded={expanded}
        onclick={() => toggleCardExpand(file)}
        title={file.path}
      >
        <span class="pg-card-chev">
          {#if expanded}
            <ChevronDown size={14} strokeWidth={2} />
          {:else}
            <ChevronRight size={14} strokeWidth={2} />
          {/if}
        </span>
        <span class="pg-card-path">
          <span class="pg-card-name">{parts.name}</span>
          {#if parts.dir}
            <span class="pg-card-dir">{parts.dir}</span>
          {/if}
        </span>
        {#if statusTag}
          <span class="pg-status-chip is-{file.status}">{statusTag}</span>
        {/if}
        {#if isTest && !expanded}
          <span class="pg-quiet-tag">Test</span>
        {/if}
        {#if activeTab === 'guide' && reviewScope === 'focused' && (file.commit_count ?? 0) > 1 && (file.key_commit_count ?? 0) > 0 && (file.key_commit_count ?? 0) < (file.commit_count ?? 0)}
          <span
            class="pg-quiet-tag"
            title="Showing {file.key_commit_count} key of {file.commit_count} atomic commits"
          >
            {file.key_commit_count}/{file.commit_count} commits
          </span>
        {/if}
      </button>

      <div class="pg-card-controls">
        <span class="pg-stat-pair">
          {#if file.additions > 0}
            <span class="stat-add">+{file.additions}</span>
          {/if}
          {#if file.deletions > 0}
            <span class="stat-del">-{file.deletions}</span>
          {/if}
        </span>

        <button
          type="button"
          class="pg-card-comment-btn"
          class:has-comments={openFileComments > 0}
          onclick={() => void openCommentComposer(file, 'new', 0)}
          title="Add file feedback comment"
          aria-label="Add file feedback comment"
        >
          <MessageSquare size={13} strokeWidth={2} />
          {#if openFileComments > 0}
            <span class="pg-card-cm-cnt">{openFileComments}</span>
          {/if}
        </button>

        <button
          type="button"
          class="pg-review-check"
          class:is-checked={reviewed}
          role="checkbox"
          aria-checked={reviewed}
          onclick={() => toggleReviewed(file)}
          title={reviewed ? 'Unmark reviewed and expand' : 'Mark reviewed and collapse'}
        >
          <span class="pg-check-box" aria-hidden="true">
            {#if reviewed}
              <Check size={11} strokeWidth={2.8} />
            {/if}
          </span>
          <span class="pg-check-label">Reviewed</span>
        </button>

        <div class="pg-card-menu-wrap">
          <button
            type="button"
            class="pg-card-more"
            aria-label="File actions"
            aria-expanded={openCardMenuPath === file.path}
            onclick={(e) => {
              e.stopPropagation();
              openCardMenuPath = openCardMenuPath === file.path ? null : file.path;
            }}
          >
            <MoreHorizontal size={14} strokeWidth={2} />
          </button>

          {#if openCardMenuPath === file.path}
            <div class="pg-card-menu" role="menu">
              <button
                type="button"
                class="pg-menu-item"
                role="menuitem"
                onclick={() => void openCommentComposer(file, 'new', 0)}
              >
                <MessageSquare size={13} strokeWidth={2} />
                <span>Add file comment</span>
              </button>
              <button
                type="button"
                class="pg-menu-item"
                role="menuitem"
                disabled={file.status === 'deleted'}
                onclick={() => openInViewer(file)}
              >
                <ExternalLink size={13} strokeWidth={2} />
                <span>Open in Viewer</span>
              </button>
              <button
                type="button"
                class="pg-menu-item"
                role="menuitem"
                onclick={() => copyFilePath(file.path)}
              >
                <Copy size={13} strokeWidth={2} />
                <span>{copiedPath === file.path ? 'Copied path' : 'Copy path'}</span>
              </button>
            </div>
          {/if}
        </div>
      </div>
    </header>

    {#if expanded}
      <div class="pg-card-body" use:observeCard={file.path}>
        {#if hasFileLevelAnchor}
          <div class="pg-file-comments-wrap">
            {@render commentThreadBox(file, 'new', 0)}
          </div>
        {/if}

        {#if isLoadingDiff && !resp}
          <div class="pg-diff-state">
            <div class="pg-diff-skeleton">
              <span class="sk-line w-65"></span>
              <span class="sk-line w-85"></span>
              <span class="sk-line w-45"></span>
            </div>
          </div>
        {:else if errText}
          <div class="pg-diff-state is-error">
            <span>{errText}</span>
            <button
              type="button"
              class="pg-inline-btn"
              onclick={() => ensureDiffLoaded(file.path, true)}
            >
              Retry
            </button>
          </div>
        {:else if resp && (commitView.useCommitView || displayHunks.length > 0)}
          {#if commitView.hasMultipleCommits}
            <div class="pg-commit-strip">
              <div class="pg-commit-modes">
                {#if commitView.keyCommits.length > 0 && commitView.keyCommits.length < commitView.commits.length}
                  <button
                    type="button"
                    class="pg-commit-pill"
                    class:is-active={!commitView.selectedSha && commitView.effectiveMode === 'key_commits'}
                    onclick={() => {
                      selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: null };
                      fileCommitMode = { ...fileCommitMode, [file.path]: 'key_commits' };
                    }}
                  >
                    Key commits ({commitView.keyCommits.length})
                  </button>
                {/if}
                <button
                  type="button"
                  class="pg-commit-pill"
                  class:is-active={!commitView.selectedSha && commitView.effectiveMode === 'all_commits'}
                  onclick={() => {
                    selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: null };
                    fileCommitMode = { ...fileCommitMode, [file.path]: 'all_commits' };
                  }}
                >
                  All commits ({commitView.commits.length})
                </button>
                <button
                  type="button"
                  class="pg-commit-pill"
                  class:is-active={!commitView.selectedSha && commitView.effectiveMode === 'combined'}
                  onclick={() => {
                    selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: null };
                    fileCommitMode = { ...fileCommitMode, [file.path]: 'combined' };
                  }}
                >
                  Combined diff
                </button>
              </div>
              <div class="pg-commit-chips">
                {#each commitView.commits as c (c.sha)}
                  <button
                    type="button"
                    class="pg-commit-pill is-commit"
                    class:is-supporting={c.importance !== 'key'}
                    class:is-active={commitView.selectedSha === c.sha}
                    title={`${c.short_sha} · ${c.subject} (+${c.additions}/-${c.deletions})`}
                    onclick={() => {
                      const nextSha = commitView.selectedSha === c.sha ? null : c.sha;
                      selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: nextSha };
                    }}
                  >
                    <span class="pg-commit-sha">{c.short_sha}</span>
                    <span class="pg-commit-subj">{c.subject}</span>
                  </button>
                {/each}
              </div>
            </div>
          {/if}

          {#if commitView.useCommitView}
            <div class="pg-commit-sections">
              {#each commitView.sections as section (section.commit.sha)}
                <div class="pg-commit-section">
                  <div class="pg-commit-section-hdr">
                    <span class="pg-commit-sha">{section.commit.short_sha}</span>
                    <span class="pg-commit-section-subj">{section.commit.subject}</span>
                    <span class="pg-commit-cat" class:is-key={section.commit.importance === 'key'}>
                      {formatHunkCategoryLabel(section.commit.category)}
                    </span>
                    <span class="pg-stat-pair pg-stat-sm">
                      {#if section.commit.additions > 0}
                        <span class="stat-add">+{section.commit.additions}</span>
                      {/if}
                      {#if section.commit.deletions > 0}
                        <span class="stat-del">-{section.commit.deletions}</span>
                      {/if}
                    </span>
                  </div>
                  {@render renderDiffTable(file, section.hunks, lang)}
                </div>
              {/each}
            </div>

            {#if commitView.hiddenCommits.length > 0}
              <div class="pg-hunk-skip-bar">
                <span>
                  {commitView.hiddenCommits.length} supporting {commitView.hiddenCommits.length === 1
                    ? 'commit'
                    : 'commits'} hidden{commitView.hiddenCommitSummary
                    ? ` (${commitView.hiddenCommitSummary})`
                    : ''}
                </span>
                <div class="pg-truncated-actions">
                  <button
                    type="button"
                    class="pg-inline-btn"
                    onclick={() => {
                      selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: null };
                      fileCommitMode = { ...fileCommitMode, [file.path]: 'all_commits' };
                    }}
                  >
                    Show all commits
                  </button>
                  <button
                    type="button"
                    class="pg-inline-btn"
                    onclick={() => {
                      selectedFileCommitSha = { ...selectedFileCommitSha, [file.path]: null };
                      fileCommitMode = { ...fileCommitMode, [file.path]: 'combined' };
                    }}
                  >
                    Combined diff
                  </button>
                </div>
              </div>
            {/if}
          {:else}
            {@render renderDiffTable(file, displayHunks, lang)}

            {#if hunkView.hiddenHunkCount > 0 || (hunkView.canToggleHunks && hunkView.showingAllHunks)}
              <div class="pg-hunk-skip-bar">
                <span>
                  {#if hunkView.hiddenHunkCount > 0}
                    {hunkView.hiddenHunkCount} supporting {hunkView.hiddenHunkCount === 1
                      ? 'hunk'
                      : 'hunks'} hidden{hunkView.hiddenSummary ? ` (${hunkView.hiddenSummary})` : ''}
                  {:else}
                    Showing all {hunkView.totalHunkCount} hunks in this file
                  {/if}
                </span>
                <button
                  type="button"
                  class="pg-inline-btn"
                  onclick={() =>
                    (expandedAllHunks = {
                      ...expandedAllHunks,
                      [file.path]: !hunkView.showingAllHunks
                    })}
                >
                  {hunkView.showingAllHunks ? 'Focus key hunks' : 'Show all hunks'}
                </button>
              </div>
            {/if}

            {#if slicedDiff.truncatedByCap || resp.truncated}
              <div class="pg-truncated-bar">
                <span>
                  {#if slicedDiff.truncatedByCap}
                    Showing first {slicedDiff.shownLines} of {slicedDiff.totalLines} diff lines.
                  {:else}
                    Diff truncated for fast preview.
                  {/if}
                </span>
                <div class="pg-truncated-actions">
                  {#if slicedDiff.truncatedByCap}
                    <button
                      type="button"
                      class="pg-inline-btn"
                      onclick={() => (expandedFullDiffs = { ...expandedFullDiffs, [file.path]: true })}
                    >
                      Show all {slicedDiff.totalLines} lines
                    </button>
                  {/if}
                  {#if file.status !== 'deleted'}
                    <button
                      type="button"
                      class="pg-inline-btn"
                      onclick={() => openInViewer(file)}
                    >
                      Open in Viewer
                    </button>
                  {/if}
                </div>
              </div>
            {/if}
          {/if}
        {:else if resp}
          <div class="pg-diff-state">
            <span>
              {file.status === 'deleted'
                ? 'File deleted (no text preview available).'
                : 'Binary, renamed, or empty text diff.'}
            </span>
            {#if file.status !== 'deleted'}
              <button
                type="button"
                class="pg-inline-btn"
                onclick={() => openInViewer(file)}
              >
                Open in Viewer
              </button>
            {/if}
          </div>
        {:else}
          <div class="pg-diff-state">
            <span>Scroll into view to load diff…</span>
            <button
              type="button"
              class="pg-inline-btn"
              onclick={() => ensureDiffLoaded(file.path, true)}
            >
              Load now
            </button>
          </div>
        {/if}
      </div>
    {/if}
  </article>
{/snippet}

<div class="pr-guide-shell">
  <!-- 1. Top Bar (52px) -->
  <header class="pg-topbar">
    <div class="pg-topbar-left">
      <button
        type="button"
        class="pg-back-pill"
        onclick={() => store.exitThreadSubView()}
        title="Back to #{threadSlug}"
      >
        <ArrowLeft size={13} strokeWidth={2.2} />
        <span>Back to #{threadSlug}</span>
      </button>

      <div class="pg-breadcrumb" title={breadcrumbTitle}>
        <span class="pg-bc-slug">#{threadSlug}</span>
        <span class="pg-bc-sep" aria-hidden="true">›</span>
        <span class="pg-bc-icon" aria-hidden="true">
          <GitPullRequest size={13} strokeWidth={2} />
        </span>
        <span class="pg-bc-title">{breadcrumbTitle}</span>
      </div>

      {#if data && data.is_git_repo && data.summary.total_files > 0}
        <span class="pg-top-stats" title={totalStatsTooltip}>
          <span class="stat-add">+{implAdditions}</span>
          <span class="stat-del">-{implDeletions}</span>
        </span>
      {/if}
    </div>

    <div class="pg-topbar-right">
      {#if gitRoots.length > 1}
        <select
          class="pg-repo-select"
          value={data?.active_root ?? ''}
          onchange={(e) => selectRoot((e.currentTarget as HTMLSelectElement).value)}
          aria-label="Select git repository"
        >
          {#each gitRoots as r (r.path)}
            <option value={r.path}>{r.label}</option>
          {/each}
        </select>
      {/if}

      <div class="pg-seg" role="group" aria-label="Diff scope">
        <button
          type="button"
          class="pg-seg-btn"
          class:active={mode === 'auto'}
          onclick={() => setMode('auto')}
        >
          Auto
        </button>
        <button
          type="button"
          class="pg-seg-btn"
          class:active={mode === 'working_tree'}
          onclick={() => setMode('working_tree')}
        >
          Working
        </button>
        <button
          type="button"
          class="pg-seg-btn"
          class:active={mode === 'branch'}
          onclick={() => setMode('branch')}
        >
          Branch
        </button>
      </div>

      {#if pendingFeedbackComments.length > 0 && thread}
        {@const threadBusy = store.isThreadStreaming(thread.id)}
        <button
          type="button"
          class="pg-send-feedback-btn"
          disabled={sendingFeedback || threadBusy}
          onclick={() => void sendFeedbackToThread()}
          title={threadBusy
            ? 'Agents are currently replying in this thread — send feedback once they finish.'
            : `Send open review comments back to #${threadSlug}`}
        >
          <Send size={12} strokeWidth={2.2} />
          <span>Send feedback ({pendingFeedbackComments.length})</span>
        </button>
      {/if}

      {#if data && data.is_git_repo && data.summary.total_files > 0}
        <button
          type="button"
          class="pg-pill-btn"
          onclick={copyGuide}
          title="Copy guide as Markdown"
        >
          {#if copiedGuide}
            <Check size={13} strokeWidth={2.2} />
            <span>Copied</span>
          {:else}
            <Copy size={13} strokeWidth={2} />
            <span>Copy guide</span>
          {/if}
        </button>
      {/if}

      <button
        type="button"
        class="pg-icon-circle"
        onclick={() => loadGuide()}
        disabled={loading}
        title="Refresh Guide"
        aria-label="Refresh Guide"
      >
        <span class:spinning={loading} class="pg-spin-wrap">
          <RefreshCw size={13} strokeWidth={2} />
        </span>
      </button>
    </div>
  </header>

  <!-- 2. Sub-Bar (Guide | Diff | Doc tabs + Display options popover) -->
  {#if data && data.is_git_repo && (data.summary.total_files > 0 || !!guideDoc)}
    <div class="pg-subbar">
      <div
        class="pg-tab-seg"
        role="tablist"
        aria-label="Guide views"
        tabindex="-1"
        onkeydown={handleTabKeydown}
      >
        <button
          type="button"
          role="tab"
          class="pg-tab-btn"
          class:active={activeTab === 'guide'}
          aria-selected={activeTab === 'guide'}
          onclick={() => (activeTab = 'guide')}
        >
          Guide
        </button>
        <button
          type="button"
          role="tab"
          class="pg-tab-btn"
          class:active={activeTab === 'diff'}
          aria-selected={activeTab === 'diff'}
          onclick={() => (activeTab = 'diff')}
        >
          Diff
        </button>
        {#if guideDoc}
          <button
            type="button"
            role="tab"
            class="pg-tab-btn"
            class:active={activeTab === 'doc'}
            aria-selected={activeTab === 'doc'}
            onclick={() => (activeTab = 'doc')}
          >
            Doc
          </button>
        {/if}
      </div>

      <div class="pg-subbar-right">
        {#if activeTab === 'guide' && allUnfilteredFiles.length > 0 && keyFileCount < allUnfilteredFiles.length}
          <div class="pg-tab-seg" role="group" aria-label="Review focus scope">
            <button
              type="button"
              class="pg-tab-btn"
              class:active={reviewScope === 'focused'}
              onclick={() => (reviewScope = 'focused')}
              title="Focus on key files and core change hunks"
            >
              Key changes ({keyFileCount})
            </button>
            <button
              type="button"
              class="pg-tab-btn"
              class:active={reviewScope === 'all'}
              onclick={() => (reviewScope = 'all')}
              title="Show all changed files and all diff hunks"
            >
              All files ({allUnfilteredFiles.length})
            </button>
          </div>
        {/if}

        {#if activeTab !== 'doc'}
          <div class="pg-display-wrap">
          <button
            type="button"
            class="pg-pill-btn"
            class:is-open={displayMenuOpen}
            aria-expanded={displayMenuOpen}
            aria-haspopup="dialog"
            onclick={(e) => {
              e.stopPropagation();
              displayMenuOpen = !displayMenuOpen;
            }}
          >
            <SlidersHorizontal size={13} strokeWidth={2} />
            <span>Display options</span>
          </button>

          {#if displayMenuOpen}
            <div class="pg-display-popover" role="dialog" aria-label="Display options">
              <div class="pg-pop-section">
                <span class="pg-pop-label">Diff layout</span>
                <div class="pg-seg pg-seg-full" role="group" aria-label="Diff layout">
                  <button
                    type="button"
                    class="pg-seg-btn"
                    class:active={diffLayout === 'unified'}
                    onclick={() => (diffLayout = 'unified')}
                  >
                    Unified
                  </button>
                  <button
                    type="button"
                    class="pg-seg-btn"
                    class:active={diffLayout === 'split'}
                    onclick={() => (diffLayout = 'split')}
                  >
                    Split
                  </button>
                </div>
              </div>

              <div class="pg-pop-divider"></div>

              <div class="pg-pop-switches">
                <button
                  type="button"
                  class="pg-switch-row"
                  role="switch"
                  aria-checked={hideTestDiffs}
                  onclick={toggleHideTestDiffs}
                >
                  <span>Hide test diffs</span>
                  <span class="pg-sw" class:on={hideTestDiffs}>
                    <span class="pg-sw-thumb"></span>
                  </span>
                </button>

                <button
                  type="button"
                  class="pg-switch-row"
                  role="switch"
                  aria-checked={hideGenerated}
                  onclick={() => (hideGenerated = !hideGenerated)}
                >
                  <span>Hide generated</span>
                  <span class="pg-sw" class:on={hideGenerated}>
                    <span class="pg-sw-thumb"></span>
                  </span>
                </button>

                <button
                  type="button"
                  class="pg-switch-row"
                  role="switch"
                  aria-checked={hideReviewed}
                  onclick={() => (hideReviewed = !hideReviewed)}
                >
                  <span>Hide reviewed</span>
                  <span class="pg-sw" class:on={hideReviewed}>
                    <span class="pg-sw-thumb"></span>
                  </span>
                </button>
              </div>

              <div class="pg-pop-divider"></div>

              <div class="pg-pop-actions">
                <button type="button" class="pg-pop-action-btn" onclick={collapseAllCards}>
                  Collapse all
                </button>
                <button
                  type="button"
                  class="pg-pop-action-btn"
                  onclick={expandUnreviewedCards}
                >
                  Expand unreviewed
                </button>
              </div>
            </div>
          {/if}
        </div>
        {/if}
      </div>
    </div>
  {/if}

  <!-- 3. Single Scrolling Editorial Canvas -->
  <div
    class="pg-canvas"
    class:is-narrow={isNarrow}
    bind:this={canvasEl}
    bind:clientWidth={canvasWidth}
  >
    {#if loading && !data}
      <div class="pg-empty-wrap">
        <div class="pg-empty-card">
          <span class="pg-spin-wrap spinning"><RefreshCw size={18} strokeWidth={1.8} /></span>
          <h3>Building Guide…</h3>
          <p>Analyzing changed files and organizing chapters by functionality added.</p>
        </div>
      </div>
    {:else if errorMsg}
      <div class="pg-empty-wrap">
        <div class="pg-empty-card">
          <h3>Could not load Guide</h3>
          <p>{errorMsg}</p>
          <button type="button" class="pg-primary-btn" onclick={() => loadGuide()}>
            Try again
          </button>
        </div>
      </div>
    {:else if !data || !data.is_git_repo}
      <div class="pg-empty-wrap">
        <div class="pg-empty-card">
          <FolderPlus size={22} strokeWidth={1.6} />
          <h3>No git repository attached</h3>
          <p>
            Attach a git project directory to <strong>#{threadSlug}</strong> to generate a
            guided walkthrough of changes.
          </p>
        </div>
      </div>
    {:else if data.summary.total_files === 0 && !guideDoc}
      <div class="pg-empty-wrap">
        <div class="pg-empty-card">
          <GitBranch size={22} strokeWidth={1.6} />
          <h3>Working tree is clean</h3>
          <p>
            No uncommitted or branch changes detected in
            <strong>{data.repo_name || 'this repository'}</strong>.
          </p>
          {#if mode !== 'branch'}
            <button
              type="button"
              class="pg-primary-btn"
              onclick={() => setMode('branch')}
            >
              Check branch diff
            </button>
          {/if}
        </div>
      </div>
    {:else}
      {#key guideRenderKey}
        <div class="pg-canvas-layout">
          {#if activeTab === 'guide' && visibleChapters.length > 1 && !isNarrow}
            <nav class="pg-minimap" aria-label="Chapter minimap">
              {#each visibleChapters as ch (ch.group.id)}
                <button
                  type="button"
                  class="pg-minimap-tick"
                  class:active={activeChapterId === ch.group.id}
                  aria-label="Jump to chapter {padChapter(ch.index + 1)}: {ch.group.title}"
                  title="{padChapter(ch.index + 1)} / {padChapter(visibleChapters.length)} · {ch.group.title}"
                  onclick={() => scrollToChapter(ch.group.id)}
                >
                  <span class="pg-tick-bar"></span>
                </button>
              {/each}
            </nav>
          {/if}

          <div class="pg-main-col">
            <!-- PR / Feature Title & Metadata Header -->
            <section class="pg-hero-header">
              <h1 class="pg-hero-title">{headerTitle}</h1>
              <div class="pg-hero-meta">
                <span class="pg-meta-slug">#{threadSlug}</span>
                {#if data.repo_name}
                  <span class="pg-meta-dot" aria-hidden="true">·</span>
                  <span>{data.repo_name}</span>
                {/if}
                {#if branchMetaLabel}
                  <span class="pg-meta-dot" aria-hidden="true">·</span>
                  <span class="pg-meta-branch">{branchMetaLabel}</span>
                {/if}
                <span class="pg-meta-dot" aria-hidden="true">·</span>
                {#if activeTab === 'guide' && reviewScope === 'focused' && keyFileCount < allUnfilteredFiles.length}
                  <span>{keyFileCount} key of {allUnfilteredFiles.length} files</span>
                  <span class="pg-meta-dot" aria-hidden="true">·</span>
                  <span>~{focusedReviewMinutes} min</span>
                  <span class="pg-meta-dot" aria-hidden="true">·</span>
                {/if}
                {#if totalCommitCount > 0}
                  <span>
                    {keyCommitCount > 0 && keyCommitCount < totalCommitCount
                      ? `${keyCommitCount} key of ${totalCommitCount} commits`
                      : `${totalCommitCount} atomic ${totalCommitCount === 1 ? 'commit' : 'commits'}`}
                  </span>
                  <span class="pg-meta-dot" aria-hidden="true">·</span>
                {/if}
                <span class="pg-meta-progress">
                  {reviewedVisibleCount} / {reviewProgressTotal} reviewed
                </span>
              </div>

              {#if guideDoc}
                <div class="pg-doc-strip" aria-label="Living Guide document">
                  <div class="pg-doc-strip-left">
                    <button
                      type="button"
                      class="pg-doc-path-btn"
                      onclick={copyDocPath}
                      title="Copy path: {guideDoc.doc_path}"
                      aria-label="Copy Guide file path {guideDoc.display_path}"
                    >
                      {#if copiedDocPath}
                        <Check size={12} strokeWidth={2.2} />
                        <span>Copied path</span>
                      {:else}
                        <FileText size={12} strokeWidth={1.85} />
                        <span class="pg-doc-path-text">{guideDoc.display_path}</span>
                      {/if}
                    </button>
                    <span class="pg-meta-dot" aria-hidden="true">·</span>
                    <span class="pg-doc-strip-count">
                      {guideDoc.update_count === 1 ? '1 entry' : `${guideDoc.update_count} updates`}
                    </span>
                    <span class="pg-meta-dot" aria-hidden="true">·</span>
                    {#if guideDoc.unreviewed_update_count > 0}
                      <span class="pg-doc-strip-new">
                        {guideDoc.unreviewed_update_count} new
                      </span>
                    {:else}
                      <span class="pg-doc-strip-done">All reviewed</span>
                    {/if}
                  </div>
                  <button
                    type="button"
                    class="pg-doc-view-link"
                    onclick={() => (activeTab = activeTab === 'doc' ? 'guide' : 'doc')}
                  >
                    {#if activeTab === 'doc'}
                      Back to Guide
                    {:else}
                      View Doc <span aria-hidden="true">›</span>
                    {/if}
                  </button>
                </div>
              {/if}
            </section>

            {#if activeTab === 'doc' && guideDoc}
              <!-- Living Guide Markdown Doc Tab -->
              <div
                class="pg-doc-card"
                role="tabpanel"
                aria-label="Living Guide Markdown document"
              >
                <header class="pg-doc-card-head">
                  <div class="pg-doc-card-meta">
                    <span class="pg-doc-card-ico" aria-hidden="true">
                      <FileText size={14} strokeWidth={1.9} />
                    </span>
                    <code class="pg-doc-card-path selectable" title={guideDoc.doc_path}>
                      {guideDoc.display_path}
                    </code>
                  </div>
                  <div class="pg-doc-card-actions">
                    <button
                      type="button"
                      class="pg-pill-btn pg-pill-btn-sm"
                      onclick={copyDocPath}
                    >
                      {#if copiedDocPath}
                        <Check size={12} strokeWidth={2.2} />
                        <span>Copied path</span>
                      {:else}
                        <Copy size={12} strokeWidth={2} />
                        <span>Copy path</span>
                      {/if}
                    </button>
                    <button
                      type="button"
                      class="pg-pill-btn pg-pill-btn-sm"
                      onclick={copyDocMarkdown}
                    >
                      {#if copiedDocMarkdown}
                        <Check size={12} strokeWidth={2.2} />
                        <span>Copied Markdown</span>
                      {:else}
                        <Copy size={12} strokeWidth={2} />
                        <span>Copy Markdown</span>
                      {/if}
                    </button>
                  </div>
                </header>
                <div class="pg-doc-body selectable">
                  {@html renderedGuideDocHtml}
                </div>
              </div>
            {:else if data.summary.total_files === 0}
              <div class="pg-filtered-empty">
                <p>No uncommitted or branch changes detected right now.</p>
                {#if mode !== 'branch'}
                  <button
                    type="button"
                    class="pg-inline-btn"
                    onclick={() => setMode('branch')}
                  >
                    Check branch diff
                  </button>
                {/if}
              </div>
            {:else if visibleFiles.length === 0}
              <div class="pg-filtered-empty">
                <p>All files are hidden by your current display filters.</p>
                <button
                  type="button"
                  class="pg-inline-btn"
                  onclick={() => {
                    hideReviewed = false;
                    hideGenerated = false;
                  }}
                >
                  Show all files
                </button>
              </div>
            {:else if activeTab === 'guide'}
              {#if guideDoc && orderedGuideUpdates.length > 0}
                <section class="pg-updates-card" aria-label="Incremental Guide updates">
                  <div class="pg-updates-head">
                    <div class="pg-updates-head-left">
                      <h2 class="pg-updates-title">Updates</h2>
                      <span class="pg-updates-sub">
                        {#if guideDoc.unreviewed_update_count > 0}
                          {guideDoc.unreviewed_update_count}
                          {guideDoc.unreviewed_update_count === 1 ? 'update' : 'updates'} pending review
                        {:else}
                          All updates reviewed
                        {/if}
                      </span>
                      {#if guideDoc.newly_appended}
                        <span class="pg-updates-new-badge">New update</span>
                      {/if}
                    </div>
                    <button
                      type="button"
                      class="pg-doc-view-link"
                      onclick={() => (activeTab = 'doc')}
                    >
                      View Doc <span aria-hidden="true">›</span>
                    </button>
                  </div>

                  <div class="pg-updates-list">
                    {#each orderedGuideUpdates as upd (upd.id)}
                      {@const expanded = isUpdateExpanded(upd)}
                      {@const busy = !!reviewBusyIds[upd.id]}
                      {@const tsLabel = formatMessageTimestamp(upd.created_at)}
                      {#if upd.reviewed && !expanded}
                        <div class="pg-update-collapsed-row">
                          <button
                            type="button"
                            class="pg-update-collapsed-btn"
                            aria-expanded="false"
                            onclick={() => toggleUpdateExpand(upd)}
                          >
                            <span class="pg-upd-bullet" aria-hidden="true">•</span>
                            <span class="pg-upd-collapsed-title">{upd.title}</span>
                            <span class="pg-meta-dot" aria-hidden="true">·</span>
                            <span class="pg-upd-collapsed-status">Reviewed</span>
                            <span class="pg-meta-dot" aria-hidden="true">·</span>
                            <span class="pg-upd-collapsed-meta">
                              {upd.files.length} {upd.files.length === 1 ? 'file' : 'files'}
                            </span>
                            <span class="pg-upd-expand-hint">
                              Expand <span aria-hidden="true">›</span>
                            </span>
                          </button>
                        </div>
                      {:else}
                        <article class="pg-update-entry" class:is-reviewed={upd.reviewed}>
                          <div class="pg-update-entry-head">
                            <button
                              type="button"
                              class="pg-update-toggle-btn"
                              aria-expanded={expanded}
                              onclick={() => toggleUpdateExpand(upd)}
                            >
                              <span class="pg-upd-chev" aria-hidden="true">
                                {#if expanded}
                                  <ChevronDown size={13} strokeWidth={2} />
                                {:else}
                                  <ChevronRight size={13} strokeWidth={2} />
                                {/if}
                              </span>
                              <span class="pg-upd-title">{upd.title}</span>
                              {#if tsLabel}
                                <span class="pg-meta-dot" aria-hidden="true">·</span>
                                <span class="pg-upd-time">{tsLabel}</span>
                              {/if}
                              <span class="pg-meta-dot" aria-hidden="true">·</span>
                              <span class="pg-upd-counts">
                                {#if upd.commits.length > 0}
                                  +{upd.commits.length}
                                  {upd.commits.length === 1 ? 'commit' : 'commits'} ·
                                {/if}
                                {upd.files.length} {upd.files.length === 1 ? 'file' : 'files'}
                              </span>
                            </button>

                            <button
                              type="button"
                              class="pg-upd-review-btn"
                              class:is-reviewed={upd.reviewed}
                              aria-pressed={upd.reviewed}
                              aria-label={upd.reviewed
                                ? `Mark ${upd.title} as unreviewed`
                                : `Mark ${upd.title} as reviewed`}
                              disabled={busy}
                              onclick={() => void toggleUpdateReviewed(upd)}
                            >
                              {#if upd.reviewed}
                                <Check size={12} strokeWidth={2.4} />
                                <span>Reviewed</span>
                              {:else}
                                <span>Mark reviewed</span>
                              {/if}
                            </button>
                          </div>

                          {#if expanded}
                            <div class="pg-update-entry-body">
                              {#if upd.summary}
                                <p class="pg-upd-summary selectable">{upd.summary}</p>
                              {/if}

                              {#if upd.files.length > 0}
                                <ul
                                  class="pg-upd-files"
                                  aria-label="Changed files in {upd.title}"
                                >
                                  {#each upd.files as uf (uf.path)}
                                    {@const parts = splitPath(uf.path)}
                                    {@const fileReviewed = !!viewedPaths[uf.path]}
                                    <li class="pg-upd-file-item">
                                      <button
                                        type="button"
                                        class="pg-upd-file-row"
                                        class:is-reviewed={fileReviewed}
                                        onclick={() => void jumpToUpdateFile(uf.path)}
                                        title={uf.summary ? `${uf.path} — ${uf.summary}` : uf.path}
                                      >
                                        <span class="pg-upd-file-left">
                                          <span class="pg-fl-icon" aria-hidden="true">
                                            <FileCode2 size={12} strokeWidth={1.85} />
                                          </span>
                                          <span class="pg-upd-file-name">{parts.name}</span>
                                          {#if parts.dir}
                                            <span class="pg-upd-file-dir">{parts.dir}</span>
                                          {/if}
                                        </span>
                                        <span class="pg-upd-file-right">
                                          <span class="pg-stat-pair pg-stat-sm">
                                            {#if uf.additions > 0}
                                              <span class="stat-add">+{uf.additions}</span>
                                            {/if}
                                            {#if uf.deletions > 0}
                                              <span class="stat-del">-{uf.deletions}</span>
                                            {/if}
                                          </span>
                                          {#if fileReviewed}
                                            <span class="pg-fl-check" aria-label="Reviewed">
                                              <Check size={11} strokeWidth={2.5} />
                                            </span>
                                          {/if}
                                        </span>
                                      </button>
                                    </li>
                                  {/each}
                                </ul>
                              {/if}

                              {#if upd.commits.length > 0}
                                <div class="pg-upd-commits" aria-label="Commits in {upd.title}">
                                  {#each upd.commits as c (c.sha)}
                                    <div class="pg-upd-commit-row">
                                      <code class="pg-upd-commit-sha">{c.short_sha}</code>
                                      <span class="pg-upd-commit-subj">{c.subject}</span>
                                      <span class="pg-stat-pair pg-stat-sm">
                                        {#if c.additions > 0}
                                          <span class="stat-add">+{c.additions}</span>
                                        {/if}
                                        {#if c.deletions > 0}
                                          <span class="stat-del">-{c.deletions}</span>
                                        {/if}
                                      </span>
                                    </div>
                                  {/each}
                                </div>
                              {/if}
                            </div>
                          {/if}
                        </article>
                      {/if}
                    {/each}
                  </div>
                </section>
              {/if}

              <!-- 4. Guide Tab: Two-Column Aligned Chapter Bands -->
              <div class="pg-chapters-stack">
                {#each visibleChapters as ch (ch.group.id)}
                  {@const narrative = ch.group.explanation?.trim() || ch.group.summary?.trim() || ''}
                  <section
                    class="pg-chapter-band"
                    use:registerChapter={ch.group.id}
                  >
                    <!-- Left Sticky Narrative + Grouped File-Link Card -->
                    <div class="pg-ch-left">
                      <div class="pg-ch-counter">
                        {padChapter(ch.index + 1)} / {padChapter(visibleChapters.length)}
                      </div>
                      <h2 class="pg-ch-title">{ch.group.title}</h2>
                      {#if narrative}
                        <p class="pg-ch-prose">
                          {narrative}{#if ch.index === 0}{' '}<button
                              type="button"
                              class="pg-inline-slug-chip"
                              onclick={() => store.exitThreadSubView()}
                              title="Return to #{threadSlug}"
                            >#{threadSlug}</button>{/if}
                        </p>
                      {:else if ch.index === 0}
                        <p class="pg-ch-prose">
                          <button
                            type="button"
                            class="pg-inline-slug-chip"
                            onclick={() => store.exitThreadSubView()}
                            title="Return to #{threadSlug}"
                          >#{threadSlug}</button>
                        </p>
                      {/if}

                      <div class="pg-file-list-card">
                        {#each ch.files as file (file.path)}
                          {@const parts = splitPath(file.path)}
                          {@const reviewed = !!viewedPaths[file.path]}
                          {@const openCount = openCommentCountForFile(file.path)}
                          {@const isSupporting = reviewScope === 'focused' && !isKeyFile(file)}
                          <button
                            type="button"
                            class="pg-file-link-row"
                            class:is-reviewed={reviewed}
                            class:is-supporting={isSupporting}
                            class:is-active={activeFilePath === file.path}
                            onclick={() => jumpToFileCard(file)}
                            title={file.key_changes && file.key_changes.length > 0
                              ? `${file.path}\nKey: ${file.key_changes.join(' · ')}`
                              : file.path}
                          >
                            <span class="pg-fl-icon" aria-hidden="true">
                              {#if file.role === 'docs' || file.role === 'config'}
                                <FileText size={13} strokeWidth={1.8} />
                              {:else}
                                <FileCode2 size={13} strokeWidth={1.8} />
                              {/if}
                            </span>
                            <span class="pg-fl-path">
                              <span class="pg-fl-name">{parts.name}</span>
                              {#if parts.dir}
                                <span class="pg-fl-dir">{parts.dir}</span>
                              {/if}
                            </span>
                            <span class="pg-fl-right">
                              {#if file.key_hunk_count && file.total_hunk_count && file.key_hunk_count < file.total_hunk_count && reviewScope === 'focused'}
                                <span
                                  class="pg-fl-hunk-badge"
                                  title="{file.key_hunk_count} key of {file.total_hunk_count} hunks shown"
                                >
                                  {file.key_hunk_count}/{file.total_hunk_count} hunks
                                </span>
                              {/if}
                              <span class="pg-stat-pair pg-stat-sm">
                                {#if file.additions > 0}
                                  <span class="stat-add">+{file.additions}</span>
                                {/if}
                                {#if file.deletions > 0}
                                  <span class="stat-del">-{file.deletions}</span>
                                {/if}
                              </span>
                              {#if openCount > 0}
                                <span
                                  class="pg-fl-comment-pill"
                                  title="{openCount} open review {openCount === 1 ? 'comment' : 'comments'}"
                                >
                                  <MessageSquare size={10} strokeWidth={2.2} />
                                  <span>{openCount}</span>
                                </span>
                              {/if}
                              {#if reviewed}
                                <span class="pg-fl-check" aria-label="Reviewed">
                                  <Check size={12} strokeWidth={2.6} />
                                </span>
                              {/if}
                            </span>
                          </button>
                        {/each}

                        {#if reviewScope === 'focused' && ch.supportingFiles.length > 0}
                          {@const showingSup = !!expandedChapterSupporting[ch.group.id]}
                          <button
                            type="button"
                            class="pg-supporting-toggle"
                            onclick={() =>
                              (expandedChapterSupporting = {
                                ...expandedChapterSupporting,
                                [ch.group.id]: !showingSup
                              })}
                          >
                            {showingSup
                              ? `Hide ${ch.supportingFiles.length} supporting ${ch.supportingFiles.length === 1 ? 'file' : 'files'}`
                              : `+ ${ch.supportingFiles.length} supporting ${ch.supportingFiles.length === 1 ? 'file' : 'files'}`}
                          </button>
                        {/if}
                      </div>
                    </div>

                    <!-- Right Stacked Collapsible Diff Cards -->
                    <div class="pg-ch-right">
                      {#each ch.files as file (file.path)}
                        {@render diffCard(file)}
                      {/each}
                    </div>
                  </section>
                {/each}

                {#if hiddenSupportingChapters.fileCount > 0}
                  <div class="pg-hidden-chapters-bar">
                    <span>
                      {hiddenSupportingChapters.fileCount} supporting {hiddenSupportingChapters.fileCount === 1
                        ? 'file'
                        : 'files'} across {hiddenSupportingChapters.chapterCount} other {hiddenSupportingChapters.chapterCount === 1
                        ? 'chapter'
                        : 'chapters'} hidden
                    </span>
                    <button
                      type="button"
                      class="pg-inline-btn"
                      onclick={() => (reviewScope = 'all')}
                    >
                      Show all files
                    </button>
                  </div>
                {/if}
              </div>
            {:else}
              <!-- 5. Diff Tab: Single Full-Width Stream of All Visible Diff Cards -->
              <div class="pg-diff-stream">
                {#each visibleFiles as file (file.path)}
                  {@render diffCard(file)}
                {/each}

                {#if hiddenSupportingChapters.fileCount > 0}
                  <div class="pg-hidden-chapters-bar">
                    <span>
                      {hiddenSupportingChapters.fileCount} supporting {hiddenSupportingChapters.fileCount === 1
                        ? 'file'
                        : 'files'} across {hiddenSupportingChapters.chapterCount} other {hiddenSupportingChapters.chapterCount === 1
                        ? 'chapter'
                        : 'chapters'} hidden
                    </span>
                    <button
                      type="button"
                      class="pg-inline-btn"
                      onclick={() => (reviewScope = 'all')}
                    >
                      Show all files
                    </button>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        </div>
      {/key}
    {/if}
  </div>
</div>

<style>
  .pr-guide-shell {
    flex: 1;
    min-width: 0;
    min-height: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  /* 1. Top Bar (52px) */
  .pg-topbar {
    height: 52px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    -webkit-app-region: drag;
  }

  .pg-topbar-left,
  .pg-topbar-right {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    -webkit-app-region: no-drag;
  }

  .pg-topbar-left {
    flex: 1;
  }

  .pg-topbar-right {
    flex-shrink: 0;
  }

  .pg-back-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .pg-back-pill:hover {
    background: var(--glass-pill-hover);
    border-color: var(--border-medium);
  }

  .pg-breadcrumb {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .pg-bc-slug {
    font-weight: 500;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .pg-bc-sep {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-bc-icon {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-bc-title {
    color: var(--text-strong);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pg-top-stats {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
    padding-left: 4px;
  }

  .pg-repo-select {
    height: 30px;
    max-width: 170px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    color: var(--text-primary);
    font-size: 12px;
    font-family: inherit;
    outline: none;
    cursor: pointer;
  }

  .pg-repo-select:hover {
    background: var(--glass-pill-hover);
  }

  .pg-seg {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    gap: 2px;
  }

  .pg-seg-full {
    width: 100%;
    border-radius: 8px;
  }

  .pg-seg-full .pg-seg-btn {
    flex: 1;
    border-radius: 6px;
    justify-content: center;
  }

  .pg-seg-btn {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 9px;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-seg-btn:hover {
    color: var(--text-primary);
  }

  .pg-seg-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .pg-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .pg-pill-btn:hover,
  .pg-pill-btn.is-open {
    background: var(--glass-pill-hover);
    border-color: var(--border-medium);
  }

  .pg-icon-circle {
    width: 30px;
    height: 30px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .pg-icon-circle:hover:not(:disabled) {
    background: var(--glass-pill-hover);
    color: var(--text-strong);
  }

  .pg-icon-circle:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .pg-spin-wrap {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .spinning {
    animation: pg-spin 0.85s linear infinite;
  }

  @keyframes pg-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  /* 2. Sub-Bar */
  .pg-subbar {
    height: 44px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 0 24px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
  }

  .pg-tab-seg {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    gap: 2px;
  }

  .pg-tab-btn {
    height: 26px;
    padding: 0 12px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-tab-btn:hover {
    color: var(--text-primary);
  }

  .pg-tab-btn.active {
    background: var(--bg-chat);
    color: var(--text-strong);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.18);
  }

  .pg-subbar-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .pg-display-wrap {
    position: relative;
  }

  .pg-display-popover {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: 248px;
    padding: 12px;
    border-radius: 12px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.36);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .pg-pop-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .pg-pop-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .pg-pop-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 0 -2px;
  }

  .pg-pop-switches {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pg-switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 5px 4px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
  }

  .pg-switch-row:hover {
    background: var(--sidebar-row-hover);
  }

  .pg-sw {
    width: 30px;
    height: 17px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    position: relative;
    flex-shrink: 0;
    transition: background 0.15s ease;
  }

  .pg-sw.on {
    background: var(--accent-color);
  }

  .pg-sw-thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 13px;
    height: 13px;
    border-radius: 999px;
    background: #ffffff;
    transition: transform 0.15s ease;
  }

  .pg-sw.on .pg-sw-thumb {
    transform: translateX(13px);
  }

  .pg-pop-actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }

  .pg-pop-action-btn {
    height: 28px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease;
  }

  .pg-pop-action-btn:hover {
    background: var(--bg-surface-hover);
  }

  /* 3. Scrolling Editorial Canvas */
  .pg-canvas {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 28px 28px 64px;
  }

  .pg-canvas-layout {
    display: flex;
    align-items: flex-start;
    gap: 20px;
    max-width: 1380px;
    margin: 0 auto;
  }

  /* Far-left sticky minimap tick rail */
  .pg-minimap {
    position: sticky;
    top: 24px;
    align-self: flex-start;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 8px;
    flex-shrink: 0;
  }

  .pg-minimap-tick {
    display: flex;
    align-items: center;
    width: 24px;
    height: 12px;
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
  }

  .pg-tick-bar {
    display: block;
    width: 12px;
    height: 2px;
    border-radius: 999px;
    background: var(--border-medium);
    transition: width 0.15s ease, background 0.15s ease;
  }

  .pg-minimap-tick:hover .pg-tick-bar {
    width: 18px;
    background: var(--text-secondary);
  }

  .pg-minimap-tick.active .pg-tick-bar {
    width: 22px;
    background: var(--text-strong);
  }

  .pg-main-col {
    flex: 1;
    min-width: 0;
  }

  /* Hero Header */
  .pg-hero-header {
    padding-bottom: 24px;
    margin-bottom: 30px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .pg-hero-title {
    margin: 0 0 8px;
    font-size: 22px;
    line-height: 1.3;
    font-weight: 650;
    letter-spacing: -0.02em;
    color: var(--text-strong);
  }

  .pg-hero-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .pg-meta-slug {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .pg-meta-branch {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .pg-meta-dot {
    opacity: 0.55;
  }

  .pg-meta-progress {
    color: var(--text-secondary);
  }

  /* 4. Two-Column Chapter Bands */
  .pg-chapters-stack {
    display: flex;
    flex-direction: column;
    gap: 48px;
  }

  .pg-chapter-band {
    display: grid;
    grid-template-columns: minmax(260px, 36%) minmax(0, 1fr);
    gap: 36px;
    align-items: start;
    scroll-margin-top: 20px;
  }

  .pg-chapter-band + .pg-chapter-band {
    padding-top: 36px;
    border-top: 1px solid var(--border-subtle);
  }

  .pg-ch-left {
    position: sticky;
    top: 20px;
    align-self: start;
    min-width: 0;
  }

  .pg-ch-counter {
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
    letter-spacing: 0.03em;
    margin-bottom: 8px;
  }

  .pg-ch-title {
    margin: 0 0 10px;
    font-size: 17px;
    line-height: 1.3;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-strong);
  }

  .pg-ch-prose {
    margin: 0 0 16px;
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--text-secondary);
  }

  .pg-inline-slug-chip {
    display: inline-flex;
    align-items: center;
    padding: 1px 7px;
    margin-left: 2px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 500;
    line-height: 1.45;
    cursor: pointer;
    vertical-align: baseline;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .pg-inline-slug-chip:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  /* Compact grouped file-link card */
  .pg-file-list-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    overflow: hidden;
  }

  .pg-file-link-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 11px;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease;
  }

  .pg-file-link-row:last-child {
    border-bottom: none;
  }

  .pg-file-link-row:hover {
    background: var(--bg-surface-hover);
  }

  .pg-file-link-row.is-active {
    background: var(--bg-surface-active);
  }

  .pg-file-link-row.is-reviewed .pg-fl-name {
    color: var(--text-secondary);
  }

  .pg-fl-icon {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-fl-path {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 5px;
    overflow: hidden;
  }

  .pg-fl-name {
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pg-fl-dir {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pg-fl-right {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .pg-fl-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .pg-fl-hunk-badge {
    font-size: 10.5px;
    color: var(--text-muted);
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    border-radius: 5px;
    padding: 1px 5px;
    white-space: nowrap;
  }

  .pg-file-link-row.is-supporting {
    opacity: 0.78;
  }

  .pg-supporting-toggle {
    width: 100%;
    padding: 7px 11px;
    border: none;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-supporting-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .pg-hidden-chapters-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-surface);
    font-size: 12px;
    color: var(--text-muted);
  }

  /* Right Stacked Diff Cards */
  .pg-ch-right,
  .pg-diff-stream {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }

  .pg-diff-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    scroll-margin-top: 16px;
    transition: border-color 0.14s ease;
  }

  .pg-diff-card.is-focused {
    border-color: var(--border-medium);
  }

  .pg-diff-card.is-reviewed .pg-card-name {
    color: var(--text-secondary);
  }

  .pg-card-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 40px;
    padding: 6px 10px 6px 10px;
    border-radius: 11px;
    background: var(--bg-surface);
  }

  .pg-diff-card:not(.is-collapsed) .pg-card-hdr {
    border-radius: 11px 11px 0 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .pg-card-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 3px 4px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .pg-card-toggle:hover {
    background: var(--sidebar-row-hover);
  }

  .pg-card-chev {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-card-path {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 6px;
    overflow: hidden;
  }

  .pg-card-name {
    font-family: var(--font-mono);
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pg-card-dir {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pg-status-chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 17px;
    height: 17px;
    border-radius: 5px;
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 600;
    flex-shrink: 0;
    background: var(--sidebar-slot-bg);
    color: var(--text-secondary);
  }

  .pg-status-chip.is-added,
  .pg-status-chip.is-untracked {
    color: #3fb950;
  }

  .pg-status-chip.is-deleted {
    color: #f85149;
  }

  .pg-quiet-tag {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--sidebar-slot-bg);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-card-controls {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .pg-stat-pair {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 500;
    flex-shrink: 0;
  }

  .pg-stat-sm {
    font-size: 11px;
  }

  .stat-add {
    color: #3fb950;
  }

  .stat-del {
    color: #f85149;
  }

  /* Interactive Reviewed checkbox button */
  .pg-review-check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .pg-review-check:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
    border-color: var(--border-medium);
  }

  .pg-review-check.is-checked {
    color: var(--text-primary);
    background: var(--sidebar-slot-bg);
  }

  .pg-check-box {
    width: 14px;
    height: 14px;
    border-radius: 4px;
    border: 1.5px solid var(--border-medium);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #ffffff;
    background: transparent;
    flex-shrink: 0;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .pg-review-check.is-checked .pg-check-box {
    background: var(--accent-color);
    border-color: var(--accent-color);
  }

  .pg-card-menu-wrap {
    position: relative;
    flex-shrink: 0;
  }

  .pg-card-more {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-card-more:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .pg-card-menu {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    min-width: 162px;
    padding: 4px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 10px 26px rgba(0, 0, 0, 0.34);
    backdrop-filter: blur(16px);
    -webkit-backdrop-filter: blur(16px);
    z-index: 30;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pg-menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 9px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
  }

  .pg-menu-item:hover:not(:disabled) {
    background: var(--sidebar-row-hover);
  }

  .pg-menu-item:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Diff Body */
  .pg-card-body {
    background: var(--bg-chat);
    border-radius: 0 0 11px 11px;
    overflow: hidden;
  }

  .diff-scroll {
    overflow-x: auto;
    width: 100%;
  }

  .diff-table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.55;
  }

  .diff-table col.col-ln {
    width: 46px;
  }

  .diff-table col.col-code {
    width: auto;
  }

  .diff-table.is-split col.col-split-code {
    width: calc(50% - 46px);
  }

  .hunk-row td {
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-muted);
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
    padding: 4px 10px;
    font-size: 11px;
  }

  .hunk-row:first-child td {
    border-top: none;
  }

  .hunk-icon {
    text-align: center;
    vertical-align: middle;
    color: var(--text-muted);
  }

  .hunk-text {
    overflow: hidden;
  }

  .hunk-text-inner {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .hunk-range {
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .hunk-ctx {
    color: var(--text-secondary);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hunk-reason {
    display: inline-block;
    flex-shrink: 0;
    margin-left: auto;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-muted);
    font-family: var(--font-sans, inherit);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 1.5;
    white-space: nowrap;
  }

  .pg-hunk-skip-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 7px 14px;
    border-top: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.02);
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .diff-ln {
    width: 46px;
    padding: 0 8px 0 6px;
    text-align: right;
    vertical-align: top;
    color: var(--text-muted);
    user-select: none;
    font-size: 11px;
    opacity: 0.72;
  }

  .diff-code {
    padding: 0 12px 0 8px;
    vertical-align: top;
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--text-primary);
  }

  .diff-sigil {
    display: inline-block;
    width: 1.15em;
    user-select: none;
    opacity: 0.75;
  }

  .diff-row.is-add td,
  .diff-code.is-add {
    background: rgba(63, 185, 80, 0.12);
  }

  .diff-row.is-add .diff-ln,
  .diff-ln.is-add {
    background: rgba(63, 185, 80, 0.18);
    color: #56d364;
    opacity: 1;
  }

  .diff-row.is-del td,
  .diff-code.is-del {
    background: rgba(248, 81, 73, 0.12);
  }

  .diff-row.is-del .diff-ln,
  .diff-ln.is-del {
    background: rgba(248, 81, 73, 0.18);
    color: #ff7b72;
    opacity: 1;
  }

  .diff-code.is-split-left {
    border-right: 1px solid var(--border-subtle);
  }

  .diff-ln.is-empty,
  .diff-code.is-empty {
    background: rgba(255, 255, 255, 0.015);
  }

  .pg-diff-state {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 16px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .pg-diff-state.is-error {
    color: var(--danger);
  }

  .pg-diff-skeleton {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sk-line {
    display: block;
    height: 10px;
    border-radius: 5px;
    background: var(--sidebar-slot-bg);
  }

  .sk-line.w-65 {
    width: 65%;
  }

  .sk-line.w-85 {
    width: 85%;
  }

  .sk-line.w-45 {
    width: 45%;
  }

  .pg-truncated-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 14px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pg-truncated-actions {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .pg-inline-btn {
    height: 26px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
  }

  .pg-inline-btn:hover {
    background: var(--bg-surface-hover);
  }

  /* Empty / Error States */
  .pg-empty-wrap {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 360px;
  }

  .pg-empty-card {
    max-width: 420px;
    padding: 28px 24px;
    border-radius: 14px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
    color: var(--text-secondary);
  }

  .pg-empty-card h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .pg-empty-card p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
  }

  .pg-primary-btn {
    margin-top: 6px;
    height: 32px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--glass-pill-border);
    background: var(--glass-pill-bg);
    color: var(--text-strong);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .pg-primary-btn:hover {
    background: var(--glass-pill-hover);
  }

  .pg-filtered-empty {
    padding: 36px 20px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    text-align: center;
    color: var(--text-secondary);
    font-size: 13px;
  }

  .pg-filtered-empty p {
    margin: 0;
  }

  /* Narrow / Split Viewer Responsive Stacking */
  .pg-canvas.is-narrow {
    padding: 20px 18px 48px;
  }

  .pg-canvas.is-narrow .pg-chapter-band {
    grid-template-columns: minmax(0, 1fr);
    gap: 18px;
  }

  .pg-canvas.is-narrow .pg-ch-left {
    position: static;
  }

  @media (max-width: 960px) {
    .pg-canvas {
      padding: 20px 18px 48px;
    }

    .pg-chapter-band {
      grid-template-columns: minmax(0, 1fr);
      gap: 18px;
    }

    .pg-ch-left {
      position: static;
    }

    .pg-minimap {
      display: none;
    }
  }

  @media (max-width: 640px) {
    .pg-check-label {
      display: none;
    }
  }

  /* Light theme parity */
  :global(:root[data-theme='light']) .stat-add,
  :global(:root[data-theme='light']) .pg-status-chip.is-added,
  :global(:root[data-theme='light']) .pg-status-chip.is-untracked {
    color: #1a7f37;
  }

  :global(:root[data-theme='light']) .stat-del,
  :global(:root[data-theme='light']) .pg-status-chip.is-deleted {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .hunk-row td {
    background: rgba(0, 0, 0, 0.03);
  }

  :global(:root[data-theme='light']) .diff-row.is-add td,
  :global(:root[data-theme='light']) .diff-code.is-add {
    background: rgba(46, 160, 67, 0.11);
  }

  :global(:root[data-theme='light']) .diff-row.is-add .diff-ln,
  :global(:root[data-theme='light']) .diff-ln.is-add {
    background: rgba(46, 160, 67, 0.18);
    color: #1a7f37;
  }

  :global(:root[data-theme='light']) .diff-row.is-del td,
  :global(:root[data-theme='light']) .diff-code.is-del {
    background: rgba(207, 34, 46, 0.09);
  }

  :global(:root[data-theme='light']) .diff-row.is-del .diff-ln,
  :global(:root[data-theme='light']) .diff-ln.is-del {
    background: rgba(207, 34, 46, 0.16);
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .diff-ln.is-empty,
  :global(:root[data-theme='light']) .diff-code.is-empty {
    background: rgba(0, 0, 0, 0.02);
  }

  :global(:root[data-theme='light']) .pg-display-popover,
  :global(:root[data-theme='light']) .pg-card-menu {
    box-shadow: 0 12px 28px rgba(0, 0, 0, 0.12);
  }

  :global(:root[data-theme='light']) .pg-tab-btn.active {
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08);
  }

  /* Send Feedback Monochrome CTA */
  .pg-send-feedback-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .pg-send-feedback-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .pg-send-feedback-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  /* File-list comment count pill */
  .pg-fl-comment-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 5px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-secondary);
    font-size: 10px;
    font-weight: 600;
  }

  /* Diff Card Header Comment Button */
  .pg-card-comment-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 7px;
    border-radius: 7px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .pg-card-comment-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .pg-card-comment-btn.has-comments {
    border-color: var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  .pg-card-cm-cnt {
    font-size: 10.5px;
    line-height: 1;
  }

  /* Line-number gutter '+' trigger */
  .diff-ln.has-add-btn {
    position: relative;
  }

  .diff-add-comment-btn {
    position: absolute;
    top: 2px;
    right: 4px;
    width: 17px;
    height: 17px;
    padding: 0;
    border: none;
    border-radius: 4px;
    background: var(--text-strong);
    color: var(--bg-chat);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.1s ease, transform 0.1s ease;
  }

  .diff-row:hover .diff-add-comment-btn,
  .diff-split-row:hover .diff-add-comment-btn,
  .diff-ln.has-add-btn:focus-within .diff-add-comment-btn {
    opacity: 1;
    pointer-events: auto;
  }

  .diff-row:hover .diff-ln.has-add-btn .ln-num,
  .diff-ln.has-add-btn:focus-within .ln-num {
    opacity: 0;
  }

  /* Inline Comment Cards & Composer */
  .pg-file-comments-wrap {
    padding: 10px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
  }

  .diff-comment-row td {
    padding: 8px 12px;
    background: var(--bg-surface);
    border-top: 1px solid var(--border-subtle);
    border-bottom: 1px solid var(--border-subtle);
  }

  .pg-comment-stack {
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-family: var(--font-sans, inherit);
  }

  .pg-comment-card {
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .pg-comment-card.is-resolved {
    opacity: 0.72;
  }

  .pg-comment-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .pg-comment-who {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
  }

  .pg-comment-author {
    font-weight: 600;
    color: var(--text-strong);
  }

  .pg-comment-loc {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
  }

  .pg-comment-tag {
    padding: 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 500;
  }

  .pg-comment-actions,
  .pg-crb-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .pg-cm-btn,
  .pg-cm-link {
    padding: 2px 4px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .pg-cm-btn:hover,
  .pg-cm-link:hover {
    color: var(--text-strong);
  }

  .pg-cm-btn.is-del:hover {
    color: var(--danger);
  }

  .pg-comment-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .pg-comment-resolved-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    font-size: 12px;
    color: var(--text-muted);
  }

  .pg-crb-text {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .pg-composer-box {
    padding: 10px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .pg-composer-box.is-inline-edit {
    padding: 6px 0 0;
    border: none;
    background: transparent;
  }

  .pg-composer-input {
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.45;
    resize: vertical;
    outline: none;
  }

  .pg-composer-input:focus {
    border-color: var(--border-medium);
  }

  .pg-composer-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .pg-composer-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .pg-composer-btns {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }

  .pg-cm-cancel {
    height: 28px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .pg-cm-cancel:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .pg-cm-submit {
    height: 28px;
    padding: 0 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .pg-cm-ask {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease, opacity 0.14s ease;
  }

  .pg-cm-ask:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .pg-cm-ask:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .pg-qa-answer {
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .pg-qa-status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .pg-qa-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    color: var(--danger);
  }

  .pg-qa-md {
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .pg-qa-md :global(p) {
    margin: 0 0 6px;
  }

  .pg-qa-md :global(p:last-child) {
    margin-bottom: 0;
  }

  .pg-qa-md :global(ul),
  .pg-qa-md :global(ol) {
    margin: 4px 0 6px 18px;
    padding: 0;
  }

  .pg-qa-md :global(code) {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .pg-qa-followups {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .pg-qa-followup-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pg-qa-followup-q {
    margin: 0;
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-primary);
  }

  .pg-cm-submit:hover:not(:disabled) {
    opacity: 0.88;
  }

  .pg-cm-submit:disabled {
    opacity: 0.45;
    cursor: default;
  }

  /* Syntax Highlighting Tokens (Dark theme default) */
  .diff-code :global(.hljs-comment),
  .diff-code :global(.hljs-quote) {
    color: #8b949e;
    font-style: italic;
  }

  .diff-code :global(.hljs-keyword),
  .diff-code :global(.hljs-selector-tag),
  .diff-code :global(.hljs-meta .hljs-keyword) {
    color: #ff7b72;
  }

  .diff-code :global(.hljs-string),
  .diff-code :global(.hljs-regexp),
  .diff-code :global(.hljs-addition),
  .diff-code :global(.hljs-meta .hljs-string) {
    color: #a5d6ff;
  }

  .diff-code :global(.hljs-number),
  .diff-code :global(.hljs-literal),
  .diff-code :global(.hljs-symbol),
  .diff-code :global(.hljs-bullet) {
    color: #79c0ff;
  }

  .diff-code :global(.hljs-title),
  .diff-code :global(.hljs-title.function_),
  .diff-code :global(.hljs-section) {
    color: #d2a8ff;
  }

  .diff-code :global(.hljs-type),
  .diff-code :global(.hljs-title.class_),
  .diff-code :global(.hljs-built_in) {
    color: #ffa657;
  }

  .diff-code :global(.hljs-attr),
  .diff-code :global(.hljs-attribute),
  .diff-code :global(.hljs-property),
  .diff-code :global(.hljs-variable),
  .diff-code :global(.hljs-template-variable) {
    color: #79c0ff;
  }

  .diff-code :global(.hljs-name),
  .diff-code :global(.hljs-tag) {
    color: #7ee787;
  }

  .diff-code :global(.hljs-meta) {
    color: #d2a8ff;
  }

  /* Light theme syntax colors */
  :global(:root[data-theme='light']) .diff-code :global(.hljs-comment),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-quote) {
    color: #6e7781;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-keyword),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-selector-tag),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-meta .hljs-keyword) {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-string),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-regexp),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-addition),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-meta .hljs-string) {
    color: #0a3069;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-number),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-literal),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-symbol),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-bullet) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-title),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-title.function_),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-section) {
    color: #8250df;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-type),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-title.class_),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-built_in) {
    color: #953800;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-attr),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-attribute),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-property),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-variable),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-template-variable) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-name),
  :global(:root[data-theme='light']) .diff-code :global(.hljs-tag) {
    color: #116329;
  }

  :global(:root[data-theme='light']) .diff-code :global(.hljs-meta) {
    color: #8250df;
  }

  /* Atomic Commit Scoping Strip & Sections */
  .pg-commit-strip {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-composer);
  }

  .pg-commit-modes,
  .pg-commit-chips {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .pg-commit-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 280px;
    padding: 3px 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .pg-commit-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-primary);
  }

  .pg-commit-pill.is-supporting {
    opacity: 0.72;
  }

  .pg-commit-pill.is-active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    opacity: 1;
    font-weight: 600;
  }

  .pg-commit-sha {
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .pg-commit-pill.is-active .pg-commit-sha {
    color: var(--accent-color);
  }

  .pg-commit-subj {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pg-commit-sections {
    display: flex;
    flex-direction: column;
  }

  .pg-commit-section + .pg-commit-section {
    border-top: 1px solid var(--border-subtle);
  }

  .pg-commit-section-hdr {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .pg-commit-section-subj {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pg-commit-cat {
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .pg-commit-cat.is-key {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  /* Quiet Living Guide Doc Strip */
  .pg-doc-strip {
    margin-top: 12px;
    padding: 7px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pg-doc-strip-left {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .pg-doc-path-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 6px;
    margin-left: -6px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 11.5px;
    cursor: pointer;
    max-width: 100%;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-doc-path-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .pg-doc-path-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pg-doc-strip-count {
    color: var(--text-secondary);
  }

  .pg-doc-strip-new {
    color: var(--text-strong);
    font-weight: 600;
  }

  .pg-doc-strip-done {
    color: var(--text-muted);
  }

  .pg-doc-view-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 550;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-doc-view-link:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  /* Incremental Updates Card */
  .pg-updates-card {
    margin-bottom: 28px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .pg-updates-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 11px 16px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .pg-updates-head-left {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .pg-updates-title {
    margin: 0;
    font-size: 13px;
    font-weight: 620;
    color: var(--text-strong);
  }

  .pg-updates-sub {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pg-updates-new-badge {
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 550;
  }

  .pg-updates-list {
    display: flex;
    flex-direction: column;
  }

  .pg-update-collapsed-row + .pg-update-collapsed-row,
  .pg-update-collapsed-row + .pg-update-entry,
  .pg-update-entry + .pg-update-collapsed-row,
  .pg-update-entry + .pg-update-entry {
    border-top: 1px solid var(--border-subtle);
  }

  .pg-update-collapsed-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 9px 16px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .pg-update-collapsed-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .pg-upd-bullet {
    color: var(--text-muted);
  }

  .pg-upd-collapsed-title {
    font-weight: 550;
    color: var(--text-secondary);
  }

  .pg-upd-collapsed-status {
    color: var(--text-muted);
  }

  .pg-upd-collapsed-meta {
    color: var(--text-muted);
  }

  .pg-upd-expand-hint {
    margin-left: auto;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .pg-update-entry {
    display: flex;
    flex-direction: column;
  }

  .pg-update-entry-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 16px;
    flex-wrap: wrap;
  }

  .pg-update-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 2px 4px;
    margin-left: -4px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    flex-wrap: wrap;
    text-align: left;
    transition: background 0.12s ease;
  }

  .pg-update-toggle-btn:hover {
    background: var(--bg-surface-hover);
  }

  .pg-upd-chev {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
  }

  .pg-upd-title {
    font-weight: 600;
    color: var(--text-strong);
  }

  .pg-upd-time,
  .pg-upd-counts {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .pg-upd-review-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 550;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease, opacity 0.12s ease;
  }

  .pg-upd-review-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .pg-upd-review-btn.is-reviewed {
    border-color: var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
  }

  .pg-upd-review-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .pg-update-entry-body {
    padding: 0 16px 14px 34px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .pg-upd-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  .pg-upd-files {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    overflow: hidden;
  }

  .pg-upd-file-item + .pg-upd-file-item {
    border-top: 1px solid var(--border-subtle);
  }

  .pg-upd-file-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease;
  }

  .pg-upd-file-row:hover {
    background: var(--bg-surface-hover);
  }

  .pg-upd-file-row.is-reviewed .pg-upd-file-name {
    color: var(--text-secondary);
  }

  .pg-upd-file-left {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .pg-upd-file-name {
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .pg-upd-file-dir {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pg-upd-file-right {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .pg-upd-commits {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pg-upd-commit-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .pg-upd-commit-sha {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .pg-upd-commit-subj {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
    min-width: 0;
  }

  /* Living Guide Markdown Doc Tab */
  .pg-doc-card {
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .pg-doc-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px 18px;
    border-bottom: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .pg-doc-card-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .pg-doc-card-ico {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .pg-doc-card-path {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pg-doc-card-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .pg-pill-btn-sm {
    height: 27px;
    padding: 0 10px;
    font-size: 11.5px;
  }

  .pg-doc-body {
    padding: 24px 28px 32px;
    color: var(--text-primary);
    font-size: 14px;
    line-height: 1.65;
    max-width: 860px;
  }

  .pg-doc-body :global(h1) {
    margin: 0 0 12px;
    font-size: 20px;
    font-weight: 650;
    line-height: 1.3;
    letter-spacing: -0.015em;
    color: var(--text-strong);
  }

  .pg-doc-body :global(h2) {
    margin: 22px 0 8px;
    font-size: 16px;
    font-weight: 620;
    line-height: 1.35;
    color: var(--text-strong);
  }

  .pg-doc-body :global(h3) {
    margin: 16px 0 6px;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .pg-doc-body :global(h4) {
    margin: 14px 0 4px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .pg-doc-body :global(p) {
    margin: 0 0 10px;
    color: var(--text-primary);
  }

  .pg-doc-body :global(blockquote) {
    margin: 0 0 14px;
    padding: 8px 12px;
    border-left: 2px solid var(--border-medium);
    background: var(--bg-chat);
    border-radius: 0 8px 8px 0;
    color: var(--text-secondary);
    font-size: 12.5px;
  }

  .pg-doc-body :global(blockquote p) {
    margin: 0;
    color: var(--text-secondary);
  }

  .pg-doc-body :global(hr) {
    margin: 22px 0;
    border: none;
    border-top: 1px solid var(--border-subtle);
  }

  .pg-doc-body :global(ul),
  .pg-doc-body :global(ol) {
    margin: 0 0 12px 20px;
    padding: 0;
  }

  .pg-doc-body :global(li) {
    margin: 4px 0;
    color: var(--text-primary);
  }

  .pg-doc-body :global(code) {
    font-family: var(--font-mono);
    font-size: 12px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .pg-doc-body :global(pre) {
    margin: 10px 0 14px;
    padding: 12px 14px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    overflow-x: auto;
  }

  .pg-doc-body :global(pre code) {
    padding: 0;
    border: none;
    background: transparent;
  }

  .pg-doc-body :global(em) {
    color: var(--text-secondary);
  }
</style>
