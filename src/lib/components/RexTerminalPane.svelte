<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    Terminal,
    RefreshCw,
    Plus,
    ExternalLink,
    X,
    Send,
    AlertTriangle,
    Globe,
    Check,
    CornerDownLeft,
    Ban,
    Code2,
    AlignLeft
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { api } from '../api';
  import type { RexBlockInfo } from '../types';

  type CaptureFormat = 'html' | 'text';
  type BlockPreset = 'claude' | 'agy' | 'zsh' | 'custom';

  const thread = $derived(store.activeThread);
  const threadId = $derived(
    store.activeViewerTab?.type === 'rex' && store.activeViewerTab.rexThreadId
      ? store.activeViewerTab.rexThreadId
      : (thread?.id ?? null)
  );
  const rexState = $derived(store.threadRexState);
  const blocks = $derived(rexState?.blocks ?? []);
  const selectedLabel = $derived.by(() => {
    if (store.activeRexBlockLabel && blocks.some((b) => b.label === store.activeRexBlockLabel)) {
      return store.activeRexBlockLabel;
    }
    return blocks[0]?.label ?? null;
  });
  const selectedBlock = $derived<RexBlockInfo | null>(
    selectedLabel ? (blocks.find((b) => b.label === selectedLabel) ?? null) : null
  );
  const sessionLabel = $derived(
    rexState?.session_label ||
      thread?.rex_session_label ||
      (thread?.slug ? `clankers-${thread.slug}` : 'Rex Session')
  );
  const isRexAvailable = $derived(
    rexState ? rexState.available : Boolean(store.rexStatus?.available)
  );

  // New block form state
  let newBlockOpen = $state(false);
  let blockPreset = $state<BlockPreset>('claude');
  let blockLabelDraft = $state('');
  let customCmdDraft = $state('');
  let spawningBlock = $state(false);

  // Capture viewport state
  let captureFormat = $state<CaptureFormat>('html');
  let captureContent = $state('');
  let captureLoading = $state(false);
  let captureError = $state<string | null>(null);
  let viewportEl: HTMLDivElement | undefined = $state();
  let autoScroll = $state(true);

  // Input bar state
  let inputDraft = $state('');
  let loadedInputDraftKey: string | null = null;
  let recordInThread = $state(false);
  let sendingInput = $state(false);

  const rexInputDraftKey = $derived(
    threadId && selectedLabel ? `rex-input:${threadId}:${selectedLabel}` : null
  );

  $effect(() => {
    const key = rexInputDraftKey;
    if (key !== loadedInputDraftKey) {
      if (loadedInputDraftKey) {
        store.setDraft(loadedInputDraftKey, untrack(() => inputDraft));
      }
      loadedInputDraftKey = key;
      inputDraft = key ? untrack(() => store.getDraft(key)) : '';
    }
  });

  // Tablist refs for arrow-key navigation
  let tabRefs: Record<string, HTMLButtonElement | undefined> = {};

  const ALLOWED_TAGS = new Set([
    'PRE',
    'CODE',
    'SPAN',
    'DIV',
    'BR',
    'B',
    'STRONG',
    'I',
    'EM',
    'U',
    'S',
    'DEL',
    'A',
    'P'
  ]);
  const ALLOWED_STYLE_PROPS = new Set([
    'color',
    'background-color',
    'background',
    'font-weight',
    'font-style',
    'text-decoration',
    'opacity'
  ]);

  function sanitizeStyle(rawStyle: string): string {
    const safeParts: string[] = [];
    for (const decl of rawStyle.split(';')) {
      const idx = decl.indexOf(':');
      if (idx === -1) continue;
      const prop = decl.slice(0, idx).trim().toLowerCase();
      const val = decl.slice(idx + 1).trim();
      if (!ALLOWED_STYLE_PROPS.has(prop)) continue;
      if (!val || /url\s*\(|expression\s*\(|javascript:|@import/i.test(val)) continue;
      safeParts.push(`${prop}: ${val}`);
    }
    return safeParts.join('; ');
  }

  function sanitizeTerminalHtml(rawHtml: string): string {
    if (!rawHtml) return '';
    if (typeof DOMParser === 'undefined') {
      return rawHtml
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;');
    }
    const parser = new DOMParser();
    const doc = parser.parseFromString(rawHtml, 'text/html');

    function cleanNode(node: Node): Node | null {
      if (node.nodeType === Node.TEXT_NODE) {
        return doc.createTextNode(node.textContent ?? '');
      }
      if (node.nodeType !== Node.ELEMENT_NODE) {
        return null;
      }
      const el = node as Element;
      const tag = el.tagName.toUpperCase();
      if (
        tag === 'SCRIPT' ||
        tag === 'STYLE' ||
        tag === 'IFRAME' ||
        tag === 'OBJECT' ||
        tag === 'EMBED' ||
        tag === 'SVG' ||
        tag === 'MATH' ||
        tag === 'FORM' ||
        tag === 'INPUT' ||
        tag === 'BUTTON' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        tag === 'LINK' ||
        tag === 'META' ||
        tag === 'BASE' ||
        tag === 'TEMPLATE'
      ) {
        return null;
      }

      if (!ALLOWED_TAGS.has(tag)) {
        const frag = doc.createDocumentFragment();
        for (const child of Array.from(el.childNodes)) {
          const cleaned = cleanNode(child);
          if (cleaned) frag.appendChild(cleaned);
        }
        return frag;
      }

      const out = doc.createElement(tag.toLowerCase());
      const cls = el.getAttribute('class');
      if (cls) {
        out.setAttribute('class', cls.replace(/[^\w\s-]/g, ''));
      }
      const style = el.getAttribute('style');
      if (style) {
        const safeStyle = sanitizeStyle(style);
        if (safeStyle) out.setAttribute('style', safeStyle);
      }
      if (tag === 'A') {
        const href = (el.getAttribute('href') ?? '').trim();
        if (/^https?:\/\//i.test(href)) {
          out.setAttribute('href', href);
          out.setAttribute('target', '_blank');
          out.setAttribute('rel', 'noopener noreferrer');
        }
      }
      for (const child of Array.from(el.childNodes)) {
        const cleaned = cleanNode(child);
        if (cleaned) out.appendChild(cleaned);
      }
      return out;
    }

    const container = doc.createElement('div');
    for (const child of Array.from(doc.body.childNodes)) {
      const cleaned = cleanNode(child);
      if (cleaned) container.appendChild(cleaned);
    }
    return container.innerHTML;
  }

  const sanitizedHtml = $derived(
    captureFormat === 'html' ? sanitizeTerminalHtml(captureContent) : ''
  );

  let captureSeq = 0;
  async function fetchCapture(silent = false) {
    const tid = threadId;
    const label = selectedLabel;
    if (!tid || !label) {
      captureContent = '';
      captureError = null;
      return;
    }
    const seq = ++captureSeq;
    if (!silent) captureLoading = true;
    captureError = null;
    try {
      const res = await api.captureRexBlock(tid, label, captureFormat);
      if (seq !== captureSeq) return;
      captureContent = res.content ?? '';
      if (autoScroll) {
        await tick();
        scrollViewportToBottom();
      }
    } catch (e: any) {
      if (seq !== captureSeq) return;
      captureError = e?.message || 'Failed to capture terminal output';
    } finally {
      if (seq === captureSeq) {
        captureLoading = false;
      }
    }
  }

  function scrollViewportToBottom() {
    if (!viewportEl) return;
    viewportEl.scrollTop = viewportEl.scrollHeight;
  }

  function handleViewportScroll() {
    if (!viewportEl) return;
    const dist = viewportEl.scrollHeight - viewportEl.scrollTop - viewportEl.clientHeight;
    autoScroll = dist < 48;
  }

  // Load Rex state when thread changes
  let lastLoadedTid = $state<string | null>(null);
  $effect(() => {
    const tid = threadId;
    if (tid && tid !== lastLoadedTid) {
      lastLoadedTid = tid;
      void store.loadThreadRexState(tid);
    }
  });

  // Fetch capture whenever selected block, format, or block status updates
  $effect(() => {
    const tid = threadId;
    const label = selectedLabel;
    const fmt = captureFormat;
    const statusKey = selectedBlock
      ? `${selectedBlock.status?.state ?? ''}:${selectedBlock.status?.updated_at ?? ''}:${selectedBlock.status?.msg ?? ''}`
      : '';
    void fmt;
    void statusKey;
    if (tid && label) {
      autoScroll = true;
      void fetchCapture(captureContent.length > 0);
    } else {
      captureContent = '';
      captureError = null;
    }
  });

  // Poll capture every 2s while selected block is working
  $effect(() => {
    const tid = threadId;
    const label = selectedLabel;
    const isWorking = selectedBlock?.status?.state === 'working';
    if (!tid || !label || !isWorking) return;
    const timer = setInterval(() => {
      void fetchCapture(true);
    }, 2000);
    return () => clearInterval(timer);
  });

  async function handleRefresh() {
    if (!threadId) return;
    await store.loadThreadRexState(threadId);
    if (selectedLabel) {
      await fetchCapture(false);
    }
  }

  function defaultLabelForPreset(preset: BlockPreset): string {
    const base =
      preset === 'claude' ? 'claude' : preset === 'agy' ? 'agy' : preset === 'zsh' ? 'zsh' : 'term';
    const existing = new Set(blocks.map((b) => b.label));
    if (!existing.has(base)) return base;
    let i = 2;
    while (existing.has(`${base}-${i}`)) i++;
    return `${base}-${i}`;
  }

  async function spawnQuickBlock(preset: 'claude' | 'agy' | 'zsh') {
    if (!threadId || spawningBlock) return;
    spawningBlock = true;
    try {
      const label = defaultLabelForPreset(preset);
      const command = preset === 'claude' ? 'claude' : preset === 'agy' ? 'agy' : 'zsh';
      await store.spawnThreadRexBlock(threadId, { label, command });
    } finally {
      spawningBlock = false;
    }
  }

  async function handleSpawnSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!threadId || spawningBlock) return;
    const command =
      blockPreset === 'claude'
        ? 'claude'
        : blockPreset === 'agy'
          ? 'agy'
          : blockPreset === 'zsh'
            ? 'zsh'
            : customCmdDraft.trim();
    if (!command) return;
    const label = blockLabelDraft.trim() || defaultLabelForPreset(blockPreset);
    spawningBlock = true;
    try {
      const created = await store.spawnThreadRexBlock(threadId, { label, command });
      if (created) {
        newBlockOpen = false;
        blockLabelDraft = '';
        customCmdDraft = '';
      }
    } finally {
      spawningBlock = false;
    }
  }

  async function handleSendInput(e: SubmitEvent) {
    e.preventDefault();
    if (!threadId || !selectedLabel || sendingInput) return;
    const text = inputDraft;
    if (!text.trim()) return;
    const key = rexInputDraftKey;
    sendingInput = true;
    inputDraft = '';
    if (key) store.setDraft(key, '');
    try {
      await store.sendRexMessage(threadId, {
        target_label: selectedLabel,
        text,
        press_enter: true,
        record_in_thread: recordInThread
      });
      setTimeout(() => void fetchCapture(true), 250);
    } finally {
      sendingInput = false;
    }
  }

  async function handleQuickKey(key: string) {
    if (!threadId || !selectedLabel) return;
    await store.sendRexKey(threadId, selectedLabel, key);
    setTimeout(() => void fetchCapture(true), 250);
  }

  async function handleApprovePrompt() {
    if (!threadId || !selectedLabel) return;
    await store.sendRexMessage(threadId, {
      target_label: selectedLabel,
      text: 'y',
      press_enter: true,
      record_in_thread: false
    });
    setTimeout(() => void fetchCapture(true), 250);
  }

  function selectBlock(label: string) {
    store.activeRexBlockLabel = label;
    if (store.activeViewerTab?.type === 'rex') {
      store.updateViewerTab(store.activeViewerTab.id, { rexBlockLabel: label });
    }
  }

  function handleTabKeydown(e: KeyboardEvent, idx: number) {
    if (blocks.length === 0) return;
    let nextIdx: number | null = null;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % blocks.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + blocks.length) % blocks.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = blocks.length - 1;
    if (nextIdx !== null) {
      e.preventDefault();
      const target = blocks[nextIdx];
      selectBlock(target.label);
      tabRefs[target.label]?.focus();
    }
  }

  function statusTone(state: string | undefined): string {
    switch (state) {
      case 'working':
        return 'working';
      case 'blocked':
        return 'blocked';
      case 'done':
        return 'done';
      case 'error':
        return 'error';
      default:
        return 'idle';
    }
  }
</script>

<section class="rex-pane" aria-label="Rex Terminal">
  <header class="rex-header">
    <div class="rex-session-meta">
      <Terminal size={14} class="rex-hdr-icon" />
      <span class="rex-session-label" title={sessionLabel}>{sessionLabel}</span>
    </div>

    <div class="rex-header-actions">
      <button
        type="button"
        class="rex-btn"
        onclick={() => void handleRefresh()}
        disabled={!threadId || store.threadRexLoading}
        title="Refresh Rex session and terminal output"
        aria-label="Refresh Rex session"
      >
        <RefreshCw size={13} class={store.threadRexLoading || captureLoading ? 'spin' : ''} />
      </button>

      {#if threadId && isRexAvailable}
        <button
          type="button"
          class="rex-btn rex-btn-text"
          class:active={newBlockOpen}
          onclick={() => (newBlockOpen = !newBlockOpen)}
          aria-expanded={newBlockOpen}
          aria-controls="rex-new-block-form"
        >
          <Plus size={13} />
          <span>New Block</span>
        </button>
      {/if}

      <button
        type="button"
        class="rex-btn rex-btn-text"
        onclick={() => void store.openRexApp()}
        title="Open native Rex app"
      >
        <ExternalLink size={12} />
        <span>Open in Rex</span>
      </button>
    </div>
  </header>

  {#if newBlockOpen && threadId && isRexAvailable}
    <form
      id="rex-new-block-form"
      class="new-block-form"
      onsubmit={handleSpawnSubmit}
      aria-label="Start new Rex terminal block"
    >
      <div class="nb-grid">
        <div class="nb-field">
          <label for="rex-block-preset">Agent CLI</label>
          <select id="rex-block-preset" bind:value={blockPreset}>
            <option value="claude">Claude Code (claude)</option>
            <option value="agy">Antigravity CLI (agy)</option>
            <option value="zsh">Shell (zsh)</option>
            <option value="custom">Custom command</option>
          </select>
        </div>

        <div class="nb-field">
          <label for="rex-block-label">Label (optional)</label>
          <input
            id="rex-block-label"
            type="text"
            class="selectable"
            placeholder={defaultLabelForPreset(blockPreset)}
            bind:value={blockLabelDraft}
          />
        </div>
      </div>

      {#if blockPreset === 'custom'}
        <div class="nb-field">
          <label for="rex-block-cmd">Command</label>
          <input
            id="rex-block-cmd"
            type="text"
            class="selectable"
            placeholder="e.g. npm run dev or zsh"
            bind:value={customCmdDraft}
            required
          />
        </div>
      {/if}

      <div class="nb-actions">
        <button type="button" class="rex-btn rex-btn-text" onclick={() => (newBlockOpen = false)}>
          Cancel
        </button>
        <button
          type="submit"
          class="rex-primary-btn"
          disabled={spawningBlock || (blockPreset === 'custom' && !customCmdDraft.trim())}
        >
          {spawningBlock ? 'Starting…' : 'Start Block'}
        </button>
      </div>
    </form>
  {/if}

  {#if !threadId}
    <div class="rex-empty">
      <Terminal size={28} class="rex-empty-ico" />
      <h4>No Thread Selected</h4>
      <p>Select a thread to view or start its Superlogical Rex terminal session.</p>
    </div>
  {:else if !isRexAvailable}
    <div class="rex-empty">
      <Terminal size={28} class="rex-empty-ico" />
      <h4>Superlogical Rex Unavailable</h4>
      <p>
        {rexState?.error ||
          store.rexStatus?.error ||
          'Start Rex.app or configure the Rex CLI path in Settings to connect.'}
      </p>
      <div class="rex-empty-actions">
        <button
          type="button"
          class="rex-primary-btn"
          onclick={() => void handleRefresh()}
          disabled={store.threadRexLoading}
        >
          Retry Connection
        </button>
        <button
          type="button"
          class="rex-btn rex-btn-text"
          onclick={() => void store.openRexApp()}
        >
          <ExternalLink size={13} />
          <span>Open in Rex</span>
        </button>
      </div>
    </div>
  {:else if blocks.length === 0}
    <div class="rex-empty">
      <Terminal size={28} class="rex-empty-ico" />
      <h4>No Active Rex Blocks</h4>
      <p>
        Launch a live terminal block in <code>{sessionLabel}</code> to run Claude Code, Antigravity CLI, or any shell command.
      </p>
      <div class="rex-empty-actions">
        <button
          type="button"
          class="rex-primary-btn"
          onclick={() => void spawnQuickBlock('claude')}
          disabled={spawningBlock}
        >
          <Plus size={13} />
          <span>Start Claude Block</span>
        </button>
        <button
          type="button"
          class="rex-secondary-btn"
          onclick={() => void spawnQuickBlock('agy')}
          disabled={spawningBlock}
        >
          <Plus size={13} />
          <span>Start Agy Block</span>
        </button>
        <button
          type="button"
          class="rex-secondary-btn"
          onclick={() => void spawnQuickBlock('zsh')}
          disabled={spawningBlock}
        >
          <Plus size={13} />
          <span>Start Shell (zsh)</span>
        </button>
      </div>
    </div>
  {:else}
    <!-- Block selector strip -->
    <div class="block-strip" role="tablist" aria-label="Rex terminal blocks">
      {#each blocks as block, idx (block.block_id || block.label)}
        {@const tone = statusTone(block.status?.state)}
        {@const isSelected = selectedLabel === block.label}
        <div
          class="block-tab-wrap"
          class:active={isSelected}
          class:blocked={tone === 'blocked'}
          role="presentation"
        >
          <button
            bind:this={tabRefs[block.label]}
            type="button"
            role="tab"
            id={`rex-tab-${block.label}`}
            aria-selected={isSelected}
            aria-controls="rex-terminal-panel"
            tabindex={isSelected ? 0 : -1}
            class="block-tab-btn"
            onclick={() => selectBlock(block.label)}
            onkeydown={(e) => handleTabKeydown(e, idx)}
          >
            <span class={`status-dot ${tone}`} aria-hidden="true"></span>
            <span class="block-label">{block.label}</span>
            {#if block.status?.state && block.status.state !== 'idle'}
              <span class={`status-pill ${tone}`}>
                {block.status.state}
                {#if tone === 'blocked' && block.status.kind}
                  · {block.status.kind}
                {/if}
              </span>
            {/if}
          </button>

          {#if block.ports && block.ports.length > 0}
            <div class="port-chips" aria-label={`Listening ports for ${block.label}`}>
              {#each block.ports as port (port)}
                <button
                  type="button"
                  class="port-chip"
                  onclick={() => store.openUrlInViewer(`http://127.0.0.1:${port}`)}
                  title={`Open http://127.0.0.1:${port} in Viewer`}
                  aria-label={`Open localhost port ${port} in Viewer`}
                >
                  <Globe size={10} />
                  <span>:{port}</span>
                </button>
              {/each}
            </div>
          {/if}

          <button
            type="button"
            class="block-close-btn"
            onclick={() => {
              if (threadId) void store.closeRexBlock(threadId, block.label);
            }}
            title={`Close block ${block.label}`}
            aria-label={`Close block ${block.label}`}
          >
            <X size={11} />
          </button>
        </div>
      {/each}
    </div>

    <!-- Blocked prompt banner -->
    {#if selectedBlock?.status?.state === 'blocked'}
      <div class="blocked-banner" role="alert" aria-live="assertive">
        <div class="blocked-info">
          <div class="blocked-title-row">
            <AlertTriangle size={14} class="blocked-ico" />
            <span class="blocked-badge">
              {selectedBlock.status.kind || 'blocked'}
            </span>
            {#if selectedBlock.status.title}
              <strong class="blocked-title">{selectedBlock.status.title}</strong>
            {/if}
          </div>
          <p class="blocked-msg">
            {selectedBlock.status.msg || 'This terminal block is waiting for confirmation or input.'}
          </p>
        </div>

        <div class="blocked-actions" role="group" aria-label="Blocked prompt quick actions">
          <button
            type="button"
            class="blocked-btn approve"
            onclick={() => void handleApprovePrompt()}
          >
            <Check size={12} />
            <span>Approve (y + Enter)</span>
          </button>
          <button
            type="button"
            class="blocked-btn"
            onclick={() => void handleQuickKey('enter')}
          >
            <CornerDownLeft size={12} />
            <span>Enter</span>
          </button>
          <button
            type="button"
            class="blocked-btn"
            onclick={() => void handleQuickKey('escape')}
          >
            <span>Escape</span>
          </button>
          <button
            type="button"
            class="blocked-btn danger"
            onclick={() => void handleQuickKey('ctrl+c')}
          >
            <Ban size={12} />
            <span>Ctrl+C</span>
          </button>
        </div>
      </div>
    {/if}

    <!-- Terminal output toolbar + viewport -->
    <div
      id="rex-terminal-panel"
      class="terminal-panel"
      role="tabpanel"
      aria-labelledby={selectedLabel ? `rex-tab-${selectedLabel}` : undefined}
    >
      <div class="viewport-toolbar">
        <div class="vt-left">
          {#if selectedBlock}
            <span class="vt-meta">
              {selectedBlock.bot_name || selectedBlock.flavor || selectedBlock.label}
            </span>
            {#if selectedBlock.status?.state === 'working'}
              <span class="vt-live-pill">Live · 2s</span>
            {/if}
          {/if}
        </div>

        <div class="format-toggle" role="group" aria-label="Terminal output format">
          <button
            type="button"
            class="fmt-btn"
            class:active={captureFormat === 'html'}
            aria-pressed={captureFormat === 'html'}
            onclick={() => (captureFormat = 'html')}
          >
            <Code2 size={11} />
            <span>Styled (HTML)</span>
          </button>
          <button
            type="button"
            class="fmt-btn"
            class:active={captureFormat === 'text'}
            aria-pressed={captureFormat === 'text'}
            onclick={() => (captureFormat = 'text')}
          >
            <AlignLeft size={11} />
            <span>Plain Text</span>
          </button>
        </div>
      </div>

      <div
        bind:this={viewportEl}
        class="terminal-viewport selectable"
        role="log"
        aria-live="off"
        onscroll={handleViewportScroll}
        aria-label={`Terminal output for ${selectedLabel ?? 'selected block'}`}
      >
        {#if captureError}
          <div class="viewport-error" role="status">{captureError}</div>
        {:else if captureLoading && !captureContent}
          <div class="viewport-placeholder">Loading terminal output…</div>
        {:else if !captureContent}
          <div class="viewport-placeholder">No terminal output yet.</div>
        {:else if captureFormat === 'html'}
          <div class="term-html">{@html sanitizedHtml}</div>
        {:else}
          <pre class="term-plain">{captureContent}</pre>
        {/if}
      </div>
    </div>

    <!-- Bottom input bar -->
    <form class="rex-input-bar" onsubmit={handleSendInput} aria-label="Send input to Rex terminal">
      <div class="input-row">
        <label class="sr-only" for="rex-terminal-input">
          Send command to {selectedLabel ?? 'terminal'}
        </label>
        <input
          id="rex-terminal-input"
          type="text"
          class="rex-input selectable"
          placeholder={`Send input to ${selectedLabel ?? 'block'}… (Enter to submit)`}
          bind:value={inputDraft}
          oninput={() => {
            if (rexInputDraftKey) store.setDraft(rexInputDraftKey, inputDraft);
          }}
          disabled={!selectedLabel || sendingInput}
        />
        <button
          type="submit"
          class="rex-send-btn"
          disabled={!selectedLabel || !inputDraft.trim() || sendingInput}
          aria-label="Send command"
          title="Send command (Enter)"
        >
          <Send size={13} />
        </button>
      </div>

      <div class="input-footer">
        <label class="record-toggle">
          <input type="checkbox" bind:checked={recordInThread} />
          <span>Also post to thread</span>
        </label>

        <div class="quick-keys" role="group" aria-label="Quick terminal keys">
          <button
            type="button"
            class="qk-btn"
            onclick={() => void handleQuickKey('ctrl+c')}
            disabled={!selectedLabel}
            title="Send Ctrl+C interrupt"
          >
            Ctrl+C
          </button>
          <button
            type="button"
            class="qk-btn"
            onclick={() => void handleQuickKey('escape')}
            disabled={!selectedLabel}
            title="Send Escape key"
          >
            Esc
          </button>
        </div>
      </div>
    </form>
  {/if}
</section>

<style>
  .rex-pane {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  .rex-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .rex-session-meta {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .rex-session-meta :global(.rex-hdr-icon) {
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .rex-session-label {
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .rex-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .rex-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 28px;
    min-width: 28px;
    padding: 0 7px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    transition: background-color 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .rex-btn:hover:not(:disabled),
  .rex-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .rex-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .rex-btn-text {
    padding: 0 9px;
  }

  .rex-primary-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
    transition: opacity 0.12s ease;
  }

  .rex-primary-btn:hover:not(:disabled) {
    opacity: 0.9;
  }

  .rex-primary-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .rex-secondary-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 600;
  }

  .rex-secondary-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .new-block-form {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 12px;
    background: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .nb-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .nb-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .nb-field label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .nb-field select,
  .nb-field input {
    height: 30px;
    padding: 0 8px;
    border-radius: 6px;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
  }

  .nb-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .rex-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 28px 20px;
    gap: 10px;
  }

  .rex-empty :global(.rex-empty-ico) {
    color: var(--text-muted);
  }

  .rex-empty h4 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .rex-empty p {
    margin: 0;
    max-width: 320px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .rex-empty code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-strong);
  }

  .rex-empty-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    margin-top: 6px;
  }

  .block-strip {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border-subtle);
    overflow-x: auto;
    scrollbar-width: none;
    flex-shrink: 0;
  }

  .block-strip::-webkit-scrollbar {
    display: none;
  }

  .block-tab-wrap {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px 2px 2px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    flex-shrink: 0;
    transition: border-color 0.12s ease, background-color 0.12s ease;
  }

  .block-tab-wrap.active {
    background: var(--bg-surface-active);
    border-color: var(--accent-border);
  }

  .block-tab-wrap.blocked {
    border-color: rgba(245, 158, 11, 0.55);
    background: rgba(245, 158, 11, 0.12);
  }

  .block-tab-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 7px;
    border-radius: 6px;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
  }

  .block-label {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .status-dot.working {
    background: #3b82f6;
    box-shadow: 0 0 0 2px rgba(59, 130, 246, 0.25);
  }

  .status-dot.blocked {
    background: #f59e0b;
    box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.3);
  }

  .status-dot.done {
    background: #22c55e;
  }

  .status-dot.error {
    background: #ef4444;
  }

  .status-dot.idle {
    background: var(--text-muted);
  }

  .status-pill {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 999px;
    text-transform: lowercase;
  }

  .status-pill.working {
    background: rgba(59, 130, 246, 0.18);
    color: #60a5fa;
  }

  .status-pill.blocked {
    background: rgba(245, 158, 11, 0.22);
    color: #fbbf24;
  }

  .status-pill.done {
    background: rgba(34, 197, 94, 0.16);
    color: #4ade80;
  }

  .status-pill.error {
    background: rgba(239, 68, 68, 0.18);
    color: #f87171;
  }

  .port-chips {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .port-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 20px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
  }

  .port-chip:hover {
    filter: brightness(1.12);
  }

  .block-close-btn {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .block-close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .blocked-banner {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    background: rgba(245, 158, 11, 0.12);
    border-bottom: 1px solid rgba(245, 158, 11, 0.35);
    flex-shrink: 0;
  }

  .blocked-info {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .blocked-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .blocked-title-row :global(.blocked-ico) {
    color: #f59e0b;
    flex-shrink: 0;
  }

  .blocked-badge {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(245, 158, 11, 0.25);
    color: #fbbf24;
  }

  .blocked-title {
    font-size: 12px;
    color: var(--text-strong);
  }

  .blocked-msg {
    margin: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .blocked-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .blocked-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
  }

  .blocked-btn:hover {
    background: var(--bg-surface-hover);
  }

  .blocked-btn.approve {
    background: #d97706;
    border-color: #f59e0b;
    color: #ffffff;
  }

  .blocked-btn.approve:hover {
    background: #b45309;
  }

  .blocked-btn.danger {
    color: #f87171;
    border-color: rgba(239, 68, 68, 0.35);
  }

  .terminal-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .viewport-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 5px 12px;
    background: #141519;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    flex-shrink: 0;
  }

  .vt-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .vt-meta {
    font-size: 11px;
    color: #9ca3af;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .vt-live-pill {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(59, 130, 246, 0.2);
    color: #60a5fa;
  }

  .format-toggle {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.05);
  }

  .fmt-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 4px;
    font-size: 11px;
    font-weight: 500;
    color: #9ca3af;
  }

  .fmt-btn.active {
    background: rgba(255, 255, 255, 0.14);
    color: #f9fafb;
  }

  .terminal-viewport {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 14px;
    background: #0c0d10;
    color: #e5e7eb;
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.48;
  }

  .term-plain {
    margin: 0;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: inherit;
    font-size: inherit;
    line-height: inherit;
  }

  .term-html {
    white-space: pre-wrap;
    word-break: break-word;
  }

  .term-html :global(pre) {
    margin: 0;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: inherit;
    font-size: inherit;
    line-height: inherit;
  }

  .viewport-placeholder {
    color: #6b7280;
    font-style: italic;
  }

  .viewport-error {
    color: #f87171;
  }

  .rex-input-bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px 10px;
    background: var(--bg-composer);
    border-top: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .input-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .rex-input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .rex-input:focus {
    outline: none;
    border-color: var(--accent-color);
  }

  .rex-send-btn {
    width: 32px;
    height: 32px;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--accent-color);
    color: #ffffff;
    flex-shrink: 0;
  }

  .rex-send-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .input-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .record-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
  }

  .record-toggle input {
    accent-color: var(--accent-color);
  }

  .quick-keys {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .qk-btn {
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
  }

  .qk-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .qk-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  :global(.spin) {
    animation: rex-spin 0.9s linear infinite;
  }

  @keyframes rex-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
