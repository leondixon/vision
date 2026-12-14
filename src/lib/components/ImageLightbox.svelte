<script lang="ts">
  import { X, ZoomIn, ZoomOut, Download, ChevronLeft, ChevronRight, RotateCcw } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { resolveAttachmentUrl } from '../api';
  import { focusTrap } from '../focusTrap';
  import { store } from '../stores/app.svelte';
  import type { Attachment, BrowserScreenshot } from '../types';

  let zoom = $state(1);

  let stageEl = $state<HTMLDivElement | null>(null);
  let imgEl = $state<HTMLImageElement | null>(null);
  let naturalWidth = $state(0);
  let naturalHeight = $state(0);
  let fitScale = $state(1);
  let panning = $state<{ pointerId: number; x: number; y: number; left: number; top: number } | null>(
    null
  );

  function screenshotToAttachment(shot: BrowserScreenshot): Attachment {
    return {
      id: shot.id,
      filename: shot.filename,
      original_name: shot.title || shot.filename,
      mime: 'image/png',
      size: 0,
      url: shot.url,
      is_image: true,
      created_at: shot.created_at
    };
  }

  const galleryImages = $derived.by((): Attachment[] => {
    const current = store.lightboxAttachment;
    if (!current) return [];

    const all: Attachment[] = [
      ...store.messages.flatMap((m) => m.attachments.filter((a) => a.is_image)),
      ...store.activeChatScreenshots.map(screenshotToAttachment)
    ];

    if (all.some((a) => a.id === current.id)) {
      return all;
    }

    return [current];
  });

  const currentIndex = $derived.by(() => {
    const current = store.lightboxAttachment;
    if (!current) return -1;
    return galleryImages.findIndex((a) => a.id === current.id);
  });

  const hasMultiple = $derived(galleryImages.length > 1);

  // Reset zoom whenever the image changes. Effects run after render, so a cached image may
  // already be complete (its load event fired or never will): read its size directly then.
  $effect(() => {
    void store.lightboxAttachment?.id;
    const img = imgEl;
    untrack(() => {
      zoom = 1;
      panning = null;
      if (img?.complete && img.naturalWidth > 0) {
        naturalWidth = img.naturalWidth;
        naturalHeight = img.naturalHeight;
        computeFitScale();
      } else {
        naturalWidth = 0;
        naturalHeight = 0;
      }
    });
  });

  const MIN_ZOOM = 0.5;
  const MAX_ZOOM = 3;

  // Zoom is relative to the fit-to-stage size; the image is sized by layout (not transform)
  // so zooming past the stage grows the scroll area and every edge stays reachable.
  const displayWidth = $derived(naturalWidth > 0 ? Math.round(naturalWidth * fitScale * zoom) : 0);
  const displayHeight = $derived(naturalHeight > 0 ? Math.round(naturalHeight * fitScale * zoom) : 0);
  const canPan = $derived.by(() => {
    if (!stageEl || displayWidth === 0) return false;
    return displayWidth > stageEl.clientWidth || displayHeight > stageEl.clientHeight;
  });

  function computeFitScale() {
    if (naturalWidth === 0 || naturalHeight === 0) return;
    const maxW = window.innerWidth * 0.82;
    const maxH = window.innerHeight * 0.74;
    fitScale = Math.min(1, maxW / naturalWidth, maxH / naturalHeight);
  }

  function handleImageLoad(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    naturalWidth = img.naturalWidth;
    naturalHeight = img.naturalHeight;
    computeFitScale();
  }

  function setZoom(next: number, anchor?: { clientX: number; clientY: number }) {
    const clamped = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(next * 100) / 100));
    if (clamped === zoom) return;
    const el = stageEl;
    if (!el) {
      zoom = clamped;
      return;
    }
    const rect = el.getBoundingClientRect();
    const ax = anchor ? anchor.clientX - rect.left : el.clientWidth / 2;
    const ay = anchor ? anchor.clientY - rect.top : el.clientHeight / 2;
    const ratio = clamped / zoom;
    const targetLeft = (el.scrollLeft + ax) * ratio - ax;
    const targetTop = (el.scrollTop + ay) * ratio - ay;
    zoom = clamped;
    requestAnimationFrame(() => {
      el.scrollLeft = targetLeft;
      el.scrollTop = targetTop;
    });
  }

  function handleWheel(e: WheelEvent) {
    if (!(e.metaKey || e.ctrlKey)) return;
    e.preventDefault();
    const factor = Math.exp(-e.deltaY * 0.0025);
    setZoom(zoom * factor, e);
  }

  function handlePointerDown(e: PointerEvent) {
    if (!canPan || !stageEl || e.button !== 0) return;
    e.preventDefault();
    stageEl.setPointerCapture(e.pointerId);
    panning = {
      pointerId: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      left: stageEl.scrollLeft,
      top: stageEl.scrollTop
    };
  }

  function handlePointerMove(e: PointerEvent) {
    if (!panning || !stageEl || e.pointerId !== panning.pointerId) return;
    stageEl.scrollLeft = panning.left - (e.clientX - panning.x);
    stageEl.scrollTop = panning.top - (e.clientY - panning.y);
  }

  function endPan(e: PointerEvent) {
    if (!panning || e.pointerId !== panning.pointerId) return;
    stageEl?.releasePointerCapture(e.pointerId);
    panning = null;
  }

  function close() {
    store.lightboxAttachment = null;
  }

  function zoomIn() {
    setZoom(zoom + 0.25);
  }

  function zoomOut() {
    setZoom(zoom - 0.25);
  }

  function resetZoom() {
    zoom = 1;
  }

  function goPrev() {
    if (!hasMultiple || currentIndex < 0) return;
    const prevIdx = (currentIndex - 1 + galleryImages.length) % galleryImages.length;
    store.lightboxAttachment = galleryImages[prevIdx];
  }

  function goNext() {
    if (!hasMultiple || currentIndex < 0) return;
    const nextIdx = (currentIndex + 1) % galleryImages.length;
    store.lightboxAttachment = galleryImages[nextIdx];
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!store.lightboxAttachment) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      goPrev();
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      goNext();
    } else if (e.key === '+' || e.key === '=') {
      e.preventDefault();
      zoomIn();
    } else if (e.key === '-') {
      e.preventDefault();
      zoomOut();
    } else if (e.key === '0') {
      e.preventDefault();
      resetZoom();
    }
  }
  let pointerDownInside = false;

  function handleBackdropPointerDown(e: PointerEvent) {
    pointerDownInside = e.target !== e.currentTarget;
  }

  function handleBackdropClick(e: MouseEvent) {
    const wasInside = pointerDownInside;
    pointerDownInside = false;
    if (e.target === e.currentTarget && !wasInside) {
      close();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} onresize={computeFitScale} />

{#if store.lightboxAttachment}
  {@const att = store.lightboxAttachment}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    use:focusTrap
    class="lb-backdrop"
    role="dialog"
    aria-modal="true"
    aria-label="Image preview"
    tabindex="-1"
    onpointerdown={handleBackdropPointerDown}
    onclick={handleBackdropClick}
  >
    <div class="lb-toolbar" role="toolbar" aria-label="Image controls" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <button
        type="button"
        class="lb-tool-btn"
        onclick={zoomOut}
        disabled={zoom <= MIN_ZOOM}
        title="Zoom out (-)"
        aria-label="Zoom out"
      >
        <ZoomOut size={16} />
      </button>
      <span class="lb-zoom-label" aria-live="polite" aria-atomic="true">
        <span class="sr-only">Zoom </span>{Math.round(zoom * 100)}%
      </span>
      <button
        type="button"
        class="lb-tool-btn"
        onclick={zoomIn}
        disabled={zoom >= MAX_ZOOM}
        title="Zoom in (+)"
        aria-label="Zoom in"
      >
        <ZoomIn size={16} />
      </button>
      {#if zoom !== 1}
        <button
          type="button"
          class="lb-tool-btn"
          onclick={resetZoom}
          title="Reset zoom (0)"
          aria-label="Reset zoom"
        >
          <RotateCcw size={15} />
        </button>
      {/if}
      <div class="lb-divider"></div>
      <a
        class="lb-tool-btn"
        href={resolveAttachmentUrl(att.url)}
        download={att.original_name}
        target="_blank"
        rel="noopener noreferrer"
        title="Download image"
        aria-label="Download image"
      >
        <Download size={16} />
      </a>
    </div>

    <button
      type="button"
      class="lb-close"
      onclick={(e) => {
        e.stopPropagation();
        close();
      }}
      title="Close (Esc)"
      aria-label="Close image preview"
    >
      <X size={18} />
    </button>

    {#if hasMultiple}
      <button
        type="button"
        class="lb-nav lb-prev"
        onclick={(e) => {
          e.stopPropagation();
          goPrev();
        }}
        title="Previous image (Left arrow)"
        aria-label="Previous image"
      >
        <ChevronLeft size={22} />
      </button>
      <button
        type="button"
        class="lb-nav lb-next"
        onclick={(e) => {
          e.stopPropagation();
          goNext();
        }}
        title="Next image (Right arrow)"
        aria-label="Next image"
      >
        <ChevronRight size={22} />
      </button>
    {/if}

    <div class="lb-content" onclick={(e) => e.stopPropagation()}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        bind:this={stageEl}
        class="lb-stage"
        class:can-pan={canPan}
        class:panning={panning !== null}
        title={canPan ? 'Drag to pan · ⌘+scroll to zoom' : '⌘+scroll to zoom'}
        onwheel={handleWheel}
        onpointerdown={handlePointerDown}
        onpointermove={handlePointerMove}
        onpointerup={endPan}
        onpointercancel={endPan}
      >
        <img
          bind:this={imgEl}
          src={resolveAttachmentUrl(att.url)}
          alt={att.original_name}
          draggable="false"
          onload={handleImageLoad}
          style:width={displayWidth > 0 ? `${displayWidth}px` : undefined}
          style:height={displayHeight > 0 ? `${displayHeight}px` : undefined}
          class:sized={displayWidth > 0}
        />
      </div>
      <div class="lb-caption">
        <span>{att.original_name}</span>
        {#if hasMultiple && currentIndex >= 0}
          <span class="lb-counter">{currentIndex + 1} / {galleryImages.length}</span>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .lb-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.86);
    backdrop-filter: blur(10px);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 400;
    -webkit-app-region: no-drag;
  }

  .lb-toolbar {
    position: absolute;
    top: 18px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 5px 8px;
    border-radius: 999px;
    background: rgba(30, 30, 34, 0.92);
    border: 1px solid rgba(255, 255, 255, 0.12);
    z-index: 410;
    -webkit-app-region: no-drag;
  }

  .lb-tool-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    color: #e4e4e7;
    display: flex;
    align-items: center;
    justify-content: center;
    text-decoration: none;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .lb-tool-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.12);
    color: #ffffff;
  }

  .lb-tool-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .lb-zoom-label {
    min-width: 44px;
    text-align: center;
    font-size: 12px;
    font-weight: 500;
    color: #d4d4d8;
    font-variant-numeric: tabular-nums;
  }

  .lb-divider {
    width: 1px;
    height: 16px;
    background: rgba(255, 255, 255, 0.14);
    margin: 0 3px;
  }

  .lb-close {
    position: absolute;
    top: 18px;
    right: 18px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: #252528;
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 410;
    cursor: pointer;
    -webkit-app-region: no-drag;
    transition: background 0.12s ease;
  }

  .lb-close:hover {
    background: #35353a;
  }

  .lb-nav {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 42px;
    height: 42px;
    border-radius: 50%;
    background: rgba(32, 32, 36, 0.88);
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #ffffff;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 410;
    cursor: pointer;
    -webkit-app-region: no-drag;
    transition: background 0.12s ease;
  }

  .lb-nav:hover {
    background: rgba(52, 52, 58, 0.96);
  }

  .lb-prev {
    left: 20px;
  }

  .lb-next {
    right: 20px;
  }

  .lb-content {
    max-width: 86vw;
    max-height: 86vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
  }

  .lb-stage {
    max-width: 84vw;
    max-height: 76vh;
    overflow: auto;
    display: grid;
    place-items: safe center;
    border-radius: 14px;
    overscroll-behavior: contain;
  }

  .lb-stage.can-pan {
    cursor: grab;
  }

  .lb-stage.panning {
    cursor: grabbing;
    user-select: none;
  }

  .lb-stage img {
    max-width: 82vw;
    max-height: 74vh;
    border-radius: 14px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.6);
    -webkit-user-drag: none;
  }

  /* Once natural size is known, layout size drives zoom; drop the fit caps so it can grow. */
  .lb-stage img.sized {
    max-width: none;
    max-height: none;
  }

  .lb-caption {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: #d4d4d8;
  }

  .lb-counter {
    font-size: 12px;
    color: #a1a1aa;
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
  }
</style>
