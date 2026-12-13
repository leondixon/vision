<script lang="ts">
  import { RefreshCw } from 'lucide-svelte';
  import { formatModelLabel } from '../models';
  import { store } from '../stores/app.svelte';
  import {
    formatBucketShortName,
    formatBucketWindowLabel,
    formatRelativeUpdated,
    formatResetCountdown,
    orderGroupBuckets,
    resolveModelUsage
  } from '../usage';
  import type { AntigravityQuotaBucket } from '../types';

  interface Props {
    placement?: 'up' | 'down';
  }

  let { placement = 'up' }: Props = $props();

  let open = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let popoverStyle = $state('');

  const POPOVER_WIDTH = 316;
  const EDGE_PAD = 10;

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

  const isDualRing = $derived(resolved.available && resolved.secondaryRingPct !== null);

  const updatedLabel = $derived(
    formatRelativeUpdated(store.antigravityUsage?.fetched_at)
  );

  function arcPct(pct: number): number {
    if (!Number.isFinite(pct) || pct <= 0) return 0;
    return Math.min(100, Math.max(3, pct));
  }

  function severityColor(pct: number, variant: 'primary' | 'secondary' = 'primary'): string {
    if (pct >= 90) return 'var(--danger)';
    if (pct >= 75) return '#f59e0b';
    if (variant === 'secondary') {
      return 'color-mix(in srgb, var(--accent-color) 70%, var(--text-strong))';
    }
    return 'var(--accent-color)';
  }

  function bucketResetText(bucket: AntigravityQuotaBucket): string {
    const countdown = formatResetCountdown(bucket.reset_time);
    if (countdown) return countdown;
    if (bucket.description && bucket.description.trim()) return bucket.description.trim();
    if (bucket.used_pct <= 0) return 'Full quota available';
    return '';
  }

  function formatSharedModels(description: string | null | undefined): string | null {
    if (!description || !description.trim()) return null;
    const cleaned = description
      .trim()
      .replace(/^Models within this group:\s*/i, '')
      .trim();
    return cleaned ? `Shared by: ${cleaned}` : null;
  }

  function togglePopover(e: MouseEvent) {
    e.stopPropagation();
    open = !open;
    if (open) {
      updatePopoverPosition();
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: 'usage-popover' })
      );
      if (resolved.supported) {
        const fetchedMs = store.antigravityUsage?.fetched_at
          ? Date.parse(store.antigravityUsage.fetched_at)
          : 0;
        const stale = !store.antigravityUsage || !Number.isFinite(fetchedMs) || Date.now() - fetchedMs > 60_000;
        if (stale) {
          void store.refreshAntigravityUsage(false);
        }
      }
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

  function handleWindowClick() {
    if (open) open = false;
  }

  function handlePopoverKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closePopover(true);
    }
  }

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== 'usage-popover' && open) {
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

<svelte:window onclick={handleWindowClick} />

<div class="usage-anchor">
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
            stroke={severityColor(resolved.primaryRingPct, 'primary')}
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
            stroke={severityColor(resolved.secondaryRingPct, 'secondary')}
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
            stroke={severityColor(resolved.primaryRingPct, 'primary')}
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
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={popoverEl}
      class="usage-popover"
      class:down={placement === 'down'}
      style={popoverStyle}
      role="dialog"
      aria-label="Model usage breakdown"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handlePopoverKeydown}
    >
      {#if resolved.supported && resolved.available && resolved.activeGroup}
        {@const sharedNote = formatSharedModels(resolved.activeGroup.description)}
        <div class="usage-hdr">
          <div class="usage-hdr-text">
            <div class="usage-title">{resolved.activeGroup.name}</div>
            <div class="usage-sub">Active: {activeModelLabel}</div>
          </div>
          <button
            type="button"
            class="usage-refresh-btn"
            class:spinning={store.antigravityUsageLoading}
            disabled={store.antigravityUsageLoading}
            aria-label="Refresh usage"
            title="Refresh usage"
            onclick={() => void store.refreshAntigravityUsage(true)}
          >
            <RefreshCw size={13} />
          </button>
        </div>

        <div class="usage-buckets">
          {#each resolved.orderedBuckets as bucket, idx (bucket.id || `${bucket.window}-${idx}`)}
            {@const used = Math.max(0, Math.min(100, Math.round(bucket.used_pct)))}
            {@const left = Math.max(0, Math.min(100, Math.round(bucket.remaining_pct)))}
            {@const winLabel = formatBucketWindowLabel(bucket)}
            {@const resetText = bucketResetText(bucket)}
            {@const colorVariant = isDualRing && idx === 1 ? 'secondary' : 'primary'}
            <div class="usage-bucket">
              <div class="usage-bucket-top">
                <span class="usage-bucket-name">
                  {#if isDualRing && idx < 2}
                    <span
                      class="usage-ring-swatch"
                      class:inner={idx === 1}
                      style:border-color={severityColor(used, colorVariant)}
                      aria-hidden="true"
                    ></span>
                  {/if}
                  <span>{winLabel}</span>
                </span>
                <span class="usage-bucket-pct">
                  <strong>{used}% used</strong>
                  <span class="usage-left">· {left}% left</span>
                </span>
              </div>

              <div
                class="usage-bar-track"
                role="progressbar"
                aria-valuenow={used}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-label={`${winLabel}: ${used}% used`}
              >
                <div
                  class="usage-bar-fill"
                  style:width={`${used}%`}
                  style:background={severityColor(used, colorVariant)}
                ></div>
              </div>

              {#if resetText}
                <div class="usage-reset">{resetText}</div>
              {/if}
            </div>
          {/each}
        </div>

        {#if sharedNote}
          <div class="usage-shared">{sharedNote}</div>
        {/if}

        {#if resolved.otherGroups.length > 0}
          <div class="usage-divider"></div>
          <div class="usage-other-section">
            <div class="usage-section-label">Other model groups</div>
            {#each resolved.otherGroups as grp (grp.name)}
              {@const grpBuckets = orderGroupBuckets(grp.buckets)}
              <div class="usage-other-row">
                <span class="usage-other-name">{grp.name}</span>
                <span class="usage-other-vals">
                  {#each grpBuckets as b, bIdx (b.id || `${b.window}-${bIdx}`)}
                    {@const bUsed = Math.max(0, Math.min(100, Math.round(b.used_pct)))}
                    <span class="usage-other-pill">
                      {formatBucketShortName(b)}: {bUsed}%
                    </span>
                  {/each}
                </span>
              </div>
            {/each}
          </div>
        {/if}

        {#if updatedLabel}
          <div class="usage-footer">
            <span>{updatedLabel}</span>
          </div>
        {/if}
      {:else if resolved.supported}
        <div class="usage-hdr">
          <div class="usage-hdr-text">
            <div class="usage-title">Usage</div>
            <div class="usage-sub">Active: {activeModelLabel}</div>
          </div>
          <button
            type="button"
            class="usage-refresh-btn"
            class:spinning={store.antigravityUsageLoading}
            disabled={store.antigravityUsageLoading}
            aria-label="Refresh usage"
            title="Refresh usage"
            onclick={() => void store.refreshAntigravityUsage(true)}
          >
            <RefreshCw size={13} />
          </button>
        </div>

        <div class="usage-empty">
          {#if store.antigravityUsageLoading}
            <span>Loading usage data…</span>
          {:else if resolved.error}
            <span>{resolved.error}</span>
          {:else}
            <span>Usage data is currently unavailable.</span>
          {/if}
        </div>
      {:else}
        <div class="usage-hdr">
          <div class="usage-hdr-text">
            <div class="usage-title">{store.activeAgent?.name ?? store.activeAgentId}</div>
            <div class="usage-sub">Active: {activeModelLabel}</div>
          </div>
        </div>

        <div class="usage-empty">
          <span>
            Live 5-hour and weekly quota breakdowns are currently available for Antigravity models.
          </span>
        </div>
      {/if}
    </div>
  {/if}
</div>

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
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .usage-popover {
    position: fixed;
    width: 316px;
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

  .usage-hdr {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .usage-hdr-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .usage-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.25;
  }

  .usage-sub {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .usage-refresh-btn {
    width: 26px;
    height: 26px;
    border-radius: 8px;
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

  .usage-refresh-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .usage-refresh-btn:disabled {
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
    gap: 10px;
  }

  .usage-bucket {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .usage-bucket-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12.5px;
  }

  .usage-bucket-name {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-primary);
    font-weight: 500;
  }

  .usage-ring-swatch {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    border: 2px solid var(--accent-color);
    flex-shrink: 0;
  }

  .usage-ring-swatch.inner {
    width: 7px;
    height: 7px;
    margin: 0 1px;
  }

  .usage-bucket-pct {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    font-size: 12px;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .usage-left {
    color: var(--text-secondary);
    font-weight: 400;
  }

  .usage-bar-track {
    width: 100%;
    height: 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .usage-bar-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 0.2s ease;
  }

  .usage-reset {
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.3;
  }

  .usage-shared {
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.35;
  }

  .usage-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 2px 0;
  }

  .usage-other-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .usage-section-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .usage-other-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
  }

  .usage-other-name {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .usage-other-vals {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .usage-other-pill {
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .usage-footer {
    font-size: 11px;
    color: var(--text-muted);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .usage-empty {
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
    padding: 4px 2px;
  }
</style>
