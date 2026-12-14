<script lang="ts">
  import { ArrowRightLeft, RotateCcw } from 'lucide-svelte';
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
  let triggerEl = $state<HTMLButtonElement | null>(null);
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
    const vh = window.innerHeight;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));

    const container = triggerEl.closest('.chat-column, .workspace-main') as HTMLElement | null;
    const containerRect = container?.getBoundingClientRect();

    let left = rect.right - width;
    if (containerRect && containerRect.width > 0) {
      if (containerRect.width >= width + EDGE_PAD * 2) {
        left = Math.max(
          containerRect.left + EDGE_PAD,
          Math.min(containerRect.right - width - EDGE_PAD, left)
        );
      } else {
        left = containerRect.left + (containerRect.width - width) / 2;
      }
    }
    left = Math.max(EDGE_PAD, Math.min(vw - width - EDGE_PAD, left));

    const parts = [`left: ${Math.round(left)}px`, `width: ${Math.round(width)}px`];
    if (placement === 'down') {
      const top = Math.round(rect.bottom + 8);
      const maxHeight = Math.max(160, Math.floor(vh - top - EDGE_PAD));
      parts.push(`top: ${top}px`, `max-height: ${maxHeight}px`);
    } else {
      const bottom = Math.round(vh - rect.top + 10);
      const maxHeight = Math.max(160, Math.floor(rect.top - 10 - EDGE_PAD));
      parts.push(`bottom: ${bottom}px`, `max-height: ${maxHeight}px`);
    }
    popoverStyle = parts.join('; ');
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
  const canReset = $derived(Boolean(store.activeChatId) && !isStreaming && resolved.used > 0);
  const canHandoff = $derived(
    Boolean(store.activeChatId) && !isStreaming && store.messages.length > 0
  );

  const sourceBadgeLabel = $derived.by(() => {
    if (resolved.source === 'acp' || resolved.source === 'claude_cli') return 'Live';
    if (resolved.source === 'estimated') return 'Estimated';
    return null;
  });

  function severityColor(sev: ContextWindowSeverity): string {
    if (sev === 'critical') return 'var(--danger)';
    if (sev === 'warning') return '#f59e0b';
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
    if (restoreFocus) {
      requestAnimationFrame(() => triggerEl?.focus());
    }
  }

  $effect(() => {
    if (!open) return;
    return listenOutsideClick(
      () => [popoverEl, triggerEl],
      () => closePopover(false)
    );
  });

  function handlePopoverKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closePopover(true);
    }
  }

  async function handleResetContext() {
    const chatId = store.activeChatId;
    if (!chatId || !canReset) return;
    await store.resetChatContext(chatId);
    closePopover(true);
  }

  function handleOpenHandoff() {
    if (!canHandoff) return;
    closePopover(false);
    store.handoffModalOpen = true;
  }

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== 'context-window-popover' && open) {
        open = false;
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

<div class="ctx-win-anchor">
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
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={popoverEl}
      class="ctx-win-popover"
      class:down={placement === 'down'}
      style={popoverStyle}
      role="dialog"
      aria-label="Context window usage"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handlePopoverKeydown}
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
      {:else if resolved.isEstimated}
        <div class="ctx-win-note">
          Estimated from conversation length. Exact token usage updates automatically during agent turns.
        </div>
      {:else if resolved.used === 0}
        <div class="ctx-win-note">
          Empty context window. Usage updates live as messages and tool outputs accumulate.
        </div>
      {/if}

      {#if store.activeChatId && (canReset || canHandoff)}
        <div class="ctx-win-actions">
          {#if canReset}
            <button
              type="button"
              class="ctx-win-action-btn"
              onclick={() => void handleResetContext()}
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span>Reset context</span>
            </button>
          {/if}
          {#if canHandoff}
            <button
              type="button"
              class="ctx-win-action-btn"
              onclick={handleOpenHandoff}
            >
              <ArrowRightLeft size={12} aria-hidden="true" />
              <span>Hand off</span>
            </button>
          {/if}
        </div>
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
    color: #f59e0b;
  }

  .ctx-win-trigger.critical {
    color: var(--danger);
  }

  .ctx-win-trigger:focus-visible {
    outline: 2px solid var(--accent-color);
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
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.5);
    z-index: 260;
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
    color: var(--accent-color);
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
    color: #f59e0b;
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
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.4;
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

  .ctx-win-action-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .ctx-win-action-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }
</style>
