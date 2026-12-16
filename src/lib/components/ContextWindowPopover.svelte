<script lang="ts">
  import { tick } from 'svelte';
  import { ArrowRightLeft, RotateCcw } from 'lucide-svelte';
  import {
    formatExactTokenCount,
    formatTokenCount,
    resolveContextWindow,
    type ContextWindowSeverity
  } from '../contextWindow';
  import {
    formatModelLabel,
    getModelBrand,
    isAntigravityProviderDetected,
    isClaudeProviderDetected
  } from '../models';
  import { store } from '../stores/app.svelte';
  import { resolveModelUsage } from '../usage';
  import UsagePopover from './UsagePopover.svelte';
  import Popover from './ui/Popover.svelte';
  import ConfirmBar from './ui/ConfirmBar.svelte';
  import Badge from './ui/Badge.svelte';
  import Button from './ui/Button.svelte';
  import Tabs from './ui/Tabs.svelte';
  import { tabId, tabPanelId, type TabItem } from './ui/types';

  interface Props {
    placement?: 'up' | 'down';
    mode?: 'chat' | 'sidechat';
  }

  let { placement = 'up', mode = 'chat' }: Props = $props();
  const isSideChat = $derived(mode === 'sidechat');

  let open = $state(false);
  let anchorEl = $state<HTMLDivElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let resetBtnEl = $state<HTMLButtonElement | null>(null);
  let confirmingReset = $state(false);
  let resetting = $state(false);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let activeTab = $state<'context' | 'usage'>('context');
  let tabsEl = $state<HTMLDivElement | null>(null);

  const uid = Math.random().toString(36).slice(2, 8);
  const popoverKey = `context-window-popover-${uid}`;
  const tabsIdPrefix = `ctx-win-${uid}`;

  const POPOVER_WIDTH = 'min(304px, calc(100vw - 20px))';
  const RING_R = 5.5;
  const RING_CIRC = 2 * Math.PI * RING_R;

  const targetChatId = $derived(isSideChat ? store.activeSideChatId : store.activeChatId);
  const targetModelId = $derived(
    isSideChat
      ? store.activeSideChat?.model || store.activeChat?.model || store.activeModel
      : store.activeModel
  );
  const targetAgentId = $derived(
    isSideChat
      ? store.activeSideChat?.agent_id || store.activeChat?.agent_id || store.activeAgentId
      : store.activeAgentId
  );
  const isStreaming = $derived(
    isSideChat ? store.isActiveSideChatStreaming : store.isActiveChatStreaming
  );

  const resolved = $derived(
    resolveContextWindow({
      usage: isSideChat ? store.activeSideChatContextUsage : store.activeChatContextUsage,
      modelId: targetModelId,
      agentId: targetAgentId,
      messages: targetChatId ? (isSideChat ? store.sideChatMessages : store.messages) : [],
      streamingContent: isStreaming
        ? isSideChat
          ? (store.activeSideChatStream?.content ?? '')
          : store.streamingContent
        : '',
      streamingThoughts: isStreaming
        ? isSideChat
          ? (store.activeSideChatStream?.thoughts ?? [])
          : store.streamingThoughts
        : []
    })
  );

  const usage = $derived(
    resolveModelUsage({
      agentId: targetAgentId,
      modelId: targetModelId,
      providerModels: store.providerModels,
      usage: store.antigravityUsage,
      claudeUsage: store.claudeUsage,
      claudeDetected: isClaudeProviderDetected(store.providerModels, store.agents, store.integrations),
      antigravityDetected: isAntigravityProviderDetected(
        store.providerModels,
        store.agents,
        store.integrations
      )
    })
  );

  const usagePeakPct = $derived(
    usage.available ? Math.max(usage.primaryRingPct, usage.secondaryRingPct ?? 0) : 0
  );
  const usageSeverity = $derived<ContextWindowSeverity>(
    usagePeakPct >= 90 ? 'critical' : usagePeakPct >= 75 ? 'warning' : 'normal'
  );

  // One quiet control replaces two unlabelled rings, so the accessible name must carry both readings.
  const triggerLabel = $derived.by(() => {
    const ctx = `Context ${resolved.exactPctLabel} used (${resolved.formattedUsed} of ${resolved.formattedSize} tokens)`;
    const use = usage.available
      ? `usage limits ${usagePeakPct}% used`
      : usage.supported
        ? 'usage limits unavailable'
        : null;
    return `${ctx}${use ? `, ${use}` : ''}. Open context and usage details`;
  });

  const activeModelLabel = $derived(formatModelLabel(targetModelId, store.providerModels));
  const activeModelBrand = $derived(getModelBrand(activeModelLabel || targetModelId));
  const resetAvailable = $derived(Boolean(targetChatId) && resolved.used > 0);
  const handoffAvailable = $derived(!isSideChat && Boolean(targetChatId) && store.messages.length > 0);
  const canReset = $derived(resetAvailable && !isStreaming);
  const canHandoff = $derived(handoffAvailable && !isStreaming);
  const STREAMING_HINT = 'Wait for the response to finish';

  const sourceBadgeLabel = $derived.by(() => {
    if (resolved.source === 'acp' || resolved.source === 'claude_cli') return 'Live';
    if (resolved.source === 'estimated') return 'Estimated';
    return null;
  });

  function severityColor(sev: ContextWindowSeverity): string {
    if (sev === 'critical') return 'var(--danger)';
    if (sev === 'warning') return 'var(--warning)';
    return 'var(--text-secondary)';
  }

  const strokeColor = $derived(severityColor(resolved.severity));

  const popoverTabs = $derived<TabItem<'context' | 'usage'>[]>([
    {
      id: 'context',
      label: 'Context',
      dot: resolved.severity !== 'normal',
      dotTone: resolved.severity === 'critical' ? 'danger' : 'warning'
    },
    {
      id: 'usage',
      label: 'Usage',
      dot: usageSeverity !== 'normal',
      dotTone: usageSeverity === 'critical' ? 'danger' : 'warning'
    }
  ]);

  function togglePopover() {
    open = !open;
    if (open) {
      activeTab = usageSeverity !== 'normal' && resolved.severity === 'normal' ? 'usage' : 'context';
      requestAnimationFrame(() =>
        tabsEl?.querySelector<HTMLButtonElement>('[role="tab"][aria-selected="true"]')?.focus()
      );
    }
  }

  function selectTab(tab: 'context' | 'usage') {
    if (tab !== 'context') confirmingReset = false;
    activeTab = tab;
  }

  function closePopover(restoreFocus = false) {
    if (!open) return;
    open = false;
    confirmingReset = false;
    if (restoreFocus) {
      requestAnimationFrame(() => triggerEl?.focus());
    }
  }

  function handleAnchorFocusout(e: FocusEvent) {
    if (!open) return;
    const next = e.relatedTarget;
    if (next instanceof Node && anchorEl?.contains(next)) return;
    if (next instanceof Node) {
      closePopover();
      return;
    }
    // Window blur (app switch) also reports a null relatedTarget; keep the popover for when the user returns.
    if (!document.hasFocus()) return;
    requestAnimationFrame(() => {
      if (!open || !anchorEl) return;
      if (!anchorEl.contains(document.activeElement)) closePopover();
    });
  }

  function armReset() {
    if (canReset) confirmingReset = true;
  }

  async function cancelReset() {
    confirmingReset = false;
    await tick();
    if (resetBtnEl) resetBtnEl.focus();
    else popoverEl?.focus();
  }

  async function handleResetContext() {
    const chatId = targetChatId;
    if (!chatId || !canReset || resetting) return;
    resetting = true;
    try {
      await store.resetChatContext(chatId);
    } finally {
      resetting = false;
    }
    closePopover(true);
  }

  $effect(() => {
    if (!confirmingReset || canReset || resetting) return;
    // The confirm row's buttons unmount with it; park focus on the popover so it isn't dropped to <body>.
    if (anchorEl?.contains(document.activeElement)) popoverEl?.focus();
    confirmingReset = false;
  });

  function handleOpenHandoff() {
    if (!canHandoff) return;
    closePopover(false);
    store.handoffModalOpen = true;
  }
</script>

<div class="ctx-win-anchor" bind:this={anchorEl} onfocusout={handleAnchorFocusout}>
  <button
    bind:this={triggerEl}
    type="button"
    class="ctx-win-trigger"
    class:open
    class:warning={resolved.severity === 'warning'}
    class:critical={resolved.severity === 'critical'}
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={triggerLabel}
    title={triggerLabel}
    onclick={togglePopover}
  >
    <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
      <circle
        cx="8"
        cy="8"
        r={RING_R}
        fill="none"
        stroke="var(--border-medium)"
        stroke-width="2"
      />
      {#if resolved.ringPct > 0}
        <circle
          cx="8"
          cy="8"
          r={RING_R}
          fill="none"
          stroke={strokeColor}
          stroke-width="2"
          stroke-linecap="round"
          stroke-dasharray={RING_CIRC}
          stroke-dashoffset={RING_CIRC * (1 - resolved.ringPct / 100)}
          transform="rotate(-90 8 8)"
        />
      {/if}
    </svg>
    {#if resolved.severity !== 'normal'}
      <span class="ctx-win-pct" aria-hidden="true">{resolved.compactPctLabel}</span>
    {/if}
    {#if usageSeverity !== 'normal'}
      <span
        class="ctx-win-usage-dot"
        class:critical={usageSeverity === 'critical'}
        aria-hidden="true"
      ></span>
    {/if}
  </button>

  <Popover
    {open}
    anchorEl={triggerEl}
    onClose={closePopover}
    {popoverKey}
    placement={placement === 'down' ? 'bottom' : 'top'}
    align="end"
    offset={8}
    ariaLabel="Context and usage"
    minWidth={POPOVER_WIDTH}
    maxWidth={POPOVER_WIDTH}
    bind:panelEl={popoverEl}
  >
    <div class="ctx-win-body">
      <Tabs
        bind:el={tabsEl}
        tabs={popoverTabs}
        active={activeTab}
        onSelect={selectTab}
        ariaLabel="Context and usage"
        idPrefix={tabsIdPrefix}
        variant="segmented"
        fill
      />

      {#if activeTab === 'usage'}
        <div
          id={tabPanelId(tabsIdPrefix, 'usage')}
          class="ctx-win-panel"
          role="tabpanel"
          aria-labelledby={tabId(tabsIdPrefix, 'usage')}
          tabindex="0"
        >
          <UsagePopover embedded />
        </div>
      {:else}
      <div
        id={tabPanelId(tabsIdPrefix, 'context')}
        class="ctx-win-panel"
        role="tabpanel"
        aria-labelledby={tabId(tabsIdPrefix, 'context')}
        tabindex="0"
      >
      <div class="ctx-win-hdr">
        <div class="ctx-win-hdr-text">
          <div class="ctx-win-title">{isSideChat ? 'Side chat context' : 'Context window'}</div>
          <div class="ctx-win-sub">
            Active:
            <span
              class="ctx-win-model"
              class:brand-gemini={activeModelBrand === 'gemini'}
              class:brand-claude={activeModelBrand === 'claude'}
              class:brand-grok={activeModelBrand === 'grok'}
            >{activeModelLabel}</span>
          </div>
        </div>
        {#if sourceBadgeLabel}
          <Badge pill tone={resolved.isEstimated ? 'muted' : 'accent'}>{sourceBadgeLabel}</Badge>
        {/if}
      </div>

      <div class="ctx-win-card">
        <div class="ctx-win-card-top">
          <span class="ctx-win-tokens">
            <strong>{resolved.formattedUsed}</strong>
            <span class="ctx-win-sep">/</span>
            <span>{resolved.formattedSize} tokens</span>
          </span>
          <span
            class="ctx-win-card-pct"
            class:warning={resolved.severity === 'warning'}
            class:critical={resolved.severity === 'critical'}
          >
            {resolved.exactPctLabel}
          </span>
        </div>

        <div
          class="ctx-win-bar-track"
          role="progressbar"
          aria-valuenow={Math.round(resolved.pct)}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-label={`Context window: ${resolved.formattedUsed} of ${resolved.formattedSize} tokens (${resolved.exactPctLabel} used)`}
        >
          <div
            class="ctx-win-bar-fill"
            style:width={`${resolved.pct}%`}
            style:background={strokeColor}
          ></div>
        </div>

        <div class="ctx-win-meta">
          <span>
            {formatExactTokenCount(resolved.used)} / {formatExactTokenCount(resolved.size)}
          </span>
          <span>{resolved.formattedRemaining} left</span>
        </div>
      </div>

      {#if resolved.turnBreakdown}
        {@const tb = resolved.turnBreakdown}
        <div class="ctx-win-breakdown">
          <div class="ctx-win-section-label">Last turn</div>
          <div class="ctx-win-stats">
            {#if tb.inputTokens !== null}
              <div class="ctx-win-stat">
                <span class="ctx-win-stat-k">Input</span>
                <span class="ctx-win-stat-v">{formatTokenCount(tb.inputTokens)}</span>
              </div>
            {/if}
            {#if tb.outputTokens !== null}
              <div class="ctx-win-stat">
                <span class="ctx-win-stat-k">Output</span>
                <span class="ctx-win-stat-v">{formatTokenCount(tb.outputTokens)}</span>
              </div>
            {/if}
            {#if tb.cachedReadTokens !== null && tb.cachedReadTokens > 0}
              <div class="ctx-win-stat">
                <span class="ctx-win-stat-k">Cached</span>
                <span class="ctx-win-stat-v">{formatTokenCount(tb.cachedReadTokens)}</span>
              </div>
            {/if}
            {#if tb.thoughtTokens !== null && tb.thoughtTokens > 0}
              <div class="ctx-win-stat">
                <span class="ctx-win-stat-k">Thinking</span>
                <span class="ctx-win-stat-v">{formatTokenCount(tb.thoughtTokens)}</span>
              </div>
            {/if}
          </div>
        </div>
      {/if}
      <div class="ctx-win-note-live" aria-live="polite">
        {#if !resolved.turnBreakdown && resolved.isEstimated}
          <div class="ctx-win-note">
            Estimated from conversation length. Exact token usage updates automatically during agent turns.
          </div>
        {:else if !resolved.turnBreakdown && resolved.used === 0}
          <div class="ctx-win-note">
            Empty context window. Usage updates live as messages and tool outputs accumulate.
          </div>
        {/if}
      </div>

      {#if confirmingReset}
        <ConfirmBar
          message="Agent forgets this conversation; messages stay."
          confirmLabel="Reset context"
          busy={resetting}
          compact
          onConfirm={() => void handleResetContext()}
          onCancel={() => void cancelReset()}
        />
      {:else if resetAvailable || handoffAvailable}
        <div class="ctx-win-actions">
          {#if resetAvailable}
            <!-- aria-disabled (not disabled) so a focused button keeps focus when streaming starts. -->
            <Button
              bind:el={resetBtnEl}
              size="sm"
              aria-disabled={canReset ? undefined : true}
              title={canReset ? undefined : STREAMING_HINT}
              onclick={armReset}
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span>Reset context</span>
            </Button>
          {/if}
          {#if handoffAvailable}
            <Button
              size="sm"
              aria-disabled={canHandoff ? undefined : true}
              title={canHandoff ? undefined : STREAMING_HINT}
              onclick={handleOpenHandoff}
            >
              <ArrowRightLeft size={12} aria-hidden="true" />
              <span>Hand off</span>
            </Button>
          {/if}
        </div>
        {#if isStreaming}
          <p class="ctx-win-note">
            {STREAMING_HINT} to reset{handoffAvailable ? ' or hand off' : ''}.
          </p>
        {/if}
      {/if}
      </div>
      {/if}
    </div>
  </Popover>
</div>

<style>
  .ctx-win-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .ctx-win-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 28px;
    height: 28px;
    padding: 0 5px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    transition:
      background var(--dur-fast, 100ms) var(--ease-out, ease),
      border-color var(--dur-fast, 100ms) var(--ease-out, ease),
      color var(--dur-fast, 100ms) var(--ease-out, ease);
  }

  @container composer (max-width: 510px) {
    .ctx-win-trigger {
      min-width: 26px;
      height: 26px;
      padding: 0 4px;
    }
  }

  @container composer (max-width: 380px) {
    .ctx-win-trigger {
      min-width: 24px;
      height: 24px;
      padding: 0 3px;
    }

    .ctx-win-pct {
      display: none;
    }
  }

  .ctx-win-trigger:hover,
  .ctx-win-trigger.open {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .ctx-win-trigger.warning {
    color: var(--warning);
  }

  .ctx-win-trigger.critical {
    color: var(--danger);
  }

  .ctx-win-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .ctx-win-usage-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warning);
    flex-shrink: 0;
  }

  .ctx-win-usage-dot.critical {
    background: var(--danger);
  }

  .ctx-win-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    border-radius: 8px;
    outline: none;
  }

  .ctx-win-panel:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .ctx-win-pct {
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .ctx-win-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 8px;
  }

  .ctx-win-hdr {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .ctx-win-hdr-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .ctx-win-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.25;
  }

  .ctx-win-sub {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-win-model.brand-claude {
    color: var(--brand-claude-text);
  }

  .ctx-win-model.brand-gemini {
    color: var(--brand-gemini-text);
    background: var(--brand-gemini-gradient);
    -webkit-background-clip: text;
    background-clip: text;
    -webkit-text-fill-color: transparent;
  }

  .ctx-win-model.brand-grok {
    color: var(--brand-grok-text);
  }

  .ctx-win-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
  }

  .ctx-win-card-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    font-size: 12.5px;
  }

  .ctx-win-tokens {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .ctx-win-tokens strong {
    color: var(--text-strong);
    font-weight: 600;
  }

  .ctx-win-sep {
    color: var(--text-muted);
  }

  .ctx-win-card-pct {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
  }

  .ctx-win-card-pct.warning {
    color: var(--warning);
  }

  .ctx-win-card-pct.critical {
    color: var(--danger);
  }

  .ctx-win-bar-track {
    width: 100%;
    height: 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .ctx-win-bar-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 0.2s ease;
  }

  .ctx-win-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .ctx-win-breakdown {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ctx-win-section-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .ctx-win-stats {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
  }

  .ctx-win-stat {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 5px 8px;
    border-radius: 8px;
    background: var(--bg-surface);
    font-size: 11.5px;
  }

  .ctx-win-stat-k {
    color: var(--text-secondary);
  }

  .ctx-win-stat-v {
    color: var(--text-strong);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .ctx-win-note {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .ctx-win-note-live:empty {
    display: none;
  }

  .ctx-win-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 2px;
  }

  .ctx-win-actions :global(.ui-btn) {
    flex: 1;
  }
</style>
