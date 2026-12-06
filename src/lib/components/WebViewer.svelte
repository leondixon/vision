<script lang="ts">
  import {
    ArrowLeft,
    ArrowRight,
    RotateCw,
    X,
    ExternalLink,
    Globe,
    AlertTriangle
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { ElectronWebviewElement } from '../types';

  interface Props {
    url: string;
    title?: string;
    dragging?: boolean;
    editableUrl?: boolean;
    onNavigate?: (url: string) => void;
    onTitleChange?: (title: string) => void;
  }

  let {
    url,
    title = 'Website',
    dragging = false,
    editableUrl = true,
    onNavigate,
    onTitleChange
  }: Props = $props();

  const isElectron = $derived(
    typeof window !== 'undefined' && Boolean(window.clankers?.isElectron)
  );

  let currentUrl = $state('');
  let urlInput = $state('');
  let loading = $state(false);
  let canGoBack = $state(false);
  let canGoForward = $state(false);
  let loadError = $state<string | null>(null);
  let iframeKey = $state(0);
  let webviewEl = $state<ElectronWebviewElement | null>(null);
  let webviewReady = false;
  let pendingLoadUrl: string | null = null;
  let lastPropUrl = '';

  const isLocalPreview = $derived.by(() => {
    try {
      const u = new URL(currentUrl || url);
      return u.hostname === '127.0.0.1' || u.hostname === 'localhost';
    } catch {
      return false;
    }
  });

  function navigateWebview(target: string) {
    if (!isElectron || !webviewEl) return;
    if (!webviewReady) {
      if (!webviewEl.getAttribute('src')) {
        webviewEl.setAttribute('src', target);
      } else {
        pendingLoadUrl = target;
      }
      return;
    }
    try {
      if (webviewEl.getURL?.() !== target) {
        void webviewEl.loadURL(target);
      }
    } catch {
      pendingLoadUrl = target;
    }
  }

  $effect(() => {
    const target = url;
    if (!target || target === lastPropUrl) return;
    lastPropUrl = target;
    if (target === currentUrl) return;
    currentUrl = target;
    urlInput = target;
    loadError = null;
    navigateWebview(target);
  });

  function normalizeAddress(raw: string): string | null {
    let s = raw.trim();
    if (!s) return null;
    if (!/^https?:\/\//i.test(s)) {
      if (/^(localhost|127\.0\.0\.1)(:\d+)?(\/|$)/i.test(s)) {
        s = `http://${s}`;
      } else {
        s = `https://${s}`;
      }
    }
    try {
      const parsed = new URL(s);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return null;
      }
      return parsed.toString();
    } catch {
      return null;
    }
  }

  function navigateToInput() {
    const normalized = normalizeAddress(urlInput);
    if (!normalized) {
      store.showToast('Enter a valid http:// or https:// URL');
      return;
    }
    loadError = null;
    currentUrl = normalized;
    urlInput = normalized;
    lastPropUrl = normalized;
    onNavigate?.(normalized);
    if (isElectron && webviewEl) {
      navigateWebview(normalized);
    } else {
      iframeKey += 1;
    }
  }

  function goBack() {
    if (isElectron && webviewEl && canGoBack) {
      try {
        webviewEl.goBack();
      } catch {
        // ignore
      }
    }
  }

  function goForward() {
    if (isElectron && webviewEl && canGoForward) {
      try {
        webviewEl.goForward();
      } catch {
        // ignore
      }
    }
  }

  function reloadOrStop() {
    if (isElectron && webviewEl) {
      try {
        if (loading) {
          webviewEl.stop();
        } else {
          loadError = null;
          webviewEl.reload();
        }
      } catch {
        // ignore
      }
    } else {
      loadError = null;
      iframeKey += 1;
    }
  }

  function syncNavFlags(wv: ElectronWebviewElement) {
    try {
      canGoBack = Boolean(wv.canGoBack?.());
      canGoForward = Boolean(wv.canGoForward?.());
    } catch {
      canGoBack = false;
      canGoForward = false;
    }
  }

  function attachWebview(node: HTMLElement) {
    const wv = node as unknown as ElectronWebviewElement;
    webviewEl = wv;
    webviewReady = false;
    pendingLoadUrl = null;

    const onDomReady = () => {
      webviewReady = true;
      syncNavFlags(wv);
      if (pendingLoadUrl) {
        const nextUrl = pendingLoadUrl;
        pendingLoadUrl = null;
        try {
          if (wv.getURL?.() !== nextUrl) {
            void wv.loadURL(nextUrl);
          }
        } catch {
          // ignore
        }
      }
    };
    const onStart = () => {
      loading = true;
      loadError = null;
    };
    const onStop = () => {
      loading = false;
      syncNavFlags(wv);
    };
    const onNav = (e: Event) => {
      const ev = e as Event & { url?: string };
      if (ev.url) {
        currentUrl = ev.url;
        urlInput = ev.url;
        lastPropUrl = ev.url;
        onNavigate?.(ev.url);
      }
      syncNavFlags(wv);
    };
    const onTitle = (e: Event) => {
      const ev = e as Event & { title?: string };
      if (ev.title) {
        onTitleChange?.(ev.title);
      }
    };
    const onFail = (e: Event) => {
      const ev = e as Event & {
        errorCode?: number;
        errorDescription?: string;
        isMainFrame?: boolean;
      };
      if (ev.errorCode === -3) return; // ERR_ABORTED on normal redirects
      if (ev.isMainFrame === false) return;
      loading = false;
      loadError = ev.errorDescription || `Failed to load page (code ${ev.errorCode ?? 'unknown'})`;
    };

    wv.addEventListener('dom-ready', onDomReady);
    wv.addEventListener('did-start-loading', onStart);
    wv.addEventListener('did-stop-loading', onStop);
    wv.addEventListener('did-navigate', onNav);
    wv.addEventListener('did-navigate-in-page', onNav);
    wv.addEventListener('page-title-updated', onTitle);
    wv.addEventListener('did-fail-load', onFail);

    const startUrl = currentUrl || url;
    if (startUrl) {
      wv.setAttribute('src', startUrl);
    }

    return {
      destroy() {
        wv.removeEventListener('dom-ready', onDomReady);
        wv.removeEventListener('did-start-loading', onStart);
        wv.removeEventListener('did-stop-loading', onStop);
        wv.removeEventListener('did-navigate', onNav);
        wv.removeEventListener('did-navigate-in-page', onNav);
        wv.removeEventListener('page-title-updated', onTitle);
        wv.removeEventListener('did-fail-load', onFail);
        webviewReady = false;
        pendingLoadUrl = null;
        if (webviewEl === wv) webviewEl = null;
      }
    };
  }
</script>

<div class="web-viewer">
  <div class="nav-bar">
    {#if isElectron}
      <button
        type="button"
        class="nav-btn"
        disabled={!canGoBack}
        onclick={goBack}
        title="Back"
        aria-label="Back"
      >
        <ArrowLeft size={14} />
      </button>
      <button
        type="button"
        class="nav-btn"
        disabled={!canGoForward}
        onclick={goForward}
        title="Forward"
        aria-label="Forward"
      >
        <ArrowRight size={14} />
      </button>
    {/if}
    <button
      type="button"
      class="nav-btn"
      onclick={reloadOrStop}
      title={loading ? 'Stop loading' : 'Reload'}
      aria-label={loading ? 'Stop loading' : 'Reload'}
    >
      {#if loading}
        <X size={14} />
      {:else}
        <RotateCw size={14} />
      {/if}
    </button>

    <form
      class="url-form"
      onsubmit={(e) => {
        e.preventDefault();
        navigateToInput();
      }}
    >
      <Globe size={13} class="url-ico" />
      <input
        class="url-input selectable"
        type="text"
        bind:value={urlInput}
        readonly={!editableUrl}
        placeholder="https://example.com"
        aria-label="Website URL"
      />
    </form>

    <button
      type="button"
      class="nav-btn"
      onclick={() => store.openExternalUrl(currentUrl || url)}
      title="Open in default browser"
      aria-label="Open in default browser"
    >
      <ExternalLink size={14} />
    </button>
  </div>

  {#if loading}
    <div class="loading-bar" aria-hidden="true"></div>
  {/if}

  {#if !isElectron && !isLocalPreview}
    <div class="frame-notice">
      <span>Some external websites block iframe embedding in browser mode.</span>
      <button
        type="button"
        class="notice-btn"
        onclick={() => store.openExternalUrl(currentUrl || url)}
      >
        Open External
      </button>
    </div>
  {/if}

  {#if loadError}
    <div class="error-banner" role="alert">
      <AlertTriangle size={15} />
      <span class="err-msg">{loadError}</span>
      <button type="button" class="err-btn" onclick={reloadOrStop}>Retry</button>
      <button
        type="button"
        class="err-btn"
        onclick={() => store.openExternalUrl(currentUrl || url)}
      >
        Open External
      </button>
    </div>
  {/if}

  <div class="viewport" class:dragging>
    {#if isElectron}
      <webview
        use:attachWebview
        partition="persist:clankers-viewer"
        allowpopups={true}
        class="web-surface webview-surface"
      ></webview>
    {:else}
      {#key iframeKey}
        <iframe
          src={currentUrl || url}
          {title}
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
          class="web-surface iframe-surface"
        ></iframe>
      {/key}
    {/if}
  </div>
</div>

<style>
  .web-viewer {
    display: flex;
    flex-direction: column;
    flex: 1;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-chat);
  }

  .nav-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-sidebar);
    flex-shrink: 0;
  }

  .nav-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
    transition: background-color 0.12s ease, color 0.12s ease;
  }

  .nav-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .nav-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .url-form {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px;
    height: 28px;
    border-radius: 8px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .url-form:focus-within {
    border-color: var(--accent-border);
  }

  .url-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 12px;
    font-family: var(--font-mono);
  }

  .loading-bar {
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--accent-color), transparent);
    background-size: 50% 100%;
    animation: slide-load 1.1s linear infinite;
    flex-shrink: 0;
  }

  @keyframes slide-load {
    from {
      background-position: -100% 0;
    }
    to {
      background-position: 200% 0;
    }
  }

  .frame-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 12px;
    font-size: 11.5px;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .notice-btn,
  .err-btn {
    padding: 3px 9px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .error-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: rgba(229, 57, 69, 0.12);
    border-bottom: 1px solid rgba(229, 57, 69, 0.3);
    color: var(--text-strong);
    font-size: 12px;
    flex-shrink: 0;
  }

  .err-msg {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .viewport {
    position: relative;
    flex: 1;
    width: 100%;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
    background: #ffffff;
  }

  .viewport.dragging .web-surface {
    pointer-events: none;
  }

  .web-surface {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border: none;
    background: #ffffff;
  }

  .webview-surface {
    display: inline-flex;
  }

  .iframe-surface {
    display: block;
  }
</style>
