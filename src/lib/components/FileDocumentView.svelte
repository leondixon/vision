<script lang="ts">
  import { tick } from 'svelte';
  import {
    Copy,
    RefreshCw,
    ListTree,
    AlertCircle,
    AlertTriangle,
    Info,
    Eye,
    Code2,
    X,
    ArrowUpRight,
    FileCode2,
    Loader2,
    Search
  } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import { detectLanguageFromPath, highlightDiffLine } from '../highlight';
  import { renderMarkdown, handleMarkdownClickEvent } from '../markdown';
  import type {
    LspDefinitionLocation,
    LspDiagnosticItem,
    LspStatusResponse,
    LspSymbolItem,
    WorkspaceFileContentResponse
  } from '../types';

  interface Props {
    filePath: string;
    fileRoot?: string | null;
    lineStart?: number | null;
    lineEnd?: number | null;
    jumpSeq?: number;
    scopeType?: 'thread' | 'bot';
    scopeId?: string | null;
  }

  let {
    filePath,
    fileRoot = null,
    lineStart = null,
    lineEnd = null,
    jumpSeq = 0,
    scopeType = 'bot',
    scopeId = null
  }: Props = $props();

  interface FlatSymbol {
    item: LspSymbolItem;
    depth: number;
    key: string;
  }

  interface InspectorState {
    line: number;
    character: number;
    token: string;
    loading: boolean;
    hoverContents: string | null;
    locations: LspDefinitionLocation[];
    serverName: string | null;
    emptyNotice: string | null;
  }

  let fileData = $state<WorkspaceFileContentResponse | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let refreshing = $state(false);

  let lspStatus = $state<LspStatusResponse | null>(null);
  let symbols = $state<LspSymbolItem[]>([]);
  let symbolsSource = $state<'lsp' | 'fallback' | null>(null);
  let diagnostics = $state<LspDiagnosticItem[]>([]);

  let outlineOpen = $state(false);
  let outlineFilter = $state('');
  let diagnosticsOpen = $state(false);
  let mdViewMode = $state<'rendered' | 'source'>('source');

  // Local highlighted line range (initialized from props, updated when clicking line/symbol/diagnostic)
  let activeLineStart = $state<number | null>(null);
  let activeLineEnd = $state<number | null>(null);

  // Floating LSP Hover & Go-to-Definition inspector
  let inspector = $state<InspectorState | null>(null);
  let hoverReqSeq = 0;

  let codeScrollEl: HTMLDivElement | undefined = $state();
  let docScrollEl: HTMLDivElement | undefined = $state();

  const isMarkdownFile = $derived(/\.(md|markdown|mdx)$/i.test(filePath));

  const hljsLang = $derived.by(() => {
    const raw = (fileData?.language || '').toLowerCase().trim();
    const map: Record<string, string> = {
      rust: 'rust',
      rs: 'rust',
      typescript: 'typescript',
      ts: 'typescript',
      tsx: 'typescript',
      javascript: 'javascript',
      js: 'javascript',
      jsx: 'javascript',
      svelte: 'svelte',
      html: 'xml',
      xml: 'xml',
      svg: 'xml',
      css: 'css',
      scss: 'scss',
      json: 'json',
      python: 'python',
      py: 'python',
      go: 'go',
      swift: 'swift',
      kotlin: 'kotlin',
      java: 'java',
      ruby: 'ruby',
      sql: 'sql',
      bash: 'bash',
      shell: 'bash',
      sh: 'bash',
      yaml: 'yaml',
      yml: 'yaml',
      toml: 'ini',
      ini: 'ini',
      markdown: 'markdown',
      md: 'markdown',
      c: 'c',
      cpp: 'cpp',
      csharp: 'csharp',
      php: 'php',
      dockerfile: 'dockerfile',
      graphql: 'graphql'
    };
    if (raw && map[raw]) return map[raw];
    return detectLanguageFromPath(fileData?.path || filePath);
  });

  const codeLines = $derived.by(() => {
    if (!fileData) return [];
    return fileData.content.split('\n');
  });

  const renderedMarkdownHtml = $derived.by(() => {
    if (!isMarkdownFile || mdViewMode !== 'rendered' || !fileData?.content) return '';
    return renderMarkdown(fileData.content);
  });

  const displayPath = $derived.by(() => {
    if (fileData?.rel_path) return fileData.rel_path;
    return filePath.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
  });

  const errorCount = $derived(diagnostics.filter((d) => d.severity === 'error').length);
  const warningCount = $derived(diagnostics.filter((d) => d.severity === 'warning').length);

  const diagnosticsByLine = $derived.by(() => {
    const map = new Map<number, LspDiagnosticItem[]>();
    for (const d of diagnostics) {
      const list = map.get(d.line) ?? [];
      list.push(d);
      map.set(d.line, list);
    }
    return map;
  });

  const flatSymbols = $derived.by(() => {
    const out: FlatSymbol[] = [];
    const walk = (items: LspSymbolItem[], depth: number, prefix: string) => {
      items.forEach((item, idx) => {
        const key = `${prefix}${idx}:${item.name}:${item.line}`;
        out.push({ item, depth, key });
        if (item.children?.length) {
          walk(item.children, depth + 1, `${key}/`);
        }
      });
    };
    walk(symbols, 0, '');
    return out;
  });

  const filteredSymbols = $derived.by(() => {
    const q = outlineFilter.trim().toLowerCase();
    if (!q) return flatSymbols;
    return flatSymbols.filter(
      (s) =>
        s.item.name.toLowerCase().includes(q) ||
        s.item.kind.toLowerCase().includes(q) ||
        (s.item.detail ?? '').toLowerCase().includes(q)
    );
  });

  let loadSeq = 0;

  async function loadFileAndLsp(targetPath: string, targetRoot: string | null, isRefresh = false) {
    const seq = ++loadSeq;
    if (isRefresh) {
      refreshing = true;
    } else {
      loading = true;
      error = null;
      lspStatus = null;
      symbols = [];
      symbolsSource = null;
      diagnostics = [];
      inspector = null;
      outlineFilter = '';
    }

    try {
      const resp = await api.readWorkspaceFile({
        path: targetPath,
        scope_type: scopeType,
        scope_id: scopeId,
        root: targetRoot
      });
      if (seq !== loadSeq) return;
      fileData = resp;
      error = null;

      // Scroll to target line once DOM renders
      if (activeLineStart !== null && mdViewMode === 'source') {
        await tick();
        scrollToLine(activeLineStart, false);
      }

      // Query LSP metadata in parallel; gracefully degrade if unavailable
      const resolvedPath = resp.path || targetPath;
      const resolvedRoot = resp.root || targetRoot || null;

      void Promise.allSettled([
        api.getLspStatus({
          path: resolvedPath,
          root: resolvedRoot,
          scope_type: scopeType,
          scope_id: scopeId
        }),
        api.getLspSymbols({
          path: resolvedPath,
          root: resolvedRoot,
          scope_type: scopeType,
          scope_id: scopeId
        }),
        api.getLspDiagnostics({
          path: resolvedPath,
          root: resolvedRoot,
          scope_type: scopeType,
          scope_id: scopeId
        })
      ]).then(([statusRes, symbolsRes, diagsRes]) => {
        if (seq !== loadSeq) return;
        if (statusRes.status === 'fulfilled') {
          lspStatus = statusRes.value;
        }
        if (symbolsRes.status === 'fulfilled') {
          symbols = symbolsRes.value.symbols ?? [];
          symbolsSource = symbolsRes.value.source;
        }
        if (diagsRes.status === 'fulfilled') {
          diagnostics = diagsRes.value.diagnostics ?? [];
        }
      });
    } catch (e: any) {
      if (seq !== loadSeq) return;
      error = e?.message || 'Unable to load file';
      if (!isRefresh) {
        fileData = null;
      }
    } finally {
      if (seq === loadSeq) {
        loading = false;
        refreshing = false;
      }
    }
  }

  let lastLoadedKey = '';
  $effect(() => {
    const key = `${filePath}\0${fileRoot ?? ''}`;
    if (key !== lastLoadedKey) {
      lastLoadedKey = key;
      activeLineStart = lineStart ?? null;
      activeLineEnd = lineEnd ?? null;
      mdViewMode = isMarkdownFile && lineStart == null ? 'rendered' : 'source';
      void loadFileAndLsp(filePath, fileRoot ?? null, false);
    }
  });

  // React to re-clicking a file:// link with a new line range on an already-open file
  let lastJumpSeq = -1;
  $effect(() => {
    const seq = jumpSeq ?? 0;
    const start = lineStart ?? null;
    const end = lineEnd ?? null;
    if (seq !== lastJumpSeq) {
      lastJumpSeq = seq;
      activeLineStart = start;
      activeLineEnd = end;
      if (start !== null) {
        if (isMarkdownFile) {
          mdViewMode = 'source';
        }
        void tick().then(() => scrollToLine(start, true));
      }
    }
  });

  function isLineHighlighted(lineNum: number): boolean {
    if (activeLineStart === null) return false;
    const end = activeLineEnd ?? activeLineStart;
    return lineNum >= activeLineStart && lineNum <= end;
  }

  function scrollToLine(lineNum: number, smooth = true) {
    if (!codeScrollEl) return;
    const row = codeScrollEl.querySelector<HTMLElement>(`[data-line="${lineNum}"]`);
    if (row) {
      row.scrollIntoView({ behavior: smooth ? 'smooth' : 'auto', block: 'center' });
    }
  }

  function jumpToLine(start: number, end?: number | null) {
    activeLineStart = start;
    activeLineEnd = end && end >= start ? end : null;
    if (isMarkdownFile && mdViewMode !== 'source') {
      mdViewMode = 'source';
      void tick().then(() => scrollToLine(start, true));
    } else {
      scrollToLine(start, true);
    }
  }

  function handleLineNumberClick(lineNum: number, e: MouseEvent) {
    if (e.shiftKey && activeLineStart !== null) {
      const a = Math.min(activeLineStart, lineNum);
      const b = Math.max(activeLineStart, lineNum);
      activeLineStart = a;
      activeLineEnd = a === b ? null : b;
    } else {
      activeLineStart = lineNum;
      activeLineEnd = null;
    }
  }

  function copyFilePath() {
    const full = fileData?.path || filePath;
    const ref =
      activeLineStart !== null && activeLineEnd !== null
        ? `${full}:${activeLineStart}-${activeLineEnd}`
        : activeLineStart !== null
          ? `${full}:${activeLineStart}`
          : full;
    store.copyText(ref, 'Path copied');
  }

  function getCharOffsetFromClick(el: HTMLElement, clientX: number, clientY: number): number | null {
    const doc = document as Document & {
      caretRangeFromPoint?: (x: number, y: number) => Range | null;
      caretPositionFromPoint?: (
        x: number,
        y: number
      ) => { offsetNode: Node; offset: number } | null;
    };

    let targetNode: Node | null = null;
    let targetOffset = 0;

    if (typeof doc.caretRangeFromPoint === 'function') {
      const range = doc.caretRangeFromPoint(clientX, clientY);
      if (range && el.contains(range.startContainer)) {
        targetNode = range.startContainer;
        targetOffset = range.startOffset;
      }
    } else if (typeof doc.caretPositionFromPoint === 'function') {
      const pos = doc.caretPositionFromPoint(clientX, clientY);
      if (pos && el.contains(pos.offsetNode)) {
        targetNode = pos.offsetNode;
        targetOffset = pos.offset;
      }
    }

    if (!targetNode) return null;

    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let offset = 0;
    let node = walker.nextNode();
    while (node) {
      if (node === targetNode) {
        return offset + targetOffset;
      }
      offset += node.textContent?.length ?? 0;
      node = walker.nextNode();
    }
    return null;
  }

  function extractTokenAt(lineText: string, col: number): { token: string; charIndex: number } {
    if (!lineText) return { token: '', charIndex: 0 };
    const clamped = Math.max(0, Math.min(col, Math.max(0, lineText.length - 1)));
    const isIdent = (ch: string) => /[A-Za-z0-9_$]/.test(ch);

    let idx = clamped;
    if (!isIdent(lineText[idx]) && idx > 0 && isIdent(lineText[idx - 1])) {
      idx -= 1;
    }
    if (!isIdent(lineText[idx])) {
      return { token: '', charIndex: clamped };
    }

    let start = idx;
    while (start > 0 && isIdent(lineText[start - 1])) start -= 1;
    let end = idx;
    while (end < lineText.length && isIdent(lineText[end])) end += 1;

    return { token: lineText.slice(start, end), charIndex: idx };
  }

  async function handleCodeLineClick(lineNum: number, lineText: string, e: MouseEvent) {
    // Allow normal text selection without interrupting with a popover
    const sel = window.getSelection();
    if (sel && !sel.isCollapsed && sel.toString().trim().length > 0) {
      return;
    }

    const codeEl = e.currentTarget as HTMLElement | null;
    if (!codeEl) return;

    const directJump = Boolean(e.metaKey || e.ctrlKey);
    const explicitTrigger = Boolean(directJump || e.altKey);

    const rawOffset = getCharOffsetFromClick(codeEl, e.clientX, e.clientY);
    const col = rawOffset ?? 0;
    const { token, charIndex } = extractTokenAt(lineText, col);

    if (!token && !explicitTrigger) {
      inspector = null;
      return;
    }

    const reqId = ++hoverReqSeq;
    const resolvedPath = fileData?.path || filePath;
    const resolvedRoot = fileData?.root || fileRoot || null;

    inspector = {
      line: lineNum,
      character: charIndex,
      token: token || `L${lineNum}`,
      loading: true,
      hoverContents: null,
      locations: [],
      serverName: lspStatus?.server_name ?? null,
      emptyNotice: null
    };

    const [hoverRes, defRes] = await Promise.allSettled([
      api.getLspHover({
        path: resolvedPath,
        line: lineNum,
        character: charIndex,
        root: resolvedRoot,
        scope_type: scopeType,
        scope_id: scopeId
      }),
      api.getLspDefinition({
        path: resolvedPath,
        line: lineNum,
        character: charIndex,
        root: resolvedRoot,
        scope_type: scopeType,
        scope_id: scopeId
      })
    ]);

    if (reqId !== hoverReqSeq) return;

    const hoverContents =
      hoverRes.status === 'fulfilled' && hoverRes.value.contents?.trim()
        ? hoverRes.value.contents.trim()
        : null;
    const locations =
      defRes.status === 'fulfilled' && Array.isArray(defRes.value.locations)
        ? defRes.value.locations
        : [];
    const serverName =
      (hoverRes.status === 'fulfilled' ? hoverRes.value.server_name : null) ??
      (defRes.status === 'fulfilled' ? defRes.value.server_name : null) ??
      lspStatus?.server_name ??
      null;

    // Cmd/Ctrl+Click jumps directly if there's an unambiguous single definition
    if (directJump && locations.length === 1) {
      const loc = locations[0];
      inspector = null;
      store.openFileInViewer(loc.path, {
        lineStart: loc.line,
        lineEnd: loc.end_line > loc.line ? loc.end_line : undefined,
        root: resolvedRoot
      });
      return;
    }

    if (!hoverContents && locations.length === 0) {
      if (explicitTrigger) {
        inspector = {
          line: lineNum,
          character: charIndex,
          token: token || `L${lineNum}`,
          loading: false,
          hoverContents: null,
          locations: [],
          serverName,
          emptyNotice: lspStatus?.available
            ? 'No hover documentation or definition found at this position.'
            : 'No live language server active for this file.'
        };
      } else {
        inspector = null;
      }
      return;
    }

    inspector = {
      line: lineNum,
      character: charIndex,
      token: token || `L${lineNum}`,
      loading: false,
      hoverContents,
      locations,
      serverName,
      emptyNotice: null
    };
  }

  function openDefinitionLocation(loc: LspDefinitionLocation) {
    inspector = null;
    store.openFileInViewer(loc.path, {
      lineStart: loc.line,
      lineEnd: loc.end_line > loc.line ? loc.end_line : undefined,
      root: fileData?.root ?? fileRoot ?? null
    });
  }

  function formatLocationLabel(loc: LspDefinitionLocation): string {
    const base = loc.path.split(/[\\/]/).filter(Boolean).pop() || loc.path;
    return `${base}:${loc.line}`;
  }

  function symbolKindShort(kind: string): string {
    const k = kind.toLowerCase();
    if (k.includes('function') || k === 'fn') return 'fn';
    if (k.includes('method')) return 'mth';
    if (k.includes('struct')) return 'str';
    if (k.includes('class')) return 'cls';
    if (k.includes('interface') || k.includes('trait')) return 'int';
    if (k.includes('enum')) return 'enm';
    if (k.includes('const')) return 'cst';
    if (k.includes('type')) return 'typ';
    if (k.includes('module') || k.includes('namespace')) return 'mod';
    if (k.includes('heading') || k.includes('section')) return 'h';
    if (k.includes('variable') || k.includes('field') || k.includes('property')) return 'var';
    return k.slice(0, 3) || 'sym';
  }

  function handleRenderedMdClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onAnchor: (id) => {
        if (!docScrollEl) return;
        const el = docScrollEl.querySelector<HTMLElement>(`#${CSS.escape(id)}`);
        el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
      },
      onOpenFile: (path, start, end) => {
        store.openFileInViewer(path, {
          lineStart: start,
          lineEnd: end,
          root: fileData?.root ?? fileRoot ?? null
        });
      },
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && inspector) {
      e.stopPropagation();
      inspector = null;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="file-doc-view" role="region" aria-label={`File viewer: ${displayPath}`}>
  <!-- Top Toolbar -->
  <div class="fd-toolbar">
    <div class="fd-path-group">
      <FileCode2 size={13} class="fd-path-ico" aria-hidden="true" />
      <span class="fd-path" title={fileData?.path || filePath}>{displayPath}</span>
      {#if activeLineStart !== null}
        <span class="fd-line-badge" title="Highlighted line target">
          L{activeLineStart}{#if activeLineEnd && activeLineEnd !== activeLineStart}–{activeLineEnd}{/if}
        </span>
      {/if}
    </div>

    <div class="fd-actions">
      <!-- Live LSP Status Badge -->
      <span
        class="fd-lsp-badge"
        class:live={Boolean(lspStatus?.available && lspStatus.server_name)}
        title={lspStatus?.detail ||
          (lspStatus?.available
            ? `Language server: ${lspStatus.server_name}`
            : 'Static outline fallback')}
      >
        <span class="fd-lsp-dot" aria-hidden="true"></span>
        <span>
          {lspStatus?.available && lspStatus.server_name ? lspStatus.server_name : 'Outline'}
        </span>
      </span>

      <!-- Markdown Rendered / Source Toggle -->
      {#if isMarkdownFile}
        <div class="fd-seg" role="tablist" aria-label="Markdown view mode">
          <button
            type="button"
            role="tab"
            aria-selected={mdViewMode === 'rendered'}
            class="fd-seg-btn"
            class:active={mdViewMode === 'rendered'}
            onclick={() => (mdViewMode = 'rendered')}
          >
            <Eye size={11.5} aria-hidden="true" />
            <span>Rendered</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mdViewMode === 'source'}
            class="fd-seg-btn"
            class:active={mdViewMode === 'source'}
            onclick={() => (mdViewMode = 'source')}
          >
            <Code2 size={11.5} aria-hidden="true" />
            <span>Source</span>
          </button>
        </div>
      {/if}

      <!-- Diagnostics Pill -->
      <button
        type="button"
        class="fd-pill-btn"
        class:active={diagnosticsOpen}
        class:has-errors={errorCount > 0}
        class:has-warnings={errorCount === 0 && warningCount > 0}
        aria-expanded={diagnosticsOpen}
        aria-label={`Diagnostics: ${errorCount} errors, ${warningCount} warnings`}
        onclick={() => {
          diagnosticsOpen = !diagnosticsOpen;
          if (diagnosticsOpen) outlineOpen = false;
        }}
        title="Toggle diagnostics"
      >
        {#if errorCount > 0}
          <AlertCircle size={12} aria-hidden="true" />
        {:else}
          <AlertTriangle size={12} aria-hidden="true" />
        {/if}
        <span>
          {#if diagnostics.length === 0}
            0
          {:else if errorCount > 0 && warningCount > 0}
            {errorCount}E · {warningCount}W
          {:else if errorCount > 0}
            {errorCount}
          {:else if warningCount > 0}
            {warningCount}
          {:else}
            {diagnostics.length}
          {/if}
        </span>
      </button>

      <!-- Outline / Symbols Pill -->
      <button
        type="button"
        class="fd-pill-btn"
        class:active={outlineOpen}
        aria-expanded={outlineOpen}
        aria-label={`Outline symbols (${flatSymbols.length})`}
        onclick={() => {
          outlineOpen = !outlineOpen;
          if (outlineOpen) diagnosticsOpen = false;
        }}
        title="Toggle document outline"
      >
        <ListTree size={12} aria-hidden="true" />
        <span>Outline{#if flatSymbols.length > 0} ({flatSymbols.length}){/if}</span>
      </button>

      <button
        type="button"
        class="fd-icon-btn"
        onclick={copyFilePath}
        title="Copy file path"
        aria-label="Copy file path"
      >
        <Copy size={13} aria-hidden="true" />
      </button>

      <button
        type="button"
        class="fd-icon-btn"
        onclick={() => void loadFileAndLsp(filePath, fileRoot ?? null, true)}
        disabled={refreshing}
        title="Reload file"
        aria-label="Reload file"
      >
        <RefreshCw size={13} class={refreshing ? 'spin' : ''} aria-hidden="true" />
      </button>
    </div>
  </div>

  <!-- Truncated Banner -->
  {#if fileData?.truncated}
    <div class="fd-notice" role="status">
      <Info size={13} aria-hidden="true" />
      <span>Showing partial file preview ({fileData.line_count} lines loaded).</span>
    </div>
  {/if}

  <!-- Collapsible Diagnostics Drawer -->
  {#if diagnosticsOpen}
    <div class="fd-drawer" role="region" aria-label="Diagnostics">
      <div class="fd-drawer-head">
        <span class="fd-drawer-title">
          Diagnostics ({diagnostics.length})
        </span>
        <button
          type="button"
          class="fd-drawer-close"
          onclick={() => (diagnosticsOpen = false)}
          aria-label="Close diagnostics"
        >
          <X size={13} aria-hidden="true" />
        </button>
      </div>
      {#if diagnostics.length === 0}
        <p class="fd-drawer-empty">No diagnostics reported for this file.</p>
      {:else}
        <div class="fd-drawer-list" role="list">
          {#each diagnostics as diag, idx (`${diag.line}:${diag.character}:${idx}`)}
            <button
              type="button"
              class="fd-diag-row"
              class:sev-error={diag.severity === 'error'}
              class:sev-warning={diag.severity === 'warning'}
              onclick={() => jumpToLine(diag.line, diag.end_line)}
            >
              <span class="fd-diag-sev" aria-hidden="true">
                {#if diag.severity === 'error'}
                  <AlertCircle size={12.5} />
                {:else if diag.severity === 'warning'}
                  <AlertTriangle size={12.5} />
                {:else}
                  <Info size={12.5} />
                {/if}
              </span>
              <span class="fd-diag-body">
                <span class="fd-diag-msg">{diag.message}</span>
                <span class="fd-diag-meta">
                  L{diag.line}:{diag.character + 1}
                  {#if diag.source}· {diag.source}{/if}
                </span>
              </span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <!-- Collapsible Outline Drawer -->
  {#if outlineOpen}
    <div class="fd-drawer" role="region" aria-label="Document outline">
      <div class="fd-drawer-head">
        <span class="fd-drawer-title">
          Outline ({flatSymbols.length}){#if symbolsSource === 'lsp'} · LSP{/if}
        </span>
        <button
          type="button"
          class="fd-drawer-close"
          onclick={() => (outlineOpen = false)}
          aria-label="Close outline"
        >
          <X size={13} aria-hidden="true" />
        </button>
      </div>
      {#if flatSymbols.length > 8}
        <div class="fd-drawer-search">
          <Search size={12} aria-hidden="true" />
          <input
            type="text"
            class="fd-search-input selectable"
            placeholder="Filter symbols..."
            aria-label="Filter outline symbols"
            bind:value={outlineFilter}
          />
        </div>
      {/if}
      {#if filteredSymbols.length === 0}
        <p class="fd-drawer-empty">
          {flatSymbols.length === 0 ? 'No symbols detected in this file.' : 'No matching symbols.'}
        </p>
      {:else}
        <div class="fd-drawer-list" role="list">
          {#each filteredSymbols as entry (entry.key)}
            <button
              type="button"
              class="fd-sym-row"
              style:padding-left={`${10 + Math.min(entry.depth, 4) * 14}px`}
              onclick={() => jumpToLine(entry.item.line, entry.item.end_line)}
            >
              <span class="fd-sym-kind">{symbolKindShort(entry.item.kind)}</span>
              <span class="fd-sym-name">{entry.item.name}</span>
              {#if entry.item.detail}
                <span class="fd-sym-detail">{entry.item.detail}</span>
              {/if}
              <span class="fd-sym-line">L{entry.item.line}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  <!-- Main Document Body -->
  <div class="fd-body">
    {#if loading && !fileData}
      <div class="fd-state" role="status">
        <Loader2 size={16} class="spin" aria-hidden="true" />
        <span>Loading {filePath.split(/[\\/]/).pop() || 'file'}…</span>
      </div>
    {:else if error}
      <div class="fd-state fd-error" role="alert">
        <AlertCircle size={16} aria-hidden="true" />
        <span>{error}</span>
      </div>
    {:else if fileData}
      {#if isMarkdownFile && mdViewMode === 'rendered'}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="fd-markdown-scroll"
          bind:this={docScrollEl}
          onclick={handleRenderedMdClick}
        >
          <div class="fd-markdown-body md-content selectable">
            {@html renderedMarkdownHtml}
          </div>
        </div>
      {:else}
        <div class="fd-code-scroll" bind:this={codeScrollEl}>
          <div class="fd-code-table" role="region" aria-label="Source code">
            {#each codeLines as rawLine, idx (idx)}
              {@const lineNum = idx + 1}
              {@const highlighted = isLineHighlighted(lineNum)}
              {@const lineDiags = diagnosticsByLine.get(lineNum)}
              {@const hasErr = lineDiags?.some((d) => d.severity === 'error') ?? false}
              {@const hasWarn = !hasErr && (lineDiags?.some((d) => d.severity === 'warning') ?? false)}
              <div
                class="fd-code-row"
                class:highlighted
                class:diag-error={hasErr}
                class:diag-warning={hasWarn}
                data-line={lineNum}
              >
                <button
                  type="button"
                  class="fd-gutter"
                  onclick={(e) => handleLineNumberClick(lineNum, e)}
                  title={lineDiags?.length
                    ? `Line ${lineNum}: ${lineDiags[0].message}`
                    : `Select line ${lineNum}`}
                  aria-label={`Line ${lineNum}`}
                >
                  {#if lineDiags?.length}
                    <span
                      class="fd-gutter-dot"
                      class:err={hasErr}
                      class:warn={hasWarn}
                      aria-hidden="true"
                    ></span>
                  {/if}
                  <span class="fd-ln">{lineNum}</span>
                </button>
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="fd-code-text selectable"
                  onclick={(e) => void handleCodeLineClick(lineNum, rawLine, e)}
                >
                  {#if rawLine.length === 0}
                    &nbsp;
                  {:else}
                    {@html highlightDiffLine(rawLine, hljsLang)}
                  {/if}
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    {/if}

    <!-- Floating LSP Hover & Go-to-Definition Inspector Card -->
    {#if inspector}
      <div class="fd-inspector" role="dialog" aria-label="Symbol inspector">
        <div class="fd-insp-head">
          <div class="fd-insp-title-row">
            <code class="fd-insp-token">{inspector.token}</code>
            <span class="fd-insp-pos">L{inspector.line}:{inspector.character + 1}</span>
            {#if inspector.serverName}
              <span class="fd-insp-srv">{inspector.serverName}</span>
            {/if}
          </div>
          <button
            type="button"
            class="fd-drawer-close"
            onclick={() => (inspector = null)}
            aria-label="Close symbol inspector"
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>

        {#if inspector.loading}
          <div class="fd-insp-loading">
            <Loader2 size={13} class="spin" aria-hidden="true" />
            <span>Querying language server…</span>
          </div>
        {:else}
          {#if inspector.hoverContents}
            <div class="fd-insp-hover md-content selectable">
              {@html renderMarkdown(inspector.hoverContents)}
            </div>
          {/if}

          {#if inspector.emptyNotice}
            <p class="fd-insp-empty">{inspector.emptyNotice}</p>
          {/if}

          {#if inspector.locations.length > 0}
            <div class="fd-insp-defs">
              {#each inspector.locations as loc, idx (`${loc.path}:${loc.line}:${idx}`)}
                <button
                  type="button"
                  class="fd-def-btn"
                  onclick={() => openDefinitionLocation(loc)}
                  title={`${loc.path}:${loc.line}`}
                >
                  <ArrowUpRight size={13} aria-hidden="true" />
                  <span>
                    {inspector.locations.length === 1
                      ? 'Go to definition'
                      : `Definition: ${formatLocationLabel(loc)}`}
                  </span>
                  {#if inspector.locations.length === 1}
                    <span class="fd-def-loc">{formatLocationLabel(loc)}</span>
                  {/if}
                </button>
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .file-doc-view {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
    overflow: hidden;
  }

  .fd-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 40px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .fd-path-group {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1 1 140px;
  }

  .fd-path-group :global(.fd-path-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .fd-path {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fd-line-badge {
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .fd-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .fd-lsp-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .fd-lsp-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .fd-lsp-badge.live {
    color: var(--text-primary);
  }

  .fd-lsp-badge.live .fd-lsp-dot {
    background: #22c55e;
  }

  .fd-seg {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .fd-seg-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .fd-seg-btn:hover {
    color: var(--text-primary);
  }

  .fd-seg-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .fd-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .fd-pill-btn:hover,
  .fd-pill-btn.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .fd-pill-btn.has-errors {
    color: #f87171;
    border-color: rgba(239, 68, 68, 0.35);
    background: rgba(239, 68, 68, 0.1);
  }

  .fd-pill-btn.has-warnings {
    color: #fbbf24;
    border-color: rgba(245, 158, 11, 0.35);
    background: rgba(245, 158, 11, 0.1);
  }

  .fd-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .fd-icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .fd-icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .fd-pill-btn:focus-visible,
  .fd-icon-btn:focus-visible,
  .fd-seg-btn:focus-visible,
  .fd-drawer-close:focus-visible,
  .fd-sym-row:focus-visible,
  .fd-diag-row:focus-visible,
  .fd-gutter:focus-visible,
  .fd-def-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .fd-notice {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    font-size: 11.5px;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .fd-drawer {
    display: flex;
    flex-direction: column;
    max-height: 210px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    flex-shrink: 0;
  }

  .fd-drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .fd-drawer-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-secondary);
  }

  .fd-drawer-close {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .fd-drawer-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .fd-drawer-search {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .fd-search-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    font-size: 12px;
    color: var(--text-primary);
  }

  .fd-drawer-empty {
    margin: 0;
    padding: 12px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .fd-drawer-list {
    overflow-y: auto;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .fd-sym-row,
  .fd-diag-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 10px;
    border-radius: 7px;
    text-align: left;
    font-size: 12px;
    color: var(--text-primary);
    transition: background 0.1s ease;
  }

  .fd-sym-row:hover,
  .fd-diag-row:hover {
    background: var(--bg-surface-hover);
  }

  .fd-sym-kind {
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 600;
    text-transform: lowercase;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .fd-sym-name {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fd-sym-detail {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
    min-width: 0;
  }

  .fd-sym-line {
    margin-left: auto;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .fd-diag-row {
    align-items: flex-start;
  }

  .fd-diag-sev {
    margin-top: 2px;
    color: var(--text-muted);
    flex-shrink: 0;
    display: inline-flex;
  }

  .fd-diag-row.sev-error .fd-diag-sev {
    color: #ef4444;
  }

  .fd-diag-row.sev-warning .fd-diag-sev {
    color: #f59e0b;
  }

  .fd-diag-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .fd-diag-msg {
    font-size: 12px;
    color: var(--text-primary);
    line-height: 1.35;
  }

  .fd-diag-meta {
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .fd-body {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .fd-state {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 24px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .fd-state.fd-error {
    color: #f87171;
  }

  .fd-markdown-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 22px 48px;
  }

  .fd-markdown-body {
    max-width: 720px;
    margin: 0 auto;
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .fd-code-scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 8px 0 64px;
  }

  .fd-code-table {
    display: table;
    width: 100%;
    border-collapse: collapse;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.55;
  }

  .fd-code-row {
    display: table-row;
  }

  .fd-code-row:hover {
    background: rgba(255, 255, 255, 0.025);
  }

  :global(:root[data-theme='light']) .fd-code-row:hover {
    background: rgba(0, 0, 0, 0.025);
  }

  .fd-code-row.highlighted {
    background: var(--accent-soft);
  }

  .fd-code-row.highlighted .fd-gutter {
    color: var(--accent-color);
    font-weight: 600;
    box-shadow: inset 3px 0 0 var(--accent-color);
  }

  .fd-code-row.diag-error .fd-code-text {
    text-decoration: underline wavy rgba(239, 68, 68, 0.7);
    text-underline-offset: 2px;
  }

  .fd-code-row.diag-warning .fd-code-text {
    text-decoration: underline wavy rgba(245, 158, 11, 0.7);
    text-underline-offset: 2px;
  }

  .fd-gutter {
    display: table-cell;
    width: 1%;
    min-width: 52px;
    padding: 0 10px 0 8px;
    text-align: right;
    vertical-align: top;
    color: var(--text-muted);
    user-select: none;
    white-space: nowrap;
    border-right: 1px solid var(--border-subtle);
  }

  .fd-gutter:hover {
    color: var(--text-primary);
  }

  .fd-gutter-dot {
    display: inline-block;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    margin-right: 5px;
    vertical-align: middle;
    background: var(--accent-color);
  }

  .fd-gutter-dot.err {
    background: #ef4444;
  }

  .fd-gutter-dot.warn {
    background: #f59e0b;
  }

  .fd-ln {
    font-variant-numeric: tabular-nums;
  }

  .fd-code-text {
    display: table-cell;
    padding: 0 14px;
    white-space: pre;
    color: var(--text-primary);
    cursor: text;
  }

  /* Floating LSP Hover + Go-to-Definition Card */
  .fd-inspector {
    position: absolute;
    left: 14px;
    right: 14px;
    bottom: 14px;
    max-width: 520px;
    max-height: 260px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.36);
    z-index: 15;
    overflow: hidden;
  }

  :global(:root[data-theme='light']) .fd-inspector {
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.14);
  }

  .fd-insp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
  }

  .fd-insp-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .fd-insp-token {
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    padding: 1px 6px;
    border-radius: 5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fd-insp-pos {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .fd-insp-srv {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .fd-insp-loading {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    padding: 4px 0;
  }

  .fd-insp-hover {
    overflow-y: auto;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-primary);
    padding-right: 4px;
  }

  .fd-insp-empty {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .fd-insp-defs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .fd-def-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 11.5px;
    font-weight: 500;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .fd-def-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .fd-def-loc {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-muted);
  }

  :global(.spin) {
    animation: fd-spin 0.9s linear infinite;
  }

  @keyframes fd-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  /* Syntax Highlighting Tokens (Dark theme default) */
  .fd-code-text :global(.hljs-comment),
  .fd-code-text :global(.hljs-quote) {
    color: #8b949e;
    font-style: italic;
  }

  .fd-code-text :global(.hljs-keyword),
  .fd-code-text :global(.hljs-selector-tag),
  .fd-code-text :global(.hljs-meta .hljs-keyword) {
    color: #ff7b72;
  }

  .fd-code-text :global(.hljs-string),
  .fd-code-text :global(.hljs-regexp),
  .fd-code-text :global(.hljs-addition),
  .fd-code-text :global(.hljs-meta .hljs-string) {
    color: #a5d6ff;
  }

  .fd-code-text :global(.hljs-number),
  .fd-code-text :global(.hljs-literal),
  .fd-code-text :global(.hljs-symbol),
  .fd-code-text :global(.hljs-bullet) {
    color: #79c0ff;
  }

  .fd-code-text :global(.hljs-title),
  .fd-code-text :global(.hljs-title.function_),
  .fd-code-text :global(.hljs-section) {
    color: #d2a8ff;
  }

  .fd-code-text :global(.hljs-type),
  .fd-code-text :global(.hljs-title.class_),
  .fd-code-text :global(.hljs-built_in) {
    color: #ffa657;
  }

  .fd-code-text :global(.hljs-attr),
  .fd-code-text :global(.hljs-attribute),
  .fd-code-text :global(.hljs-property),
  .fd-code-text :global(.hljs-variable),
  .fd-code-text :global(.hljs-template-variable) {
    color: #79c0ff;
  }

  .fd-code-text :global(.hljs-name),
  .fd-code-text :global(.hljs-tag) {
    color: #7ee787;
  }

  .fd-code-text :global(.hljs-meta) {
    color: #d2a8ff;
  }

  /* Light theme syntax colors */
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-comment),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-quote) {
    color: #6e7781;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-keyword),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-selector-tag),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-meta .hljs-keyword) {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-string),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-regexp),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-addition),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-meta .hljs-string) {
    color: #0a3069;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-number),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-literal),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-symbol),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-bullet) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-title),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-title.function_),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-section) {
    color: #8250df;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-type),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-title.class_),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-built_in) {
    color: #953800;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-attr),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-attribute),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-property),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-variable),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-template-variable) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-name),
  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-tag) {
    color: #116329;
  }

  :global(:root[data-theme='light']) .fd-code-text :global(.hljs-meta) {
    color: #8250df;
  }
</style>
