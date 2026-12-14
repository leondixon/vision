<script lang="ts">
  import {
    CircleCheck,
    Circle,
    LoaderCircle,
    ChevronDown,
    Image as ImageIcon,
    Copy,
    Target
  } from 'lucide-svelte';
  import { onDestroy } from 'svelte';
  import {
    swarmStore,
    swarmShotSrc,
    relativeTime,
    lastActiveAt,
    SWARM_STATE_GLYPH,
    SWARM_STATE_LABEL
  } from '../../stores/swarm.svelte';
  import { store } from '../../stores/app.svelte';
  import type {
    SwarmMemberState,
    SwarmScreenshotRef,
    SwarmTaskProgress,
    SwarmVisualState
  } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
    onSelectBoardSeq?: (seq: number) => void;
    onShowAttention?: () => void;
  }
  let { onSelectMember, onSelectBoardSeq, onShowAttention }: Props = $props();

  const counts = $derived(swarmStore.memberCounts);

  const overview = $derived(swarmStore.snapshot?.overview ?? null);
  const pct = $derived(
    overview && overview.tasks_total > 0
      ? Math.round((overview.tasks_done / overview.tasks_total) * 100)
      : 0
  );
  const memberStates = $derived.by(() => {
    const map: Record<string, SwarmMemberState> = {};
    for (const m of swarmStore.snapshot?.members ?? []) map[m.name] = m.state;
    for (const c of overview?.team ?? []) map[c.name] = c.state;
    return map;
  });

  let collapsed = $state<Record<string, boolean>>({});
  let failedShots = $state<Record<string, boolean>>({});
  let copiedKey = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  onDestroy(() => {
    if (copiedTimer) clearTimeout(copiedTimer);
  });

  function threadStatusLabel(s: string): string {
    if (s === 'done') return 'Done';
    if (s === 'in_progress') return 'In progress';
    return 'Pending';
  }

  function isCollapsed(id: string, status: string): boolean {
    return collapsed[id] ?? status === 'done';
  }

  function toggleThread(id: string, status: string) {
    collapsed = { ...collapsed, [id]: !isCollapsed(id, status) };
  }

  function taskState(t: SwarmTaskProgress): SwarmMemberState | null {
    return t.state ?? memberStates[t.member] ?? null;
  }

  function visual(name: string, st: SwarmMemberState | null): SwarmVisualState | null {
    return st ? swarmStore.visualState({ name, state: st }) : null;
  }

  function stateLabel(v: SwarmVisualState | null): string {
    return v ? SWARM_STATE_LABEL[v].toLowerCase() : 'unknown';
  }

  function shortModel(model: string): string {
    return model.replace(/^(claude|agy|cursor):/, '').replace(/-preview$/, '');
  }

  function activityText(kind: string, detail: string): string {
    const k = kind.replace(/_/g, ' ');
    return detail ? `${k}: ${detail}` : k;
  }

  // Index is part of the key: one post may repeat the same screenshot path (or an empty one).
  function shotKey(s: SwarmScreenshotRef, i: number): string {
    return `${s.seq}:${s.path}:${i}`;
  }

  function baseName(path: string): string {
    const parts = path.split(/[\\/]/);
    return parts[parts.length - 1] || path;
  }

  async function copyPath(s: SwarmScreenshotRef, key: string) {
    try {
      await navigator.clipboard.writeText(s.path);
      copiedKey = key;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => {
        copiedTimer = null;
        if (copiedKey === key) copiedKey = null;
      }, 1500);
    } catch {
      store.showToast("Couldn't copy screenshot path", { variant: 'error' });
    }
  }
</script>

{#if overview}
  <div class="overview">
    <section class="goal-card" aria-labelledby="swarm-goal-title">
      <div class="goal-head">
        <span class="goal-icon" aria-hidden="true"><Target size={14} /></span>
        <div class="goal-text">
          <h3 id="swarm-goal-title">{overview.goal.title || overview.title || 'Clank goal'}</h3>
          {#if overview.goal.line}
            <p class="goal-line selectable">{overview.goal.line}</p>
          {/if}
        </div>
      </div>

      {#if overview.tasks_total > 0}
        <div class="goal-progress">
          <div
            class="bar"
            role="progressbar"
            aria-label="Clank task progress"
            aria-valuemin={0}
            aria-valuemax={overview.tasks_total}
            aria-valuenow={overview.tasks_done}
            aria-valuetext={`${overview.tasks_done} of ${overview.tasks_total} tasks done (${pct}%)`}
          >
            <span class="bar-fill" class:complete={pct >= 100} style:width={`${pct}%`}></span>
          </div>
          <span class="goal-stat">
            <strong>{overview.tasks_done}/{overview.tasks_total}</strong> tasks · {pct}%
          </span>
        </div>
      {:else}
        <p class="hint">No task plan published yet — the coordinator will post one as lanes start.</p>
      {/if}

      <dl class="goal-meta">
        <div>
          <dt><span class="st-glyph st-working" aria-hidden="true">{SWARM_STATE_GLYPH.working}</span>Working</dt>
          <dd>{counts.working}</dd>
        </div>
        <div>
          <dt><span class="st-glyph st-waiting" aria-hidden="true">{SWARM_STATE_GLYPH.waiting}</span>Waiting</dt>
          <dd>{counts.waiting}</dd>
        </div>
        <div class:hot={counts.attention > 0}>
          <dt><span class="st-glyph st-attention" aria-hidden="true">{SWARM_STATE_GLYPH.attention}</span>Attention</dt>
          <dd>
            {#if counts.attention > 0 && onShowAttention}
              <button
                type="button"
                class="kpi-btn"
                onclick={() => onShowAttention?.()}
                aria-label={`${counts.attention} members need attention. Show them in Members`}
              >{counts.attention} ›</button>
            {:else}
              {counts.attention}
            {/if}
          </dd>
        </div>
        <div>
          <dt>Tasks</dt>
          <dd>{overview.tasks_done}/{overview.tasks_total}</dd>
        </div>
      </dl>
    </section>

    {#if overview.threads.length > 0}
      <section class="section" aria-labelledby="swarm-threads-h">
        <h4 id="swarm-threads-h" class="section-h">
          Work threads <span class="section-count">{overview.threads.length}</span>
        </h4>
        <ul class="threads" role="list">
          {#each overview.threads as thread (thread.id)}
            {@const status = String(thread.status)}
            {@const closed = isCollapsed(thread.id, status)}
            <li class="thread st-{status}">
              <button
                type="button"
                class="thread-head"
                aria-expanded={!closed}
                aria-controls={`thread-tasks-${thread.id}`}
                onclick={() => toggleThread(thread.id, status)}
              >
                <span class="thread-pill st-{status}">
                  {#if status === 'in_progress'}<span class="pill-dot" aria-hidden="true"></span>{/if}
                  {threadStatusLabel(status)}
                </span>
                <span class="thread-titles">
                  <span class="thread-title">{thread.title}</span>
                  {#if thread.goal}
                    <span class="thread-goal">{thread.goal}</span>
                  {/if}
                </span>
                <span class="thread-count" aria-label={`${thread.done_count} of ${thread.total_count} done`}>
                  {thread.done_count}/{thread.total_count}
                </span>
                <span class="chev" class:open={!closed} aria-hidden="true"><ChevronDown size={13} /></span>
              </button>

              {#if !closed && thread.tasks.length > 0}
                <ul class="tasks" id={`thread-tasks-${thread.id}`} role="list">
                  {#each thread.tasks as task, i (`${task.member}:${i}`)}
                    {@const st = taskState(task)}
                    {@const vs = visual(task.member, st)}
                    <li class="task" class:done={task.done}>
                      <span class="task-icon" aria-hidden="true">
                        {#if task.done}
                          <CircleCheck size={14} class="ic-done" />
                        {:else if st === 'working'}
                          <LoaderCircle size={14} class="ic-working" />
                        {:else}
                          <Circle size={14} class="ic-pending" />
                        {/if}
                      </span>
                      <span class="sr-only">{task.done ? 'Done:' : st === 'working' ? 'In progress:' : 'Pending:'}</span>
                      <span class="task-desc">{task.description}</span>
                      <span class="task-tail">
                        <button
                          type="button"
                          class="member-chip"
                          onclick={() => onSelectMember?.(task.member)}
                          aria-label={`View member ${task.member} (${stateLabel(vs)})`}
                          title={`${task.member} · ${stateLabel(vs)}`}
                        >
                          <span class="st-glyph st-{vs ?? 'unknown'}" aria-hidden="true">{vs ? SWARM_STATE_GLYPH[vs] : '·'}</span>
                          @{task.member}
                        </button>
                        {#if task.done && task.last_done_seq != null}
                          {@const seq = task.last_done_seq}
                          <button
                            type="button"
                            class="seq-chip"
                            onclick={() => onSelectBoardSeq?.(seq)}
                            aria-label={`Open board post #${seq}`}
                          >
                            #{seq}
                          </button>
                        {/if}
                      </span>
                    </li>
                  {/each}
                </ul>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if overview.team.length > 0}
      <section class="section" aria-labelledby="swarm-team-h">
        <h4 id="swarm-team-h" class="section-h">
          Team <span class="section-count">{overview.team.length}</span>
        </h4>
        <ul class="team" role="list">
          {#each overview.team as m (m.name)}
            {@const vs = swarmStore.visualState(m)}
            {@const reason = swarmStore.attention(m.name)}
            {@const member = swarmStore.memberByName(m.name)}
            {@const activeIso = member ? lastActiveAt(member) : (m.activity?.updated_at ?? null)}
            {@const ago = relativeTime(activeIso, swarmStore.nowMs)}
            <li>
              <button
                type="button"
                class="team-row"
                class:attention={vs === 'attention'}
                onclick={() => onSelectMember?.(m.name)}
                aria-label={`${m.name}, ${m.role || 'member'}, ${shortModel(m.model)}, ${m.state}${reason ? `, needs attention: ${reason}` : ''}${ago ? `, last active ${ago}` : ''}. View in Members`}
              >
                <span class="st-glyph lg st-{vs}" aria-hidden="true">{SWARM_STATE_GLYPH[vs]}</span>
                <span class="team-main">
                  <span class="team-line">
                    <span class="team-name">{m.name}</span>
                    {#if m.role}<span class="team-role">{m.role}</span>{/if}
                    <span class="fam-pill fam-{m.family}" title={`${m.backend} · ${m.model}`}>
                      {shortModel(m.model)}
                    </span>
                  </span>
                  {#if reason}
                    <span class="team-activity warn">▲ {reason}{member?.last_error ? ` — ${member.last_error}` : ''}</span>
                  {/if}
                  {#if m.activity && m.state === 'working'}
                    {@const text = activityText(m.activity.kind, m.activity.detail)}
                    <span class="team-activity live" title={text}>{text}</span>
                  {:else if m.summary}
                    <span class="team-activity" title={m.summary}>{m.summary}</span>
                  {:else}
                    <span class="team-activity">{m.state}</span>
                  {/if}
                  {#if ago && activeIso}
                    <span class="team-when">last active <time datetime={activeIso} title={new Date(activeIso).toLocaleString()}>{ago}</time></span>
                  {/if}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if overview.screenshots.length > 0}
      <section class="section" aria-labelledby="swarm-shots-h">
        <h4 id="swarm-shots-h" class="section-h">
          Screenshots <span class="section-count">{overview.screenshots.length}</span>
        </h4>
        <ul class="shots" role="list">
          {#each overview.screenshots as shot, i (shotKey(shot, i))}
            {@const key = shotKey(shot, i)}
            {@const src = swarmShotSrc(shot.path)}
            <li class="shot">
              <button
                type="button"
                class="shot-media"
                onclick={() => onSelectBoardSeq?.(shot.seq)}
                aria-label={`Screenshot by ${shot.author}: ${shot.caption || baseName(shot.path)}. Open board post #${shot.seq}`}
              >
                {#if src && !failedShots[key]}
                  <img
                    {src}
                    alt={shot.caption || baseName(shot.path)}
                    loading="lazy"
                    onerror={() => (failedShots = { ...failedShots, [key]: true })}
                  />
                {:else}
                  <span class="shot-fallback">
                    <ImageIcon size={18} aria-hidden="true" />
                    <span class="shot-file">{baseName(shot.path)}</span>
                  </span>
                {/if}
              </button>
              <div class="shot-info">
                <span class="shot-caption" title={shot.caption}>{shot.caption || baseName(shot.path)}</span>
                <span class="shot-meta">
                  <span>@{shot.author}</span>
                  <span class="mono">#{shot.seq}</span>
                  <button
                    type="button"
                    class="copy-btn"
                    onclick={() => void copyPath(shot, key)}
                    aria-label={`Copy screenshot path ${shot.path}`}
                    title={shot.path}
                  >
                    <Copy size={10} aria-hidden="true" />
                    {copiedKey === key ? 'Copied' : 'Path'}
                  </button>
                </span>
              </div>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  </div>
{/if}

<style>
  .overview {
    display: flex;
    flex-direction: column;
    gap: 16px;
    --fam-claude: #d97757;
    --fam-gemini: #4c8df6;
    --fam-grok: #a78bfa;
    --fam-other: #8a8f98;
  }

  /* ---- Goal ---- */
  .goal-card {
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .goal-head {
    display: flex;
    gap: 9px;
    align-items: flex-start;
  }

  .goal-icon {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .goal-text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .goal-text h3 {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.3;
    letter-spacing: -0.01em;
  }

  .goal-line {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .goal-progress {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .bar {
    flex: 1;
    height: 6px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .bar-fill {
    position: relative;
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent-color);
    transition: width 450ms cubic-bezier(0.2, 0.8, 0.2, 1);
    overflow: hidden;
  }

  .bar-fill:not(.complete)::after {
    content: '';
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.28), transparent);
    animation: bar-sheen 2s ease-in-out infinite;
  }

  .bar-fill.complete {
    background: var(--swarm-st-working);
  }

  @keyframes bar-sheen {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(100%);
    }
  }

  .goal-stat {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .goal-stat strong {
    color: var(--text-strong);
    font-weight: 600;
  }

  .hint {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .goal-meta {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 6px;
  }

  .goal-meta div {
    padding: 5px 7px;
    border-radius: 7px;
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .goal-meta div.hot {
    background: var(--danger-soft);
    box-shadow: inset 0 0 0 1px var(--danger-border);
  }

  .goal-meta div.hot dd,
  .goal-meta div.hot .kpi-btn {
    color: var(--swarm-st-attention);
  }

  .kpi-btn {
    padding: 0;
    border: none;
    background: transparent;
    font: inherit;
    color: inherit;
    cursor: pointer;
  }

  .kpi-btn:hover {
    text-decoration: underline;
  }

  .kpi-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 3px;
  }

  .goal-meta dt {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 10px;
    font-weight: 500;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .goal-meta dd {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
  }

  /* ---- Sections ---- */
  .section {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .section-h {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .section-count {
    font-size: 10px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    letter-spacing: 0;
  }

  /* ---- Threads ---- */
  .threads,
  .tasks,
  .team,
  .shots {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .threads {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .thread {
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .thread.st-in_progress {
    border-color: var(--accent-border);
  }

  .thread-head {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 9px 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .thread-head:hover {
    background: var(--bg-surface-hover);
  }

  .thread-head:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
    border-radius: 9px;
  }

  .thread-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    height: 18px;
    padding: 0 7px;
    margin-top: 1px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .thread-pill.st-done {
    background: rgba(63, 185, 80, 0.14);
    color: var(--swarm-st-working);
  }

  .thread-pill.st-in_progress {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .pill-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: currentColor;
    animation: pulse-dot 1.6s ease-in-out infinite;
  }

  .thread-titles {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .thread-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.35;
  }

  .thread-goal {
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.35;
  }

  .thread-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    margin-top: 2px;
  }

  .chev {
    color: var(--text-muted);
    display: inline-flex;
    margin-top: 2px;
    transform: rotate(-90deg);
    transition: transform 140ms ease;
  }

  .chev.open {
    transform: rotate(0deg);
  }

  .tasks {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
    padding: 4px 0;
  }

  .task {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 5px 10px;
  }

  .task-icon {
    display: inline-flex;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .task-icon :global(.ic-done) {
    color: var(--swarm-st-working);
  }

  .task-icon :global(.ic-working) {
    color: var(--accent-text);
    animation: ov-spin 1s linear infinite;
  }

  .task-icon :global(.ic-pending) {
    color: var(--text-muted);
  }

  @keyframes ov-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .task-desc {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
    word-break: break-word;
  }

  .task.done .task-desc {
    color: var(--text-secondary);
  }

  .task-tail {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    max-width: 45%;
  }

  .member-chip,
  .seq-chip,
  .copy-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 19px;
    padding: 0 6px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 10.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    min-width: 0;
  }

  .member-chip {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .seq-chip {
    font-family: var(--font-mono);
    font-size: 10px;
  }

  .member-chip:hover,
  .seq-chip:hover,
  .copy-btn:hover {
    border-color: var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  /* ---- State glyphs (shape + shared token colour, never colour alone) ---- */
  .st-glyph {
    display: inline-block;
    width: 1em;
    flex-shrink: 0;
    text-align: center;
    font-size: 9px;
    line-height: 1;
    color: var(--text-muted);
  }

  .st-glyph.lg {
    font-size: 11px;
    margin-top: 3px;
  }

  .st-glyph.st-working {
    color: var(--swarm-st-working);
    animation: st-pulse 1.6s ease-in-out infinite;
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-stopped {
    color: var(--swarm-st-stopped);
  }

  .st-glyph.st-killed {
    color: var(--swarm-st-killed);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  @keyframes st-pulse {
    50% {
      opacity: 0.4;
    }
  }

  /* ---- Team ---- */
  .team {
    display: flex;
    flex-direction: column;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .team li + li {
    border-top: 1px solid var(--border-subtle);
  }

  .team-row {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 8px 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .team-row:hover {
    background: var(--bg-surface-hover);
  }

  .team-row:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .team-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .team-line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .team-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .team-role {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .fam-pill {
    --fam: var(--fam-other);
    margin-left: auto;
    flex-shrink: 0;
    max-width: 120px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    height: 17px;
    line-height: 15px;
    padding: 0 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    color: var(--fam);
    border: 1px solid color-mix(in srgb, var(--fam) 45%, transparent);
    background: color-mix(in srgb, var(--fam) 12%, transparent);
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

  .team-activity {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .team-activity.live {
    color: var(--text-secondary);
  }

  .team-activity.warn {
    color: var(--swarm-st-attention);
    font-weight: 500;
  }

  .team-row.attention {
    box-shadow: inset 2px 0 0 var(--swarm-st-attention);
  }

  .team-when {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  /* ---- Screenshots ---- */
  .shots {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 8px;
  }

  .shot {
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .shot-media {
    display: block;
    width: 100%;
    aspect-ratio: 16 / 10;
    padding: 0;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    cursor: pointer;
    overflow: hidden;
  }

  .shot-media:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .shot-media img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top center;
    display: block;
    transition: transform 200ms ease;
  }

  .shot-media:hover img {
    transform: scale(1.03);
  }

  .shot-fallback {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 8px;
    box-sizing: border-box;
    color: var(--text-muted);
  }

  .shot-file {
    max-width: 100%;
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shot-info {
    padding: 6px 8px 7px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .shot-caption {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-primary);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .shot-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 10.5px;
    color: var(--text-muted);
    min-width: 0;
  }

  .shot-meta > span:first-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .mono {
    font-family: var(--font-mono);
  }

  .copy-btn {
    margin-left: auto;
    height: 17px;
    padding: 0 5px;
    font-size: 10px;
  }

  @media (prefers-reduced-motion: reduce) {
    .bar-fill,
    .bar-fill:not(.complete)::after,
    .pill-dot,
    .st-glyph.st-working,
    .task-icon :global(.ic-working),
    .shot-media img,
    .chev {
      animation: none;
      transition: none;
    }
  }
</style>
