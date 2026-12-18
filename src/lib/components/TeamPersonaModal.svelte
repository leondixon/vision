<script lang="ts">
  import { Plus, Play, Trash2, AlertTriangle, FolderOpen } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import Modal from './Modal.svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import {
    TEAM_EVENT_SUBSCRIPTIONS,
    type PersonaBuilderDraft,
    type PersonaRoutingMode,
    type PersonaRuntime,
    type TeamEventSubscription,
    type TeamPersona,
    type UpsertPersonaInput
  } from '../teamTypes';
  import {
    EVENT_SUBSCRIPTION_LABELS,
    describeCron,
    personaRuntimeLabel,
    personaScheduleLabel,
    validateCronExpr
  } from '../teamDisplay';
  import { ROBOT_AVATARS, resolvePersonaAvatar, type RobotAvatarId } from '../robotAvatars';
  import RobotAvatar from './RobotAvatar.svelte';
  import { SegmentedControl, type SegmentedOption } from './ui';

  interface Props {
    initialPersonaId?: string | null;
    /** Open straight into the "new persona" form. */
    startNew?: boolean;
    /** Optional draft from the chat Persona Builder to prefill a new persona. */
    initialDraft?: PersonaBuilderDraft | null;
    onCreated?: (persona: TeamPersona) => void;
    onClose: () => void;
  }

  let {
    initialPersonaId = null,
    startNew: openAsNew = false,
    initialDraft = null,
    onCreated,
    onClose
  }: Props = $props();

  const RUNTIMES: { id: PersonaRuntime; label: string; hint: string }[] = [
    { id: 'llm', label: 'LLM / Cloud Brain', hint: 'Lightweight reasoning loop, no tools' },
    { id: 'acp', label: 'ACP Agent', hint: 'A coding agent with tools, in its own workspace' },
    { id: 'cursor', label: 'Cursor (Grok)', hint: 'Cursor CLI runtime running the Grok model' }
  ];

  const ROUTING_OPTIONS: SegmentedOption<PersonaRoutingMode>[] = [
    { value: 'auto', label: 'Auto (Smart Route)' },
    { value: 'pinned', label: 'Pinned' }
  ];
  const ROUTING_HINTS: Record<PersonaRoutingMode, string> = {
    auto: 'Picks the right model per message (fast for chat, Opus for design/architecture, Neon/Sonnet for tools & delegation).',
    pinned: 'Always use the agent and model selected below.'
  };

  const ACCENTS = [
    { id: 'Indigo', hex: '#5e6ad2' },
    { id: 'Blue', hex: '#2584f4' },
    { id: 'Teal', hex: '#14b8a6' },
    { id: 'Green', hex: '#3fb950' },
    { id: 'Amber', hex: '#f59e0b' },
    { id: 'Red', hex: '#e5484d' },
    { id: 'Pink', hex: '#ec4899' },
    { id: 'Violet', hex: '#a855f7' }
  ];

  type SchedulePreset = { id: string; label: string; minutes: number; cron: string | null };
  const CUSTOM_CRON = 'custom';
  // Cron runs are evaluated in UTC by the backend runner, so the labels say so.
  const SCHEDULES: SchedulePreset[] = [
    { id: 'manual', label: 'Manual', minutes: 0, cron: null },
    { id: 'every-15', label: 'Every 15m', minutes: 15, cron: null },
    { id: 'every-30', label: 'Every 30m', minutes: 30, cron: null },
    { id: 'every-60', label: 'Every 1h', minutes: 60, cron: null },
    { id: 'every-240', label: 'Every 4h', minutes: 240, cron: null },
    { id: 'weekdays-9', label: 'Weekdays 9am (UTC)', minutes: 0, cron: '0 9 * * 1-5' },
    { id: 'daily-9', label: 'Daily 9am (UTC)', minutes: 0, cron: '0 9 * * *' }
  ];

  const EVENT_HINTS: Record<TeamEventSubscription, string> = {
    'linear.issue': 'New or updated Linear issues',
    'chat.completed': 'A local coding chat finishes',
    'grok_bot.reply': 'A Grok Bot posts a reply'
  };

  const SOURCES = [
    { id: 'linear', label: 'Linear', hint: 'Issues & project updates' },
    { id: 'chats', label: 'Chats', hint: 'Recent local coding chats' }
  ];

  let listEl = $state<HTMLUListElement | null>(null);
  let swatchesEl = $state<HTMLDivElement | null>(null);
  let avatarsEl = $state<HTMLDivElement | null>(null);
  const AVATAR_COLUMNS = 5;

  let editingId = $state<string | null>(
    untrack(() => (openAsNew ? null : (initialPersonaId ?? teamStore.personas[0]?.id ?? null)))
  );
  const editingPersona = $derived(editingId ? teamStore.getPersona(editingId) : undefined);
  const isNew = $derived(editingId === null);

  let name = $state('');
  let role = $state('');
  let initials = $state('');
  let accent = $state(ACCENTS[0].hex);
  let avatar = $state<RobotAvatarId>(ROBOT_AVATARS[0].id);
  let scheduleChoice = $state('manual');
  let customCron = $state('');
  let customCronTouched = $state(false);
  let eventSubscriptions = $state<TeamEventSubscription[]>([]);
  let sources = $state<string[]>(['linear']);
  let systemPrompt = $state('');
  let runtime = $state<PersonaRuntime>('llm');
  let agentId = $state('');
  let model = $state('');
  let routingMode = $state<PersonaRoutingMode>('auto');
  let runtimesEl = $state<HTMLDivElement | null>(null);

  const enabledAgents = $derived(store.agents.filter((a) => a.enabled));
  function preferredDefaultAgentId(): string {
    const enabled = store.agents.filter((a) => a.enabled && a.id !== 'mock');
    for (const id of ['agy', 'claude']) {
      if (enabled.some((a) => a.id === id)) return id;
    }
    return enabled[0]?.id ?? '';
  }
  /** Keep a persona's current agent selectable even if it was disabled since. */
  const agentOptions = $derived(
    agentId && !enabledAgents.some((a) => a.id === agentId)
      ? [
          ...enabledAgents,
          {
            id: agentId,
            name: `${store.agents.find((a) => a.id === agentId)?.name ?? agentId} (disabled)`
          }
        ]
      : enabledAgents
  );
  const fallbackLabels = $derived(routingMode === 'auto' && runtime === 'acp');
  const modelPlaceholder = $derived(runtime === 'cursor' ? 'grok' : 'Agent default');

  let saving = $state(false);
  let deleting = $state(false);
  let confirmingDelete = $state(false);
  let formError = $state<string | null>(null);

  type FieldKey = 'name' | 'role' | 'cron' | 'prompt' | 'agent';
  const FIELD_INPUT_IDS: Record<FieldKey, string> = {
    name: 'persona-name',
    role: 'persona-role',
    cron: 'persona-cron',
    prompt: 'persona-prompt',
    agent: 'persona-agent'
  };
  let fieldErrors = $state<Partial<Record<FieldKey, string>>>({});

  let baseline = $state('');
  const dirty = $derived(serializeForm() !== baseline);

  /** Deferred action (switch persona / new persona / cancel) awaiting "discard unsaved changes". */
  let pendingDiscard = $state<(() => void) | null>(null);
  let keepEditingBtn = $state<HTMLButtonElement | null>(null);

  const derivedInitials = $derived(deriveInitials(name));
  /** Keeps a persona's non-preset interval selectable. */
  let extraInterval = $state<SchedulePreset | null>(null);
  const scheduleOptions = $derived(extraInterval ? [...SCHEDULES, extraInterval] : SCHEDULES);
  const isCustomCron = $derived(scheduleChoice === CUSTOM_CRON);
  const customCronError = $derived(isCustomCron ? validateCronExpr(customCron) : null);
  const customCronPreview = $derived(
    isCustomCron && !customCronError ? describeCron(customCron) : null
  );
  const visibleCronError = $derived(
    fieldErrors.cron ?? (customCronTouched && customCron.trim() ? customCronError : null)
  );
  /** The schedule the form would save: an interval, a cron expression, or neither. */
  const resolvedSchedule = $derived.by((): { minutes: number; cron: string | null } => {
    if (isCustomCron) return { minutes: 0, cron: customCron.trim().replace(/\s+/g, ' ') || null };
    const preset = scheduleOptions.find((o) => o.id === scheduleChoice) ?? SCHEDULES[0];
    return { minutes: preset.cron ? 0 : preset.minutes, cron: preset.cron };
  });

  function loadSchedule(minutes: number, cron: string | null) {
    extraInterval = null;
    customCronTouched = false;
    customCron = '';
    if (cron) {
      const preset = SCHEDULES.find((o) => o.cron === cron);
      scheduleChoice = preset?.id ?? CUSTOM_CRON;
      if (!preset) customCron = cron;
      return;
    }
    const preset = SCHEDULES.find((o) => !o.cron && o.minutes === minutes);
    if (preset) {
      scheduleChoice = preset.id;
      return;
    }
    extraInterval = { id: `every-${minutes}`, label: `Every ${scheduleBadge(minutes)}`, minutes, cron: null };
    scheduleChoice = extraInterval.id;
  }

  function handleScheduleChange() {
    clearFieldError('cron');
    if (scheduleChoice !== CUSTOM_CRON) return;
    customCronTouched = false;
    requestAnimationFrame(() => document.getElementById('persona-cron')?.focus());
  }

  function toggleEvent(id: TeamEventSubscription, checked: boolean) {
    const next = new Set(eventSubscriptions);
    if (checked) next.add(id);
    else next.delete(id);
    eventSubscriptions = TEAM_EVENT_SUBSCRIPTIONS.filter((ev) => next.has(ev));
  }
  const busy = $derived(saving || deleting);

  untrack(() => {
    if (editingId) loadForm(teamStore.getPersona(editingId));
    else if (initialDraft) loadDraft(initialDraft);
    else loadForm(undefined);
  });

  function loadDraft(draft: PersonaBuilderDraft) {
    name = draft.name ?? '';
    role = draft.role ?? '';
    initials = draft.initials ?? '';
    accent = draft.accent ?? ACCENTS[teamStore.personas.length % ACCENTS.length].hex;
    avatar = resolvePersonaAvatar({ id: draft.name || 'draft', name: draft.name, avatar: draft.avatar });
    loadSchedule(draft.scheduleMinutes ?? 0, null);
    eventSubscriptions = [];
    sources = draft.sources.length > 0 ? [...draft.sources] : ['linear', 'chats'];
    systemPrompt = draft.systemPrompt ?? '';
    runtime = draft.runtime ?? 'llm';
    agentId = draft.agentId ?? '';
    model = draft.model ?? '';
    routingMode = 'auto';
    formError = null;
    fieldErrors = {};
    confirmingDelete = false;
    pendingDiscard = null;
    baseline = serializeForm();
  }

  function loadForm(persona: TeamPersona | undefined) {
    name = persona?.name ?? '';
    role = persona?.role ?? '';
    initials = persona?.initials ?? '';
    accent = persona?.accent ?? ACCENTS[teamStore.personas.length % ACCENTS.length].hex;
    avatar = persona
      ? resolvePersonaAvatar(persona)
      : ROBOT_AVATARS[teamStore.personas.length % ROBOT_AVATARS.length].id;
    loadSchedule(persona?.scheduleMinutes ?? 0, persona?.cronExpr ?? null);
    eventSubscriptions = persona ? [...persona.eventSubscriptions] : [];
    sources = persona ? [...persona.sources] : ['linear'];
    systemPrompt = persona?.systemPrompt ?? '';
    if (persona) {
      runtime = persona.runtime ?? 'llm';
      agentId = persona.agentId ?? '';
    } else {
      const defaultAgent = preferredDefaultAgentId();
      runtime = defaultAgent ? 'acp' : 'llm';
      agentId = defaultAgent;
    }
    model = persona?.model ?? '';
    routingMode = persona?.routingMode ?? 'auto';
    formError = null;
    fieldErrors = {};
    confirmingDelete = false;
    pendingDiscard = null;
    baseline = serializeForm();
  }

  function serializeForm(): string {
    return JSON.stringify([
      name,
      role,
      initials,
      accent,
      avatar,
      resolvedSchedule.minutes,
      resolvedSchedule.cron,
      eventSubscriptions,
      [...sources].sort(),
      systemPrompt,
      runtime,
      runtime === 'acp' ? agentId : '',
      runtime === 'llm' ? '' : model,
      routingMode
    ]);
  }

  function clearFieldError(key: FieldKey) {
    if (!fieldErrors[key]) return;
    fieldErrors = { ...fieldErrors, [key]: undefined };
  }

  async function guardDiscard(action: () => void) {
    if (busy) return;
    if (!dirty) {
      action();
      return;
    }
    pendingDiscard = action;
    await tick();
    keepEditingBtn?.focus();
  }

  function confirmDiscard() {
    const action = pendingDiscard;
    pendingDiscard = null;
    action?.();
  }

  function keepEditing() {
    pendingDiscard = null;
    requestAnimationFrame(() => document.getElementById('persona-name')?.focus());
  }

  // Registered after Modal's own layer, so LIFO order makes Escape back out of this bar first.
  $effect(() => {
    if (!pendingDiscard) return;
    return untrack(() =>
      registerEscapeLayer('team-persona-pending-discard', () => {
        keepEditing();
      })
    );
  });

  function deriveInitials(value: string): string {
    const words = value.trim().split(/\s+/).filter(Boolean);
    if (words.length === 0) return '';
    if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
    return (words[0][0] + words[1][0]).toUpperCase();
  }

  function scheduleBadge(minutes: number): string {
    if (!minutes) return 'Manual';
    if (minutes < 60) return `${minutes}m`;
    if (minutes % 60 === 0) return `${minutes / 60}h`;
    return `${minutes}m`;
  }

  function formatLastRun(iso: string | null): string {
    if (!iso) return 'Never run';
    const ts = Date.parse(iso);
    if (Number.isNaN(ts)) return 'Never run';
    const mins = Math.round((Date.now() - ts) / 60000);
    if (mins < 1) return 'Ran just now';
    if (mins < 60) return `Ran ${mins}m ago`;
    const hours = Math.round(mins / 60);
    if (hours < 24) return `Ran ${hours}h ago`;
    return `Ran ${Math.round(hours / 24)}d ago`;
  }

  function errorMessage(err: unknown, fallback: string): string {
    return err instanceof Error && err.message ? err.message : fallback;
  }

  function close() {
    if (busy) return;
    onClose();
  }

  function editPersona(id: string) {
    if (busy || id === editingId) return;
    void guardDiscard(() => {
      editingId = id;
      loadForm(teamStore.getPersona(id));
    });
  }

  function startNew() {
    if (busy || isNew) return;
    void guardDiscard(() => {
      editingId = null;
      loadForm(undefined);
      requestAnimationFrame(() => document.getElementById('persona-name')?.focus());
    });
  }

  function cancel() {
    void guardDiscard(close);
  }

  function toggleSource(id: string, checked: boolean) {
    sources = checked ? [...sources.filter((s) => s !== id), id] : sources.filter((s) => s !== id);
  }

  async function toggleEnabled(persona: TeamPersona, input: HTMLInputElement) {
    const next = input.checked;
    try {
      await teamStore.updatePersona(persona.id, { enabled: next });
    } catch (err) {
      input.checked = persona.enabled;
      store.showToast(errorMessage(err, `Failed to update ${persona.name}`), 4000);
    }
  }

  async function runNow(persona: TeamPersona) {
    try {
      await teamStore.runPersona(persona.id);
    } catch (err) {
      store.showToast(errorMessage(err, `${persona.name}'s check failed`), 4000);
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    const trimmedName = name.trim();
    const trimmedRole = role.trim();
    const trimmedPrompt = systemPrompt.trim();
    const errors: Partial<Record<FieldKey, string>> = {};
    if (!trimmedName) errors.name = 'Give this bot a name.';
    if (!trimmedRole) errors.role = 'Describe the role, e.g. "PM" or "QA".';
    if (isCustomCron && customCronError) {
      errors.cron = customCron.trim() ? customCronError : 'Enter a cron expression, e.g. 0 9 * * 1-5.';
    }
    if (runtime === 'acp' && !agentId) {
      errors.agent =
        agentOptions.length === 0
          ? 'No enabled agents. Add one in Settings first.'
          : 'Choose which agent this bot runs on.';
    }
    if (!trimmedPrompt) errors.prompt = 'Write a system prompt so the bot knows what to do.';
    fieldErrors = errors;
    const firstInvalid = (Object.keys(FIELD_INPUT_IDS) as FieldKey[]).find((k) => errors[k]);
    if (firstInvalid) {
      formError = null;
      document.getElementById(FIELD_INPUT_IDS[firstInvalid])?.focus();
      return;
    }

    const input: UpsertPersonaInput = {
      name: trimmedName,
      role: trimmedRole,
      initials: (initials.trim() || derivedInitials).toUpperCase(),
      accent,
      avatar,
      systemPrompt: trimmedPrompt,
      enabled: editingPersona?.enabled ?? true,
      scheduleMinutes: resolvedSchedule.minutes,
      cronExpr: resolvedSchedule.cron,
      eventSubscriptions: [...eventSubscriptions],
      sources: [...sources],
      runtime,
      agentId: runtime === 'acp' ? agentId : null,
      model: runtime === 'llm' ? null : model.trim() || null,
      routingMode
    };

    const wasNew = isNew;
    formError = null;
    saving = true;
    try {
      const saved = editingId
        ? await teamStore.updatePersona(editingId, input)
        : await teamStore.createPersona(input);
      editingId = saved.id;
      loadForm(saved);
      store.showToast(wasNew ? `Added ${saved.name}` : `Saved ${saved.name}`);
      if (wasNew && onCreated) onCreated(saved);
    } catch (err) {
      formError = errorMessage(err, 'Failed to save bot');
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    const persona = editingPersona;
    if (!persona || persona.isBuiltin || busy) return;
    if (!confirmingDelete) {
      confirmingDelete = true;
      return;
    }
    deleting = true;
    try {
      await teamStore.deletePersona(persona.id);
      store.showToast(`Removed ${persona.name}`);
      const next = teamStore.personas[0];
      editingId = next?.id ?? null;
      loadForm(next);
    } catch (err) {
      formError = errorMessage(err, `Failed to delete ${persona.name}`);
    } finally {
      deleting = false;
      confirmingDelete = false;
    }
  }

  $effect(() => {
    if (!confirmingDelete) return;
    return untrack(() =>
      registerEscapeLayer('team-persona-confirm-delete', () => {
        if (deleting || busy) return false;
        confirmingDelete = false;
      })
    );
  });

  function handleListKeydown(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const buttons = Array.from(
      listEl?.querySelectorAll<HTMLButtonElement>('.persona-select') ?? []
    );
    const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (idx === -1) return;
    e.preventDefault();
    let nextIdx = idx;
    if (e.key === 'ArrowDown') nextIdx = (idx + 1) % buttons.length;
    else if (e.key === 'ArrowUp') nextIdx = (idx - 1 + buttons.length) % buttons.length;
    else if (e.key === 'Home') nextIdx = 0;
    else nextIdx = buttons.length - 1;
    buttons[nextIdx]?.focus();
  }

  function selectRuntime(id: PersonaRuntime) {
    runtime = id;
    if (id === 'acp' && !agentId) agentId = enabledAgents[0]?.id ?? '';
  }

  function handleRuntimeKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') nextIdx = (idx + 1) % RUNTIMES.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
      nextIdx = (idx - 1 + RUNTIMES.length) % RUNTIMES.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = RUNTIMES.length - 1;
    else return;
    e.preventDefault();
    selectRuntime(RUNTIMES[nextIdx].id);
    runtimesEl?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[nextIdx]?.focus();
  }

  function handleSwatchKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') nextIdx = (idx + 1) % ACCENTS.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
      nextIdx = (idx - 1 + ACCENTS.length) % ACCENTS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = ACCENTS.length - 1;
    else return;
    e.preventDefault();
    accent = ACCENTS[nextIdx].hex;
    swatchesEl?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[nextIdx]?.focus();
  }

  function handleAvatarKeydown(e: KeyboardEvent, idx: number) {
    const count = ROBOT_AVATARS.length;
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % count;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + count) % count;
    else if (e.key === 'ArrowDown') nextIdx = (idx + AVATAR_COLUMNS) % count;
    else if (e.key === 'ArrowUp') nextIdx = (idx - AVATAR_COLUMNS + count) % count;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = count - 1;
    else if (e.key === 'Enter' || e.key === ' ') nextIdx = idx;
    else return;
    e.preventDefault();
    avatar = ROBOT_AVATARS[nextIdx].id;
    avatarsEl?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[nextIdx]?.focus();
  }

  // Rendered at <body> so `position: fixed` is never
  // clipped by an ancestor that establishes a containing block (backdrop-filter, transforms).
  function portal(node: HTMLElement) {
    document.body.appendChild(node);
    return {
      destroy() {
        node.remove();
      }
    };
  }
</script>

<div use:portal class="persona-modal-portal">
  <Modal
    open={true}
    onClose={close}
    title="Bots"
    subtitle="Scheduled bots that watch your sources and check in on a cadence."
    maxWidth="760px"
    {dirty}
    submitting={busy}
  >
    <div class="modal-layout">
      <nav class="persona-nav" aria-label="Bots">
        <button type="button" class="new-btn" onclick={startNew} aria-pressed={isNew}>
          <Plus size={13} aria-hidden="true" />
          <span>New Bot</span>
        </button>

        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <ul bind:this={listEl} class="persona-list" role="list" onkeydown={handleListKeydown}>
          {#each teamStore.personas as persona (persona.id)}
            {@const active = persona.id === editingId}
            {@const running = teamStore.isPersonaRunning(persona.id)}
            <li class="persona-item" class:active class:off={!persona.enabled}>
              <button
                type="button"
                class="persona-select"
                aria-current={active ? 'true' : undefined}
                aria-label={`Edit ${persona.name}, ${persona.role}. ${persona.enabled ? 'Enabled' : 'Disabled'}, schedule ${personaScheduleLabel(persona)}, ${formatLastRun(persona.lastRunAt)}`}
                onclick={() => editPersona(persona.id)}
              >
                <span class="avatar" aria-hidden="true">
                  <RobotAvatar
                    avatar={persona.avatar}
                    personaId={persona.id}
                    name={persona.name}
                    initials={persona.initials}
                    accent={persona.accent}
                    size={28}
                    rounded="rounded"
                  />
                  {#if running}<span class="running-ring"></span>{/if}
                </span>
                <span class="persona-text">
                  <span class="persona-name-row">
                    <span class="persona-name">{persona.name}</span>
                    <span class="sched-badge" title={persona.cronExpr ? `${describeCron(persona.cronExpr)} (${persona.cronExpr})` : undefined}
                      >{persona.cronExpr ? 'Cron' : scheduleBadge(persona.scheduleMinutes)}</span
                    >
                  </span>
                  <span class="persona-meta">
                    {persona.role} · {personaRuntimeLabel(persona, store.agents)} · {running
                      ? 'Running…'
                      : formatLastRun(persona.lastRunAt)}
                  </span>
                </span>
              </button>

              <div class="persona-controls">
                <input
                  type="checkbox"
                  role="switch"
                  class="switch"
                  checked={persona.enabled}
                  aria-checked={persona.enabled}
                  aria-label={`Enable ${persona.name} (included in scheduled and Run Check runs)`}
                  title="Enabled bots are included in scheduled and Run Check runs"
                  onchange={(e) => void toggleEnabled(persona, e.currentTarget)}
                />
                <button
                  type="button"
                  class="icon-btn"
                  disabled={running}
                  aria-busy={running}
                  aria-label={running ? `${persona.name} is running` : `Run ${persona.name} now`}
                  title="Run now"
                  onclick={() => void runNow(persona)}
                >
                  {#if running}
                    <span class="spinner" aria-hidden="true"></span>
                  {:else}
                    <Play size={11} aria-hidden="true" />
                  {/if}
                </button>
              </div>
            </li>
          {:else}
            <li class="list-empty">No bots yet.</li>
          {/each}
        </ul>
      </nav>

      <form
        id="persona-form"
        class="persona-form"
        aria-labelledby="persona-form-title"
        novalidate
        onsubmit={(e) => void save(e)}
      >
        <h3 id="persona-form-title" class="form-title">
          {isNew ? 'New bot' : `Edit ${editingPersona?.name ?? 'bot'}`}
          {#if editingPersona?.isBuiltin}
            <span class="builtin-badge">Built-in</span>
          {/if}
          {#if dirty}
            <span class="unsaved-badge">Unsaved</span>
          {/if}
        </h3>

        {#if pendingDiscard}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            class="discard-bar"
            role="group"
            aria-labelledby="persona-discard-text"
          >
            <p id="persona-discard-text" role="alert">
              Discard unsaved changes to {isNew ? 'this new bot' : (editingPersona?.name ?? 'this bot')}?
            </p>
            <div class="discard-actions">
              <button type="button" class="btn-secondary" bind:this={keepEditingBtn} onclick={keepEditing}>
                Keep editing
              </button>
              <button type="button" class="btn-danger confirm" onclick={confirmDiscard}>Discard</button>
            </div>
          </div>
        {/if}

        {#if formError}
          <p class="form-err" role="alert">{formError}</p>
        {/if}

        <div class="field-pair">
          <div class="field">
            <label for="persona-name">Name</label>
            <input
              id="persona-name"
              type="text"
              bind:value={name}
              placeholder="Alex"
              aria-required="true"
              aria-invalid={fieldErrors.name ? 'true' : undefined}
              aria-describedby={fieldErrors.name ? 'persona-name-error' : undefined}
              oninput={() => clearFieldError('name')}
            />
            {#if fieldErrors.name}
              <span id="persona-name-error" class="field-error">{fieldErrors.name}</span>
            {/if}
          </div>
          <div class="field">
            <label for="persona-role">Role</label>
            <input
              id="persona-role"
              type="text"
              bind:value={role}
              placeholder="PM"
              aria-required="true"
              aria-invalid={fieldErrors.role ? 'true' : undefined}
              aria-describedby={fieldErrors.role ? 'persona-role-error' : undefined}
              oninput={() => clearFieldError('role')}
            />
            {#if fieldErrors.role}
              <span id="persona-role-error" class="field-error">{fieldErrors.role}</span>
            {/if}
          </div>
        </div>

        <div class="field-pair">
          <div class="field narrow">
            <label for="persona-initials">Initials</label>
            <input
              id="persona-initials"
              type="text"
              maxlength="3"
              bind:value={initials}
              placeholder={derivedInitials || 'AB'}
              aria-describedby="persona-initials-hint"
            />
            <span id="persona-initials-hint" class="field-hint">Auto from name if blank</span>
          </div>
          <div class="field">
            <label for="persona-schedule">Schedule</label>
            <select id="persona-schedule" bind:value={scheduleChoice} onchange={handleScheduleChange}>
              {#each scheduleOptions as opt (opt.id)}
                <option value={opt.id}>{opt.label}</option>
              {/each}
              <option value={CUSTOM_CRON}>Custom cron…</option>
            </select>
          </div>
        </div>

        {#if isCustomCron}
          <div class="field">
            <label for="persona-cron">Cron expression</label>
            <input
              id="persona-cron"
              type="text"
              class="mono-input"
              bind:value={customCron}
              placeholder="0 9 * * 1-5"
              autocomplete="off"
              spellcheck="false"
              aria-required="true"
              aria-invalid={visibleCronError ? 'true' : undefined}
              aria-describedby={visibleCronError ? 'persona-cron-error' : 'persona-cron-hint'}
              oninput={() => clearFieldError('cron')}
              onblur={() => (customCronTouched = true)}
            />
            {#if visibleCronError}
              <span id="persona-cron-error" class="field-error">{visibleCronError}</span>
            {:else}
              <span id="persona-cron-hint" class="field-hint">
                {customCronPreview ?? 'minute hour day-of-month month day-of-week, in UTC'}
              </span>
            {/if}
          </div>
        {/if}

        <div class="field">
          <span id="persona-runtime-label">Runtime</span>
          <div
            bind:this={runtimesEl}
            class="runtime-options"
            role="radiogroup"
            aria-labelledby="persona-runtime-label"
          >
            {#each RUNTIMES as opt, idx (opt.id)}
              {@const checked = runtime === opt.id}
              <button
                type="button"
                class="runtime-option"
                class:selected={checked}
                role="radio"
                aria-checked={checked}
                aria-describedby={`persona-runtime-hint-${opt.id}`}
                tabindex={checked ? 0 : -1}
                onclick={() => selectRuntime(opt.id)}
                onkeydown={(e) => handleRuntimeKeydown(e, idx)}
              >
                <span class="runtime-radio" aria-hidden="true"></span>
                <span class="runtime-text">
                  <span class="runtime-label">{opt.label}</span>
                  <span id={`persona-runtime-hint-${opt.id}`} class="field-hint">{opt.hint}</span>
                </span>
              </button>
            {/each}
          </div>
        </div>

        {#if runtime !== 'cursor'}
          <div class="field">
            <span id="persona-routing-label">Model routing</span>
            <SegmentedControl
              options={ROUTING_OPTIONS}
              value={routingMode}
              onChange={(v) => (routingMode = v)}
              ariaLabelledBy="persona-routing-label"
              ariaDescribedBy="persona-routing-hint"
              size="sm"
              fill
            />
            <span id="persona-routing-hint" class="field-hint">
              {ROUTING_HINTS[routingMode]}
              {#if routingMode === 'auto' && runtime === 'acp'}
                The agent and model below are the fallback; the router overrides them per message.
              {/if}
            </span>
          </div>
        {/if}

        {#if runtime !== 'llm'}
          <div class="field-pair">
            {#if runtime === 'acp'}
              <div class="field">
                <label for="persona-agent">{fallbackLabels ? 'Fallback agent' : 'Agent'}</label>
                <select
                  id="persona-agent"
                  bind:value={agentId}
                  aria-required="true"
                  aria-invalid={fieldErrors.agent ? 'true' : undefined}
                  aria-describedby={fieldErrors.agent ? 'persona-agent-error' : undefined}
                  onchange={() => clearFieldError('agent')}
                >
                  {#if agentOptions.length === 0}
                    <option value="" disabled>No enabled agents — add one in Settings</option>
                  {/if}
                  {#each agentOptions as agent (agent.id)}
                    <option value={agent.id}>{agent.name}</option>
                  {/each}
                </select>
                {#if fieldErrors.agent}
                  <span id="persona-agent-error" class="field-error">{fieldErrors.agent}</span>
                {/if}
              </div>
            {/if}
            <div class="field">
              <label for="persona-model"
                >{fallbackLabels ? 'Fallback model' : 'Model'} <span class="optional">optional</span></label
              >
              <input
                id="persona-model"
                type="text"
                bind:value={model}
                placeholder={modelPlaceholder}
                spellcheck="false"
                autocomplete="off"
              />
            </div>
          </div>
        {/if}

        {#if runtime === 'cursor'}
          <div class="runtime-warning" role="note">
            <AlertTriangle size={13} aria-hidden="true" />
            <span>
              Runs with <code>--yolo --trust</code> inside the bot's workspace without interactive
              permission prompts.
            </span>
          </div>
        {/if}

        {#if !isNew && editingPersona?.workspaceDir}
          <div class="field">
            <label for="persona-workspace">Workspace</label>
            <div class="readonly-path">
              <FolderOpen size={12} aria-hidden="true" />
              <input
                id="persona-workspace"
                type="text"
                readonly
                value={editingPersona.workspaceDir}
                aria-describedby="persona-workspace-hint"
                onfocus={(e) => e.currentTarget.select()}
              />
            </div>
            <span id="persona-workspace-hint" class="field-hint">
              INSTRUCTIONS.md, MEMORY.md and automations live here. Managed by Roger.
            </span>
          </div>
        {/if}

        <div class="field">
          <span id="persona-avatar-label">Robot avatar</span>
          <div
            bind:this={avatarsEl}
            class="avatar-options"
            role="radiogroup"
            aria-labelledby="persona-avatar-label"
          >
            {#each ROBOT_AVATARS as opt, idx (opt.id)}
              {@const checked = avatar === opt.id}
              <button
                type="button"
                class="avatar-option"
                class:selected={checked}
                style:--option-accent={checked ? accent : null}
                role="radio"
                aria-checked={checked}
                aria-label={`${opt.name}, ${opt.archetype}: ${opt.tagline}`}
                title={opt.tagline}
                tabindex={checked ? 0 : -1}
                onclick={() => (avatar = opt.id)}
                onkeydown={(e) => handleAvatarKeydown(e, idx)}
              >
                <RobotAvatar
                  avatar={opt.id}
                  name={opt.name}
                  initials={opt.name.slice(0, 2)}
                  accent={checked ? accent : opt.defaultAccent}
                  size={40}
                  rounded="rounded"
                />
                <span class="avatar-option-name">{opt.name}</span>
                <span class="avatar-option-archetype">{opt.archetype}</span>
              </button>
            {/each}
          </div>
        </div>

        <div class="field">
          <span id="persona-accent-label">Accent color</span>
          <div
            bind:this={swatchesEl}
            class="swatches"
            role="radiogroup"
            aria-labelledby="persona-accent-label"
          >
            {#each ACCENTS as sw, idx (sw.hex)}
              {@const checked = accent === sw.hex}
              <button
                type="button"
                class="swatch"
                class:selected={checked}
                style:background={sw.hex}
                role="radio"
                aria-checked={checked}
                aria-label={sw.id}
                tabindex={checked || (idx === 0 && !ACCENTS.some((a) => a.hex === accent)) ? 0 : -1}
                onclick={() => (accent = sw.hex)}
                onkeydown={(e) => handleSwatchKeydown(e, idx)}
              ></button>
            {/each}
            <span class="preview-avatar" aria-hidden="true">
              <RobotAvatar
                {avatar}
                name={name.trim() || undefined}
                initials={(initials.trim() || derivedInitials || '··').toUpperCase()}
                {accent}
                size={28}
                rounded="rounded"
              />
            </span>
          </div>
        </div>

        <fieldset class="field sources">
          <legend>Sources</legend>
          {#each SOURCES as src (src.id)}
            <label class="check-row" for={`persona-src-${src.id}`}>
              <input
                id={`persona-src-${src.id}`}
                type="checkbox"
                checked={sources.includes(src.id)}
                onchange={(e) => toggleSource(src.id, e.currentTarget.checked)}
              />
              <span class="check-label">{src.label}</span>
              <span class="field-hint">{src.hint}</span>
            </label>
          {/each}
        </fieldset>

        <fieldset class="field sources">
          <legend>Wake on events</legend>
          {#each TEAM_EVENT_SUBSCRIPTIONS as ev (ev)}
            <label class="check-row" for={`persona-event-${ev}`}>
              <input
                id={`persona-event-${ev}`}
                type="checkbox"
                checked={eventSubscriptions.includes(ev)}
                onchange={(e) => toggleEvent(ev, e.currentTarget.checked)}
              />
              <span class="check-label">{EVENT_SUBSCRIPTION_LABELS[ev]}</span>
              <span class="field-hint">{EVENT_HINTS[ev]}</span>
            </label>
          {/each}
        </fieldset>

        <div class="field">
          <label for="persona-prompt">System prompt</label>
          <textarea
            id="persona-prompt"
            rows="6"
            bind:value={systemPrompt}
            placeholder="You are a pragmatic PM. Scan Linear for unblocked, small tickets and suggest one focused coding chat at a time…"
            aria-required="true"
            aria-invalid={fieldErrors.prompt ? 'true' : undefined}
            aria-describedby={fieldErrors.prompt ? 'persona-prompt-error' : undefined}
            oninput={() => clearFieldError('prompt')}
          ></textarea>
          {#if fieldErrors.prompt}
            <span id="persona-prompt-error" class="field-error">{fieldErrors.prompt}</span>
          {/if}
        </div>
      </form>
    </div>

    {#snippet footer()}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="form-footer">
        <div class="footer-left">
          {#if !isNew}
            <button
              type="button"
              class="btn-danger"
              class:confirm={confirmingDelete}
              disabled={busy || editingPersona?.isBuiltin}
              title={editingPersona?.isBuiltin ? 'Built-in bots can be disabled but not deleted' : undefined}
              aria-label={editingPersona?.isBuiltin
                ? 'Delete unavailable for built-in bots'
                : confirmingDelete
                  ? `Confirm delete ${editingPersona?.name ?? 'bot'}, its workspace and MEMORY.md`
                  : `Delete ${editingPersona?.name ?? 'bot'}`}
              aria-describedby={confirmingDelete ? 'persona-delete-warning' : undefined}
              onclick={() => void handleDelete()}
            >
              <Trash2 size={13} aria-hidden="true" />
              <span>{deleting ? 'Deleting…' : confirmingDelete ? 'Confirm delete' : 'Delete'}</span>
            </button>
            {#if confirmingDelete}
              <p id="persona-delete-warning" class="delete-warning" role="alert">
                Permanently deletes {editingPersona?.name ?? 'this bot'}, its workspace folder and
                its MEMORY.md. This can't be undone.
              </p>
            {/if}
          {/if}
        </div>

        <div class="footer-right">
          {#if confirmingDelete}
            <button type="button" class="btn-secondary" disabled={busy} onclick={() => (confirmingDelete = false)}>
              Keep bot
            </button>
          {:else}
            <button type="button" class="btn-secondary" disabled={busy} onclick={cancel}>Cancel</button>
            <button type="submit" form="persona-form" class="btn-primary" disabled={busy} aria-busy={saving}>
              {saving ? 'Saving…' : isNew ? 'Create Bot' : 'Save'}
            </button>
          {/if}
        </div>
      </div>
    {/snippet}
  </Modal>
</div>

<style>
  .persona-modal-portal {
    display: contents;
  }

  /* Bleeds over Modal's body padding and fixes its height so the persona list and form scroll independently. */
  .modal-layout {
    margin: -18px;
    height: min(640px, calc(85vh - 150px));
    min-height: 0;
    display: grid;
    grid-template-columns: 260px 1fr;
  }

  .persona-nav {
    border-right: 1px solid var(--border-subtle);
    padding: 12px 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    overflow-y: auto;
    min-height: 0;
  }

  .new-btn {
    height: 30px;
    border-radius: 8px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    cursor: pointer;
  }

  .new-btn:hover,
  .new-btn[aria-pressed='true'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .persona-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .persona-item {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px 2px 2px;
    border-radius: 8px;
    border: 1px solid transparent;
  }

  .persona-item:hover {
    background: var(--sidebar-row-hover);
  }

  .persona-item.active {
    background: var(--bg-selected);
  }

  .persona-item.off .avatar {
    opacity: 0.45;
  }

  .persona-select {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px;
    border: none;
    border-radius: 7px;
    background: transparent;
    text-align: left;
    cursor: pointer;
    color: inherit;
  }

  .avatar,
  .preview-avatar {
    position: relative;
    width: 28px;
    height: 28px;
    flex-shrink: 0;
    border-radius: 7px;
    color: #ffffff;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .running-ring {
    position: absolute;
    inset: -3px;
    border-radius: 9px;
    border: 1.5px solid var(--accent-color);
    animation: ring-pulse 1.4s ease-out infinite;
  }

  .persona-text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .persona-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .persona-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sched-badge,
  .builtin-badge {
    font-size: 9.5px;
    font-weight: 600;
    padding: 0 5px;
    line-height: 15px;
    border-radius: 4px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .persona-meta {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .persona-controls {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--accent-text);
  }

  .icon-btn:disabled {
    cursor: default;
  }

  .spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid currentColor;
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }

  .switch {
    appearance: none;
    -webkit-appearance: none;
    position: relative;
    width: 26px;
    height: 15px;
    margin: 0;
    border-radius: 999px;
    background: var(--bg-surface-active);
    border: none;
    cursor: pointer;
    flex-shrink: 0;
    transition: background-color 120ms ease;
  }

  .switch::after {
    content: '';
    position: absolute;
    top: 2px;
    left: 2px;
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: var(--text-secondary);
    transition: transform 140ms ease, background-color 120ms ease;
  }

  .switch:checked {
    background: var(--accent-color);
  }

  .switch:checked::after {
    transform: translateX(11px);
    background: #ffffff;
  }

  .list-empty {
    padding: 12px 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .persona-form {
    padding: 14px 18px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow-y: auto;
    min-height: 0;
  }

  .form-title {
    margin: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .unsaved-badge {
    font-size: 9.5px;
    font-weight: 600;
    padding: 0 5px;
    line-height: 15px;
    border-radius: 4px;
    background: var(--warning-soft);
    color: var(--warning);
    flex-shrink: 0;
  }

  .discard-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--danger-soft);
  }

  .discard-bar p {
    margin: 0;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .discard-actions {
    display: flex;
    gap: 8px;
  }

  .form-err {
    margin: 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: rgba(229, 72, 77, 0.14);
    color: var(--danger);
    font-size: 12px;
  }

  .field-pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .field input[type='text'],
  .field select,
  .field textarea {
    width: 100%;
    padding: 7px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: none;
    color: var(--text-primary);
    font-size: 13px;
    font-family: var(--font-sans);
  }

  .field textarea {
    resize: vertical;
    min-height: 110px;
    line-height: 1.45;
  }

  .field input:focus,
  .field select:focus,
  .field textarea:focus {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .field [aria-invalid='true'] {
    background: var(--danger-soft);
  }

  .field [aria-invalid='true']:focus {
    outline: 2px solid var(--danger);
    outline-offset: -2px;
  }

  .field-error {
    font-size: 11px;
    color: var(--danger);
  }

  .field-hint {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .swatches {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .swatch {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    border: 2px solid transparent;
    cursor: pointer;
    transition: transform 120ms ease;
  }

  .swatch.selected {
    border-color: var(--text-strong);
    transform: scale(1.1);
  }

  .preview-avatar {
    margin-left: auto;
  }

  .avatar-options {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 6px;
    max-height: 260px;
    overflow-y: auto;
    padding: 2px;
  }

  .avatar-option {
    --option-accent: var(--accent-color);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 6px 3px 5px;
    border-radius: 9px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-primary);
    cursor: pointer;
    transition:
      background-color 120ms ease,
      transform 120ms ease;
  }

  .avatar-option:hover {
    background: var(--bg-surface-hover);
    transform: translateY(-1px);
  }

  .avatar-option.selected {
    background: color-mix(in srgb, var(--option-accent) 22%, var(--bg-surface));
  }

  .avatar-option:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .avatar-option-name {
    margin-top: 3px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.2;
  }

  .avatar-option-archetype {
    font-size: 10.5px;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    line-height: 1.2;
  }

  @media (prefers-reduced-motion: reduce) {
    .avatar-option,
    .avatar-option:hover {
      transition: none;
      transform: none;
    }
  }

  .field input.mono-input {
    font-family: var(--font-mono);
    font-size: 12px;
  }

  .sources {
    margin: 0;
    padding: 0;
    border: none;
    gap: 6px;
  }

  .sources legend {
    padding: 0;
    margin-bottom: 5px;
  }

  .check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .check-row input[type='checkbox']:not(.switch) {
    margin: 0;
    accent-color: var(--accent-color);
  }

  .check-label {
    font-weight: 500;
  }

  .optional {
    font-weight: 400;
    color: var(--text-muted);
  }

  .runtime-options {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }

  .runtime-option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background-color 120ms ease;
  }

  .runtime-option:hover {
    background: var(--bg-surface-hover);
  }

  .runtime-option.selected {
    background: var(--accent-soft);
  }

  .runtime-option:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .runtime-radio {
    flex-shrink: 0;
    width: 12px;
    height: 12px;
    margin-top: 2px;
    border-radius: 50%;
    border: 1.5px solid var(--border-medium);
    box-sizing: border-box;
  }

  .runtime-option.selected .runtime-radio {
    border: 4px solid var(--accent-color);
  }

  .runtime-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .runtime-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .runtime-warning {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 12px;
    line-height: 1.4;
  }

  .runtime-warning span {
    color: var(--text-primary);
  }

  .runtime-warning code {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 0 3px;
    border-radius: 3px;
    background: var(--bg-surface);
  }

  .readonly-path {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-surface);
    color: var(--text-muted);
  }

  .field .readonly-path input[type='text'] {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 6px 0;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .form-footer {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .footer-left {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .delete-warning {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--danger);
  }

  .footer-right {
    display: flex;
    gap: 8px;
    flex-shrink: 0;
  }

  .btn-primary,
  .btn-secondary,
  .btn-danger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 7px 13px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-primary {
    background: var(--accent-color);
    color: #fff;
    border: none;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .btn-secondary {
    background: var(--bg-surface);
    border: none;
    color: var(--text-primary);
  }

  .btn-secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .btn-danger {
    background: var(--danger-soft);
    border: none;
    color: var(--danger);
  }

  .btn-danger.confirm {
    background: rgba(229, 72, 77, 0.15);
  }

  .btn-primary:disabled,
  .btn-secondary:disabled,
  .btn-danger:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .new-btn:focus-visible,
  .persona-select:focus-visible,
  .icon-btn:focus-visible,
  .switch:focus-visible,
  .swatch:focus-visible,
  .btn-primary:focus-visible,
  .btn-secondary:focus-visible,
  .btn-danger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @keyframes ring-pulse {
    0% {
      transform: scale(0.9);
      opacity: 0.9;
    }
    100% {
      transform: scale(1.25);
      opacity: 0;
    }
  }

  @media (max-width: 640px) {
    .modal-layout {
      grid-template-columns: 1fr;
    }

    .persona-nav {
      border-right: none;
      border-bottom: 1px solid var(--border-subtle);
      max-height: 200px;
    }

    .modal-layout {
      height: auto;
    }
  }

  @media (max-width: 540px) {
    .runtime-options {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spinner,
    .running-ring {
      animation: none;
    }

    .switch,
    .switch::after,
    .swatch {
      transition: none;
    }
  }
</style>
