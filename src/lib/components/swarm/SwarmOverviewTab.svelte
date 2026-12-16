<script lang="ts">
  import {
    CircleCheck,
    Circle,
    ChevronDown,
    Image as ImageIcon,
    Copy,
    Target
  } from 'lucide-svelte';
  import { onDestroy, tick, untrack } from 'svelte';
  import { registerEscapeLayer } from '../../escapeStack';
  import {
    swarmStore,
    swarmShotSrc,
    relativeTime,
    lastActiveAt,
    SWARM_STATE_GLYPH,
    SWARM_STATE_LABEL
  } from '../../stores/swarm.svelte';
  import { store } from '../../stores/app.svelte';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import RobotAvatar from '../RobotAvatar.svelte';
  import type {
    SwarmMemberState,
    SwarmScreenshotRef,
    SwarmTaskProgress,
    SwarmVisualState
  } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
    onSelectBoardSeq?: (seq: number) => void;
    /** Kept for API compatibility; attention now lives in the panel header. */
    onShowAttention?: () => void;
  }
  let { onSelectMember, onSelectBoardSeq }: Props = $props();

  const overview = $derived(swarmStore.snapshot?.overview ?? null);
  const isLive = $derived(String(overview?.status ?? '') === 'live');
  const liveStatus = $derived(overview?.live_status ?? swarmStore.snapshot?.meta.live_status ?? null);
  const liveStatusText = $derived(liveStatus?.text?.trim() ?? '');
  const liveStatusAgo = $derived(
    liveStatus?.updated_at ? relativeTime(liveStatus.updated_at, swarmStore.nowMs) : ''
  );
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

  let lightbox = $state<SwarmScreenshotRef | null>(null);
  let lightboxEl = $state<HTMLDialogElement | null>(null);
  let lightboxReturnEl: HTMLElement | null = null;

  onDestroy(() => {
    if (copiedTimer) clearTimeout(copiedTimer);
  });

  // The capture-phase Escape stack runs before the app shell's handler, so Escape closes only the
  // lightbox and never the surrounding drawer.
  $effect(() => {
    if (!lightbox) return;
    return untrack(() => registerEscapeLayer('swarm-overview-lightbox', () => closeLightbox()));
  });

  async function openLightbox(shot: SwarmScreenshotRef) {
    lightboxReturnEl = document.activeElement as HTMLElement | null;
    lightbox = shot;
    await tick();
    lightboxEl?.showModal();
  }

  function closeLightbox() {
    if (lightboxEl?.open) lightboxEl.close();
    else void onLightboxClosed();
  }

  // The dialog unmounts on close, so hand focus back to the thumbnail that opened it.
  async function onLightboxClosed() {
    if (!lightbox) return;
    lightbox = null;
    const el = lightboxReturnEl;
    lightboxReturnEl = null;
    await tick();
    if (el?.isConnected) el.focus();
  }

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

      {#if liveStatusText}
        <div class="live-status" class:active={isLive}>
          <span class="live-status-icon" aria-hidden="true">
            {#if isLive}
              <ChatStatusIcon
                status="running"
                size={12}
                seed={`${swarmStore.selectedSwarmId ?? 'clank'}:live-status`}
                decorative
              />
            {:else}
              <CircleCheck size={12} />
            {/if}
          </span>
          <div class="live-status-body">
            <p class="live-status-text selectable">{liveStatusText}</p>
            {#if liveStatusAgo && liveStatus?.updated_at}
              <span class="live-status-when">
                Updated <time
                  datetime={liveStatus.updated_at}
                  title={new Date(liveStatus.updated_at).toLocaleString()}
                >{liveStatusAgo}</time>
              </span>
            {/if}
          </div>
        </div>
      {/if}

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
                  {#if status === 'in_progress'}
                    <ChatStatusIcon status="running" size={11} seed={thread.id} decorative />
                  {/if}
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
                    {@const av = swarmStore.memberAvatar(task.member)}
                    <li class="task" class:done={task.done} class:working={!task.done && st === 'working'}>
                      <span class="task-icon" aria-hidden="true">
                        {#if task.done}
                          <CircleCheck size={14} class="ic-done" />
                        {:else if st === 'working'}
                          <span class="task-spinner"></span>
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
                          style:--member-accent={av.accent}
                          onclick={() => onSelectMember?.(task.member)}
                          aria-label={`View member ${task.member} (${stateLabel(vs)})`}
                          title={`${task.member} · ${stateLabel(vs)}`}
                        >
                          <RobotAvatar
                            avatar={av.avatar}
                            accent={av.accent}
                            hueRotate={av.hueRotate}
                            saturate={av.saturate}
                            name={task.member}
                            size={15}
                            rounded="rounded"
                          />
                          <span class="member-chip-name">{task.member}</span>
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
          Agents <span class="section-count">{overview.team.length}</span>
        </h4>
        <ul class="team" role="list">
          {#each overview.team as m (m.name)}
            {@const vs = swarmStore.visualState(m)}
            {@const reason = swarmStore.attention(m.name)}
            {@const member = swarmStore.memberByName(m.name)}
            {@const activeIso = member ? lastActiveAt(member) : (m.activity?.updated_at ?? null)}
            {@const ago = relativeTime(activeIso, swarmStore.nowMs)}
            {@const av = swarmStore.memberAvatar(m.name)}
            <li>
              <button
                type="button"
                class="team-row"
                class:attention={vs === 'attention'}
                onclick={() => onSelectMember?.(m.name)}
                aria-label={`${m.name}, ${m.role || 'member'}, ${shortModel(m.model)}, ${m.state}${reason ? `, needs attention: ${reason}` : ''}${ago ? `, last active ${ago}` : ''}. View in Members`}
              >
                <span class="team-avatar-wrap" aria-hidden="true">
                  <RobotAvatar
                    avatar={av.avatar}
                    accent={av.accent}
                    hueRotate={av.hueRotate}
                    saturate={av.saturate}
                    name={m.name}
                    size={32}
                    rounded="rounded"
                  />
                  <span class="st-badge st-{vs}">
                    {#if vs === 'working'}
                      <ChatStatusIcon status="running" size={10} seed={m.name} decorative />
                    {:else}
                      {SWARM_STATE_GLYPH[vs]}
                    {/if}
                  </span>
                </span>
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
            {@const shotAv = swarmStore.memberAvatar(shot.author)}
            <li class="shot">
              <button
                type="button"
                class="shot-media"
                onclick={() => void openLightbox(shot)}
                aria-label={`Screenshot by ${shot.author}: ${shot.caption || baseName(shot.path)}. Open preview`}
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
                  <span class="shot-author">
                    <RobotAvatar
                      avatar={shotAv.avatar}
                      accent={shotAv.accent}
                      hueRotate={shotAv.hueRotate}
                      saturate={shotAv.saturate}
                      name={shot.author}
                      size={14}
                      rounded="rounded"
                    />
                    @{shot.author}
                  </span>
                  <button
                    type="button"
                    class="seq-link mono"
                    onclick={() => onSelectBoardSeq?.(shot.seq)}
                    aria-label={`Open board post #${shot.seq}`}
                  >#{shot.seq}</button>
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

  {#if lightbox}
    {@const src = swarmShotSrc(lightbox.path)}
    {@const shot = lightbox}
    {@const label = shot.caption?.trim() || baseName(shot.path)}
    <!-- Native modal dialog: focus trap for free; clicking the backdrop closes it. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <dialog
      bind:this={lightboxEl}
      class="lightbox"
      aria-label={`Screenshot: ${label}`}
      onclose={() => void onLightboxClosed()}
      onclick={(e) => {
        if (e.target === e.currentTarget) closeLightbox();
      }}
    >
      <div class="lb-body">
        {#if src}
          <img {src} alt={label} />
        {:else}
          <p class="lb-empty">This screenshot can't be previewed here.</p>
        {/if}
        <div class="lb-bar">
          <span class="lb-caption">
            <strong>{label}</strong>
            <span class="lb-meta">@{shot.author} · #{shot.seq}</span>
          </span>
          <button
            type="button"
            class="lb-btn"
            onclick={() => {
              closeLightbox();
              onSelectBoardSeq?.(shot.seq);
            }}
          >
            Open post
          </button>
          {#if shot.path}
            <button type="button" class="lb-btn" onclick={() => void copyPath(shot, `lb:${shot.path}`)}>
              {copiedKey === `lb:${shot.path}` ? 'Copied' : 'Copy path'}
            </button>
          {/if}
          <button type="button" class="lb-btn" onclick={closeLightbox}>Close</button>
        </div>
      </div>
    </dialog>
  {/if}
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

  .live-status {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .live-status.active {
    background: color-mix(in srgb, var(--accent-color) 7%, var(--bg-surface));
    border-color: color-mix(in srgb, var(--accent-color) 22%, var(--border-subtle));
  }

  .live-status-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--swarm-st-working);
  }

  .live-status-body {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .live-status-text {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-strong);
    word-break: break-word;
  }

  .live-status-when {
    font-size: 10.5px;
    color: var(--text-muted);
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
    background: var(--success-soft);
    color: var(--swarm-st-working);
  }

  .thread-pill.st-in_progress {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .thread-pill.st-in_progress :global(.chat-status-icon) {
    --cs-running: currentColor;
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

  .task-spinner {
    box-sizing: border-box;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 1.5px solid var(--border-medium);
    border-top-color: var(--spark, var(--accent-color));
    animation: task-spin var(--dur-spin, 1s) linear infinite;
  }

  @keyframes task-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .task-icon :global(.ic-pending) {
    color: var(--text-muted);
  }

  .task-desc {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
    word-break: break-word;
  }

  .task.working .task-desc {
    color: var(--text-strong);
    font-weight: 600;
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
    height: 21px;
    padding: 0 7px 0 3px;
    gap: 5px;
    overflow: hidden;
    border-color: color-mix(in srgb, var(--member-accent, var(--border-subtle)) 32%, var(--border-subtle));
    background: color-mix(in srgb, var(--member-accent, transparent) 7%, var(--bg-surface));
    color: var(--text-primary);
  }

  .member-chip-name {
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

  .team-avatar-wrap {
    position: relative;
    flex-shrink: 0;
    display: inline-flex;
    margin-top: 1px;
  }

  .st-badge {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 14px;
    height: 14px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 8px;
    line-height: 1;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
  }

  .st-badge.st-working {
    color: var(--swarm-st-working);
  }

  .st-badge.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-badge.st-stopped {
    color: var(--swarm-st-stopped);
  }

  .st-badge.st-killed {
    color: var(--swarm-st-killed);
  }

  .st-badge.st-attention {
    color: var(--swarm-st-attention);
  }

  .shot-author {
    display: inline-flex;
    align-items: center;
    gap: 4px;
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
    background: linear-gradient(
      90deg,
      var(--text-secondary) 0%,
      var(--text-secondary) 40%,
      var(--text-primary) 50%,
      var(--text-secondary) 60%,
      var(--text-secondary) 100%
    );
    background-size: 250% 100%;
    background-clip: text;
    -webkit-background-clip: text;
    -webkit-text-fill-color: transparent;
    animation: team-activity-shimmer var(--dur-shimmer, 2s) linear infinite;
  }

  @keyframes team-activity-shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: 0% 0;
    }
  }

  .team-activity.warn {
    color: var(--swarm-st-attention);
    font-weight: 500;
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

  .seq-link {
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 10.5px;
    cursor: pointer;
  }

  .seq-link:hover {
    color: var(--accent-text);
    text-decoration: underline;
  }

  .member-chip:focus-visible,
  .seq-chip:focus-visible,
  .copy-btn:focus-visible,
  .seq-link:focus-visible,
  .lb-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  /* ---- Lightbox ---- */
  .lightbox {
    max-width: min(92vw, 1100px);
    max-height: 90vh;
    padding: 0;
    border: 1px solid var(--border-medium);
    border-radius: 12px;
    background: var(--bg-elevated);
    color: var(--text-primary);
    overflow: hidden;
  }

  .lightbox::backdrop {
    background: rgba(0, 0, 0, 0.6);
  }

  .lb-body {
    display: flex;
    flex-direction: column;
    max-height: 90vh;
  }

  .lb-body img {
    display: block;
    max-width: 100%;
    max-height: calc(90vh - 52px);
    object-fit: contain;
    background: var(--bg-surface);
  }

  .lb-empty {
    margin: 0;
    padding: 24px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .lb-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .lb-caption {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: 12px;
  }

  .lb-meta {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .lb-btn {
    height: 26px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
  }

  .lb-btn:hover {
    background: var(--bg-surface-hover);
  }

  @media (prefers-reduced-motion: reduce) {
    .bar-fill,
    .bar-fill:not(.complete)::after,
    .task-spinner,
    .shot-media img,
    .chev {
      animation: none;
      transition: none;
    }

    .team-activity.live {
      animation: none;
      background: none;
      color: var(--text-primary);
      -webkit-text-fill-color: currentColor;
    }
  }
</style>
