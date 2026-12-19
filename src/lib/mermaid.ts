import type { Mermaid } from 'mermaid';

type MermaidTheme = 'dark' | 'light';

const MERMAID_CACHE_MAX = 200;
const MERMAID_FONT_FAMILY =
  'Inter, -apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display", system-ui, sans-serif';

const THEME_CONFIGS: Record<
  MermaidTheme,
  { theme: 'dark' | 'base'; themeVariables: Record<string, string> }
> = {
  dark: {
    theme: 'dark',
    themeVariables: {
      background: 'transparent',
      fontFamily: MERMAID_FONT_FAMILY,
      fontSize: '13px',
      primaryColor: '#1e2026',
      primaryTextColor: '#eef0f2',
      primaryBorderColor: '#5e6ad2',
      secondaryColor: '#16171b',
      secondaryTextColor: '#eef0f2',
      secondaryBorderColor: '#3a3d4a',
      tertiaryColor: '#22242c',
      tertiaryTextColor: '#eef0f2',
      tertiaryBorderColor: '#3a3d4a',
      lineColor: '#8b9099',
      textColor: '#eef0f2',
      titleColor: '#f7f8f8',
      mainBkg: '#1e2026',
      nodeBorder: '#4c5166',
      clusterBkg: '#16171b',
      clusterBorder: '#333644',
      edgeLabelBackground: '#16171b',
      labelBackground: '#16171b',
      noteBkgColor: '#22242c',
      noteTextColor: '#eef0f2',
      noteBorderColor: '#3a3d4a',
      actorBkg: '#1e2026',
      actorBorder: '#4c5166',
      actorTextColor: '#eef0f2',
      signalColor: '#9aa0a9',
      signalTextColor: '#eef0f2'
    }
  },
  light: {
    theme: 'base',
    themeVariables: {
      background: 'transparent',
      fontFamily: MERMAID_FONT_FAMILY,
      fontSize: '13px',
      primaryColor: '#eceef2',
      primaryTextColor: '#17181c',
      primaryBorderColor: '#5e6ad2',
      secondaryColor: '#f4f5f7',
      secondaryTextColor: '#17181c',
      secondaryBorderColor: '#c5cad4',
      tertiaryColor: '#e3e6ec',
      tertiaryTextColor: '#17181c',
      tertiaryBorderColor: '#c5cad4',
      lineColor: '#5f646c',
      textColor: '#17181c',
      titleColor: '#08090a',
      mainBkg: '#f4f5f7',
      nodeBorder: '#b6bcc8',
      clusterBkg: '#f7f8fa',
      clusterBorder: '#d2d6de',
      edgeLabelBackground: '#ffffff',
      labelBackground: '#ffffff',
      noteBkgColor: '#eef0f4',
      noteTextColor: '#17181c',
      noteBorderColor: '#c5cad4',
      actorBkg: '#f4f5f7',
      actorBorder: '#b6bcc8',
      actorTextColor: '#17181c',
      signalColor: '#4f535a',
      signalTextColor: '#17181c'
    }
  }
};

const svgCache = new Map<string, string>();
let mermaidPromise: Promise<Mermaid> | null = null;
let initializedTheme: MermaidTheme | null = null;
let renderQueue: Promise<void> = Promise.resolve();
let renderSeq = 0;

function getCurrentTheme(): MermaidTheme {
  if (typeof document === 'undefined') return 'dark';
  return document.documentElement.getAttribute('data-theme') === 'light' ? 'light' : 'dark';
}

function getCache(key: string): string | undefined {
  const hit = svgCache.get(key);
  if (hit === undefined) return undefined;
  // Promote on hit for true LRU eviction.
  svgCache.delete(key);
  svgCache.set(key, hit);
  return hit;
}

function setCache(key: string, svg: string): void {
  if (svgCache.has(key)) svgCache.delete(key);
  if (svgCache.size >= MERMAID_CACHE_MAX) {
    const oldest = svgCache.keys().next().value;
    if (oldest !== undefined) svgCache.delete(oldest);
  }
  svgCache.set(key, svg);
}

function loadMermaid(): Promise<Mermaid> {
  if (!mermaidPromise) {
    mermaidPromise = import('mermaid')
      .then((mod) => mod.default)
      .catch((err) => {
        mermaidPromise = null;
        throw err;
      });
  }
  return mermaidPromise;
}

function ensureThemeConfig(mermaid: Mermaid, theme: MermaidTheme): void {
  if (initializedTheme === theme) return;
  const preset = THEME_CONFIGS[theme];
  mermaid.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    suppressErrorRendering: true,
    theme: preset.theme,
    themeVariables: preset.themeVariables
  });
  initializedTheme = theme;
}

function cleanupOrphanMermaidNodes(renderId: string): void {
  if (typeof document === 'undefined') return;
  for (const id of [renderId, `d${renderId}`]) {
    const node = document.getElementById(id);
    if (node && node.parentElement === document.body) {
      node.remove();
    }
  }
}

function formatErrorMessage(err: unknown): string {
  const raw = err instanceof Error ? err.message : String(err ?? 'Unknown render error');
  const firstLine = raw
    .split('\n')
    .map((line) => line.trim())
    .find(Boolean);
  if (!firstLine) return 'Unable to render Mermaid diagram.';
  const trimmed = firstLine.length > 180 ? `${firstLine.slice(0, 179)}…` : firstLine;
  return `Diagram syntax error: ${trimmed}`;
}

function applySvg(
  container: HTMLElement,
  theme: MermaidTheme,
  source: string,
  svg: string,
  bindFunctions?: (element: Element) => void
): void {
  const stage = container.querySelector<HTMLElement>('[data-mermaid-stage="true"]');
  const errorEl = container.querySelector<HTMLElement>('[data-mermaid-error="true"]');
  const codeEl = container.querySelector<HTMLElement>('[data-mermaid-code="true"]');
  const toggleBtn = container.querySelector<HTMLButtonElement>('button[data-mermaid-toggle="true"]');
  if (!stage) return;

  stage.innerHTML = svg;
  const svgEl = stage.querySelector('svg');
  if (svgEl) {
    const rawMaxWidth = svgEl.style.maxWidth.trim();
    const maxWidthMatch = rawMaxWidth.match(/^([0-9.]+)px$/i);
    const viewBoxParts = (svgEl.getAttribute('viewBox') ?? '').trim().split(/[\s,]+/);
    const viewBoxWidth = viewBoxParts.length === 4 ? Number.parseFloat(viewBoxParts[2]) : NaN;
    const natural = maxWidthMatch
      ? Number.parseFloat(maxWidthMatch[1])
      : Number.isFinite(viewBoxWidth) && viewBoxWidth > 0
        ? viewBoxWidth
        : NaN;

    if (Number.isFinite(natural) && natural > 0) {
      svgEl.style.maxWidth = `min(100%, ${natural}px)`;
      // Floor scaling at 0.8x so wide diagrams scroll horizontally instead of shrinking into unreadable text.
      svgEl.style.minWidth = `${Math.round(natural * 0.8)}px`;
    } else {
      svgEl.style.maxWidth = '100%';
      svgEl.style.minWidth = '';
    }
    svgEl.style.height = 'auto';
  }
  bindFunctions?.(stage);

  container.classList.remove('is-error');
  container.dataset.mermaidRenderedTheme = theme;
  container.dataset.mermaidRenderedSource = source;

  if (errorEl) {
    errorEl.textContent = '';
    errorEl.hidden = true;
  }

  const showSource = container.classList.contains('is-source');
  stage.hidden = showSource;
  if (codeEl) codeEl.hidden = !showSource;
  if (toggleBtn) {
    toggleBtn.hidden = false;
    toggleBtn.setAttribute('aria-pressed', showSource ? 'true' : 'false');
    toggleBtn.setAttribute(
      'aria-label',
      showSource ? 'Show mermaid diagram' : 'Show mermaid source'
    );
    toggleBtn.textContent = showSource ? 'Diagram' : 'Code';
  }
}

function applyError(
  container: HTMLElement,
  theme: MermaidTheme,
  source: string,
  err: unknown
): void {
  const stage = container.querySelector<HTMLElement>('[data-mermaid-stage="true"]');
  const errorEl = container.querySelector<HTMLElement>('[data-mermaid-error="true"]');
  const codeEl = container.querySelector<HTMLElement>('[data-mermaid-code="true"]');
  const toggleBtn = container.querySelector<HTMLButtonElement>('button[data-mermaid-toggle="true"]');

  container.classList.add('is-error');
  container.dataset.mermaidRenderedTheme = theme;
  container.dataset.mermaidRenderedSource = source;

  if (stage) {
    stage.innerHTML = '';
    stage.hidden = true;
  }
  if (errorEl) {
    errorEl.textContent = formatErrorMessage(err);
    errorEl.hidden = false;
  }
  if (codeEl) {
    codeEl.hidden = false;
  }
  if (toggleBtn) {
    toggleBtn.hidden = true;
  }
}

function enqueueRender(task: () => Promise<void>): Promise<void> {
  const run = renderQueue.then(task, task);
  renderQueue = run.catch(() => {});
  return run;
}

function needsHydration(el: HTMLElement, theme: MermaidTheme, source: string): boolean {
  return (
    el.dataset.mermaidRenderedTheme !== theme || el.dataset.mermaidRenderedSource !== source
  );
}

export async function hydrateMermaidDiagrams(root?: ParentNode): Promise<void> {
  if (typeof document === 'undefined') return;
  const scope = root ?? document;
  const candidates = Array.from(scope.querySelectorAll<HTMLElement>('[data-md-mermaid="true"]'));
  if (candidates.length === 0) return;

  const currentTheme = getCurrentTheme();
  const pending: HTMLElement[] = [];

  for (const el of candidates) {
    if (!el.isConnected) continue;
    const source = el.getAttribute('data-mermaid-source') ?? '';
    if (!needsHydration(el, currentTheme, source)) continue;

    const cached = getCache(`${currentTheme}\0${source}`);
    if (cached !== undefined) {
      applySvg(el, currentTheme, source, cached);
    } else {
      pending.push(el);
    }
  }

  if (pending.length === 0) return;

  await enqueueRender(async () => {
    let mermaid: Mermaid;
    try {
      mermaid = await loadMermaid();
    } catch (err) {
      const theme = getCurrentTheme();
      for (const el of pending) {
        if (!el.isConnected) continue;
        const source = el.getAttribute('data-mermaid-source') ?? '';
        applyError(el, theme, source, err);
      }
      return;
    }

    for (const el of pending) {
      if (!el.isConnected) continue;
      const theme = getCurrentTheme();
      const source = el.getAttribute('data-mermaid-source') ?? '';
      if (!needsHydration(el, theme, source)) continue;

      const cacheKey = `${theme}\0${source}`;
      const cached = getCache(cacheKey);
      if (cached !== undefined) {
        applySvg(el, theme, source, cached);
        continue;
      }

      if (!source.trim()) {
        applyError(el, theme, source, new Error('Empty diagram definition.'));
        continue;
      }

      const renderId = `md-mermaid-${++renderSeq}`;
      try {
        ensureThemeConfig(mermaid, theme);
        const result = await mermaid.render(renderId, source);
        cleanupOrphanMermaidNodes(renderId);
        setCache(cacheKey, result.svg);

        // Skip applying if the element was removed or the theme switched while rendering.
        if (!el.isConnected || getCurrentTheme() !== theme) continue;
        const latestSource = el.getAttribute('data-mermaid-source') ?? '';
        if (latestSource !== source) continue;

        applySvg(el, theme, source, result.svg, result.bindFunctions);
      } catch (err) {
        cleanupOrphanMermaidNodes(renderId);
        if (!el.isConnected || getCurrentTheme() !== theme) continue;
        applyError(el, theme, source, err);
      }
    }
  });
}

function nodeHasMermaid(node: Node): boolean {
  if (node.nodeType !== 1) return false;
  const el = node as Element;
  return el.matches('[data-md-mermaid="true"]') || el.querySelector('[data-md-mermaid="true"]') !== null;
}

export function initMermaidObserver(root?: HTMLElement): () => void {
  if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') {
    return () => {};
  }

  const target = root ?? document.body;
  let scheduled = false;
  let disposed = false;

  const scheduleHydrate = () => {
    if (scheduled || disposed) return;
    scheduled = true;
    const flush = () => {
      scheduled = false;
      if (disposed) return;
      void hydrateMermaidDiagrams(target);
    };
    if (typeof requestAnimationFrame === 'function') {
      requestAnimationFrame(flush);
    } else {
      queueMicrotask(flush);
    }
  };

  const domObserver = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type !== 'childList' || mutation.addedNodes.length === 0) continue;
      for (const added of mutation.addedNodes) {
        if (nodeHasMermaid(added)) {
          scheduleHydrate();
          return;
        }
      }
    }
  });

  const themeObserver = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === 'attributes' && mutation.attributeName === 'data-theme') {
        scheduleHydrate();
        return;
      }
    }
  });

  domObserver.observe(target, { childList: true, subtree: true });
  themeObserver.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme']
  });

  // Hydrate any diagrams already mounted before the observer attached.
  scheduleHydrate();

  return () => {
    disposed = true;
    domObserver.disconnect();
    themeObserver.disconnect();
  };
}
