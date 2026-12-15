<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { ArrowRightLeft, RotateCcw } from 'lucide-svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import { computeFloatingPosition } from '../floating';
  import {
    formatExactTokenCount,
    formatTokenCount,
    resolveContextWindow,
    type ContextWindowSeverity
  } from '../contextWindow';
  import { formatModelLabel, getModelBrand } from '../models';
  import { listenOutsideClick } from '../outsideClick';
  import { store } from '../stores/app.svelte';

  interface Props {
    placement?: 'up' | 'down';
  }

  let { placement = 'up' }: Props = $props();

  let open = $state(false);
  let anchorEl = $state<HTMLDivElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let resetBtnEl = $state<HTMLButtonElement | null>(null);
  let cancelResetBtnEl = $state<HTMLButtonElement | null>(null);
  let confirmingReset = $state(false);
  let resetting = $state(false);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let popoverStyle = $state('');

  const POPOVER_WIDTH = 304;
  const EDGE_PAD = 10;
  const RING_R = 5.5;
  const RING_CIRC = 2 * Math.PI * RING_R;

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const naturalHeight = popoverEl?.scrollHeight ?? 280;

    const pos = computeFloatingPosition(
      rect,
      { width, height: naturalHeight },
      {
        placement: placement === 'down' ? 'bottom' : 'top',
        align: 'end',
        offset: 8,
        padding: EDGE_PAD
      }
    );

    // Keep the popover inside the chat column so it never spills over the sidebar or drawer.
    let left = pos.left;
    const container = triggerEl.closest('.chat-column, .workspace-main') as HTMLElement | null;
    const containerRect = container?.getBoundingClientRect();
    if (containerRect && containerRect.width > 0) {
      if (containerRect.width >= width + EDGE_PAD * 2) {
        left = Math.max(
          containerRect.left + EDGE_PAD,
          Math.min(containerRect.right - width - EDGE_PAD, left)
        );
      } else {
        left = containerRect.left + (containerRect.width - width) / 2;
      }
      left = Math.max(EDGE_PAD, Math.min(vw - width - EDGE_PAD, left));
    }

    popoverStyle = [
      `left: ${Math.round(left)}px`,
      // Anchor upward popovers by `bottom` so content that grows while open expands away from the trigger.
      pos.placement === 'top'
        ? `bottom: ${Math.round(window.innerHeight - rect.top + 8)}px`
        : `top: ${pos.top}px`,
      `width: ${Math.round(width)}px`,
      `max-height: ${Math.max(160, pos.maxHeight)}px`
    ].join('; ');
  }

  const resolved = $derived(
    resolveContextWindow({
      usage: store.activeChatContextUsage,
      modelId: store.activeModel,
      agentId: store.activeAgentId,
      messages: store.activeChatId ? store.messages : [],
      streamingContent: store.isActiveChatStreaming ? store.streamingContent : '',
      streamingThoughts: store.isActiveChatStreaming ? store.streamingThoughts : []
    })
  );

  const activeModelLabel = $derived(formatModelLabel(store.activeModel, store.providerModels));
  const activeModelBrand = $derived(getModelBrand(activeModelLabel || store.activeModel));
  const isStreaming = $derived(store.isActiveChatStreaming);
  const resetAvailable = $derived(Boolean(store.activeChatId) && resolved.used > 0);
  const handoffAvailable = $derived(Boolean(store.activeChatId) && store.messages.length > 0);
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
    return 'var(--accent-color)';
  }

  const strokeColor = $derived(severityColor(resolved.severity));

  function togglePopover(e: MouseEvent) {
    e.stopPropagation();
    open = !open;
    if (open) {
      updatePopoverPosition();
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: 'context-window-popover' })
      );
      requestAnimationFrame(() => {
        updatePopoverPosition();
        popoverEl?.focus();
      });
    }
  }

  function closePopover(restoreFocus = false) {
    if (!open) return;
    open = false;
    confirmingReset = false;
    if (restoreFocus) {
      requestAnimationFrame(() => triggerEl?.focus());
    }
  }

  $effect(() => {
    if (!open) return;
    return untrack(() => registerEscapeLayer('context-window-popover', handleEscape));
  });

  $effect(() => {
    if (!open) return;
    return listenOutsideClick(
      () => [popoverEl, triggerEl],
      () => closePopover(false)
    );
  });

  function handleEscape(): boolean {
    if (resetting) return false;
    if (confirmingReset) {
      void cancelReset();
      return false;
    }
    closePopover(true);
    return true;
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

  async function armReset() {
    if (!canReset) return;
    confirmingReset = true;
    await tick();
    cancelResetBtnEl?.focus();
  }

  async function cancelReset() {
    confirmingReset = false;
    await tick();
    if (resetBtnEl) resetBtnEl.focus();
    else popoverEl?.focus();
  }

  async function handleResetContext() {
    const chatId = store.activeChatId;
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

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== 'context-window-popover' && open) {
        closePopover();
      }
    };
    window.addEventListener('clankers:close-popovers', onClosePopovers);
    return () => window.removeEventListener('clankers:close-popovers', onClosePopovers);
  });

  $effect(() => {
    if (!open || !triggerEl) return;
    updatePopoverPosition();
    const onViewportChange = () => updatePopoverPosition();
    window.addEventListener('resize', onViewportChange);
    window.addEventListener('scroll', onViewportChange, true);
    const container = triggerEl.closest('.chat-column, .workspace-main') as HTMLElement | null;
    const ro =
      typeof ResizeObserver !== 'undefined' && container
        ? new ResizeObserver(() => updatePopoverPosition())
        : null;
    if (ro && container) ro.observe(container);
    return () => {
      window.removeEventListener('resize', onViewportChange);
      window.removeEventListener('scroll', onViewportChange, true);
      ro?.disconnect();
    };
  });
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
    aria-label={resolved.summaryText}
    title={resolved.summaryText}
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
    <span class="ctx-win-pct">{resolved.compactPctLabel}</span>
  </button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={popoverEl}
      class="ctx-win-popover"
      class:down={placement === 'down'}
      style={popoverStyle}
      role="dialog"
      aria-label="Context window usage"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="ctx-win-hdr">
        <div class="ctx-win-hdr-text">
          <div class="ctx-win-title">Context window</div>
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
          <span class="ctx-win-badge" class:estimated={resolved.isEstimated}>
            {sourceBadgeLabel}
          </span>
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
        <div class="ctx-win-confirm" role="group" aria-labelledby="ctx-win-reset-consequence">
          <p id="ctx-win-reset-consequence" class="ctx-win-confirm-text">
            Agent forgets this conversation; messages stay.
          </p>
          <div class="ctx-win-confirm-actions">
            <button
              type="button"
              class="btn btn-secondary"
              bind:this={cancelResetBtnEl}
              aria-disabled={resetting ? 'true' : undefined}
              onclick={() => {
                if (!resetting) void cancelReset();
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              class="btn btn-danger"
              aria-disabled={resetting ? 'true' : undefined}
              aria-describedby="ctx-win-reset-consequence"
              onclick={() => void handleResetContext()}
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span>{resetting ? 'Resetting…' : 'Reset context'}</span>
            </button>
          </div>
        </div>
      {:else if resetAvailable || handoffAvailable}
        <div class="ctx-win-actions">
          {#if resetAvailable}
            <!-- aria-disabled (not disabled) so a focused button keeps focus when streaming starts. -->
            <button
              type="button"
              class="ctx-win-action-btn"
              bind:this={resetBtnEl}
              aria-disabled={canReset ? undefined : 'true'}
              title={canReset ? undefined : STREAMING_HINT}
              onclick={() => void armReset()}
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span>Reset context</span>
            </button>
          {/if}
          {#if handoffAvailable}
            <button
              type="button"
              class="ctx-win-action-btn"
              aria-disabled={canHandoff ? undefined : 'true'}
              title={canHandoff ? undefined : STREAMING_HINT}
              onclick={handleOpenHandoff}
            >
              <ArrowRightLeft size={12} aria-hidden="true" />
              <span>Hand off</span>
            </button>
          {/if}
        </div>
        {#if isStreaming}
          <p class="ctx-win-note">{STREAMING_HINT} to reset or hand off.</p>
        {/if}
      {/if}
    </div>
  {/if}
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
    gap: 5px;
    height: 28px;
    padding: 0 7px 0 6px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .ctx-win-trigger:hover,
  .ctx-win-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-subtle);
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

  .ctx-win-pct {
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }

  .ctx-win-popover {
    position: fixed;
    width: 304px;
    padding: 12px;
    border-radius: 16px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: var(--shadow-pop);
    z-index: var(--z-popover);
    outline: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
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

  .ctx-win-badge {
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 10.5px;
    font-weight: 600;
    flex-shrink: 0;
  }

  .ctx-win-badge.estimated {
    background: var(--bg-surface);
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .ctx-win-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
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
    border: 1px solid var(--border-subtle);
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

  .ctx-win-confirm {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
  }

  .ctx-win-confirm-text {
    margin: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .ctx-win-confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .ctx-win-confirm-actions .btn {
    height: 28px;
    font-size: 12px;
  }

  .ctx-win-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 2px;
  }

  .ctx-win-action-btn {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .ctx-win-action-btn[aria-disabled='true'] {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .ctx-win-action-btn:hover:not([aria-disabled='true']) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .ctx-win-action-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
</style>
