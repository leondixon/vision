<script lang="ts">
  import {
    ChevronLeft,
    ChevronRight,
    FileCode,
    GalleryHorizontalEnd,
    ImageOff,
    LayoutGrid,
    Maximize2
  } from 'lucide-svelte';
  import type { MarkdownCarouselSlide } from '../markdown';

  interface Props {
    slides: MarkdownCarouselSlide[];
    onOpenImage?: (src: string, alt: string) => void;
    onMarkdownClick?: (e: MouseEvent) => void;
  }

  let { slides, onOpenImage, onMarkdownClick }: Props = $props();

  let activeIndex = $state(0);
  let mode = $state<'carousel' | 'grid'>('carousel');
  let brokenSlides = $state<Record<number, boolean>>({});

  const safeIndex = $derived(
    slides.length === 0 ? 0 : Math.min(Math.max(0, activeIndex), slides.length - 1)
  );
  const currentSlide = $derived(slides[safeIndex] ?? null);
  const hasMultiple = $derived(slides.length > 1);
  const allImages = $derived(slides.length > 0 && slides.every((s) => Boolean(s.image)));

  function go(next: number) {
    if (slides.length <= 1) return;
    activeIndex = ((next % slides.length) + slides.length) % slides.length;
  }

  function markBroken(idx: number) {
    if (brokenSlides[idx]) return;
    brokenSlides = { ...brokenSlides, [idx]: true };
  }

  function markLoaded(idx: number) {
    if (!brokenSlides[idx]) return;
    const next = { ...brokenSlides };
    delete next[idx];
    brokenSlides = next;
  }

  function handleKeydown(e: KeyboardEvent) {
    if (mode !== 'carousel' || !hasMultiple) return;
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      go(safeIndex - 1);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      go(safeIndex + 1);
    }
  }

  function shortPath(raw: string): string {
    const parts = raw.split(/[\\/]/).filter(Boolean);
    return parts.length > 2 ? `…/${parts.slice(-2).join('/')}` : raw;
  }
</script>

{#if slides.length > 0}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    class="md-carousel-card"
    aria-roledescription="carousel"
    aria-label={allImages ? `Visual gallery (${slides.length} images)` : `Slide deck (${slides.length} slides)`}
    onkeydown={handleKeydown}
  >
    {#if hasMultiple}
      <header class="mc-header">
        <span class="mc-count" aria-live="polite">
          {#if mode === 'carousel'}
            Slide {safeIndex + 1} of {slides.length}
          {:else}
            {slides.length} {allImages ? 'images' : 'slides'}
          {/if}
        </span>
        <div class="mc-controls">
          <div class="mc-mode-group" role="group" aria-label="Gallery layout">
            <button
              type="button"
              class="mc-mode-btn"
              class:active={mode === 'carousel'}
              aria-pressed={mode === 'carousel'}
              onclick={() => (mode = 'carousel')}
              title="Carousel view"
            >
              <GalleryHorizontalEnd size={12} aria-hidden="true" />
              <span>Slides</span>
            </button>
            <button
              type="button"
              class="mc-mode-btn"
              class:active={mode === 'grid'}
              aria-pressed={mode === 'grid'}
              onclick={() => (mode = 'grid')}
              title="Grid view"
            >
              <LayoutGrid size={12} aria-hidden="true" />
              <span>Grid</span>
            </button>
          </div>
          {#if mode === 'carousel'}
            <div class="mc-nav-group">
              <button
                type="button"
                class="mc-icon-btn"
                onclick={() => go(safeIndex - 1)}
                aria-label="Previous slide"
                title="Previous slide (←)"
              >
                <ChevronLeft size={14} aria-hidden="true" />
              </button>
              <button
                type="button"
                class="mc-icon-btn"
                onclick={() => go(safeIndex + 1)}
                aria-label="Next slide"
                title="Next slide (→)"
              >
                <ChevronRight size={14} aria-hidden="true" />
              </button>
            </div>
          {/if}
        </div>
      </header>
    {/if}

    {#if mode === 'grid' && hasMultiple}
      <div class="mc-grid">
        {#each slides as slide, idx (idx)}
          <div class="mc-grid-item">
            {#if slide.image}
              {#if brokenSlides[idx]}
                <div class="mc-broken compact" role="status">
                  <ImageOff size={18} aria-hidden="true" />
                  <span class="mc-broken-title">{slide.image.alt || 'Image unavailable'}</span>
                  <code class="mc-broken-path">{shortPath(slide.image.rawSrc)}</code>
                </div>
              {:else}
                <button
                  type="button"
                  class="mc-grid-img-btn"
                  onclick={() => onOpenImage?.(slide.image!.src, slide.image!.alt)}
                  aria-label={`Inspect ${slide.image.alt || `image ${idx + 1}`} full size`}
                >
                  <img
                    src={slide.image.src}
                    alt={slide.image.alt}
                    loading="lazy"
                    onload={() => markLoaded(idx)}
                    onerror={() => markBroken(idx)}
                  />
                  <span class="mc-zoom-badge" aria-hidden="true">
                    <Maximize2 size={11} />
                  </span>
                </button>
              {/if}
              {#if slide.image.alt}
                <p class="mc-grid-caption">{slide.image.alt}</p>
              {/if}
            {:else}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="md-content mc-rich-slide" onclick={onMarkdownClick}>
                {@html slide.html}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {:else if currentSlide}
      <div class="mc-stage">
        {#if currentSlide.image}
          {#if brokenSlides[safeIndex]}
            <div class="mc-broken" role="status">
              <ImageOff size={22} aria-hidden="true" />
              <p class="mc-broken-title">Couldn't load image</p>
              {#if currentSlide.image.alt}
                <p class="mc-broken-alt">{currentSlide.image.alt}</p>
              {/if}
              <code class="mc-broken-path">{currentSlide.image.rawSrc}</code>
            </div>
          {:else}
            <div class="mc-image-frame">
              <button
                type="button"
                class="mc-image-trigger"
                onclick={() => onOpenImage?.(currentSlide.image!.src, currentSlide.image!.alt)}
                aria-label={`Zoom ${currentSlide.image.alt || `slide ${safeIndex + 1}`}`}
                title="Click to inspect full size"
              >
                <img
                  src={currentSlide.image.src}
                  alt={currentSlide.image.alt}
                  onload={() => markLoaded(safeIndex)}
                  onerror={() => markBroken(safeIndex)}
                />
                <span class="mc-expand-pill" aria-hidden="true">
                  <Maximize2 size={12} />
                  <span>Inspect</span>
                </span>
              </button>
            </div>
          {/if}
          {#if currentSlide.image.alt}
            <p class="mc-caption">{currentSlide.image.alt}</p>
          {/if}
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="md-content mc-rich-slide" onclick={onMarkdownClick}>
            {@html currentSlide.html}
          </div>
        {/if}
      </div>

      {#if hasMultiple}
        <div class="mc-thumbs" role="tablist" aria-label="Choose slide">
          {#each slides as slide, idx (idx)}
            <button
              type="button"
              role="tab"
              class="mc-thumb"
              class:active={idx === safeIndex}
              aria-selected={idx === safeIndex}
              aria-label={slide.image?.alt ? `Slide ${idx + 1}: ${slide.image.alt}` : `Slide ${idx + 1}`}
              title={slide.image?.alt || `Slide ${idx + 1}`}
              onclick={() => (activeIndex = idx)}
            >
              {#if slide.image && !brokenSlides[idx]}
                <img
                  src={slide.image.src}
                  alt=""
                  loading="lazy"
                  onerror={() => markBroken(idx)}
                />
              {:else if slide.image}
                <span class="mc-thumb-fallback"><ImageOff size={13} aria-hidden="true" /></span>
              {:else}
                <span class="mc-thumb-fallback">
                  <FileCode size={13} aria-hidden="true" />
                  <span>{idx + 1}</span>
                </span>
              {/if}
              <span class="mc-thumb-idx">{idx + 1}</span>
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .md-carousel-card {
    margin: 6px 0;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .mc-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
  }

  .mc-count {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .mc-controls {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .mc-mode-group {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    gap: 2px;
  }

  .mc-mode-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 7px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font: inherit;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background var(--motion-fast) ease, color var(--motion-fast) ease;
  }

  .mc-mode-btn:hover {
    color: var(--text-primary);
  }

  .mc-mode-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .mc-nav-group {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .mc-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--motion-fast) ease, color var(--motion-fast) ease;
  }

  .mc-icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .mc-icon-btn:focus-visible,
  .mc-mode-btn:focus-visible,
  .mc-thumb:focus-visible,
  .mc-image-trigger:focus-visible,
  .mc-grid-img-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .mc-stage {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .mc-image-frame {
    position: relative;
    border-radius: 8px;
    background: var(--bg-canvas, rgba(0, 0, 0, 0.24));
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mc-image-trigger {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    padding: 0;
    border: none;
    background: transparent;
    cursor: zoom-in;
  }

  .mc-image-trigger img {
    display: block;
    max-width: 100%;
    max-height: 440px;
    width: auto;
    height: auto;
    object-fit: contain;
  }

  .mc-expand-pill {
    position: absolute;
    right: 8px;
    bottom: 8px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 999px;
    background: rgba(15, 15, 18, 0.78);
    color: #f4f4f5;
    font-size: 11px;
    font-weight: 500;
    opacity: 0;
    transition: opacity var(--motion-fast) ease;
    pointer-events: none;
  }

  .mc-image-trigger:hover .mc-expand-pill,
  .mc-image-trigger:focus-visible .mc-expand-pill {
    opacity: 1;
  }

  .mc-caption {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .mc-rich-slide {
    padding: 4px 2px;
  }

  .mc-thumbs {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    overflow-x: auto;
    overscroll-behavior-x: contain;
  }

  .mc-thumb {
    position: relative;
    flex: 0 0 auto;
    width: 72px;
    height: 48px;
    padding: 0;
    border-radius: 6px;
    border: 1.5px solid var(--border-subtle);
    background: var(--bg-canvas, rgba(0, 0, 0, 0.25));
    overflow: hidden;
    cursor: pointer;
    opacity: 0.7;
    transition: opacity var(--motion-fast) ease, border-color var(--motion-fast) ease;
  }

  .mc-thumb:hover {
    opacity: 0.95;
  }

  .mc-thumb.active {
    opacity: 1;
    border-color: var(--accent, #60a5fa);
  }

  .mc-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .mc-thumb-fallback {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 3px;
    color: var(--text-muted);
    font-size: 11px;
  }

  .mc-thumb-idx {
    position: absolute;
    left: 3px;
    bottom: 3px;
    min-width: 15px;
    height: 15px;
    padding: 0 4px;
    border-radius: 4px;
    background: rgba(15, 15, 18, 0.78);
    color: #f4f4f5;
    font-size: 9.5px;
    font-weight: 600;
    line-height: 15px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .mc-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 10px;
    padding: 10px;
  }

  .mc-grid-item {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
  }

  .mc-grid-img-btn {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    aspect-ratio: 16 / 10;
    width: 100%;
    padding: 0;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-canvas, rgba(0, 0, 0, 0.24));
    overflow: hidden;
    cursor: zoom-in;
    transition: border-color var(--motion-fast) ease;
  }

  .mc-grid-img-btn:hover {
    border-color: var(--border-strong, var(--border-medium));
  }

  .mc-grid-img-btn img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .mc-zoom-badge {
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(15, 15, 18, 0.76);
    color: #f4f4f5;
    display: flex;
    align-items: center;
    justify-content: center;
    opacity: 0;
    transition: opacity var(--motion-fast) ease;
    pointer-events: none;
  }

  .mc-grid-img-btn:hover .mc-zoom-badge,
  .mc-grid-img-btn:focus-visible .mc-zoom-badge {
    opacity: 1;
  }

  .mc-grid-caption {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .mc-broken {
    padding: 20px 14px;
    border-radius: 8px;
    border: 1px dashed var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    text-align: center;
  }

  .mc-broken.compact {
    padding: 12px 10px;
    aspect-ratio: 16 / 10;
  }

  .mc-broken-title {
    margin: 0;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .mc-broken-alt {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .mc-broken-path {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10.5px;
  }
</style>
