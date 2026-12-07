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
    ChevronRight,
    ArrowUp,
    Trash2,
    RefreshCw,
    ExternalLink,
    Search,
    GitPullRequest,
    Terminal
  } from 'lucide-svelte';
  import WebViewer from './WebViewer.svelte';
  import ArtifactRenderer from './ArtifactRenderer.svelte';
  import RexTerminalPane from './RexTerminalPane.svelte';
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

  // Workspace files browser state
  let wsData = $state<WorkspaceFilesResponse | null>(null);
  let wsLoading = $state(false);
  let wsError = $state<string | null>(null);
  let selectedRoot = $state<string | null>(null);
  let currentSubpath = $state('');

  const activeTab = $derived(store.activeViewerTab);
  const showLauncher = $derived(
    store.viewerLauncherOpen || store.viewerTabs.length === 0 || !activeTab
  );

  const scopeType = $derived(
    store.activeView === 'thread' && store.activeThreadId ? 'thread' : 'bot'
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

  $effect(() => {
    const key = `${scopeType}:${scopeId ?? ''}`;
    if (showLauncher && key !== lastScopeKey) {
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
      const maxW = Math.max(320, window.innerWidth - 620);
      store.viewerWidth = Math.max(300, Math.min(maxW, startWidth + delta));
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
    if (tab.type === 'rex') return 'rex';
    if (tab.type === 'artifact') return tab.artifact?.kind || 'file';
    return 'file';
  }
</script>

<aside
  class="viewer-pane"
  class:maximized={store.viewerMaximized}
  style:width={store.viewerMaximized ? undefined : `${store.viewerWidth}px`}
  aria-label="Website and Artifact Viewer"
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

  <header class="viewer-tabbar">
    <div class="tabs-scroll">
      {#each store.viewerTabs as tab (tab.id)}
        {@const kind = tabIconKind(tab)}
        <div
          class="v-tab"
          class:active={!showLauncher && activeTab?.id === tab.id}
        >
          <button
            type="button"
            class="v-tab-main"
            onclick={() => store.selectViewerTab(tab.id)}
            title={tab.title}
          >
            {#if kind === 'website'}
              <Globe size={12} />
            {:else if kind === 'rex'}
              <Terminal size={12} />
            {:else if kind === 'markdown'}
              <FileText size={12} />
            {:else if kind === 'html' || kind === 'svg'}
              <Layout size={12} />
            {:else if kind === 'code' || kind === 'json'}
              <Code2 size={12} />
            {:else}
              <File size={12} />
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
            aria-label="Close tab"
          >
            <X size={11} />
          </button>
        </div>
      {/each}

      <button
        type="button"
        class="tab-add-btn"
        class:active={showLauncher}
        onclick={() => {
          store.viewerLauncherOpen = true;
          void loadWorkspaceFiles();
        }}
        title="Open URL, artifact, or workspace file"
        aria-label="New viewer tab"
      >
        <Plus size={14} />
      </button>
    </div>

    <div class="viewer-controls">
      <button
        type="button"
        class="vc-btn"
        onclick={() => (store.viewerMaximized = !store.viewerMaximized)}
        title={store.viewerMaximized ? 'Restore split view' : 'Maximize viewer'}
        aria-label={store.viewerMaximized ? 'Restore split view' : 'Maximize viewer'}
      >
        {#if store.viewerMaximized}
          <Minimize2 size={14} />
        {:else}
          <Maximize2 size={14} />
        {/if}
      </button>
      <button
        type="button"
        class="vc-btn"
        onclick={() => store.closeViewer()}
        title="Close viewer"
        aria-label="Close viewer"
      >
        <X size={15} />
      </button>
    </div>
  </header>

  <div class="viewer-content">
    {#if showLauncher}
      <div class="launcher">
        <section class="l-section">
          <div class="l-head">
            <h3>Open Website</h3>
            {#if scopeType === 'thread' && scopeId}
              <button
                type="button"
                class="l-ghost-btn"
                onclick={() => store.openRexViewer()}
                title="Open live Superlogical Rex terminal for this thread"
                aria-label="Open Rex Terminal"
              >
                <Terminal size={12} />
                <span>Open Rex Terminal</span>
              </button>
            {/if}
          </div>
          <form
            class="open-url-form"
            onsubmit={(e) => {
              e.preventDefault();
              handleOpenUrl();
            }}
          >
            <Globe size={14} class="l-ico" />
            <input
              type="text"
              class="l-input selectable"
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
                <Plus size={12} />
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
                  placeholder="Title (e.g. Architecture Spec)"
                  bind:value={newSpecTitle}
                />
                <select class="ns-select" bind:value={newSpecKind}>
                  <option value="markdown">Markdown</option>
                  <option value="html">HTML</option>
                  <option value="code">Code</option>
                </select>
              </div>
              <textarea
                class="ns-textarea selectable"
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
              <Search size={13} />
              <input
                type="text"
                class="filter-input selectable"
                placeholder="Filter artifacts..."
                bind:value={artifactFilter}
              />
            </div>
          {/if}

          {#if filteredArtifacts.length === 0}
            <p class="l-empty">
              No artifacts in this conversation yet. Ask a bot to open a website, preview a local site, or write a spec — or browse workspace files below.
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
                    <span class="item-ico">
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
                    aria-label="Delete artifact"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </section>

        <section class="l-section">
          <div class="l-head">
            <h3>Workspace Files</h3>
            <div class="l-head-actions">
              {#if scopeType === 'thread' && scopeId}
                <button
                  type="button"
                  class="l-ghost-btn"
                  onclick={() => store.openThreadPrGuide(scopeId, wsData?.active_root ?? null)}
                  title="Open Guide for this thread"
                >
                  <GitPullRequest size={12} />
                  <span>Guide</span>
                </button>
              {/if}
              <button
                type="button"
                class="l-ghost-btn"
                onclick={() => void loadWorkspaceFiles()}
                disabled={wsLoading}
              >
                <RefreshCw size={12} class={wsLoading ? 'spin' : ''} />
                <span>Refresh</span>
              </button>
            </div>
          </div>

          {#if wsData && wsData.roots.length > 1}
            <div class="root-chips">
              {#each wsData.roots as r (r.path)}
                <button
                  type="button"
                  class="root-chip"
                  class:active={wsData.active_root === r.path}
                  onclick={() => {
                    selectedRoot = r.path;
                    currentSubpath = '';
                    void loadWorkspaceFiles(r.path, '');
                  }}
                  title={r.path}
                >
                  <Folder size={12} />
                  <span>{r.label}</span>
                </button>
              {/each}
            </div>
          {/if}

          {#if wsData && wsData.active_root}
            <div class="breadcrumbs">
              <button
                type="button"
                class="bc-btn"
                onclick={() => {
                  currentSubpath = '';
                  void loadWorkspaceFiles(wsData?.active_root, '');
                }}
              >
                root
              </button>
              {#each breadcrumbs as bc (bc.subpath)}
                <ChevronRight size={12} />
                <button
                  type="button"
                  class="bc-btn"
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
                  class="bc-up"
                  onclick={() => {
                    const parent = currentSubpath.split('/').slice(0, -1).join('/');
                    currentSubpath = parent;
                    void loadWorkspaceFiles(wsData?.active_root, parent);
                  }}
                  title="Up one folder"
                >
                  <ArrowUp size={12} />
                  <span>Up</span>
                </button>
              {/if}
            </div>
          {/if}

          {#if wsError}
            <p class="l-empty">{wsError}</p>
          {:else if wsLoading && !wsData}
            <p class="l-empty">Loading workspace files…</p>
          {:else if !wsData || wsData.entries.length === 0}
            <p class="l-empty">
              No workspace files found. Attach a Project folder to this thread or configure a working directory.
            </p>
          {:else}
            <div class="item-list">
              {#each wsData.entries as entry (entry.path)}
                <div class="item-row">
                  <button
                    type="button"
                    class="item-main"
                    onclick={() => {
                      if (entry.is_dir) {
                        currentSubpath = entry.rel_path;
                        void loadWorkspaceFiles(wsData?.active_root, entry.rel_path);
                      } else {
                        void store.openWorkspaceFileInViewer(entry.path, entry.name, false);
                      }
                    }}
                  >
                    <span class="item-ico">
                      {#if entry.is_dir}
                        <Folder size={14} />
                      {:else if /\.(md|markdown|mdx)$/i.test(entry.name)}
                        <FileText size={14} />
                      {:else if /\.(html|htm|svg)$/i.test(entry.name)}
                        <Layout size={14} />
                      {:else}
                        <File size={14} />
                      {/if}
                    </span>
                    <span class="item-text">
                      <span class="item-title">{entry.name}</span>
                      {#if !entry.is_dir}
                        <span class="item-sub">{(entry.size / 1024).toFixed(1)} KB</span>
                      {/if}
                    </span>
                  </button>

                  {#if entry.is_dir && entry.has_index_html}
                    <button
                      type="button"
                      class="preview-site-btn"
                      onclick={() =>
                        void store.openWorkspaceFileInViewer(entry.path, entry.name, true)
                      }
                      title="Preview static website in Viewer"
                    >
                      <ExternalLink size={12} />
                      <span>Preview Site</span>
                    </button>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </section>
      </div>
    {:else if activeTab?.type === 'url' && activeTab.url}
      {#key activeTab.id}
        <WebViewer
          url={activeTab.url}
          title={activeTab.title}
          {dragging}
          onNavigate={(nextUrl) => store.updateViewerTab(activeTab.id, { url: nextUrl })}
          onTitleChange={(nextTitle) => store.updateViewerTab(activeTab.id, { title: nextTitle })}
        />
      {/key}
    {:else if activeTab?.type === 'artifact' && activeTab.artifact}
      <ArtifactRenderer artifact={activeTab.artifact} {dragging} />
    {:else if activeTab?.type === 'attachment' && activeTab.attachment}
      <ArtifactRenderer attachment={activeTab.attachment} {dragging} />
    {:else if activeTab?.type === 'rex'}
      <RexTerminalPane />
    {/if}
  </div>
</aside>

<style>
  .viewer-pane {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 300px;
    max-width: max(300px, calc(100vw - 620px));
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
      width: min(520px, calc(100vw - 290px)) !important;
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

  .viewer-tabbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: 56px;
    padding: 0 12px;
    background: var(--bg-chat);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .tabs-scroll {
    display: flex;
    align-items: center;
    gap: 6px;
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
    max-width: 180px;
    height: 32px;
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
    gap: 6px;
    padding: 0 4px 0 11px;
    height: 100%;
    min-width: 0;
    color: inherit;
    font-size: 12px;
    font-weight: 500;
  }

  .v-tab-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .v-tab-close {
    width: 20px;
    height: 20px;
    margin-right: 5px;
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

  .tab-add-btn,
  .vc-btn {
    width: 32px;
    height: 32px;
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
  .vc-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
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

  .root-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .root-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 999px;
    font-size: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .root-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .breadcrumbs {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .bc-btn {
    padding: 2px 6px;
    border-radius: 5px;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .bc-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .bc-up {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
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

  .preview-site-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.15);
    border: 1px solid rgba(34, 197, 94, 0.32);
    color: #22c55e;
    font-size: 11.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .preview-site-btn:hover {
    background: rgba(34, 197, 94, 0.24);
  }
</style>
