<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { X, Users, Minus, Plus, Maximize2, MessagesSquare, HelpCircle } from 'lucide-svelte';
  import { registerEscapeLayer } from '../../escapeStack';
  import { listenOutsideClick } from '../../outsideClick';
  import { avatarImageFilter, getRobotAvatar } from '../../robotAvatars';
  import { getAnimationDelayOffset } from '../../chatStatus';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { SegmentedControl } from '../ui';
  import type { SegmentedOption } from '../ui';
  import {
    swarmStore,
    relativeTime,
    lastActiveAt,
    parseQuotaPct,
    quotaLevel,
    SWARM_STATE_GLYPH,
    SWARM_STATE_LABEL
  } from '../../stores/swarm.svelte';
  import type { SwarmGraphEdge, SwarmGraphNode, SwarmVisualState } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
    onOpenBoardSeq?: (seq: number) => void;
  }
  let { onSelectMember, onOpenBoardSeq }: Props = $props();

  const uid = $props.id();

  // Same 8-tooth gear geometry as ChatStatusIcon so working graph nodes match the chat cog.
  const GEAR_PATH =
    'M6.72 2.65 L7.01 0.67 L8.99 0.67 L9.28 2.65 A5.5 5.5 0 0 1 10.87 3.31 L12.49 2.12 L13.88 3.51 L12.69 5.13 A5.5 5.5 0 0 1 13.35 6.72 L15.33 7.01 L15.33 8.99 L13.35 9.28 A5.5 5.5 0 0 1 12.69 10.87 L13.88 12.49 L12.49 13.88 L10.87 12.69 A5.5 5.5 0 0 1 9.28 13.35 L8.99 15.33 L7.01 15.33 L6.72 13.35 A5.5 5.5 0 0 1 5.13 12.69 L3.51 13.88 L2.12 12.49 L3.31 10.87 A5.5 5.5 0 0 1 2.65 9.28 L0.67 8.99 L0.67 7.01 L2.65 6.72 A5.5 5.5 0 0 1 3.31 5.13 L2.12 3.51 L3.51 2.12 L5.13 3.31 A5.5 5.5 0 0 1 6.72 2.65Z M10.1 8 A2.1 2.1 0 1 0 5.9 8 A2.1 2.1 0 1 0 10.1 8Z';

  const VIEW_OPTIONS: SegmentedOption<'graph' | 'list'>[] = [
    { value: 'graph', label: 'Graph' },
    { value: 'list', label: 'List' }
  ];

  // Layout constants (SVG user units).
  const NW = 140; // node width
  const NH = 52; // node height
  const HG = 12; // horizontal gap between nodes in a leaf grid
  const RG = 26; // row gap inside a wrapped leaf grid
  const VG = 58; // vertical gap parent -> first child row
  const BG = 22; // gap between sibling subtrees
  const PAD = 18; // outer padding
  // Auto-fit may shrink to 55% so a whole clank fits the 360px drawer; past that it pans instead.
  const MIN_AUTO_SCALE = 0.55;
  // Below this container width leaf grids wrap at 2 columns so the graph fits the drawer.
  const NARROW_W = 400;
  // Pointer travel (px) before a press on the canvas becomes a pan instead of a click.
  const PAN_THRESHOLD = 4;
  const MIN_ZOOM = 0.4;
  const MAX_ZOOM = 2.5;
  const ZOOM_STEP = 1.2;
  // Mentions older than this many posts are drawn at the faintest opacity.
  const STALE_SEQ_SPAN = 60;

  interface Pos {
    x: number;
    y: number;
    row: number;
  }
  interface Block {
    w: number;
    h: number;
    items: { id: string; x: number; y: number; row: number }[];
  }
  interface SpawnLink {
    from: string;
    to: string;
    d: string;
  }
  interface MentionLink {
    key: string;
    from: string;
    to: string;
    count: number;
    lastSeq: number | null;
    d: string;
    lx: number;
    ly: number;
  }

  let containerW = $state(0);
  let canvasEl = $state<HTMLDivElement | null>(null);
  let svgEl = $state<SVGSVGElement | null>(null);
  let inspectorH = $state(0);
  let legendOpen = $state(false);
  let legendBtn = $state<HTMLButtonElement | null>(null);
  let legendEl = $state<HTMLDivElement | null>(null);
  let panning = $state(false);
  let selectedId = $state<string | null>(null);
  let activeId = $state<string | null>(null);
  let hoverId = $state<string | null>(null);
  let hoverEdge = $state<string | null>(null);
  let view = $state<'graph' | 'list'>('graph');
  let zoom = $state<number | null>(null);

  const graph = $derived(swarmStore.snapshot?.graph ?? { nodes: [], edges: [] });
  const nodeById = $derived(new Map(graph.nodes.map((n) => [n.id, n] as const)));
  const headSeq = $derived(swarmStore.snapshot?.meta.head_seq ?? 0);
  const narrow = $derived(containerW > 0 && containerW < NARROW_W);

  onMount(() => {
    if (!swarmStore.modelsCatalog && !swarmStore.loadingModels) void swarmStore.refreshModels(true);
  });

  const layout = $derived.by(() => {
    const nodes = graph.nodes;
    const byId = new Map(nodes.map((n) => [n.id, n] as const));
    const rootId = byId.has('coordinator') ? 'coordinator' : (nodes[0]?.id ?? null);
    const positions = new Map<string, Pos>();
    const parentOf = new Map<string, string | null>();
    const children = new Map<string, string[]>();
    if (!rootId) return { positions, parentOf, children, rootId, w: 0, h: 0 };

    for (const n of nodes) {
      if (n.id === rootId) {
        parentOf.set(n.id, null);
        continue;
      }
      const p = n.added_by && n.added_by !== n.id && byId.has(n.added_by) ? n.added_by : rootId;
      parentOf.set(n.id, p);
    }
    // Break any spawn cycles by re-attaching to the root.
    for (const n of nodes) {
      const seen = new Set([n.id]);
      let cur = parentOf.get(n.id) ?? null;
      while (cur) {
        if (seen.has(cur)) {
          parentOf.set(n.id, rootId);
          break;
        }
        seen.add(cur);
        cur = parentOf.get(cur) ?? null;
      }
    }

    for (const n of nodes) children.set(n.id, []);
    for (const n of nodes) {
      const p = parentOf.get(n.id);
      if (p) children.get(p)?.push(n.id);
    }

    const layoutTree = (id: string, depth: number): Block => {
      const kids = depth > 12 ? [] : (children.get(id) ?? []);
      if (kids.length === 0) return { w: NW, h: NH, items: [{ id, x: 0, y: 0, row: 0 }] };

      const branchKids = kids.filter((k) => (children.get(k)?.length ?? 0) > 0);
      const leafKids = kids.filter((k) => (children.get(k)?.length ?? 0) === 0);
      const blocks: Block[] = [];

      if (leafKids.length > 0) {
        const maxCols = narrow ? (branchKids.length > 0 ? 1 : 2) : branchKids.length > 0 ? 2 : 3;
        const cols = Math.min(maxCols, leafKids.length);
        const rows = Math.ceil(leafKids.length / cols);
        const gw = cols * NW + (cols - 1) * HG;
        const items: Block['items'] = [];
        leafKids.forEach((k, i) => {
          const r = Math.floor(i / cols);
          const c = i % cols;
          const inRow = r === rows - 1 ? leafKids.length - r * cols : cols;
          const rowW = inRow * NW + (inRow - 1) * HG;
          const offset = (gw - rowW) / 2;
          items.push({ id: k, x: offset + c * (NW + HG), y: r * (NH + RG), row: r });
        });
        blocks.push({ w: gw, h: rows * NH + (rows - 1) * RG, items });
      }
      for (const k of branchKids) blocks.push(layoutTree(k, depth + 1));

      const childrenW = blocks.reduce((s, b) => s + b.w, 0) + (blocks.length - 1) * BG;
      const w = Math.max(NW, childrenW);
      const items: Block['items'] = [{ id, x: (w - NW) / 2, y: 0, row: 0 }];
      let cx = (w - childrenW) / 2;
      for (const b of blocks) {
        for (const it of b.items) items.push({ ...it, x: cx + it.x, y: NH + VG + it.y });
        cx += b.w + BG;
      }
      const h = NH + VG + Math.max(...blocks.map((b) => b.h));
      return { w, h, items };
    };

    const root = layoutTree(rootId, 0);
    for (const it of root.items) positions.set(it.id, { x: it.x + PAD, y: it.y + PAD, row: it.row });
    // Orphans (unreachable due to depth guard) get appended on a final row.
    let ox = PAD;
    const orphanY = root.h + PAD + VG;
    let hasOrphans = false;
    for (const n of nodes) {
      if (!positions.has(n.id)) {
        positions.set(n.id, { x: ox, y: orphanY, row: 0 });
        ox += NW + HG;
        hasOrphans = true;
      }
    }
    // Keyboard siblings follow on-screen order (row, then column).
    for (const list of children.values()) {
      list.sort((a, b) => {
        const pa = positions.get(a);
        const pb = positions.get(b);
        return (pa?.y ?? 0) - (pb?.y ?? 0) || (pa?.x ?? 0) - (pb?.x ?? 0);
      });
    }
    const w = Math.max(root.w, ox - PAD - HG) + PAD * 2;
    const h = (hasOrphans ? orphanY + NH : root.h + PAD) + PAD;
    return { positions, parentOf, children, rootId, w, h };
  });

  const orderedIds = $derived(
    [...layout.positions.entries()]
      .sort((a, b) => a[1].y - b[1].y || a[1].x - b[1].x)
      .map(([id]) => id)
  );

  const depthOf = $derived.by(() => {
    const map = new Map<string, number>();
    for (const id of layout.positions.keys()) {
      let d = 0;
      let cur = layout.parentOf.get(id) ?? null;
      while (cur && d < 64) {
        d += 1;
        cur = layout.parentOf.get(cur) ?? null;
      }
      map.set(id, d);
    }
    return map;
  });

  function siblingsOf(id: string): string[] {
    const parent = layout.parentOf.get(id) ?? null;
    if (!parent) return [id];
    return layout.children.get(parent) ?? [id];
  }

  const spawnLinks = $derived.by<SpawnLink[]>(() => {
    const out: SpawnLink[] = [];
    for (const [id, pos] of layout.positions) {
      const parent = layout.parentOf.get(id);
      if (!parent) continue;
      const pp = layout.positions.get(parent);
      if (!pp) continue;
      const px = pp.x + NW / 2;
      const py = pp.y + NH;
      const cx = pos.x + NW / 2;
      const cy = pos.y;
      const busY = py + VG / 2;
      let d: string;
      if (pos.row > 0) {
        // Route through the column gutter so the line never crosses an upper-row node.
        const gx = pos.x - HG / 2;
        d = `M${px},${py} V${busY} H${gx} V${cy - RG / 2} H${cx} V${cy}`;
      } else {
        d = `M${px},${py} V${busY} H${cx} V${cy}`;
      }
      out.push({ from: parent, to: id, d });
    }
    return out;
  });

  function clip(cx: number, cy: number, dx: number, dy: number, pad: number): [number, number] {
    const hw = NW / 2 + pad;
    const hh = NH / 2 + pad;
    const tx = dx === 0 ? Infinity : hw / Math.abs(dx);
    const ty = dy === 0 ? Infinity : hh / Math.abs(dy);
    const t = Math.min(tx, ty);
    if (!Number.isFinite(t)) return [cx, cy];
    return [cx + dx * t, cy + dy * t];
  }

  const mentionLinks = $derived.by<MentionLink[]>(() => {
    const out: MentionLink[] = [];
    const placed: { x: number; y: number; w: number }[] = [];
    for (const e of graph.edges as SwarmGraphEdge[]) {
      if (e.kind !== 'mention' || e.from === e.to) continue;
      const a = layout.positions.get(e.from);
      const b = layout.positions.get(e.to);
      if (!a || !b) continue;
      const ax = a.x + NW / 2;
      const ay = a.y + NH / 2;
      const bx = b.x + NW / 2;
      const by = b.y + NH / 2;
      const dx = bx - ax;
      const dy = by - ay;
      const dist = Math.hypot(dx, dy) || 1;
      const nx = -dy / dist;
      const ny = dx / dist;
      const off = Math.min(64, Math.max(18, dist * 0.2));
      const qx = (ax + bx) / 2 + nx * off;
      const qy = (ay + by) / 2 + ny * off;
      const [sx, sy] = clip(ax, ay, qx - ax, qy - ay, 1);
      const [ex, ey] = clip(bx, by, qx - bx, qy - by, 4);
      const label = e.count > 99 ? '99+' : String(e.count);
      const bw = 10 + label.length * 6;
      const lx = 0.25 * sx + 0.5 * qx + 0.25 * ex;
      let ly = 0.25 * sy + 0.5 * qy + 0.25 * ey;
      // Nudge count badges that would sit on top of an earlier one.
      for (let tries = 0; tries < 4; tries++) {
        const hit = placed.some((b) => Math.abs(b.x - lx) < (b.w + bw) / 2 + 2 && Math.abs(b.y - ly) < 16);
        if (!hit) break;
        ly += 16;
      }
      placed.push({ x: lx, y: ly, w: bw });
      out.push({
        key: `${e.from}->${e.to}`,
        from: e.from,
        to: e.to,
        count: e.count,
        lastSeq: e.last_seq,
        d: `M${sx.toFixed(1)},${sy.toFixed(1)} Q${qx.toFixed(1)},${qy.toFixed(1)} ${ex.toFixed(1)},${ey.toFixed(1)}`,
        lx,
        ly
      });
    }
    return out;
  });

  function edgeWidth(count: number): number {
    return Math.min(3.5, Math.max(1, 1 + Math.log2(Math.max(1, count))));
  }

  function edgeRecency(lastSeq: number | null): number {
    if (lastSeq == null) return 0.35;
    const age = Math.max(0, headSeq - lastSeq);
    return 1 - (Math.min(age, STALE_SEQ_SPAN) / STALE_SEQ_SPAN) * 0.65;
  }

  function edgeTip(m: MentionLink): string {
    return `@${m.from} → @${m.to} · ${m.count}×${m.lastSeq != null ? ` · last #${m.lastSeq}` : ''}`;
  }

  const hoveredLink = $derived(hoverEdge ? (mentionLinks.find((m) => m.key === hoverEdge) ?? null) : null);
  const focusId = $derived(hoverId ?? selectedId);
  const neighbors = $derived.by(() => {
    const set = new Set<string>();
    if (hoveredLink) {
      set.add(hoveredLink.from);
      set.add(hoveredLink.to);
      return set;
    }
    if (!focusId) return set;
    set.add(focusId);
    for (const m of mentionLinks) {
      if (m.from === focusId) set.add(m.to);
      if (m.to === focusId) set.add(m.from);
    }
    for (const s of spawnLinks) {
      if (s.from === focusId) set.add(s.to);
      if (s.to === focusId) set.add(s.from);
    }
    return set;
  });
  const dimming = $derived(focusId !== null || hoveredLink !== null);

  function isEdgeHl(m: MentionLink): boolean {
    if (hoveredLink) return hoveredLink.key === m.key;
    return focusId !== null && (m.from === focusId || m.to === focusId);
  }

  const autoScale = $derived(
    !layout.w || !containerW ? 1 : Math.min(1, Math.max(MIN_AUTO_SCALE, containerW / layout.w))
  );
  const scale = $derived(zoom ?? autoScale);
  const displayW = $derived(layout.w * scale);
  const displayH = $derived(layout.h * scale);

  function clampZoom(z: number): number {
    return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));
  }

  /** Zoom keeping the graph point under `anchor` (canvas-relative px) fixed; defaults to the view centre. */
  async function zoomBy(factor: number, anchor?: { x: number; y: number }) {
    const el = canvasEl;
    const prev = scale;
    const next = clampZoom(prev * factor);
    if (next === prev) return;
    if (!el) {
      zoom = next;
      return;
    }
    const ax = anchor?.x ?? el.clientWidth / 2;
    const ay = anchor?.y ?? el.clientHeight / 2;
    // The SVG is horizontally centred while narrower than the canvas, so account for that margin.
    const marginX = (s: number) => Math.max(0, (el.clientWidth - layout.w * s) / 2);
    const gx = (el.scrollLeft + ax - marginX(prev)) / prev;
    const gy = (el.scrollTop + ay) / prev;
    zoom = next;
    await tick();
    el.scrollLeft = gx * next + marginX(next) - ax;
    el.scrollTop = gy * next - ay;
  }

  function fit() {
    zoom = layout.w && containerW ? clampZoom(containerW / layout.w) : null;
  }

  // Ctrl/⌘ + wheel (and trackpad pinch) zooms around the cursor; plain wheel keeps scrolling the
  // canvas/drawer. Needs a non-passive listener to stop the page zoom.
  $effect(() => {
    const el = canvasEl;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      const rect = el.getBoundingClientRect();
      void zoomBy(Math.exp(-e.deltaY * 0.0025), { x: e.clientX - rect.left, y: e.clientY - rect.top });
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  });

  // Non-reactive drag bookkeeping; only `panning` drives the UI.
  let panStart: { id: number; x: number; y: number; left: number; top: number } | null = null;
  let suppressClick = false;

  function onCanvasPointerDown(e: PointerEvent) {
    // Touch already pans natively via overflow scrolling.
    if (e.button !== 0 || e.pointerType === 'touch' || !canvasEl) return;
    panStart = { id: e.pointerId, x: e.clientX, y: e.clientY, left: canvasEl.scrollLeft, top: canvasEl.scrollTop };
  }

  function onCanvasPointerMove(e: PointerEvent) {
    const start = panStart;
    const el = canvasEl;
    if (!start || !el || e.pointerId !== start.id) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    if (!panning) {
      if (Math.hypot(dx, dy) < PAN_THRESHOLD) return;
      panning = true;
      el.setPointerCapture(e.pointerId);
    }
    el.scrollLeft = start.left - dx;
    el.scrollTop = start.top - dy;
  }

  function endPan(e: PointerEvent) {
    if (!panStart || e.pointerId !== panStart.id) return;
    if (panning) {
      suppressClick = true;
      canvasEl?.releasePointerCapture?.(e.pointerId);
    }
    panning = false;
    panStart = null;
  }

  // A drag that ends over a node must not also toggle that node.
  function onCanvasClickCapture(e: MouseEvent) {
    if (!suppressClick) return;
    suppressClick = false;
    e.stopPropagation();
    e.preventDefault();
  }

  const selectedNode = $derived(selectedId ? (nodeById.get(selectedId) ?? null) : null);
  const selectedMember = $derived(selectedId ? swarmStore.memberByName(selectedId) : null);
  const selParent = $derived(selectedId ? (layout.parentOf.get(selectedId) ?? null) : null);
  const selChildren = $derived(selectedId ? (layout.children.get(selectedId) ?? []) : []);
  const selOut = $derived(selectedId ? mentionLinks.filter((m) => m.from === selectedId) : []);
  const selIn = $derived(selectedId ? mentionLinks.filter((m) => m.to === selectedId) : []);
  const mentionCount = $derived(mentionLinks.length);
  const selPool = $derived.by(() => {
    const m = selectedMember;
    const cat = swarmStore.modelsCatalog;
    if (!m || !cat) return null;
    const info = cat.models.find((x) => x.id === m.model && x.backend === m.backend);
    return info ? (cat.pools.find((p) => p.pool === info.pool) ?? null) : null;
  });
  const rovingId = $derived(
    activeId && layout.positions.has(activeId) ? activeId : (selectedId ?? layout.rootId)
  );

  // Drop the selection if the node disappears (e.g. swarm switched).
  $effect(() => {
    if (selectedId && !nodeById.has(selectedId)) selectedId = null;
  });

  // Escape closes only the inspector overlay, never the whole drawer.
  $effect(() => {
    if (!selectedId) return;
    return untrack(() => registerEscapeLayer(`swarm-graph-inspector-${uid}`, () => closeInspector()));
  });

  $effect(() => {
    if (!legendOpen) return;
    return untrack(() => {
      const offEsc = registerEscapeLayer(`swarm-graph-legend-${uid}`, () => {
        legendOpen = false;
        legendBtn?.focus();
      });
      const offOutside = listenOutsideClick(() => [legendEl, legendBtn], () => (legendOpen = false));
      return () => {
        offEsc();
        offOutside();
      };
    });
  });

  function trunc(s: string, n: number): string {
    return s.length > n ? `${s.slice(0, n - 1)}…` : s;
  }

  function shortModel(model: string): string {
    return model.replace(/^(claude|agy|cursor):/, '').replace(/-preview$/, '');
  }

  function subtitle(n: SwarmGraphNode): string {
    if (n.id === layout.rootId && n.role === 'coordinator') return 'coordinator';
    const role = n.role?.trim();
    return role || shortModel(n.model);
  }

  function vstate(n: SwarmGraphNode): SwarmVisualState {
    return swarmStore.visualState({ name: n.id, state: n.state });
  }

  function nodeAria(n: SwarmGraphNode): string {
    const parts = [n.label || n.id, n.role || 'member', SWARM_STATE_LABEL[vstate(n)].toLowerCase(), `${n.post_count} posts`];
    if (n.model && n.model !== 'host') parts.push(shortModel(n.model));
    return parts.join(', ');
  }

  function nodeDescription(n: SwarmGraphNode): string {
    const parts: string[] = [];
    const parent = layout.parentOf.get(n.id);
    if (parent) parts.push(`spawned by ${parent}`);
    const kids = layout.children.get(n.id)?.length ?? 0;
    if (kids) parts.push(`${kids} ${kids === 1 ? 'child' : 'children'}`);
    const out = mentionLinks.filter((m) => m.from === n.id).reduce((s, m) => s + m.count, 0);
    if (out) parts.push(`mentions ${out}`);
    const reason = swarmStore.attention(n.id);
    if (reason) parts.push(`▲ ${reason}`);
    return parts.join(' · ');
  }

  function nameChars(n: SwarmGraphNode): number {
    // ~7px per 12px semibold glyph; leave room for the posts badge.
    const posts = n.post_count > 999 ? 4 : String(n.post_count).length;
    const badge = n.post_count > 0 ? 12 + posts * 6 + 8 : 8;
    return Math.max(6, Math.floor((NW - 28 - badge) / 7));
  }

  function focusNode(id: string) {
    activeId = id;
    const el = svgEl?.querySelector<SVGGElement>(`[data-node-id="${CSS.escape(id)}"]`);
    el?.focus();
  }

  /** Scroll the canvas so a node sits in the area not covered by the inspector overlay. */
  function revealNode(id: string) {
    const el = canvasEl;
    const p = layout.positions.get(id);
    if (!el || !p) return;
    const marginX = Math.max(0, (el.clientWidth - displayW) / 2);
    const left = p.x * scale + marginX;
    const top = p.y * scale;
    const w = NW * scale;
    const h = NH * scale;
    const visibleH = Math.max(h, el.clientHeight - inspectorH - 16);
    if (top < el.scrollTop) el.scrollTop = top - 8;
    else if (top + h > el.scrollTop + visibleH) el.scrollTop = top + h - visibleH + 8;
    if (left < el.scrollLeft) el.scrollLeft = left - 8;
    else if (left + w > el.scrollLeft + el.clientWidth) el.scrollLeft = left + w - el.clientWidth + 8;
  }

  async function openInspector(id: string) {
    selectedId = id;
    if (view !== 'graph') return;
    await tick();
    // Wait a frame so the overlay's measured height is current.
    requestAnimationFrame(() => revealNode(id));
  }

  function toggleNode(id: string) {
    activeId = id;
    if (selectedId === id) selectedId = null;
    else void openInspector(id);
  }

  function jumpTo(id: string) {
    void openInspector(id);
    if (view === 'graph') focusNode(id);
  }

  function closeInspector() {
    const id = selectedId;
    selectedId = null;
    if (id && view === 'graph') focusNode(id);
  }

  function handleNodeKeydown(e: KeyboardEvent, id: string) {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      toggleNode(id);
      return;
    }
    let next: string | null = null;
    if (e.key === 'ArrowUp') next = layout.parentOf.get(id) ?? null;
    else if (e.key === 'ArrowDown') next = layout.children.get(id)?.[0] ?? null;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      const sibs = siblingsOf(id);
      const i = sibs.indexOf(id);
      const j = e.key === 'ArrowRight' ? i + 1 : i - 1;
      next = sibs[j] ?? null;
    } else if (e.key === 'Home') next = layout.rootId;
    else if (e.key === 'End') next = orderedIds[orderedIds.length - 1] ?? null;
    else return;
    e.preventDefault();
    if (next) focusNode(next);
  }
</script>

{#snippet glyph(v: SwarmVisualState, seed?: string)}
  {#if v === 'working'}
    <ChatStatusIcon status="running" size={12} {seed} decorative />
  {:else}
    <span class="st-glyph st-{v}" aria-hidden="true">{SWARM_STATE_GLYPH[v]}</span>
  {/if}
{/snippet}

{#snippet inspector(n: SwarmGraphNode)}
  {@const vs = vstate(n)}
  {@const reason = swarmStore.attention(n.id)}
  {@const activeIso = selectedMember ? lastActiveAt(selectedMember) : null}
  {@const lastPost = selectedMember?.last_post_seq ?? null}
  <section
    class="inspector fam-{n.family}"
    class:overlay={view === 'graph'}
    aria-labelledby={`${uid}-insp-title`}
    bind:clientHeight={inspectorH}
  >
    <header class="insp-head">
      {@render glyph(vs, n.id)}
      <h4 id={`${uid}-insp-title`} title={n.label || n.id}>{n.label || n.id}</h4>
      <span class="state-pill st-{n.state}">{SWARM_STATE_LABEL[n.state]}</span>
      {#if reason}
        <span class="state-pill st-attention">▲ {reason}</span>
      {/if}
      <button type="button" class="icon-btn" aria-label="Close inspector" onclick={closeInspector}>
        <X size={13} />
      </button>
    </header>

    {#if selectedMember?.quota_exhausted}
      <p class="insp-error">Quota exhausted — switch model in Members to continue.</p>
    {/if}
    {#if selectedMember?.last_error}
      <p class="insp-error selectable">{selectedMember.last_error}</p>
    {/if}

    <dl class="insp-grid">
      <dt>Role</dt>
      <dd>{n.role || '—'}</dd>
      <dt>Model</dt>
      <dd><span class="fam-pill">{shortModel(n.model)}</span>{#if selectedMember?.effort}<span class="muted"> · {selectedMember.effort}</span>{/if}</dd>
      <dt>Backend</dt>
      <dd>{n.backend} · {n.family}</dd>
      {#if selPool}
        {@const five = selPool.exhausted ? 0 : parseQuotaPct(selPool.five_hour_remaining)}
        {@const week = selPool.exhausted ? 0 : parseQuotaPct(selPool.weekly_remaining)}
        <dt>Pool</dt>
        <dd class="pool">
          <span class="meters" aria-hidden="true">
            <span class="meter lvl-{quotaLevel(five)}"><span class="meter-fill" style:width={`${five ?? 100}%`}></span></span>
            <span class="meter lvl-{quotaLevel(week)}"><span class="meter-fill" style:width={`${week ?? 100}%`}></span></span>
          </span>
          <span class="mono">{selPool.pool}</span>
          <span class="muted">
            {selPool.exhausted
              ? 'exhausted'
              : [
                  selPool.five_hour_remaining && `5h ${selPool.five_hour_remaining}`,
                  selPool.weekly_remaining && `wk ${selPool.weekly_remaining}`
                ]
                  .filter(Boolean)
                  .join(' · ') || 'live'}
          </span>
        </dd>
      {/if}
      {#if n.group_name}
        <dt>Group</dt>
        <dd>{n.group_name}</dd>
      {/if}
      {#if selectedMember?.git_branch}
        <dt>Branch</dt>
        <dd class="mono">{selectedMember.git_branch}</dd>
      {/if}
      <dt>Posts</dt>
      <dd>{n.post_count}</dd>
      {#if activeIso}
        <dt>Last active</dt>
        <dd><time datetime={activeIso} title={new Date(activeIso).toLocaleString()}>{relativeTime(activeIso, swarmStore.nowMs)}</time></dd>
      {/if}
      {#if selParent}
        {@const parentId = selParent}
        <dt>Spawned by</dt>
        <dd>
          <button type="button" class="chip" onclick={() => jumpTo(parentId)}>@{parentId}</button>
        </dd>
      {/if}
      {#if selChildren.length > 0}
        <dt>Spawned</dt>
        <dd class="chips">
          {#each selChildren as c (c)}
            <button type="button" class="chip" onclick={() => jumpTo(c)}>@{c}</button>
          {/each}
        </dd>
      {/if}
      {#if selOut.length > 0}
        <dt>Mentions →</dt>
        <dd class="chips">
          {#each selOut as m (m.key)}
            {@const seq = m.lastSeq}
            <span class="chip-pair">
              <button
                type="button"
                class="chip"
                onclick={() => jumpTo(m.to)}
                aria-label={`Inspect ${m.to}, mentioned ${m.count} times`}
              >
                @{m.to} <span class="x">×{m.count}</span>
              </button>
              {#if seq != null && onOpenBoardSeq}
                <button
                  type="button"
                  class="chip seq"
                  onclick={() => onOpenBoardSeq?.(seq)}
                  aria-label={`Open board post #${seq}, latest mention of ${m.to}`}
                >#{seq}</button>
              {/if}
            </span>
          {/each}
        </dd>
      {/if}
      {#if selIn.length > 0}
        <dt>Mentioned by</dt>
        <dd class="chips">
          {#each selIn as m (m.key)}
            {@const seq = m.lastSeq}
            <span class="chip-pair">
              <button
                type="button"
                class="chip"
                onclick={() => jumpTo(m.from)}
                aria-label={`Inspect ${m.from}, mentioned this member ${m.count} times`}
              >
                @{m.from} <span class="x">×{m.count}</span>
              </button>
              {#if seq != null && onOpenBoardSeq}
                <button
                  type="button"
                  class="chip seq"
                  onclick={() => onOpenBoardSeq?.(seq)}
                  aria-label={`Open board post #${seq}, latest mention by ${m.from}`}
                >#{seq}</button>
              {/if}
            </span>
          {/each}
        </dd>
      {/if}
    </dl>

    <div class="insp-actions">
      {#if lastPost != null && onOpenBoardSeq}
        <button type="button" class="view-btn" onclick={() => onOpenBoardSeq?.(lastPost)}>
          <MessagesSquare size={12} aria-hidden="true" />
          <span>Open #{lastPost}</span>
        </button>
      {/if}
      {#if selectedMember && onSelectMember}
        {@const memberName = selectedMember.name}
        <button type="button" class="view-btn secondary" onclick={() => onSelectMember?.(memberName)}>
          <Users size={12} aria-hidden="true" />
          <span>View in Members</span>
        </button>
      {/if}
    </div>
  </section>
{/snippet}

<div class="graph-tab">
  {#if graph.nodes.length === 0}
    <p class="empty">No members in this clank yet.</p>
  {:else}
    <div class="toolbar" role="group" aria-label="Graph view controls">
      <SegmentedControl
        options={VIEW_OPTIONS}
        value={view}
        onChange={(v) => (view = v)}
        ariaLabel="View as"
        role="group"
        size="xs"
      />
      {#if view === 'graph'}
        <div class="seg" role="group" aria-label="Zoom">
          <button
            type="button"
            class="seg-btn icon"
            aria-label="Zoom out"
            title="Zoom out (Ctrl/⌘ + scroll)"
            disabled={scale <= MIN_ZOOM + 0.001}
            onclick={() => zoomBy(1 / ZOOM_STEP)}
          >
            <Minus size={12} aria-hidden="true" />
          </button>
          <button type="button" class="seg-btn" aria-label="Fit graph to width" title="Fit to width" onclick={fit}>
            <Maximize2 size={11} aria-hidden="true" />
            <span>Fit</span>
          </button>
          <button
            type="button"
            class="seg-btn icon"
            aria-label="Zoom in"
            title="Zoom in (Ctrl/⌘ + scroll)"
            disabled={scale >= MAX_ZOOM - 0.001}
            onclick={() => zoomBy(ZOOM_STEP)}
          >
            <Plus size={12} aria-hidden="true" />
          </button>
        </div>
        <span class="zoom-val" aria-live="off">{Math.round(scale * 100)}%</span>
      {/if}
      <div class="legend-wrap">
        <button
          type="button"
          class="seg-btn icon legend-btn"
          bind:this={legendBtn}
          aria-label="Graph legend"
          title="Legend"
          aria-expanded={legendOpen}
          aria-controls={`${uid}-legend`}
          onclick={() => (legendOpen = !legendOpen)}
        >
          <HelpCircle size={13} aria-hidden="true" />
        </button>
        {#if legendOpen}
          <div class="legend-pop" id={`${uid}-legend`} bind:this={legendEl}>
            <ul class="legend" role="list" aria-label="Graph legend">
              <li>
                <svg width="22" height="8" aria-hidden="true"><line x1="1" y1="4" x2="21" y2="4" class="spawn" /></svg>
                Spawn
              </li>
              <li class="wide">
                <svg width="24" height="10" aria-hidden="true">
                  <path d="M1,8 Q11,0 18,5" class="mention" />
                </svg>
                Mention (thicker = more, faded = older)
              </li>
              {#each ['working', 'waiting', 'stopped', 'killed', 'attention'] as const as v (v)}
                <li>{@render glyph(v)}{SWARM_STATE_LABEL[v]}</li>
              {/each}
              <li><span class="fam-swatch fam-claude" aria-hidden="true"></span>Claude</li>
              <li><span class="fam-swatch fam-gemini" aria-hidden="true"></span>Gemini</li>
              <li><span class="fam-swatch fam-grok" aria-hidden="true"></span>Grok</li>
              <li><span class="fam-swatch fam-other" aria-hidden="true"></span>Other</li>
            </ul>
            <p class="legend-tip">Drag to pan · Ctrl/⌘ + scroll to zoom</p>
          </div>
        {/if}
      </div>
    </div>

    {#if view === 'graph'}
      <p class="sr-only" id={`${uid}-help`}>
        Clank graph with {graph.nodes.length} members and {mentionCount} mention links. Up arrow moves to the
        member that spawned this one, Down to its first child, Left and Right between siblings. Enter inspects.
      </p>

      <div class="viewport" class:has-inspector={selectedNode !== null}>
        <!-- Pointer handlers implement mouse drag-to-pan; keyboard users navigate nodes with arrows. -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="canvas"
          class:panning
          bind:this={canvasEl}
          bind:clientWidth={containerW}
          style:padding-bottom={selectedNode ? `${inspectorH + 16}px` : undefined}
          onpointerdown={onCanvasPointerDown}
          onpointermove={onCanvasPointerMove}
          onpointerup={endPan}
          onpointercancel={endPan}
          onclickcapture={onCanvasClickCapture}
        >
          <svg
            bind:this={svgEl}
            class="graph-svg"
            role="group"
            aria-label="Clank spawn and mention graph"
            aria-describedby={`${uid}-help`}
            viewBox={`0 0 ${layout.w} ${layout.h}`}
            width={displayW}
            height={displayH}
          >
            <defs>
              <marker
                id={`${uid}-arrow`}
                viewBox="0 0 10 10"
                refX="8"
                refY="5"
                markerWidth="6"
                markerHeight="6"
                orient="auto-start-reverse"
              >
                <path d="M0,1 L9,5 L0,9 z" class="arrow" />
              </marker>
              <marker
                id={`${uid}-arrow-hl`}
                viewBox="0 0 10 10"
                refX="8"
                refY="5"
                markerWidth="6"
                markerHeight="6"
                orient="auto-start-reverse"
              >
                <path d="M0,1 L9,5 L0,9 z" class="arrow hl" />
              </marker>
              <clipPath id={`${uid}-avatar-clip`}>
                <rect x="10" y="13" width="24" height="24" rx="6" />
              </clipPath>
            </defs>

            <g class="spawn-layer" aria-hidden="true">
              {#each spawnLinks as s (s.to)}
                <path
                  d={s.d}
                  class="spawn"
                  class:hl={focusId !== null && (s.from === focusId || s.to === focusId)}
                  class:dim={dimming && !(focusId !== null && (s.from === focusId || s.to === focusId))}
                />
              {/each}
            </g>

            <g class="mention-layer" aria-hidden="true">
              {#each mentionLinks as m (m.key)}
                {@const hl = isEdgeHl(m)}
                <path
                  d={m.d}
                  class="mention"
                  class:hl
                  style:stroke-width={hl ? edgeWidth(m.count) + 0.6 : edgeWidth(m.count)}
                  style:opacity={hl ? 1 : dimming ? 0.12 : edgeRecency(m.lastSeq)}
                  marker-end={`url(#${uid}-${hl ? 'arrow-hl' : 'arrow'})`}
                />
              {/each}
              {#each mentionLinks as m (m.key)}
                <path
                  d={m.d}
                  class="mention-hit"
                  role="presentation"
                  onmouseenter={() => (hoverEdge = m.key)}
                  onmouseleave={() => (hoverEdge = null)}
                >
                  <title>{edgeTip(m)}</title>
                </path>
              {/each}
              {#each mentionLinks as m (m.key)}
                {@const hl = isEdgeHl(m)}
                {@const label = m.count > 99 ? '99+' : String(m.count)}
                {@const bw = 10 + label.length * 6}
                <g
                  class="badge"
                  class:hl
                  class:dim={dimming && !hl}
                  transform={`translate(${m.lx.toFixed(1)},${m.ly.toFixed(1)})`}
                >
                  <title>{edgeTip(m)}</title>
                  <rect x={-bw / 2} y="-7" width={bw} height="14" rx="7" />
                  <text x="0" y="3.5" text-anchor="middle">{label}</text>
                </g>
              {/each}
            </g>

            <g class="node-layer" role="tree" aria-label="Clank members by who spawned them">
              {#each graph.nodes as n, ni (n.id)}
                {@const p = layout.positions.get(n.id)}
                {#if p}
                  {@const isSel = selectedId === n.id}
                  {@const vs = vstate(n)}
                  {@const posts = n.post_count > 999 ? '999+' : String(n.post_count)}
                  {@const pw = 12 + posts.length * 6}
                  {@const sibs = siblingsOf(n.id)}
                  {@const kids = layout.children.get(n.id)?.length ?? 0}
                  {@const av = swarmStore.memberAvatar(n.id)}
                  {@const avDef = getRobotAvatar(av.avatar)}
                  {@const avFilter = avatarImageFilter(av.hueRotate, av.saturate)}
                  <g
                    class="node fam-{n.family} st-{n.state}"
                    class:selected={isSel}
                    class:attention={vs === 'attention'}
                    class:dim={dimming && !neighbors.has(n.id)}
                    data-node-id={n.id}
                    transform={`translate(${p.x},${p.y})`}
                    role="treeitem"
                    tabindex={rovingId === n.id ? 0 : -1}
                    aria-label={nodeAria(n)}
                    aria-describedby={`${uid}-desc-${ni}`}
                    aria-level={(depthOf.get(n.id) ?? 0) + 1}
                    aria-setsize={sibs.length}
                    aria-posinset={sibs.indexOf(n.id) + 1}
                    aria-selected={isSel}
                    aria-expanded={kids > 0 ? true : undefined}
                    onclick={() => toggleNode(n.id)}
                    onkeydown={(e) => handleNodeKeydown(e, n.id)}
                    onmouseenter={() => (hoverId = n.id)}
                    onmouseleave={() => (hoverId = null)}
                    onfocus={() => {
                      activeId = n.id;
                      hoverId = n.id;
                    }}
                    onblur={() => (hoverId = null)}
                  >
                    <title>{n.label || n.id}{n.role ? ` — ${n.role}` : ''} · {SWARM_STATE_LABEL[vs]}</title>
                    {#if vs === 'attention'}
                      <rect class="attn-ring" x="-3" y="-3" width={NW + 6} height={NH + 6} rx="12" />
                    {/if}
                    <rect class="node-bg" width={NW} height={NH} rx="10" />
                    <rect class="node-accent" x="0" y="8" width="4" height={NH - 16} rx="2" style:fill={av.accent} />
                    {#if avDef}
                      <rect x="10" y="13" width="24" height="24" rx="6" fill="#151619" />
                      <image
                        href={avDef.src}
                        x="10"
                        y="13"
                        width="24"
                        height="24"
                        clip-path={`url(#${uid}-avatar-clip)`}
                        style:filter={avFilter ?? null}
                        style:image-rendering="pixelated"
                      />
                      <rect
                        x="10"
                        y="13"
                        width="24"
                        height="24"
                        rx="6"
                        fill="none"
                        stroke={av.accent}
                        stroke-opacity="0.7"
                        stroke-width="1.25"
                      />
                    {/if}
                    {#if vs === 'working'}
                      <g class="node-cog-wrap" transform="translate(37.5 12.5) scale(0.6875)">
                        <g class="node-cog" style:animation-delay={getAnimationDelayOffset(n.id)}>
                          <path d={GEAR_PATH} fill="currentColor" fill-rule="evenodd" />
                        </g>
                      </g>
                    {:else}
                      <text class="node-glyph st-{vs}" x="43" y="22" text-anchor="middle">{SWARM_STATE_GLYPH[vs]}</text>
                    {/if}
                    <text class="node-name" x="51" y="22">{trunc(n.label || n.id, Math.max(6, nameChars(n) - 3))}</text>
                    <text class="node-sub" x="40" y="40">{trunc(subtitle(n), 16)}</text>
                    {#if n.post_count > 0}
                      <g class="posts" transform={`translate(${NW - 8 - pw},10)`}>
                        <rect width={pw} height="14" rx="7" />
                        <text x={pw / 2} y="10.5" text-anchor="middle">{posts}</text>
                      </g>
                    {/if}
                  </g>
                {/if}
              {/each}
            </g>
          </svg>
        </div>
        {#if selectedNode}
          {@render inspector(selectedNode)}
        {/if}
      </div>

      <div class="sr-only">
        {#each graph.nodes as n, ni (n.id)}
          <span id={`${uid}-desc-${ni}`}>{nodeDescription(n)}</span>
        {/each}
      </div>

      {#if hoveredLink}
        <p class="edge-tip" aria-hidden="true">{edgeTip(hoveredLink)}</p>
      {/if}
    {:else}
      <table class="list">
        <caption class="sr-only">Clank members, who spawned them, state and mentions</caption>
        <thead>
          <tr>
            <th scope="col">Member</th>
            <th scope="col">Spawned by</th>
            <th scope="col">State</th>
            <th scope="col" class="num">Posts</th>
            <th scope="col" class="num">Mentions in / out</th>
          </tr>
        </thead>
        <tbody>
          {#each orderedIds as id (id)}
            {@const n = nodeById.get(id)}
            {#if n}
              {@const vs = vstate(n)}
              {@const av = swarmStore.memberAvatar(n.id)}
              {@const mIn = mentionLinks.filter((m) => m.to === id).reduce((s, m) => s + m.count, 0)}
              {@const mOut = mentionLinks.filter((m) => m.from === id).reduce((s, m) => s + m.count, 0)}
              <tr class:selected={selectedId === id}>
                <th scope="row">
                  <button
                    type="button"
                    class="row-btn"
                    style:padding-left={`${(depthOf.get(id) ?? 0) * 10}px`}
                    aria-pressed={selectedId === id}
                    onclick={() => toggleNode(id)}
                  >
                    <RobotAvatar
                      avatar={av.avatar}
                      accent={av.accent}
                      hueRotate={av.hueRotate}
                      saturate={av.saturate}
                      name={n.label || n.id}
                      size={16}
                      rounded="rounded"
                    />
                    <span>@{n.label || n.id}</span>
                  </button>
                </th>
                <td>{layout.parentOf.get(id) ? `@${layout.parentOf.get(id)}` : '—'}</td>
                <td class="state-cell">
                  {@render glyph(vs, n.id)}
                  <span>{SWARM_STATE_LABEL[vs]}</span>
                </td>
                <td class="num">{n.post_count}</td>
                <td class="num">{mIn} / {mOut}</td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
      {#if selectedNode}
        {@render inspector(selectedNode)}
      {/if}
    {/if}

    {#if graph.nodes.length === 1}
      <p class="hint">No clankers spawned yet — they appear here as the coordinator adds them.</p>
    {/if}


  {/if}
</div>

<style>
  .graph-tab {
    display: flex;
    flex-direction: column;
    gap: 10px;
    --fam-claude: #d97757;
    --fam-gemini: #4c8df6;
    --fam-grok: #a78bfa;
    --fam-other: #8a8f98;
  }

  .fam-claude {
    --fam: var(--fam-claude);
  }
  .fam-gemini {
    --fam: var(--fam-gemini);
  }
  .fam-grok {
    --fam: var(--fam-grok);
  }
  .fam-other {
    --fam: var(--fam-other);
  }

  .empty,
  .hint {
    margin: 4px 0;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    justify-content: flex-end;
  }

  .legend-wrap {
    position: relative;
  }

  .legend-btn {
    border: 1px solid var(--border-subtle);
    border-radius: 7px;
  }

  .legend-btn[aria-expanded='true'] {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .legend-pop {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 5;
    width: min(260px, calc(100vw - 32px));
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.22);
  }

  .legend-tip {
    margin: 8px 0 0;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .seg {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border: none;
    border-radius: 7px;
    background: var(--bg-track);
  }

  .seg-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out);
  }

  .seg-btn.icon {
    padding: 0 6px;
  }

  .seg-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .seg-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .seg-btn:focus-visible,
  .legend-btn:focus-visible,
  .chip:focus-visible,
  .view-btn:focus-visible,
  .icon-btn:focus-visible,
  .row-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .zoom-val {
    min-width: 36px;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .edge-tip {
    margin: -4px 0 0;
    font-size: 11px;
    color: var(--text-secondary);
    font-family: var(--font-mono);
  }

  .viewport {
    position: relative;
  }

  .viewport.has-inspector .canvas {
    min-height: 260px;
  }

  .canvas {
    width: 100%;
    max-height: min(70vh, 720px);
    overflow: auto;
    overscroll-behavior: contain;
    cursor: grab;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background:
      radial-gradient(circle, var(--border-subtle) 1px, transparent 1px) 0 0 / 16px 16px,
      var(--bg-elevated);
  }

  .canvas.panning {
    cursor: grabbing;
  }

  .graph-svg {
    display: block;
    margin: 0 auto;
    overflow: visible;
    user-select: none;
  }

  /* ---- Edges ---- */
  .spawn {
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1.2;
    stroke-dasharray: 3 4;
    opacity: 0.7;
    transition: opacity 140ms ease, stroke 140ms ease;
  }

  .spawn.hl {
    stroke: var(--text-secondary);
    opacity: 1;
  }

  .spawn.dim {
    opacity: 0.25;
  }

  .mention {
    fill: none;
    stroke: var(--accent-color);
    stroke-width: 1.4;
    stroke-linecap: round;
    transition: opacity 140ms ease, stroke-width 140ms ease;
  }

  .mention-hit {
    fill: none;
    stroke: transparent;
    stroke-width: 10;
    pointer-events: stroke;
    cursor: help;
  }

  .arrow {
    fill: var(--accent-color);
    opacity: 0.6;
  }

  .arrow.hl {
    opacity: 1;
  }

  .badge rect {
    fill: var(--bg-elevated);
    stroke: var(--accent-border);
    stroke-width: 1;
  }

  .badge text {
    font-size: 9.5px;
    font-weight: 600;
    fill: var(--accent-text);
    font-variant-numeric: tabular-nums;
  }

  .badge.hl rect {
    fill: var(--accent-color);
    stroke: var(--accent-color);
  }

  .badge.hl text {
    fill: #fff;
  }

  .badge.dim {
    opacity: 0.2;
  }

  /* ---- Nodes ---- */
  .node {
    cursor: pointer;
    outline: none;
    transition: opacity 140ms ease;
  }

  .node.dim {
    opacity: 0.45;
  }

  .node-bg {
    fill: var(--bg-surface);
    stroke: color-mix(in srgb, var(--fam) 45%, var(--border-medium));
    stroke-width: 1;
    transition: stroke 120ms ease, fill 120ms ease;
  }

  .node:hover .node-bg {
    fill: var(--bg-surface-hover);
  }

  .node.selected .node-bg {
    stroke: var(--accent-color);
    stroke-width: 2;
    fill: color-mix(in srgb, var(--accent-color) 8%, var(--bg-surface));
  }

  .node:focus-visible .node-bg {
    stroke: var(--focus-ring);
    stroke-width: 2.5;
  }

  .node.st-killed .node-bg {
    stroke-dasharray: 4 3;
  }

  .attn-ring {
    fill: none;
    stroke: var(--swarm-st-attention);
    stroke-width: 2;
  }

  .node-cog-wrap {
    color: var(--swarm-st-working);
  }

  .node-cog {
    transform-origin: 8px 8px;
    animation: node-cog-spin 2.4s linear infinite;
  }

  @keyframes node-cog-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .node-glyph {
    font-size: 11px;
    fill: var(--swarm-st-stopped);
  }

  .node-glyph.st-attention {
    fill: var(--swarm-st-attention);
  }

  .node-glyph.st-waiting {
    fill: var(--swarm-st-waiting);
  }

  .node-glyph.st-killed {
    fill: var(--swarm-st-killed);
  }

  .node.st-killed .node-name,
  .node.st-stopped .node-name {
    fill: var(--text-secondary);
  }

  .node-accent {
    fill: var(--fam);
  }

  .node-name {
    font-size: 12px;
    font-weight: 600;
    fill: var(--text-strong);
  }

  .node-sub {
    font-size: 10px;
    fill: var(--text-secondary);
  }

  .posts rect {
    fill: var(--bg-surface-active);
  }

  .posts text {
    font-size: 9.5px;
    font-weight: 600;
    fill: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  /* ---- Inspector ---- */
  .inspector {
    max-height: 55vh;
    overflow-y: auto;
    padding: 10px 12px 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 -8px 24px rgba(0, 0, 0, 0.22);
    display: flex;
    flex-direction: column;
    gap: 9px;
  }

  /* Docked over the bottom of the graph viewport so details never push the graph off screen. */
  .inspector.overlay {
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: 8px;
    z-index: 3;
    max-height: calc(100% - 16px);
    cursor: auto;
  }

  .insp-head {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .insp-head h4 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .state-pill {
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    text-transform: capitalize;
  }

  .state-pill.st-working {
    background: var(--success-soft);
    color: var(--swarm-st-working);
  }

  .state-pill.st-waiting {
    background: var(--warning-soft);
    color: var(--swarm-st-waiting);
  }

  .state-pill.st-killed {
    background: var(--danger-soft);
    color: var(--swarm-st-killed);
  }

  .state-pill.st-attention {
    background: var(--danger-soft);
    color: var(--swarm-st-attention);
    text-transform: none;
  }

  .icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .insp-grid {
    margin: 0;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 5px 12px;
    font-size: 12px;
  }

  .insp-grid dt {
    color: var(--text-muted);
    font-size: 11.5px;
    white-space: nowrap;
  }

  .insp-grid dd {
    margin: 0;
    color: var(--text-primary);
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 19px;
    padding: 0 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .chip:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .chip-pair {
    display: inline-flex;
    gap: 2px;
  }

  .chip.seq {
    font-family: var(--font-mono);
    font-size: 10px;
  }

  .chip .x {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .fam-pill {
    display: inline-block;
    padding: 0 6px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--fam);
    border: 1px solid color-mix(in srgb, var(--fam) 45%, transparent);
    background: color-mix(in srgb, var(--fam) 12%, transparent);
  }

  .muted {
    color: var(--text-muted);
  }

  .mono {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .insp-error {
    margin: 0;
    padding: 6px 8px;
    border-radius: 7px;
    font-size: 11.5px;
    line-height: 1.4;
    background: rgba(229, 72, 77, 0.08);
    border: 1px solid rgba(229, 72, 77, 0.35);
    color: var(--text-primary);
  }

  .view-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .view-btn:hover {
    filter: brightness(1.1);
  }

  .view-btn.secondary {
    border-color: var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .insp-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .pool {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .meters {
    display: inline-flex;
    flex-direction: column;
    gap: 2px;
    width: 30px;
  }

  .meter {
    display: block;
    height: 3px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .meter-fill {
    display: block;
    height: 100%;
    background: var(--text-muted);
  }

  .meter.lvl-ok .meter-fill {
    background: var(--success);
  }

  .meter.lvl-low .meter-fill {
    background: var(--warning);
  }

  .meter.lvl-critical .meter-fill {
    background: var(--danger);
  }

  .meter.lvl-unknown .meter-fill {
    opacity: 0.35;
  }

  /* ---- List view ---- */
  .list {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }

  .list th,
  .list td {
    padding: 5px 6px;
    text-align: left;
    border-bottom: 1px solid var(--border-subtle);
    white-space: nowrap;
  }

  .list thead th {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .list tbody th {
    font-weight: 500;
  }

  .list .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .list tr.selected {
    background: var(--accent-soft);
  }

  .row-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    border: none;
    background: transparent;
    color: var(--text-strong);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
    padding: 0;
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-btn:hover {
    color: var(--accent-text);
  }

  .state-cell {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  /* ---- Legend & dots ---- */
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px 12px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .legend li {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .legend li.wide {
    grid-column: 1 / -1;
  }

  .legend svg {
    overflow: visible;
  }

  .st-glyph {
    display: inline-block;
    width: 1em;
    flex-shrink: 0;
    text-align: center;
    font-size: 10px;
    line-height: 1;
    color: var(--swarm-st-stopped);
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-killed {
    color: var(--swarm-st-killed);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  .fam-swatch {
    width: 3px;
    height: 11px;
    border-radius: 2px;
    background: var(--fam);
  }

  @media (prefers-reduced-motion: reduce) {
    .spawn,
    .mention,
    .node,
    .node-bg {
      transition: none;
    }

    .node-cog {
      animation: none;
    }
  }
</style>
