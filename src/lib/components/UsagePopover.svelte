<script lang="ts">
  import { untrack } from 'svelte';
  import { RefreshCw } from 'lucide-svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import { computeFloatingPosition } from '../floating';
  import { formatModelLabel, getModelBrand } from '../models';
  import { listenOutsideClick } from '../outsideClick';
  import { store } from '../stores/app.svelte';
  import {
    formatBucketShortName,
    formatCompactResetCountdown,
    formatGroupDisplayName,
    formatRelativeUpdated,
    formatResetCountdown,
    isClaudeQuotaGroup,
    isGeminiQuotaGroup,
    orderGroupBuckets,
    resolveModelUsage
  } from '../usage';

  interface Props {
    placement?: 'up' | 'down';
    /** Render only the usage breakdown (no trigger/popover) for hosting inside another popover. */
    embedded?: boolean;
  }

  let { placement = 'up', embedded = false }: Props = $props();

  let open = $state(false);
  let anchorEl = $state<HTMLDivElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let popoverStyle = $state('');

  const popoverKey = `usage-popover-${Math.random().toString(36).slice(2, 8)}`;
  const POPOVER_WIDTH = 264;
  const EDGE_PAD = 10;

  type UsageBrand = 'claude' | 'gemini' | 'default';

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const naturalHeight = popoverEl?.scrollHeight ?? 240;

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

  const OUTER_R = 8;
  const OUTER_CIRC = 2 * Math.PI * OUTER_R;
  const INNER_R = 4.5;
  const INNER_CIRC = 2 * Math.PI * INNER_R;
  const SINGLE_R = 7.5;
  const SINGLE_CIRC = 2 * Math.PI * SINGLE_R;

  const resolved = $derived(
    resolveModelUsage({
      agentId: store.activeAgentId,
      modelId: store.activeModel,
      providerModels: store.providerModels,
      usage: store.antigravityUsage
    })
  );

  const activeModelLabel = $derived(
    formatModelLabel(store.activeModel, store.providerModels)
  );

  function groupBrandOf(group: typeof resolved.activeGroup): UsageBrand {
    if (isClaudeQuotaGroup(group)) return 'claude';
    if (isGeminiQuotaGroup(group)) return 'gemini';
    return 'default';
  }

  const isDualRing = $derived(resolved.available && resolved.secondaryRingPct !== null);
  const activeBrand = $derived<UsageBrand>(groupBrandOf(resolved.activeGroup));
  const activeModelBrand = $derived(getModelBrand(activeModelLabel || store.activeModel));
  const allGroups = $derived(
    resolved.activeGroup ? [resolved.activeGroup, ...resolved.otherGroups] : []
  );

  const updatedLabel = $derived(
    formatRelativeUpdated(store.antigravityUsage?.fetched_at)
  );

  function arcPct(pct: number): number {
    if (!Number.isFinite(pct) || pct <= 0) return 0;
    return Math.min(100, Math.max(3, pct));
  }

  function barColor(
    pct: number,
    brand: UsageBrand,
    variant: 'primary' | 'secondary' = 'primary'
  ): string {
    if (pct >= 90) return 'var(--danger)';
    if (brand === 'claude') {
      if (variant === 'secondary') {
        return 'color-mix(in srgb, var(--brand-claude) 78%, var(--text-strong))';
      }
      return 'var(--brand-claude)';
    }
    if (brand === 'gemini') {
      if (variant === 'secondary') {
        return 'color-mix(in srgb, var(--brand-gemini) 62%, #c084fc)';
      }
      return 'var(--brand-gemini)';
    }
    if (pct >= 75) return 'var(--warning)';
    if (variant === 'secondary') {
      return 'color-mix(in srgb, var(--accent-color) 70%, var(--text-strong))';
    }
    return 'var(--accent-color)';
  }

  function refreshIfStale() {
    if (!resolved.supported) return;
    const fetchedMs = store.antigravityUsage?.fetched_at
      ? Date.parse(store.antigravityUsage.fetched_at)
      : 0;
    const stale =
      !store.antigravityUsage || !Number.isFinite(fetchedMs) || Date.now() - fetchedMs > 60_000;
    if (stale) {
      void store.refreshAntigravityUsage(false);
    }
  }

  $effect(() => {
    if (embedded) untrack(refreshIfStale);
  });

  function togglePopover(e: MouseEvent) {
    e.stopPropagation();
    open = !open;
    if (open) {
      updatePopoverPosition();
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: popoverKey })
      );
      refreshIfStale();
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
    return untrack(() => registerEscapeLayer(popoverKey, () => closePopover(true)));
  });

  $effect(() => {
    if (!open) return;
    return listenOutsideClick(
      () => [popoverEl, triggerEl],
      () => closePopover(false)
    );
  });

  function refreshUsage(e?: MouseEvent) {
    // aria-disabled instead of disabled so the focused button keeps focus while loading.
    if (store.antigravityUsageLoading) return;
    // Retry unmounts with the error row; park focus on the host dialog so its focusout
    // handler doesn't read the dropped focus as "left the popover" and close it.
    const btn = e?.currentTarget as HTMLElement | undefined;
    if (btn && btn.classList.contains('usage-retry-btn')) {
      btn.closest<HTMLElement>('[role="dialog"]')?.focus();
    }
    void store.refreshAntigravityUsage(true);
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

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== popoverKey && open) {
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

{#snippet usageErrorRow(message: string)}
  <div class="usage-error" role="alert">
    <span class="usage-error-text">Couldn't refresh usage: {message}</span>
    <button type="button" class="usage-retry-btn" onclick={refreshUsage}>Retry</button>
  </div>
{/snippet}

{#snippet usageBody()}
  {#if resolved.supported && resolved.available && allGroups.length > 0}
    {#each allGroups as group, groupIdx (group.name)}
      {@const groupName = formatGroupDisplayName(group)}
      {@const groupBrand = groupBrandOf(group)}
      {@const isActiveGroup = groupIdx === 0}
      {@const buckets = orderGroupBuckets(group.buckets)}
      {#if groupIdx > 0}
        <div class="usage-divider"></div>
      {/if}
      <div
        class="usage-group"
        class:claude={groupBrand === 'claude'}
        class:gemini={groupBrand === 'gemini'}
      >
        <div class="usage-group-hdr">
          <div
            class="usage-group-title"
            class:claude={groupBrand === 'claude'}
            class:gemini={groupBrand === 'gemini'}
          >
            {#if groupBrand === 'claude' || groupBrand === 'gemini'}
              <span
                class="usage-brand-dot"
                class:claude={groupBrand === 'claude'}
                class:gemini={groupBrand === 'gemini'}
                aria-hidden="true"
              ></span>
            {/if}
            <span class="usage-group-name">{groupName}</span>
          </div>
          {#if isActiveGroup}
            <button
              type="button"
              class="usage-refresh-btn"
              class:spinning={store.antigravityUsageLoading}
              aria-disabled={store.antigravityUsageLoading ? 'true' : undefined}
              aria-label="Refresh usage"
              title="Refresh usage"
              onclick={refreshUsage}
            >
              <RefreshCw size={12} aria-hidden="true" />
            </button>
            <span class="sr-only" aria-live="polite">
              {store.antigravityUsageLoading ? 'Refreshing usage data…' : ''}
            </span>
          {/if}
        </div>

        <div class="usage-buckets">
          {#each buckets as bucket, idx (bucket.id || `${bucket.window}-${idx}`)}
            {@const used = Math.max(0, Math.min(100, Math.round(bucket.used_pct)))}
            {@const winLabel = formatBucketShortName(bucket)}
            {@const compactReset = formatCompactResetCountdown(bucket.reset_time)}
            {@const fullReset = formatResetCountdown(bucket.reset_time)}
            {@const colorVariant = isActiveGroup && isDualRing && idx === 1 ? 'secondary' : 'primary'}
            {@const fillColor = barColor(used, groupBrand, colorVariant)}
            <div class="usage-row">
              <div class="usage-row-top">
                <span class="usage-row-left">
                  {#if isActiveGroup && isDualRing && idx < 2}
                    <span
                      class="usage-ring-swatch"
                      class:inner={idx === 1}
                      style:border-color={fillColor}
                      aria-hidden="true"
                    ></span>
                  {/if}
                  <span class="usage-row-name">{winLabel}</span>
                  {#if compactReset}
                    <span class="usage-row-reset" title={fullReset ?? undefined}>
                      {compactReset}
                    </span>
                  {/if}
                </span>
                <span class="usage-row-pct">{used}%</span>
              </div>

              <div
                class="usage-bar-track"
                role="progressbar"
                aria-valuenow={used}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-label={`${groupName} ${winLabel}: ${used}% used${fullReset ? `, ${fullReset}` : ''}`}
              >
                <div
                  class="usage-bar-fill"
                  style:width={`${used}%`}
                  style:background={fillColor}
                ></div>
              </div>
            </div>
          {/each}
        </div>
      </div>
    {/each}

    {#if store.usageError && !store.antigravityUsageLoading}
      {@render usageErrorRow(store.usageError)}
    {:else if updatedLabel}
      <div class="usage-footer">
        <span>{updatedLabel}</span>
      </div>
    {/if}
  {:else if resolved.supported}
    <div class="usage-group-hdr">
      <div class="usage-group-title">Usage</div>
      <button
        type="button"
        class="usage-refresh-btn"
        class:spinning={store.antigravityUsageLoading}
        aria-disabled={store.antigravityUsageLoading ? 'true' : undefined}
        aria-label="Refresh usage"
        title="Refresh usage"
        onclick={refreshUsage}
      >
        <RefreshCw size={12} aria-hidden="true" />
      </button>
    </div>

    <div class="usage-empty" aria-live="polite">
      {#if store.antigravityUsageLoading}
        <span>Loading usage data…</span>
      {:else if store.usageError || resolved.error}
        {@render usageErrorRow(store.usageError || resolved.error || '')}
      {:else}
        <span>Usage data is currently unavailable.</span>
      {/if}
    </div>
  {:else}
    <div class="usage-group-hdr">
      <div class="usage-group-title">{store.activeAgent?.name ?? store.activeAgentId}</div>
      <span
        class="usage-sub-inline"
        class:brand-gemini={activeModelBrand === 'gemini'}
        class:brand-claude={activeModelBrand === 'claude'}
        class:brand-grok={activeModelBrand === 'grok'}
      >{activeModelLabel}</span>
    </div>

    <div class="usage-empty" aria-live="polite">
      <span>
        Live 5-hour and weekly quota breakdowns are currently available for Antigravity models.
      </span>
    </div>
  {/if}
{/snippet}

{#if embedded}
  <div class="usage-embedded">
    {@render usageBody()}
  </div>
{:else}
<div class="usage-anchor" bind:this={anchorEl} onfocusout={handleAnchorFocusout}>
  <button
    bind:this={triggerEl}
    type="button"
    class="usage-trigger"
    class:open
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={resolved.summaryText}
    title={resolved.summaryText}
    onclick={togglePopover}
  >
    <svg viewBox="0 0 20 20" width="20" height="20" aria-hidden="true">
      {#if isDualRing && resolved.secondaryRingPct !== null}
        <!-- Outer ring: Weekly usage -->
        <circle
          cx="10"
          cy="10"
          r={OUTER_R}
          fill="none"
          stroke="var(--border-medium)"
          stroke-width="2.1"
        />
        {#if arcPct(resolved.primaryRingPct) > 0}
          <circle
            cx="10"
            cy="10"
            r={OUTER_R}
            fill="none"
            stroke={barColor(resolved.primaryRingPct, activeBrand, 'primary')}
            stroke-width="2.1"
            stroke-linecap="round"
            stroke-dasharray={OUTER_CIRC}
            stroke-dashoffset={OUTER_CIRC * (1 - arcPct(resolved.primaryRingPct) / 100)}
            transform="rotate(-90 10 10)"
          />
        {/if}

        <!-- Inner ring: 5-hour usage -->
        <circle
          cx="10"
          cy="10"
          r={INNER_R}
          fill="none"
          stroke="var(--border-subtle)"
          stroke-width="2"
        />
        {#if arcPct(resolved.secondaryRingPct) > 0}
          <circle
            cx="10"
            cy="10"
            r={INNER_R}
            fill="none"
            stroke={barColor(resolved.secondaryRingPct, activeBrand, 'secondary')}
            stroke-width="2"
            stroke-linecap="round"
            stroke-dasharray={INNER_CIRC}
            stroke-dashoffset={INNER_CIRC * (1 - arcPct(resolved.secondaryRingPct) / 100)}
            transform="rotate(-90 10 10)"
          />
        {/if}
      {:else if resolved.available}
        <circle
          cx="10"
          cy="10"
          r={SINGLE_R}
          fill="none"
          stroke="var(--border-medium)"
          stroke-width="2.2"
        />
        {#if arcPct(resolved.primaryRingPct) > 0}
          <circle
            cx="10"
            cy="10"
            r={SINGLE_R}
            fill="none"
            stroke={barColor(resolved.primaryRingPct, activeBrand, 'primary')}
            stroke-width="2.2"
            stroke-linecap="round"
            stroke-dasharray={SINGLE_CIRC}
            stroke-dashoffset={SINGLE_CIRC * (1 - arcPct(resolved.primaryRingPct) / 100)}
            transform="rotate(-90 10 10)"
          />
        {/if}
      {:else}
        <circle
          cx="10"
          cy="10"
          r={SINGLE_R}
          fill="none"
          stroke="var(--border-medium)"
          stroke-width="2"
          opacity="0.7"
        />
      {/if}
    </svg>
  </button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={popoverEl}
      class="usage-popover"
      style={popoverStyle}
      role="dialog"
      aria-label="Model usage breakdown"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      {@render usageBody()}
    </div>
  {/if}
</div>
{/if}

<style>
  .usage-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .usage-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1px solid transparent;
    background: transparent;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .usage-trigger:hover,
  .usage-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-subtle);
  }

  .usage-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .usage-popover {
    position: fixed;
    width: 264px;
    padding: 10px 11px;
    border-radius: 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: var(--shadow-pop);
    z-index: var(--z-popover);
    outline: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .usage-embedded {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .usage-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .usage-group-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 20px;
  }

  .usage-group-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.2;
  }

  .usage-group-title.claude .usage-group-name {
    color: var(--brand-claude-text);
  }

  .usage-group-title.gemini .usage-group-name {
    color: var(--brand-gemini-text);
    background: var(--brand-gemini-gradient);
    -webkit-background-clip: text;
    background-clip: text;
    -webkit-text-fill-color: transparent;
  }

  .usage-brand-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--brand-claude);
    flex-shrink: 0;
  }

  .usage-brand-dot.claude {
    background: var(--brand-claude);
  }

  .usage-brand-dot.gemini {
    background: var(--brand-gemini-gradient);
  }

  .usage-sub-inline {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .usage-sub-inline.brand-claude {
    color: var(--brand-claude-text);
  }

  .usage-sub-inline.brand-gemini {
    color: var(--brand-gemini-text);
    background: var(--brand-gemini-gradient);
    -webkit-background-clip: text;
    background-clip: text;
    -webkit-text-fill-color: transparent;
  }

  .usage-sub-inline.brand-grok {
    color: var(--brand-grok-text);
  }

  .usage-refresh-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    transition: background 0.12s ease, color 0.12s ease, border-color 0.12s ease;
  }

  .usage-refresh-btn:hover:not([aria-disabled='true']) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .usage-refresh-btn[aria-disabled='true'] {
    opacity: 0.65;
    cursor: default;
  }

  .usage-refresh-btn.spinning :global(svg) {
    animation: usage-spin 0.85s linear infinite;
  }

  @keyframes usage-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .usage-buckets {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .usage-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .usage-row-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    line-height: 1.2;
  }

  .usage-row-left {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }

  .usage-ring-swatch {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1.75px solid var(--accent-color);
    flex-shrink: 0;
  }

  .usage-ring-swatch.inner {
    width: 6px;
    height: 6px;
    margin: 0 1px;
  }

  .usage-row-name {
    color: var(--text-primary);
    font-weight: 500;
  }

  .usage-row-reset {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .usage-row-pct {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .usage-bar-track {
    width: 100%;
    height: 5px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .usage-bar-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 0.2s ease;
  }

  .usage-divider {
    height: 1px;
    background: var(--border-subtle);
  }

  .usage-footer {
    font-size: 10.5px;
    color: var(--text-muted);
    line-height: 1.2;
  }

  .usage-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    font-size: 11.5px;
    color: var(--text-primary);
    line-height: 1.35;
  }

  .usage-error-text {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .usage-retry-btn {
    flex: none;
    height: 22px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .usage-retry-btn:hover {
    background: var(--bg-surface-hover);
  }

  .usage-empty {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.4;
  }
</style>
