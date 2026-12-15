<script module lang="ts">
  interface ChatBrowserState {
    url: string;
    label: string;
  }

  const MAX_CHAT_BROWSER_STATES = 100;
  const chatBrowserStates = new Map<string, ChatBrowserState>();

  function rememberBrowserState(key: string, entry: ChatBrowserState): void {
    chatBrowserStates.delete(key);
    chatBrowserStates.set(key, entry);
    while (chatBrowserStates.size > MAX_CHAT_BROWSER_STATES) {
      const oldest = chatBrowserStates.keys().next().value;
      if (oldest === undefined) break;
      chatBrowserStates.delete(oldest);
    }
  }
</script>

<script lang="ts">
  import {
    AlertCircle,
    ArrowLeft,
    ArrowRight,
    ExternalLink,
    FileCode,
    Globe,
    Home,
    RotateCw,
    X
  } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type { ChatMarkdownFile } from '../types';

  interface ElectronWebviewElement extends HTMLElement {
    src: string;
    partition: string;
    loadURL: (url: string) => Promise<void>;
    reload: () => void;
    stop: () => void;
    goBack: () => void;
    goForward: () => void;
    canGoBack: () => boolean;
    canGoForward: () => boolean;
    getURL: () => string;
  }

  const isElectron = typeof window !== 'undefined' && Boolean(window.clankers?.isElectron);

  let currentUrl = $state('');
  let urlInput = $state('');
  let pageTitle = $state('');
  let loading = $state(false);
  let loadError = $state<string | null>(null);
  let canGoBack = $state(false);
  let canGoForward = $state(false);
  let frameReloadKey = $state(0);

  let webviewHostEl = $state<HTMLDivElement | null>(null);
  let webviewEl: ElectronWebviewElement | null = null;
  let webviewReady = false;
  let lastAppliedNavSeq = -1;
  let prevChatKey: string | null = null;

  const chatKey = $derived(store.activeChatId ?? '__global__');

  const chatHtmlFiles = $derived<ChatMarkdownFile[]>(
    store.chatMarkdownFiles.filter((f) => f.exists && /\.html?$/i.test(f.name))
  );

  const iframeSandbox = 'allow-scripts allow-forms allow-popups allow-modals allow-same-origin';

  function formatAddressBarUrl(raw: string): string {
    if (!raw) return '';
    try {
      const parsed = new URL(raw);
      if (parsed.pathname.includes('/files/raw') && parsed.searchParams.has('path')) {
        const filePath = parsed.searchParams.get('path') ?? '';
        return filePath || raw;
      }
      parsed.searchParams.delete('token');
      return parsed.toString();
    } catch {
      return raw;
    }
  }

  function normalizeUrl(raw: string): { url: string | null; error: string | null } {
    const trimmed = raw.trim();
    if (!trimmed) return { url: null, error: null };

    // Support pasting local file paths (e.g. /Users/.../mockup.html or file:///Users/.../mockup.html)
    if (trimmed.startsWith('/') || trimmed.startsWith('file://')) {
      const chatId = store.activeChatId;
      if (!chatId) {
        return { url: null, error: 'Open a chat to preview local HTML files.' };
      }
      let localPath = trimmed;
      if (localPath.startsWith('file://')) {
        try {
          localPath = decodeURIComponent(new URL(localPath).pathname);
        } catch {
          localPath = localPath.replace(/^file:\/\//, '');
        }
      }
      return { url: api.getChatFilePreviewUrl(chatId, localPath), error: null };
    }

    let candidate = trimmed;
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(candidate)) {
      if (
        /^localhost(?::|\/|$)/i.test(candidate) ||
        /^127\.0\.0\.1(?::|\/|$)/.test(candidate) ||
        /^0\.0\.0\.0(?::|\/|$)/.test(candidate) ||
        /^\[::1\](?::|\/|$)/.test(candidate)
      ) {
        candidate = `http://${candidate}`;
      } else {
        candidate = `https://${candidate}`;
      }
    }

    try {
      const parsed = new URL(candidate);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return { url: null, error: 'Only http:// and https:// URLs are supported.' };
      }
      return { url: parsed.toString(), error: null };
    } catch {
      return { url: null, error: 'Enter a valid URL (for example http://localhost:5173).' };
    }
  }

  function navigateTo(rawUrl: string, label?: string) {
    const { url, error } = normalizeUrl(rawUrl);
    if (error) {
      loadError = error;
      return;
    }
    if (!url) {
      goHome();
      return;
    }
    loadError = null;
    currentUrl = url;
    pageTitle = label ?? '';
    urlInput = formatAddressBarUrl(url);
    rememberBrowserState(chatKey, { url, label: label ?? '' });

    if (isElectron && webviewEl && webviewReady) {
      try {
        void webviewEl.loadURL(url);
      } catch {
        webviewEl.src = url;
      }
    } else if (!isElectron) {
      loading = true;
    }
  }

  function goHome() {
    currentUrl = '';
    urlInput = '';
    pageTitle = '';
    loading = false;
    loadError = null;
    canGoBack = false;
    canGoForward = false;
    chatBrowserStates.delete(chatKey);
  }

  function openHtmlFile(file: ChatMarkdownFile) {
    const chatId = store.activeChatId;
    if (!chatId) return;
    const previewUrl = api.getChatFilePreviewUrl(chatId, file.path);
    navigateTo(previewUrl, file.name);
  }

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = urlInput.trim();
    if (!trimmed) {
      goHome();
      return;
    }
    // If user didn't edit a local file path currently displayed in the bar, reload it.
    if (currentUrl && trimmed === formatAddressBarUrl(currentUrl)) {
      reloadPage();
      return;
    }
    navigateTo(trimmed);
  }

  function reloadPage() {
    if (!currentUrl) return;
    loadError = null;
    if (isElectron && webviewEl) {
      if (loading) {
        webviewEl.stop();
      } else {
        webviewEl.reload();
      }
    } else {
      loading = true;
      frameReloadKey += 1;
    }
  }

  function handleBack() {
    if (isElectron && webviewEl && webviewEl.canGoBack()) {
      webviewEl.goBack();
    }
  }

  function handleForward() {
    if (isElectron && webviewEl && webviewEl.canGoForward()) {
      webviewEl.goForward();
    }
  }

  function openExternally() {
    if (!currentUrl) return;
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(currentUrl);
    } else {
      window.open(currentUrl, '_blank', 'noopener,noreferrer');
    }
  }

  function syncWebviewNavState() {
    if (!webviewEl) return;
    try {
      canGoBack = webviewEl.canGoBack();
      canGoForward = webviewEl.canGoForward();
    } catch {
      canGoBack = false;
      canGoForward = false;
    }
  }

  // React to store.openInBrowser(...) requests
  $effect(() => {
    const seq = store.browserNavSeq;
    const targetUrl = store.browserUrl;
    const targetLabel = store.browserLabel;
    if (seq > 0 && seq !== lastAppliedNavSeq && targetUrl) {
      lastAppliedNavSeq = seq;
      untrack(() => {
        navigateTo(targetUrl, targetLabel || undefined);
      });
    }
  });

  // Restore per-chat browser URL when switching chats
  $effect(() => {
    const key = chatKey;
    if (key === prevChatKey) return;
    prevChatKey = key;
    untrack(() => {
      const saved = chatBrowserStates.get(key);
      if (saved) {
        currentUrl = saved.url;
        pageTitle = saved.label;
        urlInput = formatAddressBarUrl(saved.url);
        loadError = null;
      } else if (store.browserNavSeq === lastAppliedNavSeq) {
        currentUrl = '';
        pageTitle = '';
        urlInput = '';
        loading = false;
        loadError = null;
        canGoBack = false;
        canGoForward = false;
      }
    });
  });

  // Listen for target="_blank" links from Electron webview
  $effect(() => {
    if (!isElectron || !window.clankers?.onViewerOpenUrl) return;
    return window.clankers.onViewerOpenUrl((url: string) => {
      if (store.contextDrawerOpen && store.contextDrawerTab === 'browser') {
        navigateTo(url);
      }
    });
  });

  // Mount and manage Electron <webview> when a URL is active
  $effect(() => {
    if (!isElectron) return;
    const host = webviewHostEl;
    const url = currentUrl;
    if (!host || !url) {
      if (webviewEl) {
        webviewEl.remove();
        webviewEl = null;
        webviewReady = false;
      }
      return;
    }

    if (webviewEl && webviewEl.parentElement === host) {
      try {
        const active = webviewReady ? webviewEl.getURL() : webviewEl.src;
        if (active !== url) {
          if (webviewReady) {
            void webviewEl.loadURL(url);
          } else {
            webviewEl.src = url;
          }
        }
      } catch {
        webviewEl.src = url;
      }
      return;
    }

    const wv = document.createElement('webview') as ElectronWebviewElement;
    wv.className = 'browser-webview';
    wv.setAttribute('partition', 'persist:clankers-browser');
    wv.setAttribute('allowpopups', '');
    wv.src = url;

    const onDomReady = () => {
      webviewReady = true;
      syncWebviewNavState();
    };
    const onStartLoading = () => {
      loading = true;
      loadError = null;
    };
    const onStopLoading = () => {
      loading = false;
      syncWebviewNavState();
    };
    const onDidNavigate = (ev: Event) => {
      const navUrl = (ev as Event & { url?: string }).url;
      if (navUrl) {
        currentUrl = navUrl;
        urlInput = formatAddressBarUrl(navUrl);
        rememberBrowserState(chatKey, { url: navUrl, label: pageTitle });
      }
      syncWebviewNavState();
    };
    const onTitleUpdated = (ev: Event) => {
      const title = (ev as Event & { title?: string }).title;
      if (title) pageTitle = title;
    };
    const onFailLoad = (ev: Event) => {
      const failEv = ev as Event & {
        errorCode?: number;
        errorDescription?: string;
        isMainFrame?: boolean;
      };
      // -3 is ERR_ABORTED (normal when navigating away mid-load)
      if (failEv.isMainFrame === false || failEv.errorCode === -3) return;
      loading = false;
      loadError = failEv.errorDescription || 'Failed to load page.';
    };

    wv.addEventListener('dom-ready', onDomReady);
    wv.addEventListener('did-start-loading', onStartLoading);
    wv.addEventListener('did-stop-loading', onStopLoading);
    wv.addEventListener('did-navigate', onDidNavigate);
    wv.addEventListener('did-navigate-in-page', onDidNavigate);
    wv.addEventListener('page-title-updated', onTitleUpdated);
    wv.addEventListener('did-fail-load', onFailLoad);

    host.replaceChildren(wv);
    webviewEl = wv;
    webviewReady = false;

    return () => {
      wv.removeEventListener('dom-ready', onDomReady);
      wv.removeEventListener('did-start-loading', onStartLoading);
      wv.removeEventListener('did-stop-loading', onStopLoading);
      wv.removeEventListener('did-navigate', onDidNavigate);
      wv.removeEventListener('did-navigate-in-page', onDidNavigate);
      wv.removeEventListener('page-title-updated', onTitleUpdated);
      wv.removeEventListener('did-fail-load', onFailLoad);
      wv.remove();
      if (webviewEl === wv) {
        webviewEl = null;
        webviewReady = false;
      }
    };
  });
</script>

<div class="browser-panel">
  <div class="browser-toolbar">
    <div class="browser-nav-btns">
      {#if isElectron}
        <button
          type="button"
          class="nav-btn"
          onclick={handleBack}
          disabled={!canGoBack}
          aria-label="Back"
          title="Back"
        >
          <ArrowLeft size={13} aria-hidden="true" />
        </button>
        <button
          type="button"
          class="nav-btn"
          onclick={handleForward}
          disabled={!canGoForward}
          aria-label="Forward"
          title="Forward"
        >
          <ArrowRight size={13} aria-hidden="true" />
        </button>
      {/if}
      <button
        type="button"
        class="nav-btn"
        onclick={reloadPage}
        disabled={!currentUrl}
        aria-label={loading ? 'Stop loading' : 'Reload page'}
        title={loading ? 'Stop' : 'Reload'}
      >
        {#if loading}
          <X size={13} aria-hidden="true" />
        {:else}
          <RotateCw size={13} aria-hidden="true" />
        {/if}
      </button>
      {#if currentUrl}
        <button
          type="button"
          class="nav-btn"
          onclick={goHome}
          aria-label="Browser home"
          title="Home & chat HTML files"
        >
          <Home size={13} aria-hidden="true" />
        </button>
      {/if}
    </div>

    <form class="address-form" onsubmit={handleSubmit}>
      <Globe size={12} class="address-icon" aria-hidden="true" />
      <input
        type="text"
        class="address-input"
        bind:value={urlInput}
        placeholder="Enter URL (e.g. localhost:5173 or https://...)"
        aria-label="Browser address"
        spellcheck="false"
        autocomplete="off"
      />
    </form>

    {#if currentUrl}
      <button
        type="button"
        class="nav-btn"
        onclick={openExternally}
        aria-label="Open in system browser"
        title="Open in system browser"
      >
        <ExternalLink size={13} aria-hidden="true" />
      </button>
    {/if}
  </div>

  {#if loading}
    <div class="loading-bar" aria-hidden="true"></div>
  {/if}

  {#if loadError}
    <div class="browser-error" role="alert">
      <AlertCircle size={13} aria-hidden="true" />
      <span>{loadError}</span>
    </div>
  {/if}

  <div class="browser-stage">
    {#if currentUrl}
      {#if isElectron}
        <div class="browser-webview-host" bind:this={webviewHostEl}></div>
      {:else}
        {#key `${currentUrl}-${frameReloadKey}`}
          <iframe
            class="browser-iframe"
            src={currentUrl}
            sandbox={iframeSandbox}
            title={pageTitle || `Browser view of ${formatAddressBarUrl(currentUrl)}`}
            onload={() => (loading = false)}
          ></iframe>
        {/key}
      {/if}
    {:else}
      <div class="browser-home">
        <div class="browser-home-inner">
          <div class="home-hero">
            <span class="home-icon" aria-hidden="true">
              <Globe size={20} />
            </span>
            <h2 class="home-title">In-App Browser</h2>
            <p class="home-sub">
              Open a local dev server, web page, or interactive HTML mockup side-by-side with your chat.
            </p>
          </div>

          {#if chatHtmlFiles.length > 0}
            <section class="home-section" aria-label="HTML files in this chat">
              <h3 class="section-heading">HTML mockups in this chat</h3>
              <ul class="html-file-list">
                {#each chatHtmlFiles as file (file.path)}
                  <li>
                    <button
                      type="button"
                      class="html-file-btn"
                      onclick={() => openHtmlFile(file)}
                      title={file.resolved_path}
                    >
                      <FileCode size={14} class="html-file-icon" aria-hidden="true" />
                      <span class="html-file-meta">
                        <span class="html-file-name">{file.name}</span>
                        <span class="html-file-path">{file.display_path}</span>
                      </span>
                    </button>
                  </li>
                {/each}
              </ul>
            </section>
          {/if}

          <section class="home-section" aria-label="Quick links">
            <h3 class="section-heading">Quick open</h3>
            <div class="quick-links">
              <button
                type="button"
                class="quick-chip"
                onclick={() => navigateTo('http://localhost:5173')}
              >
                localhost:5173
              </button>
              <button
                type="button"
                class="quick-chip"
                onclick={() => navigateTo('http://localhost:3000')}
              >
                localhost:3000
              </button>
              <button
                type="button"
                class="quick-chip"
                onclick={() => navigateTo('http://localhost:8080')}
              >
                localhost:8080
              </button>
            </div>
          </section>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .browser-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-surface);
  }

  .browser-toolbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .browser-nav-btns {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .nav-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .nav-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .address-form {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-base, var(--bg-elevated));
    transition: border-color 0.12s ease;
  }

  .address-form:focus-within {
    border-color: var(--accent);
  }

  .address-form :global(.address-icon) {
    color: var(--text-tertiary);
    flex-shrink: 0;
  }

  .address-input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    outline: none;
  }

  .address-input::placeholder {
    color: var(--text-tertiary);
    font-family: inherit;
  }

  .loading-bar {
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--accent), transparent);
    animation: browser-load 1.1s ease-in-out infinite;
    flex-shrink: 0;
  }

  @keyframes browser-load {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(100%);
    }
  }

  .browser-error {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    font-size: 11.5px;
    color: var(--danger, #f87171);
    background: color-mix(in srgb, var(--danger, #f87171) 10%, transparent);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .browser-stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
  }

  .browser-webview-host,
  .browser-iframe {
    flex: 1;
    width: 100%;
    height: 100%;
    border: none;
    background: #ffffff;
  }

  .browser-webview-host {
    display: flex;
  }

  .browser-webview-host :global(.browser-webview) {
    flex: 1;
    width: 100%;
    height: 100%;
    border: none;
  }

  .browser-home {
    flex: 1;
    overflow-y: auto;
    padding: 28px 18px;
    display: flex;
    justify-content: center;
  }

  .browser-home-inner {
    width: 100%;
    max-width: 420px;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }

  .home-hero {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }

  .home-icon {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    background: var(--bg-elevated, rgba(128, 128, 128, 0.1));
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .home-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .home-sub {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .home-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .section-heading {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-tertiary);
  }

  .html-file-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .html-file-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated, transparent);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: border-color 0.12s ease, background 0.12s ease;
  }

  .html-file-btn:hover {
    background: var(--bg-hover);
    border-color: var(--border-default);
  }

  .html-file-btn :global(.html-file-icon) {
    color: var(--accent);
    flex-shrink: 0;
  }

  .html-file-meta {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .html-file-name {
    font-size: 12.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .html-file-path {
    font-size: 11px;
    color: var(--text-tertiary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .quick-links {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .quick-chip {
    padding: 5px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    cursor: pointer;
    transition: color 0.12s ease, background 0.12s ease, border-color 0.12s ease;
  }

  .quick-chip:hover {
    color: var(--text-primary);
    background: var(--bg-hover);
    border-color: var(--border-default);
  }
</style>
