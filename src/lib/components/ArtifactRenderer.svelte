<script lang="ts">
  import {
    RefreshCw,
    Copy,
    ExternalLink,
    Trash2,
    ListTree,
    Code2,
    Eye,
    FileText,
    AlertTriangle
  } from 'lucide-svelte';
  import WebViewer from './WebViewer.svelte';
  import { store } from '../stores/app.svelte';
  import { api, resolveAttachmentUrl, resolvePreviewUrl } from '../api';
  import {
    renderMarkdown,
    extractMarkdownHeadings,
    handleMarkdownClickEvent
  } from '../markdown';
  import type { Artifact, Attachment } from '../types';

  interface Props {
    artifact?: Artifact | null;
    attachment?: Attachment | null;
    dragging?: boolean;
  }

  let { artifact = null, attachment = null, dragging = false }: Props = $props();

  let viewMode = $state<'rendered' | 'raw'>('rendered');
  let prettyJson = $state(true);
  let outlineOpen = $state(true);
  let refreshing = $state(false);
  let attachmentText = $state<string | null>(null);
  let attachmentLoading = $state(false);
  let attachmentError = $state<string | null>(null);
  let docScrollEl: HTMLDivElement | undefined = $state();

  let lastItemKey = $state<string | null>(null);

  $effect(() => {
    const key = artifact ? `art:${artifact.id}` : attachment ? `att:${attachment.id}` : null;
    if (key !== lastItemKey) {
      lastItemKey = key;
      viewMode = 'rendered';
      prettyJson = true;
      attachmentText = null;
      attachmentError = null;
    }
  });

  // Load text-like attachments on demand
  const isPdfAttachment = $derived(
    Boolean(attachment && (attachment.mime === 'application/pdf' || /\.pdf$/i.test(attachment.original_name)))
  );
  const isMarkdownAttachment = $derived(
    Boolean(attachment && /\.(md|markdown|mdx)$/i.test(attachment.original_name))
  );
  const isTextLikeAttachment = $derived.by(() => {
    if (!attachment || isPdfAttachment) return false;
    if (attachment.mime.startsWith('text/') || attachment.mime.includes('json') || attachment.mime.includes('xml')) {
      return true;
    }
    return /\.(md|markdown|txt|json|csv|ts|tsx|js|jsx|rs|py|go|css|html|xml|yml|yaml|toml|sh|sql|svelte)$/i.test(
      attachment.original_name
    );
  });

  $effect(() => {
    const att = attachment;
    if (!att || !isTextLikeAttachment) return;
    let cancelled = false;
    attachmentLoading = true;
    attachmentError = null;
    api
      .fetchAttachmentText(att.url)
      .then((txt) => {
        if (!cancelled) attachmentText = txt;
      })
      .catch((e: any) => {
        if (!cancelled) attachmentError = e?.message || 'Failed to load file';
      })
      .finally(() => {
        if (!cancelled) attachmentLoading = false;
      });
    return () => {
      cancelled = true;
    };
  });

  const resolvedPreviewUrl = $derived(
    artifact ? resolvePreviewUrl(artifact.preview_url) : null
  );

  const webTargetUrl = $derived.by(() => {
    if (!artifact) return null;
    if (artifact.source_type === 'url' && artifact.url) return artifact.url;
    return resolvedPreviewUrl;
  });

  const isWebsiteArtifact = $derived(artifact?.kind === 'website');
  const isHtmlOrSvg = $derived(artifact?.kind === 'html' || artifact?.kind === 'svg');
  const isMarkdown = $derived(artifact?.kind === 'markdown');
  const isJson = $derived(artifact?.kind === 'json');
  const isFileBacked = $derived(
    artifact?.source_type === 'file' || artifact?.source_type === 'directory'
  );

  const needsCodeView = $derived(
    viewMode === 'raw' ||
      (!isMarkdown && !isHtmlOrSvg && !isWebsiteArtifact && !isMarkdownAttachment)
  );

  const headings = $derived(
    viewMode === 'rendered' && isMarkdown && artifact?.content
      ? extractMarkdownHeadings(artifact.content)
      : []
  );

  const renderedMarkdownHtml = $derived.by(() => {
    if (viewMode !== 'rendered') return '';
    if (isMarkdown && artifact?.content) {
      return renderMarkdown(artifact.content);
    }
    if (isMarkdownAttachment && attachmentText) {
      return renderMarkdown(attachmentText);
    }
    return '';
  });

  const formattedCodeText = $derived.by(() => {
    if (!needsCodeView) return '';
    const raw = artifact?.content ?? attachmentText ?? '';
    if (isJson && prettyJson && raw.trim()) {
      try {
        return JSON.stringify(JSON.parse(raw), null, 2);
      } catch {
        return raw;
      }
    }
    return raw;
  });

  const codeLines = $derived(formattedCodeText ? formattedCodeText.split('\n') : []);

  async function handleRefresh() {
    if (!artifact || refreshing) return;
    refreshing = true;
    try {
      await store.refreshArtifactInViewer(artifact.id);
    } finally {
      refreshing = false;
    }
  }

  function handleCopy() {
    const text =
      artifact?.content ??
      artifact?.url ??
      artifact?.file_path ??
      attachmentText ??
      '';
    if (!text) return;
    store.copyText(text, 'Copied to clipboard');
  }

  function scrollToHeading(id: string) {
    if (!docScrollEl) return;
    const el = docScrollEl.querySelector<HTMLElement>(`#${CSS.escape(id)}`);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }

  function onDocClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onAnchor: (id) => scrollToHeading(id),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) {
          void store.openExternalUrl(href);
        } else {
          store.openUrlInViewer(href);
        }
      }
    });
  }
</script>

{#if artifact}
  <div class="artifact-view">
    <div class="art-toolbar">
      <div class="tb-left">
        <span class="kind-pill">{artifact.kind}</span>
        <span class="tb-title" title={artifact.title}>{artifact.title}</span>
        {#if artifact.file_path}
          <span class="tb-sub" title={artifact.file_path}>
            {artifact.file_path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')}
          </span>
        {/if}
      </div>

      <div class="tb-actions">
        {#if isMarkdown || isHtmlOrSvg || (isWebsiteArtifact && artifact.content)}
          <div class="seg-toggle" role="group" aria-label="View mode">
            <button
              type="button"
              class="seg-btn"
              class:active={viewMode === 'rendered'}
              onclick={() => (viewMode = 'rendered')}
            >
              <Eye size={12} />
              <span>{isMarkdown ? 'Rendered' : 'Preview'}</span>
            </button>
            <button
              type="button"
              class="seg-btn"
              class:active={viewMode === 'raw'}
              onclick={() => (viewMode = 'raw')}
            >
              <Code2 size={12} />
              <span>{isMarkdown ? 'Raw' : 'Source'}</span>
            </button>
          </div>
        {/if}

        {#if isMarkdown && viewMode === 'rendered' && headings.length > 1}
          <button
            type="button"
            class="tb-icon-btn"
            class:active={outlineOpen}
            onclick={() => (outlineOpen = !outlineOpen)}
            title="Toggle outline"
            aria-label="Toggle outline"
          >
            <ListTree size={14} />
          </button>
        {/if}

        {#if isJson}
          <button
            type="button"
            class="tb-text-btn"
            onclick={() => (prettyJson = !prettyJson)}
          >
            {prettyJson ? 'Raw JSON' : 'Pretty JSON'}
          </button>
        {/if}

        {#if isFileBacked}
          <button
            type="button"
            class="tb-icon-btn"
            onclick={handleRefresh}
            disabled={refreshing}
            title="Refresh from disk"
            aria-label="Refresh from disk"
          >
            <RefreshCw size={14} class={refreshing ? 'spin' : ''} />
          </button>
        {/if}

        {#if artifact.content || artifact.url}
          <button
            type="button"
            class="tb-icon-btn"
            onclick={handleCopy}
            title="Copy content"
            aria-label="Copy content"
          >
            <Copy size={14} />
          </button>
        {/if}

        {#if webTargetUrl}
          <button
            type="button"
            class="tb-icon-btn"
            onclick={() => store.openExternalUrl(webTargetUrl)}
            title="Open in default browser"
            aria-label="Open in default browser"
          >
            <ExternalLink size={14} />
          </button>
        {/if}

        <button
          type="button"
          class="tb-icon-btn danger"
          onclick={() => store.deleteArtifact(artifact.id)}
          title="Delete artifact"
          aria-label="Delete artifact"
        >
          <Trash2 size={14} />
        </button>
      </div>
    </div>

    {#if artifact.truncated}
      <div class="trunc-banner">
        <AlertTriangle size={14} />
        <span>
          File preview truncated to 512 KB
          {#if artifact.file_size}
            (total {(artifact.file_size / 1024).toFixed(0)} KB)
          {/if}.
        </span>
      </div>
    {/if}

    <div class="art-body">
      {#if (isWebsiteArtifact || isHtmlOrSvg) && viewMode === 'rendered'}
        {#if webTargetUrl}
          <WebViewer
            url={webTargetUrl}
            title={artifact.title}
            {dragging}
            editableUrl={artifact.source_type === 'url'}
          />
        {:else if isHtmlOrSvg && artifact.content}
          <iframe
            title={artifact.title}
            srcdoc={artifact.content}
            sandbox="allow-scripts allow-forms"
            class="inline-preview-frame"
            class:no-pointer={dragging}
          ></iframe>
        {:else}
          <div class="empty-msg">No preview URL available for this artifact.</div>
        {/if}
      {:else if isMarkdown && viewMode === 'rendered'}
        <div class="md-layout">
          {#if outlineOpen && headings.length > 1}
            <nav class="toc-rail" aria-label="Document outline">
              <div class="toc-title">Outline</div>
              {#each headings as h (h.id)}
                <button
                  type="button"
                  class="toc-link"
                  style:padding-left={`${8 + Math.max(0, h.level - 1) * 10}px`}
                  onclick={() => scrollToHeading(h.id)}
                  title={h.text}
                >
                  {h.text}
                </button>
              {/each}
            </nav>
          {/if}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="doc-scroll selectable" bind:this={docScrollEl} onclick={onDocClick}>
            {#if artifact.content == null && isFileBacked}
              <div class="empty-msg">Loading document…</div>
            {:else}
              <article class="md-content spec-article">
                {@html renderedMarkdownHtml}
              </article>
            {/if}
          </div>
        </div>
      {:else}
        <div class="code-scroll selectable">
          {#if artifact.content == null && isFileBacked}
            <div class="empty-msg">Loading file…</div>
          {:else if codeLines.length === 0}
            <div class="empty-msg">Empty file.</div>
          {:else}
            <table class="code-table">
              <tbody>
                {#each codeLines as line, idx}
                  <tr>
                    <td class="ln">{idx + 1}</td>
                    <td class="lc">{line || ' '}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        </div>
      {/if}
    </div>
  </div>
{:else if attachment}
  <div class="artifact-view">
    <div class="art-toolbar">
      <div class="tb-left">
        <span class="kind-pill">file</span>
        <span class="tb-title" title={attachment.original_name}>{attachment.original_name}</span>
      </div>
      <div class="tb-actions">
        {#if attachmentText}
          <button
            type="button"
            class="tb-icon-btn"
            onclick={handleCopy}
            title="Copy content"
            aria-label="Copy content"
          >
            <Copy size={14} />
          </button>
        {/if}
        <button
          type="button"
          class="tb-icon-btn"
          onclick={() => store.openExternalUrl(resolveAttachmentUrl(attachment.url))}
          title="Open externally"
          aria-label="Open externally"
        >
          <ExternalLink size={14} />
        </button>
      </div>
    </div>

    <div class="art-body">
      {#if isPdfAttachment}
        <iframe
          src={resolveAttachmentUrl(attachment.url)}
          title={attachment.original_name}
          class="inline-preview-frame"
          class:no-pointer={dragging}
        ></iframe>
      {:else if isTextLikeAttachment}
        {#if attachmentLoading}
          <div class="empty-msg">Loading file…</div>
        {:else if attachmentError}
          <div class="empty-msg">{attachmentError}</div>
        {:else if isMarkdownAttachment}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="doc-scroll selectable" bind:this={docScrollEl} onclick={onDocClick}>
            <article class="md-content spec-article">
              {@html renderedMarkdownHtml}
            </article>
          </div>
        {:else}
          <div class="code-scroll selectable">
            <table class="code-table">
              <tbody>
                {#each codeLines as line, idx}
                  <tr>
                    <td class="ln">{idx + 1}</td>
                    <td class="lc">{line || ' '}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      {:else}
        <div class="binary-fallback">
          <FileText size={32} />
          <div class="bf-name">{attachment.original_name}</div>
          <div class="bf-sub">{attachment.mime} · {(attachment.size / 1024).toFixed(1)} KB</div>
          <button
            type="button"
            class="bf-btn"
            onclick={() => store.openExternalUrl(resolveAttachmentUrl(attachment.url))}
          >
            <ExternalLink size={14} />
            <span>Open File</span>
          </button>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .artifact-view {
    display: flex;
    flex-direction: column;
    flex: 1;
    width: 100%;
    min-width: 0;
    height: 100%;
    min-height: 0;
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  .art-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-sidebar);
    flex-shrink: 0;
  }

  .tb-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .kind-pill {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .tb-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tb-sub {
    font-size: 11px;
    color: var(--text-muted);
    font-family: var(--font-mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tb-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .seg-toggle {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .seg-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
    transition: background-color 0.12s ease, color 0.12s ease;
  }

  .seg-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .tb-text-btn {
    padding: 4px 8px;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 600;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .tb-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: background-color 0.12s ease, color 0.12s ease;
  }

  .tb-icon-btn:hover,
  .tb-icon-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tb-icon-btn.danger:hover {
    color: var(--danger);
  }

  .trunc-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    font-size: 12px;
    background: rgba(245, 158, 11, 0.13);
    border-bottom: 1px solid rgba(245, 158, 11, 0.28);
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .art-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .md-layout {
    display: flex;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  .toc-rail {
    width: 190px;
    flex-shrink: 0;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-sidebar);
    padding: 12px 8px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toc-title {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
    padding: 0 8px 8px;
  }

  .toc-link {
    text-align: left;
    font-size: 12px;
    color: var(--text-secondary);
    padding: 4px 8px;
    border-radius: 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .toc-link:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .doc-scroll {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 22px 26px 40px;
  }

  .spec-article {
    max-width: 760px;
    margin: 0 auto;
    font-size: 14px;
    line-height: 1.65;
  }

  .code-scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 0;
    font-family: var(--font-mono);
    font-size: 12.5px;
    line-height: 1.55;
  }

  .code-table {
    border-collapse: collapse;
    width: 100%;
  }

  .ln {
    width: 1%;
    min-width: 44px;
    padding: 0 12px;
    text-align: right;
    color: var(--text-muted);
    user-select: none;
    vertical-align: top;
    border-right: 1px solid var(--border-subtle);
  }

  .lc {
    padding: 0 14px;
    white-space: pre;
    color: var(--text-primary);
  }

  .inline-preview-frame {
    display: block;
    flex: 1;
    min-height: 0;
    width: 100%;
    height: 100%;
    border: none;
    background: #ffffff;
  }

  .inline-preview-frame.no-pointer {
    pointer-events: none;
  }

  .empty-msg {
    padding: 32px;
    text-align: center;
    color: var(--text-secondary);
    font-size: 13px;
  }

  .binary-fallback {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text-secondary);
    padding: 32px;
  }

  .bf-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .bf-sub {
    font-size: 12px;
    color: var(--text-muted);
  }

  .bf-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding: 7px 14px;
    border-radius: 9px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 13px;
    font-weight: 600;
  }

  :global(.spin) {
    animation: spin-icon 0.8s linear infinite;
  }

  @keyframes spin-icon {
    to {
      transform: rotate(360deg);
    }
  }
</style>
