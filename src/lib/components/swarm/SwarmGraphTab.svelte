<script lang="ts">
  import { X, Users } from 'lucide-svelte';
  import { swarmStore } from '../../stores/swarm.svelte';
  import type { SwarmGraphEdge, SwarmGraphNode } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
  }
  let { onSelectMember }: Props = $props();

  const uid = $props.id();

  // Layout constants (SVG user units).
  const NW = 124; // node width
  const NH = 46; // node height
  const HG = 12; // horizontal gap between nodes in a leaf grid
  const RG = 26; // row gap inside a wrapped leaf grid
  const VG = 58; // vertical gap parent -> first child row
  const BG = 22; // gap between sibling subtrees
  const PAD = 18; // outer padding
  const MAX_SCALE_DOWN = 0.62;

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
  let svgEl = $state<SVGSVGElement | null>(null);
  let selectedId = $state<string | null>(null);
  let hoverId = $state<string | null>(null);

  const graph = $derived(swarmStore.snapshot?.graph ?? { nodes: [], edges: [] });
  const nodeById = $derived(new Map(graph.nodes.map((n) => [n.id, n] as const)));

  const layout = $derived.by(() => {
    const nodes = graph.nodes;
    const byId = new Map(nodes.map((n) => [n.id, n] as const));
    const rootId = byId.has('coordinator') ? 'coordinator' : (nodes[0]?.id ?? null);
    const positions = new Map<string, Pos>();
    const parentOf = new Map<string, string | null>();
    if (!rootId) return { positions, parentOf, rootId, w: 0, h: 0 };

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

    const children = new Map<string, string[]>();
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
        const maxCols = branchKids.length > 0 ? 2 : 3;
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
    const w = Math.max(root.w, ox - PAD - HG) + PAD * 2;
    const h = (hasOrphans ? orphanY + NH : root.h + PAD) + PAD;
    return { positions, parentOf, rootId, w, h };
  });

  const orderedIds = $derived(
    [...layout.positions.entries()]
      .sort((a, b) => a[1].y - b[1].y || a[1].x - b[1].x)
      .map(([id]) => id)
  );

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
      out.push({
        key: `${e.from}->${e.to}`,
        from: e.from,
        to: e.to,
        count: e.count,
        lastSeq: e.last_seq,
        d: `M${sx.toFixed(1)},${sy.toFixed(1)} Q${qx.toFixed(1)},${qy.toFixed(1)} ${ex.toFixed(1)},${ey.toFixed(1)}`,
        lx: 0.25 * sx + 0.5 * qx + 0.25 * ex,
        ly: 0.25 * sy + 0.5 * qy + 0.25 * ey
      });
    }
    return out;
  });

  const focusId = $derived(hoverId ?? selectedId);
  const neighbors = $derived.by(() => {
    const set = new Set<string>();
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

  const displayW = $derived.by(() => {
    if (!layout.w) return 0;
    if (!containerW || layout.w <= containerW) return layout.w;
    return Math.max(containerW, layout.w * MAX_SCALE_DOWN);
  });
  const displayH = $derived(layout.w ? (layout.h * displayW) / layout.w : 0);

  const selectedNode = $derived(selectedId ? (nodeById.get(selectedId) ?? null) : null);
  const selectedMember = $derived(
    selectedId ? (swarmStore.snapshot?.members.find((m) => m.name === selectedId) ?? null) : null
  );
  const selParent = $derived(selectedId ? (layout.parentOf.get(selectedId) ?? null) : null);
  const selChildren = $derived(
    selectedId ? spawnLinks.filter((s) => s.from === selectedId).map((s) => s.to) : []
  );
  const selOut = $derived(selectedId ? mentionLinks.filter((m) => m.from === selectedId) : []);
  const selIn = $derived(selectedId ? mentionLinks.filter((m) => m.to === selectedId) : []);
  const mentionCount = $derived(mentionLinks.length);

  // Drop the selection if the node disappears (e.g. swarm switched).
  $effect(() => {
    if (selectedId && !nodeById.has(selectedId)) selectedId = null;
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

  function nodeAria(n: SwarmGraphNode): string {
    const parts = [n.label || n.id, n.role || 'member', n.state, `${n.post_count} posts`];
    if (n.model && n.model !== 'host') parts.push(shortModel(n.model));
    return parts.join(', ');
  }

  function focusNode(id: string) {
    const el = svgEl?.querySelector<SVGGElement>(`[data-node-id="${CSS.escape(id)}"]`);
    el?.focus();
  }

  function selectNode(id: string) {
    selectedId = selectedId === id ? null : id;
  }

  function jumpTo(id: string) {
    selectedId = id;
    focusNode(id);
  }

  function handleNodeKeydown(e: KeyboardEvent, id: string) {
    const idx = orderedIds.indexOf(id);
    let next: number | null = null;
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      selectNode(id);
      return;
    }
    if (e.key === 'Escape' && selectedId) {
      e.preventDefault();
      selectedId = null;
      return;
    }
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % orderedIds.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
      next = (idx - 1 + orderedIds.length) % orderedIds.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = orderedIds.length - 1;
    if (next === null) return;
    e.preventDefault();
    focusNode(orderedIds[next]);
  }
</script>

<div class="graph-tab">
  {#if graph.nodes.length === 0}
    <p class="empty">No members in this clank yet.</p>
  {:else}
    <p class="sr-only">
      Clank graph with {graph.nodes.length} members and {mentionCount} mention links. Use arrow keys to move
      between members and Enter to inspect.
    </p>

    <div class="canvas" bind:clientWidth={containerW}>
      <svg
        bind:this={svgEl}
        class="graph-svg"
        role="group"
        aria-label="Clank spawn and mention graph"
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
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M0,1 L9,5 L0,9 z" class="arrow" />
          </marker>
          <marker
            id={`${uid}-arrow-hl`}
            viewBox="0 0 10 10"
            refX="8"
            refY="5"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M0,1 L9,5 L0,9 z" class="arrow hl" />
          </marker>
        </defs>

        <g class="spawn-layer" aria-hidden="true">
          {#each spawnLinks as s (s.to)}
            <path
              d={s.d}
              class="spawn"
              class:hl={focusId !== null && (s.from === focusId || s.to === focusId)}
              class:dim={focusId !== null && s.from !== focusId && s.to !== focusId}
            />
          {/each}
        </g>

        <g class="mention-layer" aria-hidden="true">
          {#each mentionLinks as m (m.key)}
            {@const hl = focusId !== null && (m.from === focusId || m.to === focusId)}
            <path
              d={m.d}
              class="mention"
              class:hl
              class:dim={focusId !== null && !hl}
              marker-end={`url(#${uid}-${hl ? 'arrow-hl' : 'arrow'})`}
            />
          {/each}
          {#each mentionLinks as m (m.key)}
            {@const hl = focusId !== null && (m.from === focusId || m.to === focusId)}
            {@const label = m.count > 99 ? '99+' : String(m.count)}
            {@const bw = 10 + label.length * 6}
            <g
              class="badge"
              class:hl
              class:dim={focusId !== null && !hl}
              transform={`translate(${m.lx.toFixed(1)},${m.ly.toFixed(1)})`}
            >
              <rect x={-bw / 2} y="-7" width={bw} height="14" rx="7" />
              <text x="0" y="3.5" text-anchor="middle">{label}</text>
            </g>
          {/each}
        </g>

        <g class="node-layer">
          {#each graph.nodes as n (n.id)}
            {@const p = layout.positions.get(n.id)}
            {#if p}
              {@const isSel = selectedId === n.id}
              {@const posts = n.post_count > 999 ? '999+' : String(n.post_count)}
              {@const pw = 12 + posts.length * 6}
              <g
                class="node fam-{n.family} st-{n.state}"
                class:selected={isSel}
                class:dim={focusId !== null && !neighbors.has(n.id)}
                data-node-id={n.id}
                transform={`translate(${p.x},${p.y})`}
                role="button"
                tabindex="0"
                aria-label={nodeAria(n)}
                aria-pressed={isSel}
                onclick={() => selectNode(n.id)}
                onkeydown={(e) => handleNodeKeydown(e, n.id)}
                onmouseenter={() => (hoverId = n.id)}
                onmouseleave={() => (hoverId = null)}
                onfocus={() => (hoverId = n.id)}
                onblur={() => (hoverId = null)}
              >
                <title>{nodeAria(n)}</title>
                <rect class="node-bg" width={NW} height={NH} rx="10" />
                <rect class="node-accent" x="0" y="9" width="3" height={NH - 18} rx="1.5" />
                {#if n.state === 'working'}
                  <circle class="pulse" cx="15" cy="16" r="4" />
                {/if}
                <circle class="state-dot" cx="15" cy="16" r="4" />
                <text class="node-name" x="25" y="20">
                  {trunc(n.label || n.id, n.post_count > 0 ? 11 : 14)}
                </text>
                <text class="node-sub" x="11" y="36">{trunc(subtitle(n), 19)}</text>
                {#if n.post_count > 0}
                  <g class="posts" transform={`translate(${NW - 8 - pw},8)`}>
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

    {#if graph.nodes.length === 1}
      <p class="hint">No clankers spawned yet — they appear here as the coordinator adds them.</p>
    {/if}

    {#if selectedNode}
      {@const n = selectedNode}
      <section class="inspector fam-{n.family}" aria-labelledby={`${uid}-insp-title`}>
        <header class="insp-head">
          <span class="dot st-{n.state}" aria-hidden="true"></span>
          <h4 id={`${uid}-insp-title`}>{n.label || n.id}</h4>
          <span class="state-pill st-{n.state}">{n.state}</span>
          <button
            type="button"
            class="icon-btn"
            aria-label="Close inspector"
            onclick={() => {
              const id = selectedId;
              selectedId = null;
              if (id) focusNode(id);
            }}
          >
            <X size={13} />
          </button>
        </header>

        <dl class="insp-grid">
          <dt>Role</dt>
          <dd>{n.role || '—'}</dd>
          <dt>Model</dt>
          <dd><span class="fam-pill">{shortModel(n.model)}</span>{#if selectedMember?.effort}<span class="muted"> · {selectedMember.effort}</span>{/if}</dd>
          <dt>Backend</dt>
          <dd>{n.backend} · {n.family}</dd>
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
                <button
                  type="button"
                  class="chip"
                  onclick={() => jumpTo(m.to)}
                  aria-label={`Mentioned ${m.to} ${m.count} times${m.lastSeq != null ? `, last in #${m.lastSeq}` : ''}`}
                >
                  @{m.to} <span class="x">×{m.count}</span>
                </button>
              {/each}
            </dd>
          {/if}
          {#if selIn.length > 0}
            <dt>Mentioned by</dt>
            <dd class="chips">
              {#each selIn as m (m.key)}
                <button
                  type="button"
                  class="chip"
                  onclick={() => jumpTo(m.from)}
                  aria-label={`Mentioned by ${m.from} ${m.count} times${m.lastSeq != null ? `, last in #${m.lastSeq}` : ''}`}
                >
                  @{m.from} <span class="x">×{m.count}</span>
                </button>
              {/each}
            </dd>
          {/if}
        </dl>

        {#if selectedMember?.last_error}
          <p class="insp-error selectable">{selectedMember.last_error}</p>
        {/if}

        {#if selectedMember && onSelectMember}
          {@const memberName = selectedMember.name}
          <button type="button" class="view-btn" onclick={() => onSelectMember?.(memberName)}>
            <Users size={12} />
            <span>View in Members</span>
          </button>
        {/if}
      </section>
    {/if}

    <ul class="legend" aria-label="Graph legend">
      <li>
        <svg width="22" height="8" aria-hidden="true"><line x1="1" y1="4" x2="21" y2="4" class="spawn" /></svg>
        Spawn
      </li>
      <li>
        <svg width="24" height="10" aria-hidden="true">
          <path d="M1,8 Q11,0 18,5" class="mention" marker-end={`url(#${uid}-arrow)`} />
        </svg>
        Mention
      </li>
      <li><span class="dot st-working" aria-hidden="true"></span>Working</li>
      <li><span class="dot st-waiting" aria-hidden="true"></span>Waiting</li>
      <li><span class="dot st-stopped" aria-hidden="true"></span>Stopped</li>
      <li><span class="dot st-killed" aria-hidden="true"></span>Killed</li>
      <li><span class="fam-swatch fam-claude" aria-hidden="true"></span>Claude</li>
      <li><span class="fam-swatch fam-gemini" aria-hidden="true"></span>Gemini</li>
      <li><span class="fam-swatch fam-grok" aria-hidden="true"></span>Grok</li>
      <li><span class="fam-swatch fam-other" aria-hidden="true"></span>Other</li>
    </ul>
  {/if}
</div>

<style>
  .graph-tab {
    display: flex;
    flex-direction: column;
    gap: 10px;
    --st-working: #3fb950;
    --st-waiting: #d4a72c;
    --st-stopped: var(--text-muted);
    --st-killed: var(--danger);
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

  .canvas {
    width: 100%;
    overflow-x: auto;
    overflow-y: hidden;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background:
      radial-gradient(circle, var(--border-subtle) 1px, transparent 1px) 0 0 / 16px 16px,
      var(--bg-elevated);
  }

  .graph-svg {
    display: block;
    margin: 0 auto;
    overflow: visible;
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
    opacity: 0.45;
    transition: opacity 140ms ease, stroke-width 140ms ease;
  }

  .mention.hl {
    opacity: 1;
    stroke-width: 2;
  }

  .mention.dim {
    opacity: 0.12;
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
    fill: var(--accent-color);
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
    stroke: var(--accent-color);
    stroke-width: 2.5;
  }

  .node.st-killed .node-bg {
    stroke-dasharray: 4 3;
  }

  .node.st-killed .node-name,
  .node.st-stopped .node-name {
    fill: var(--text-secondary);
  }

  .node-accent {
    fill: var(--fam);
  }

  .state-dot {
    fill: var(--text-muted);
    stroke: var(--bg-surface);
    stroke-width: 1.5;
  }

  .st-working .state-dot {
    fill: var(--st-working);
  }
  .st-waiting .state-dot {
    fill: var(--st-waiting);
  }
  .st-stopped .state-dot {
    fill: var(--st-stopped);
  }
  .st-killed .state-dot {
    fill: var(--st-killed);
  }

  .pulse {
    fill: var(--st-working);
    transform-box: fill-box;
    transform-origin: center;
    animation: node-pulse 1.6s ease-out infinite;
  }

  @keyframes node-pulse {
    0% {
      transform: scale(1);
      opacity: 0.55;
    }
    100% {
      transform: scale(2.8);
      opacity: 0;
    }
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
    padding: 10px 12px 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--fam);
    display: flex;
    flex-direction: column;
    gap: 9px;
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
    background: rgba(63, 185, 80, 0.14);
    color: var(--st-working);
  }

  .state-pill.st-waiting {
    background: rgba(212, 167, 44, 0.14);
    color: var(--st-waiting);
  }

  .state-pill.st-killed {
    background: rgba(229, 72, 77, 0.12);
    color: var(--st-killed);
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
    color: var(--accent-color);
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
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .view-btn:hover {
    filter: brightness(1.1);
  }

  /* ---- Legend & dots ---- */
  .legend {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .legend li {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .legend svg {
    overflow: visible;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--text-muted);
  }

  .dot.st-working {
    background: var(--st-working);
  }
  .dot.st-waiting {
    background: var(--st-waiting);
  }
  .dot.st-stopped {
    background: var(--st-stopped);
  }
  .dot.st-killed {
    background: var(--st-killed);
  }

  .fam-swatch {
    width: 3px;
    height: 11px;
    border-radius: 2px;
    background: var(--fam);
  }

  @media (prefers-reduced-motion: reduce) {
    .pulse {
      animation: none;
      opacity: 0;
    }
    .spawn,
    .mention,
    .node,
    .node-bg {
      transition: none;
    }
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
</style>
