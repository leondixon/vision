<script lang="ts">
  import { untrack } from 'svelte';
  import {
    X,
    Plus,
    Maximize2,
    Minimize2,
    Globe,
    FileText,
    Code2,
    Layout,
    File,
    Folder,
    FolderTree,
    FileCode2,
    PanelLeft,
    ChevronRight,
    ArrowUp,
    Trash2,
    RefreshCw,
    ExternalLink,
    Search,
    GitPullRequest,
    Layers
  } from 'lucide-svelte';
  import WebViewer from './WebViewer.svelte';
  import ArtifactRenderer from './ArtifactRenderer.svelte';
  import FileDocumentView from './FileDocumentView.svelte';
  import { store } from '../stores/app.svelte';
  import { api } from '../api';
  import type { WorkspaceFilesResponse, ViewerTab } from '../types';

  let dragging = $state(false);
  let urlDraft = $state('');
  let artifactFilter = $state('');
  let creatingSpec = $state(false);
  let newSpecTitle = $state('');
  let newSpecKind = $state<'markdown' | 'html' | 'code'>('markdown');
  let newSpecContent = $state('');
  let savingSpec = $state(false);

  // Files mode: collapsible left file explorer
  let explorerOpen = $state(true);

  // Workspace files browser state
  let wsData = $state<WorkspaceFilesResponse | null>(null);
  let wsLoading = $state(false);
  let wsError = $state<string | null>(null);
  let selectedRoot = $state<string | null>(null);
  let currentSubpath = $state('');

  const activeTab = $derived(store.activeViewerTab);

  const browserTabs = $derived(
    store.viewerTabs.filter((t) => t.type !== 'file')
  );
  const fileTabs = $derived(
    store.viewerTabs.filter((t) => t.type === 'file')
  );

  const activeBrowserTab = $derived.by(() => {
    if (activeTab && activeTab.type !== 'file') return activeTab;
    return browserTabs[browserTabs.length - 1] ?? null;
  });

  const activeFileTab = $derived.by(() => {
    if (activeTab && activeTab.type === 'file') return activeTab;
    return fileTabs[fileTabs.length - 1] ?? null;
  });

  const showBrowserLauncher = $derived(
    store.viewerMode === 'browser' &&
      (store.viewerLauncherOpen || browserTabs.length === 0 || !activeBrowserTab)
  );

  const scopeType = $derived<'thread' | 'bot'>(
    store.activeView === 'thread' && store.activeThreadId
      ? 'thread'
      : 'bot'
  );
  const scopeId = $derived(
    scopeType === 'thread' ? store.activeThreadId : store.activeBotId
  );

  const filteredArtifacts = $derived.by(() => {
    const q = artifactFilter.trim().toLowerCase();
    if (!q) return store.artifacts;
    return store.artifacts.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        a.kind.toLowerCase().includes(q) ||
        (a.file_path ?? '').toLowerCase().includes(q) ||
        (a.url ?? '').toLowerCase().includes(q)
    );
  });

  const breadcrumbs = $derived.by(() => {
    if (!currentSubpath) return [];
    const parts = currentSubpath.split('/').filter(Boolean);
    return parts.map((name, idx) => ({
      name,
      subpath: parts.slice(0, idx + 1).join('/')
    }));
  });

  async function loadWorkspaceFiles(rootOverride?: string | null, subpathOverride?: string) {
    wsLoading = true;
    wsError = null;
    try {
      const resp = await api.listWorkspaceFiles({
        scope_type: scopeType,
        scope_id: scopeId,
        root: rootOverride !== undefined ? rootOverride : selectedRoot,
        subpath: subpathOverride !== undefined ? subpathOverride : currentSubpath
      });
      wsData = resp;
      selectedRoot = resp.active_root;
      currentSubpath = resp.subpath || '';
    } catch (e: any) {
      wsError = e?.message || 'Unable to load workspace files';
    } finally {
      wsLoading = false;
    }
  }

  let lastScopeKey = $state<string | null>(null);
  let loadedUrlDraftKey: string | null = null;
  const urlDraftKey = $derived(`viewer-url:${scopeType}:${scopeId ?? 'global'}`);
  $effect(() => {
    const key = urlDraftKey;
    if (key !== loadedUrlDraftKey) {
      loadedUrlDraftKey = key;
      urlDraft = untrack(() => store.getDraft(key));
    }
  });

  // Load workspace files whenever scope changes while in Files mode or launcher is visible
  $effect(() => {
    const key = `${scopeType}:${scopeId ?? ''}`;
    const needsFiles = store.viewerMode === 'files' || showBrowserLauncher;
    if (needsFiles && key !== lastScopeKey) {
      lastScopeKey = key;
      selectedRoot = null;
      currentSubpath = '';
      void loadWorkspaceFiles(null, '');
    }
  });

  function handleOpenUrl() {
    const raw = urlDraft.trim();
    if (!raw) return;
    store.openUrlInViewer(raw);
    store.setDraft(urlDraftKey, '');
    urlDraft = '';
  }

  function handleModeKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
      e.preventDefault();
      store.setViewerMode(store.viewerMode === 'browser' ? 'files' : 'browser');
    }
  }

  function openArtifactsLauncher() {
    store.viewerMode = 'browser';
    store.viewerLauncherOpen = true;
    void loadWorkspaceFiles();
  }

  async function submitNewSpec() {
    const title = newSpecTitle.trim();
    const content = newSpecContent;
    if (!title || !content.trim() || savingSpec) return;
    savingSpec = true;
    try {
      const created = await api.createArtifact({
        scope_type: scopeType,
        scope_id: scopeId,
        title,
        kind: newSpecKind,
        source_type: 'inline',
        content,
        language: newSpecKind === 'markdown' ? 'markdown' : newSpecKind === 'html' ? 'html' : null
      });
      newSpecTitle = '';
      newSpecContent = '';
      creatingSpec = false;
      store.openArtifactInViewer(created);
      store.showToast('Artifact created');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create artifact');
    } finally {
      savingSpec = false;
    }
  }

  function startResize(e: PointerEvent) {
    if (store.viewerMaximized) return;
    e.preventDefault();
    dragging = true;
    const startX = e.clientX;
    const startWidth = store.viewerWidth;

    const onMove = (ev: PointerEvent) => {
      const delta = startX - ev.clientX;
      const maxW = Math.max(360, window.innerWidth - 520);
      store.viewerWidth = Math.max(320, Math.min(maxW, startWidth + delta));
    };

    const onUp = () => {
      dragging = false;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  }

  function tabIconKind(tab: ViewerTab): string {
    if (tab.type === 'url') return 'website';
    if (tab.type === 'file') return 'file-code';
    if (tab.type === 'artifact') return tab.artifact?.kind || 'file';
    return 'file';
  }
</script>

<aside
  class="viewer-pane"
  class:maximized={store.viewerMaximized}
  style:width={store.viewerMaximized ? undefined : `${store.viewerWidth}px`}
  aria-label="Browser and Files Viewer"
>
  {#if !store.viewerMaximized}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="resize-handle"
      class:active={dragging}
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize viewer"
      onpointerdown={startResize}
    ></div>
  {/if}

  <!-- Top Mode Header: Browser | Files + Artifacts + Window Controls -->
  <header class="viewer-header">
    <div class="viewer-header-left">
      {#if store.viewerMode === 'files'}
        <button
          type="button"
          class="vc-btn"
          class:active={explorerOpen}
          onclick={() => (explorerOpen = !explorerOpen)}
          aria-expanded={explorerOpen}
          aria-label={explorerOpen ? 'Hide file explorer' : 'Show file explorer'}
          title={explorerOpen ? 'Hide file explorer' : 'Show file explorer'}
        >
          <PanelLeft size={14} aria-hidden="true" />
        </button>
      {/if}

      <div
        class="mode-switcher"
        role="tablist"
        aria-label="Viewer mode"
        tabindex="-1"
        onkeydown={handleModeKeydown}
      >
        <button
          type="button"
          role="tab"
          aria-selected={store.viewerMode === 'browser'}
          class="mode-tab"
          class:active={store.viewerMode === 'browser'}
          onclick={() => store.setViewerMode('browser')}
        >
          <Globe size={13} aria-hidden="true" />
          <span>Browser</span>
          {#if browserTabs.length > 0}
            <span class="mode-count">{browserTabs.length}</span>
          {/if}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={store.viewerMode === 'files'}
          class="mode-tab"
          class:active={store.viewerMode === 'files'}
          onclick={() => store.setViewerMode('files')}
        >
          <FolderTree size={13} aria-hidden="true" />
          <span>Files</span>
          {#if fileTabs.length > 0}
            <span class="mode-count">{fileTabs.length}</span>
          {/if}
        </button>
      </div>
    </div>

    <div class="viewer-controls">
      <button
        type="button"
        class="artifacts-pill"
        class:active={showBrowserLauncher && store.artifacts.length > 0}
        onclick={openArtifactsLauncher}
        title="Open URL & Artifacts launcher"
        aria-label={`Artifacts (${store.artifacts.length})`}
      >
        <Layers size={12.5} aria-hidden="true" />
        <span>Artifacts</span>
        {#if store.artifacts.length > 0}
          <span class="artifacts-count">{store.artifacts.length}</span>
        {/if}
      </button>

      <button
        type="button"
        class="vc-btn"
        onclick={() => (store.viewerMaximized = !store.viewerMaximized)}
        title={store.viewerMaximized ? 'Restore split view' : 'Maximize viewer'}
        aria-label={store.viewerMaximized ? 'Restore split view' : 'Maximize viewer'}
      >
        {#if store.viewerMaximized}
          <Minimize2 size={14} aria-hidden="true" />
        {:else}
          <Maximize2 size={14} aria-hidden="true" />
        {/if}
      </button>
      <button
        type="button"
        class="vc-btn"
        onclick={() => store.closeViewer()}
        title="Close viewer"
        aria-label="Close viewer"
      >
        <X size={15} aria-hidden="true" />
      </button>
    </div>
  </header>

  {#if store.viewerMode === 'browser'}
    <!-- Browser Mode: Tabs Strip (when tabs exist) -->
    {#if browserTabs.length > 0}
      <div class="sub-tabbar" role="tablist" aria-label="Browser and artifact tabs">
        <div class="tabs-scroll">
          {#each browserTabs as tab (tab.id)}
            {@const kind = tabIconKind(tab)}
            <div
              class="v-tab"
              class:active={!showBrowserLauncher && activeBrowserTab?.id === tab.id}
            >
              <button
                type="button"
                role="tab"
                aria-selected={!showBrowserLauncher && activeBrowserTab?.id === tab.id}
                class="v-tab-main"
                onclick={() => store.selectViewerTab(tab.id)}
                title={tab.title}
              >
                {#if kind === 'website'}
                  <Globe size={12} aria-hidden="true" />
                {:else if kind === 'markdown'}
                  <FileText size={12} aria-hidden="true" />
                {:else if kind === 'html' || kind === 'svg'}
                  <Layout size={12} aria-hidden="true" />
                {:else if kind === 'code' || kind === 'json'}
                  <Code2 size={12} aria-hidden="true" />
                {:else}
                  <File size={12} aria-hidden="true" />
                {/if}
                <span class="v-tab-title">{tab.title}</span>
              </button>
              <button
                type="button"
                class="v-tab-close"
                onclick={(e) => {
                  e.stopPropagation();
                  store.closeViewerTab(tab.id);
                }}
                aria-label={`Close ${tab.title}`}
              >
                <X size={11} aria-hidden="true" />
              </button>
            </div>
          {/each}

          <button
            type="button"
            class="tab-add-btn"
            class:active={showBrowserLauncher}
            onclick={openArtifactsLauncher}
            title="New URL or Artifact"
            aria-label="New browser or artifact tab"
          >
            <Plus size={13} aria-hidden="true" />
          </button>
        </div>
      </div>
    {/if}

    <div class="viewer-content" role="tabpanel" aria-label="Browser view">
      {#if showBrowserLauncher}
        <div class="launcher">
          <section class="l-section">
            <div class="l-head">
              <h3>Open Website</h3>
            </div>
            <form
              class="open-url-form"
              onsubmit={(e) => {
                e.preventDefault();
                handleOpenUrl();
              }}
            >
              <Globe size={14} class="l-ico" aria-hidden="true" />
              <input
                type="text"
                class="l-input selectable"
                aria-label="Website URL"
                bind:value={urlDraft}
                oninput={() => store.setDraft(urlDraftKey, urlDraft)}
                placeholder="https://example.com or localhost:3000"
              />
              <button type="submit" class="l-primary-btn" disabled={!urlDraft.trim()}>
                Open
              </button>
            </form>
          </section>

          <section class="l-section">
            <div class="l-head">
              <h3>Artifacts ({store.artifacts.length})</h3>
              <div class="l-head-actions">
                <button
                  type="button"
                  class="l-ghost-btn"
                  onclick={() => (creatingSpec = !creatingSpec)}
                >
                  <Plus size={12} aria-hidden="true" />
                  <span>New Spec / Doc</span>
                </button>
              </div>
            </div>

            {#if creatingSpec}
              <div class="new-spec-card">
                <div class="ns-row">
                  <input
                    type="text"
                    class="l-input selectable"
                    aria-label="Artifact title"
                    placeholder="Title (e.g. Architecture Spec)"
                    bind:value={newSpecTitle}
                  />
                  <select
                    class="ns-select"
                    aria-label="Artifact kind"
                    bind:value={newSpecKind}
                  >
                    <option value="markdown">Markdown</option>
                    <option value="html">HTML</option>
                    <option value="code">Code</option>
                  </select>
                </div>
                <textarea
                  class="ns-textarea selectable"
                  aria-label="Artifact content"
                  rows="5"
                  placeholder="Write or paste markdown, HTML, or code..."
                  bind:value={newSpecContent}
                ></textarea>
                <div class="ns-actions">
                  <button
                    type="button"
                    class="l-ghost-btn"
                    onclick={() => (creatingSpec = false)}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    class="l-primary-btn"
                    disabled={!newSpecTitle.trim() || !newSpecContent.trim() || savingSpec}
                    onclick={submitNewSpec}
                  >
                    {savingSpec ? 'Saving…' : 'Create & Open'}
                  </button>
                </div>
              </div>
            {/if}

            {#if store.artifacts.length > 4}
              <div class="filter-bar">
                <Search size={13} aria-hidden="true" />
                <input
                  type="text"
                  class="filter-input selectable"
                  aria-label="Filter artifacts"
                  placeholder="Filter artifacts..."
                  bind:value={artifactFilter}
                />
              </div>
            {/if}

            {#if filteredArtifacts.length === 0}
              <p class="l-empty">
                No artifacts in this conversation yet. Open a website above, create a spec, or switch to Files to browse the workspace.
              </p>
            {:else}
              <div class="item-list">
                {#each filteredArtifacts as art (art.id)}
                  <div class="item-row">
                    <button
                      type="button"
                      class="item-main"
                      onclick={() => store.openArtifactInViewer(art)}
                    >
                      <span class="item-ico" aria-hidden="true">
                        {#if art.kind === 'website'}
                          <Globe size={14} />
                        {:else if art.kind === 'markdown'}
                          <FileText size={14} />
                        {:else if art.kind === 'html' || art.kind === 'svg'}
                          <Layout size={14} />
                        {:else if art.kind === 'code' || art.kind === 'json'}
                          <Code2 size={14} />
                        {:else}
                          <File size={14} />
                        {/if}
                      </span>
                      <span class="item-text">
                        <span class="item-title">{art.title}</span>
                        <span class="item-sub">
                          {art.kind}
                          {#if art.url}
                            · {art.url}
                          {:else if art.file_path}
                            · {art.file_path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')}
                          {/if}
                        </span>
                      </span>
                    </button>
                    <button
                      type="button"
                      class="item-del"
                      onclick={() => store.deleteArtifact(art.id)}
                      title="Delete artifact"
                      aria-label={`Delete artifact ${art.title}`}
                    >
                      <Trash2 size={13} aria-hidden="true" />
                    </button>
                  </div>
                {/each}
              </div>
            {/if}
          </section>
        </div>
      {:else if activeBrowserTab?.type === 'url' && activeBrowserTab.url}
        {#key activeBrowserTab.id}
          <WebViewer
            url={activeBrowserTab.url}
            title={activeBrowserTab.title}
            {dragging}
            onNavigate={(nextUrl) => store.updateViewerTab(activeBrowserTab.id, { url: nextUrl })}
            onTitleChange={(nextTitle) =>
              store.updateViewerTab(activeBrowserTab.id, { title: nextTitle })}
          />
        {/key}
      {:else if activeBrowserTab?.type === 'artifact' && activeBrowserTab.artifact}
        <ArtifactRenderer artifact={activeBrowserTab.artifact} {dragging} />
      {:else if activeBrowserTab?.type === 'attachment' && activeBrowserTab.attachment}
        <ArtifactRenderer attachment={activeBrowserTab.attachment} {dragging} />
      {/if}
    </div>
  {:else}
    <!-- Files Mode: Split Left File Explorer + Right File Document Viewer -->
    <div class="files-split" role="tabpanel" aria-label="Files view">
      {#if explorerOpen}
        <nav class="file-explorer" aria-label="Workspace file explorer">
          <div class="fe-header">
            <span class="fe-title">Explorer</span>
            <div class="fe-actions">
              {#if scopeType === 'thread' && scopeId}
                <button
                  type="button"
                  class="fe-icon-btn"
                  onclick={() => store.openThreadPrGuide(scopeId, wsData?.active_root ?? null)}
                  title="Open PR Guide"
                  aria-label="Open PR Guide"
                >
                  <GitPullRequest size={12.5} aria-hidden="true" />
                </button>
              {/if}
              <button
                type="button"
                class="fe-icon-btn"
                onclick={() => void loadWorkspaceFiles()}
                disabled={wsLoading}
                title="Refresh files"
                aria-label="Refresh workspace files"
              >
                <RefreshCw size={12.5} class={wsLoading ? 'spin' : ''} aria-hidden="true" />
              </button>
            </div>
          </div>

          {#if wsData && wsData.roots.length > 1}
            <div class="fe-roots" role="group" aria-label="Workspace roots">
              {#each wsData.roots as r (r.path)}
                <button
                  type="button"
                  class="fe-root-chip"
                  class:active={wsData.active_root === r.path}
                  aria-pressed={wsData.active_root === r.path}
                  onclick={() => {
                    selectedRoot = r.path;
                    currentSubpath = '';
                    void loadWorkspaceFiles(r.path, '');
                  }}
                  title={r.path}
                >
                  <Folder size={11} aria-hidden="true" />
                  <span>{r.label}</span>
                </button>
              {/each}
            </div>
          {/if}

          {#if wsData && wsData.active_root}
            <div class="fe-breadcrumbs" aria-label="Current folder path">
              <button
                type="button"
                class="fe-bc-btn"
                onclick={() => {
                  currentSubpath = '';
                  void loadWorkspaceFiles(wsData?.active_root, '');
                }}
              >
                root
              </button>
              {#each breadcrumbs as bc (bc.subpath)}
                <ChevronRight size={11} aria-hidden="true" />
                <button
                  type="button"
                  class="fe-bc-btn"
                  onclick={() => {
                    currentSubpath = bc.subpath;
                    void loadWorkspaceFiles(wsData?.active_root, bc.subpath);
                  }}
                >
                  {bc.name}
                </button>
              {/each}
              {#if currentSubpath}
                <button
                  type="button"
                  class="fe-up-btn"
                  onclick={() => {
                    const parent = currentSubpath.split('/').slice(0, -1).join('/');
                    currentSubpath = parent;
                    void loadWorkspaceFiles(wsData?.active_root, parent);
                  }}
                  title="Up one folder"
                  aria-label="Up one folder"
                >
                  <ArrowUp size={11} aria-hidden="true" />
                </button>
              {/if}
            </div>
          {/if}

          <div class="fe-tree" role="tree" aria-label="Workspace files">
            {#if wsError}
              <p class="fe-empty">{wsError}</p>
            {:else if wsLoading && !wsData}
              <p class="fe-empty">Loading workspace…</p>
            {:else if !wsData || wsData.entries.length === 0}
              <p class="fe-empty">
                No workspace files found. Attach a Project folder to this thread or configure a working directory.
              </p>
            {:else}
              {#each wsData.entries as entry (entry.path)}
                {@const isSelected = !entry.is_dir && activeFileTab?.filePath === entry.path}
                <div class="fe-row" class:selected={isSelected} role="treeitem" aria-selected={isSelected}>
                  <button
                    type="button"
                    class="fe-row-btn"
                    onclick={() => {
                      if (entry.is_dir) {
                        currentSubpath = entry.rel_path;
                        void loadWorkspaceFiles(wsData?.active_root, entry.rel_path);
                      } else {
                        store.openFileInViewer(entry.path, {
                          root: wsData?.active_root ?? null,
                          title: entry.name
                        });
                      }
                    }}
                    title={entry.path}
                  >
                    <span class="fe-row-ico" aria-hidden="true">
                      {#if entry.is_dir}
                        <Folder size={13} />
                      {:else if /\.(md|markdown|mdx)$/i.test(entry.name)}
                        <FileText size={13} />
                      {:else if /\.(html|htm|svg)$/i.test(entry.name)}
                        <Layout size={13} />
                      {:else}
                        <FileCode2 size={13} />
                      {/if}
                    </span>
                    <span class="fe-row-name">{entry.name}</span>
                  </button>

                  {#if entry.is_dir && entry.has_index_html}
                    <button
                      type="button"
                      class="fe-preview-btn"
                      onclick={() =>
                        void store.openWorkspaceFileInViewer(entry.path, entry.name, true)
                      }
                      title="Preview static website in Browser"
                      aria-label={`Preview ${entry.name} in Browser`}
                    >
                      <ExternalLink size={11} aria-hidden="true" />
                    </button>
                  {/if}
                </div>
              {/each}
            {/if}
          </div>
        </nav>
      {/if}

      <!-- Right Side: Open File Tabs + Active FileDocumentView -->
      <div class="files-main">
        {#if fileTabs.length > 0}
          <div class="sub-tabbar" role="tablist" aria-label="Open files">
            <div class="tabs-scroll">
              {#each fileTabs as tab (tab.id)}
                <div class="v-tab" class:active={activeFileTab?.id === tab.id}>
                  <button
                    type="button"
                    role="tab"
                    aria-selected={activeFileTab?.id === tab.id}
                    class="v-tab-main"
                    onclick={() => store.selectViewerTab(tab.id)}
                    title={tab.filePath || tab.title}
                  >
                    <FileCode2 size={12} aria-hidden="true" />
                    <span class="v-tab-title">{tab.title}</span>
                  </button>
                  <button
                    type="button"
                    class="v-tab-close"
                    onclick={(e) => {
                      e.stopPropagation();
                      store.closeViewerTab(tab.id);
                    }}
                    aria-label={`Close ${tab.title}`}
                  >
                    <X size={11} aria-hidden="true" />
                  </button>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        {#if activeFileTab && activeFileTab.filePath}
          <FileDocumentView
            filePath={activeFileTab.filePath}
            fileRoot={activeFileTab.fileRoot ?? wsData?.active_root ?? null}
            lineStart={activeFileTab.lineStart ?? null}
            lineEnd={activeFileTab.lineEnd ?? null}
            jumpSeq={activeFileTab.jumpSeq ?? 0}
            {scopeType}
            {scopeId}
          />
        {:else}
          <div class="files-empty">
            <FileCode2 size={24} aria-hidden="true" />
            <p class="files-empty-title">No file open</p>
            <p class="files-empty-sub">
              Pick a file from the workspace explorer or click any file link in chat to inspect code with syntax highlighting, outline symbols, diagnostics, and go-to-definition.
            </p>
            {#if !explorerOpen}
              <button
                type="button"
                class="l-ghost-btn"
                onclick={() => (explorerOpen = true)}
              >
                <PanelLeft size={13} aria-hidden="true" />
                <span>Show Explorer</span>
              </button>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</aside>

<style>
  .viewer-pane {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 320px;
    max-width: max(320px, calc(100vw - 520px));
    flex-shrink: 0;
    background: var(--bg-chat);
    border-left: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .viewer-pane.maximized {
    flex: 1;
    width: auto;
    min-width: 0;
    max-width: none;
  }

  @media (max-width: 1120px) {
    .viewer-pane:not(.maximized) {
      position: fixed;
      top: 0;
      right: 0;
      bottom: 0;
      width: min(560px, calc(100vw - 260px)) !important;
      max-width: calc(100vw - 24px);
      z-index: 45;
      box-shadow: -12px 0 36px rgba(0, 0, 0, 0.5);
    }
  }

  .resize-handle {
    position: absolute;
    left: -3px;
    top: 0;
    bottom: 0;
    width: 6px;
    cursor: col-resize;
    z-index: 20;
  }

  .resize-handle:hover,
  .resize-handle.active {
    background: var(--accent-border);
  }

  /* Primary Viewer Header with Browser | Files Switcher */
  .viewer-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: 52px;
    padding: 0 12px;
    background: var(--bg-chat);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .viewer-header-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .mode-switcher {
    display: inline-flex;
    align-items: center;
    padding: 3px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .mode-tab {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 11px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .mode-tab:hover {
    color: var(--text-primary);
  }

  .mode-tab.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
    font-weight: 600;
  }

  .mode-count {
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-chat);
    color: var(--text-secondary);
    line-height: 16px;
  }

  .artifacts-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .artifacts-pill:hover,
  .artifacts-pill.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .artifacts-count {
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-chat);
    color: var(--text-secondary);
    line-height: 16px;
  }

  /* Secondary Tabs Strip (for open Browser tabs or open File tabs) */
  .sub-tabbar {
    display: flex;
    align-items: center;
    height: 38px;
    padding: 0 10px;
    background: var(--bg-chat);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .tabs-scroll {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    flex: 1;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .tabs-scroll::-webkit-scrollbar {
    display: none;
  }

  .v-tab {
    display: inline-flex;
    align-items: center;
    max-width: 185px;
    height: 27px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-secondary);
    flex-shrink: 0;
    transition: background-color 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .v-tab:hover {
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .v-tab.active {
    background: var(--bg-surface-active);
    border-color: var(--border-subtle);
    color: var(--text-strong);
  }

  .v-tab-main {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 0 4px 0 10px;
    height: 100%;
    min-width: 0;
    color: inherit;
    font-size: 11.5px;
    font-weight: 500;
  }

  .v-tab-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .v-tab-close {
    width: 18px;
    height: 18px;
    margin-right: 4px;
    border-radius: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .v-tab-close:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tab-add-btn {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .vc-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .tab-add-btn:hover,
  .tab-add-btn.active,
  .vc-btn:hover,
  .vc-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .mode-tab:focus-visible,
  .artifacts-pill:focus-visible,
  .vc-btn:focus-visible,
  .tab-add-btn:focus-visible,
  .v-tab-main:focus-visible,
  .v-tab-close:focus-visible,
  .fe-row-btn:focus-visible,
  .fe-bc-btn:focus-visible,
  .fe-root-chip:focus-visible,
  .fe-icon-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .viewer-controls {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .viewer-content {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  /* Files Mode Split Layout */
  .files-split {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .file-explorer {
    width: 210px;
    min-width: 170px;
    max-width: 42%;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-sidebar);
    overflow: hidden;
  }

  .fe-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .fe-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  .fe-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .fe-icon-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .fe-icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .fe-roots {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .fe-root-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fe-root-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .fe-breadcrumbs {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 2px;
    padding: 5px 8px;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .fe-bc-btn {
    padding: 1px 4px;
    border-radius: 4px;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .fe-bc-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .fe-up-btn {
    margin-left: auto;
    width: 20px;
    height: 20px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .fe-up-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .fe-tree {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .fe-empty {
    margin: 0;
    padding: 10px 6px;
    font-size: 11.5px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .fe-row {
    display: flex;
    align-items: center;
    gap: 2px;
    border-radius: 7px;
    transition: background 0.1s ease;
  }

  .fe-row:hover {
    background: var(--sidebar-row-hover);
  }

  .fe-row.selected {
    background: var(--bg-surface-active);
  }

  .fe-row-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 6px;
    text-align: left;
    color: var(--text-primary);
    font-size: 12px;
  }

  .fe-row-ico {
    display: inline-flex;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .fe-row.selected .fe-row-ico {
    color: var(--accent-color);
  }

  .fe-row-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fe-preview-btn {
    width: 22px;
    height: 22px;
    margin-right: 4px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #22c55e;
    flex-shrink: 0;
  }

  .fe-preview-btn:hover {
    background: rgba(34, 197, 94, 0.16);
  }

  .files-main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .files-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 28px;
    text-align: center;
    color: var(--text-muted);
  }

  .files-empty-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .files-empty-sub {
    margin: 0;
    max-width: 300px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  /* Browser & Artifacts Launcher Styles */
  .launcher {
    flex: 1;
    overflow-y: auto;
    padding: 18px 18px 32px;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }

  .l-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .l-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .l-head-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .l-head h3 {
    margin: 0;
    font-size: 12px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  .open-url-form {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px 5px 14px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .open-url-form:focus-within {
    border-color: var(--accent-border);
  }

  .l-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13px;
  }

  .l-primary-btn {
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .l-primary-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .l-ghost-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .l-ghost-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .new-spec-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 16px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .ns-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }

  .ns-row .l-input {
    padding: 6px 9px;
    border-radius: 7px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .ns-select {
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
  }

  .ns-textarea {
    width: 100%;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    resize: vertical;
  }

  .ns-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .filter-bar {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 13px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .filter-input {
    flex: 1;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .l-empty {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-muted);
  }

  .item-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .item-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .item-row:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .item-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 4px;
    text-align: left;
    color: var(--text-primary);
  }

  .item-ico {
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .item-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .item-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-sub {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
  }

  .item-del {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .item-del:hover {
    background: rgba(229, 57, 69, 0.14);
    color: var(--danger);
  }
</style>
