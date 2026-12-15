<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import {
    RefreshCw,
    CheckCircle2,
    AlertCircle,
    Sparkles,
    Cpu,
    Bot,
    Plus,
    Trash2,
    Plug,
    KeyRound,
    Eye,
    EyeOff,
    Cloud,
    Laptop,
    Search,
    SlidersHorizontal,
    ShieldCheck,
    ChevronDown,
    Check,
    X
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import type { TeamBrainConfig, TeamBrainMode, TeamConnectionTestResult } from '../teamTypes';
  import { getPermissionModesForAgent, type PermissionModeOption } from '../permissions';
  import type {
    AgentStatusView,
    IntegrationCheck,
    ProviderModelOption,
    QuickEntryStatus,
    SavedApprovalRule,
    TranscriptDetailMode
  } from '../types';
  import type { SettingsTab } from '../uiState';
  import Modal from './Modal.svelte';

  // 'approvals' is local to this modal: SettingsTab is persisted UI state owned elsewhere.
  type SectionId = SettingsTab | 'approvals';

  const SECTIONS: { id: SectionId; label: string }[] = [
    { id: 'general', label: 'General' },
    { id: 'approvals', label: 'Approvals' },
    { id: 'agents', label: 'Agents' },
    { id: 'providers', label: 'Models & Providers' },
    { id: 'integrations', label: 'Integrations' },
    { id: 'brain', label: 'Cloud Brain' }
  ];

  const LOCAL_MACHINE =
    typeof window !== 'undefined' && window.clankers?.platform === 'darwin' ? 'on this Mac' : 'locally';
  const IS_MAC =
    typeof window !== 'undefined' &&
    (window.clankers?.platform === 'darwin' ||
      (typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)));

  const SECTION_DESCRIPTIONS: Record<SectionId, string> = {
    general: 'Appearance, input, and how much detail chats show.',
    approvals: 'Rules that let agents run trusted tools without asking each time.',
    agents: 'ACP and CLI coding agents configured in agents.json.',
    providers: 'Models are discovered from your local Antigravity and Claude CLIs.',
    integrations: 'External tools available to agents via the Roger CLI and approval gate.',
    brain: `Choose where your Team personas think. Coding chats always run ${LOCAL_MACHINE}.`
  };

  interface SettingEntry {
    id: string;
    section: SectionId;
    label: string;
    description: string;
    keywords?: string;
  }

  // Single source for row labels/descriptions so search and the rendered rows can't drift apart.
  const BASE_ENTRIES: SettingEntry[] = [
    {
      id: 'theme',
      section: 'general',
      label: 'Theme',
      description: 'Follow your system appearance, or pin light or dark.',
      keywords: 'appearance dark light mode colour color scheme system'
    },
    {
      id: 'accent',
      section: 'general',
      label: 'Accent color',
      description: 'Used for primary buttons, focus rings, and selection.',
      keywords: 'appearance colour indigo blue graphite highlight'
    },
    {
      id: 'send-shortcut',
      section: 'general',
      label: `Send with ${IS_MAC ? '⌘' : 'Ctrl'} + Enter`,
      description: 'When on, Enter adds a new line and the shortcut sends.',
      keywords: 'composer keyboard enter return submit message cmd ctrl newline'
    },
    {
      id: 'transcript-detail',
      section: 'general',
      label: 'Transcript detail',
      description: 'How much tool and thinking detail chats show. Press Ctrl+O to cycle.',
      keywords: 'normal thinking verbose thoughts tools collapse expand reasoning ctrl+o ctrl o'
    },
    {
      id: 'quick-entry',
      section: 'general',
      label: 'Quick-entry window',
      description: 'A floating prompt you can summon from any app with a global shortcut.',
      keywords: 'global shortcut hotkey floating spotlight popup open now keyboard'
    },
    {
      id: 'saved-approvals',
      section: 'approvals',
      label: 'Saved approvals',
      description: '“Always allow” rules, kept per project. Revoke one to be asked again.',
      keywords: 'permissions always allow revoke rules trust tools project'
    },
    {
      id: 'session-approvals',
      section: 'approvals',
      label: 'This session',
      description: '“Allow for this session” rules. They clear when Roger restarts.',
      keywords: 'permissions session allow revoke rules temporary'
    },
    {
      id: 'agents-list',
      section: 'agents',
      label: 'Coding agents',
      description: 'Enable, disable, or remove agents. Built-in agents can only be disabled.',
      keywords: 'acp cli enable disable delete remove agents.json'
    },
    {
      id: 'agents-add',
      section: 'agents',
      label: 'Add custom ACP agent',
      description: 'Register any ACP-compatible agent by command and arguments.',
      keywords: 'new create acp agent command arguments transport default model'
    },
    {
      id: 'provider-antigravity',
      section: 'providers',
      label: 'Antigravity',
      description: 'CLI path, default model, and permission mode for agy.',
      keywords: 'agy gemini acp cli path default model permission mode turbo quota usage install'
    },
    {
      id: 'provider-claude',
      section: 'providers',
      label: 'Claude Code',
      description: 'CLI path, default model, and permission mode for claude.',
      keywords: 'claude cli path default model permission mode bypass sonnet opus install login'
    },
    {
      id: 'linear-key',
      section: 'integrations',
      label: 'Linear API key',
      description: 'Lets agents search, comment on, and update issues (approval gated).',
      keywords: 'linear api key token credentials secret'
    },
    {
      id: 'slack-token',
      section: 'integrations',
      label: 'Slack bot token',
      description: 'Lets agents read channels and post messages (approval gated).',
      keywords: 'slack bot token xoxb credentials secret'
    },
    {
      id: 'integration-status',
      section: 'integrations',
      label: 'Integration status',
      description: 'Whether Linear, Slack, and the browser tool are ready to use.',
      keywords: 'linear slack browser playwright configured connected screenshot'
    },
    {
      id: 'cloud-brain',
      section: 'brain',
      label: 'Team brain location',
      description: 'Run Team personas locally or on an always-on cloud VM.',
      keywords: 'cloud vm remote local backend tailscale url auth token team connection'
    }
  ];

  const entries = $derived(
    BASE_ENTRIES.map((e) =>
      e.id === 'agents-list'
        ? { ...e, keywords: `${e.keywords} ${store.agents.map((a) => `${a.id} ${a.name}`).join(' ')}` }
        : e
    )
  );
  const entryById = $derived(new Map(entries.map((e) => [e.id, e])));

  let localSection = $state<'approvals' | null>(null);
  const activeSection = $derived<SectionId>(localSection ?? store.settingsTab);

  // openSettings(tab) from elsewhere must win over a locally selected Approvals section.
  $effect(() => {
    void store.settingsTab;
    untrack(() => (localSection = null));
  });

  function selectSection(id: SectionId) {
    if (id === 'approvals') {
      localSection = 'approvals';
    } else {
      localSection = null;
      store.settingsTab = id;
    }
  }

  let query = $state('');
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let contentEl = $state<HTMLDivElement | null>(null);
  const terms = $derived(query.trim().toLowerCase().split(/\s+/).filter(Boolean));
  const searching = $derived(terms.length > 0);

  function sectionLabel(id: SectionId): string {
    return SECTIONS.find((s) => s.id === id)?.label ?? id;
  }

  const matchedIds = $derived.by(() => {
    const ids = new Set<string>();
    if (!searching) return ids;
    for (const e of entries) {
      const hay = `${e.label} ${e.description} ${e.keywords ?? ''} ${sectionLabel(e.section)}`.toLowerCase();
      if (terms.every((t) => hay.includes(t))) ids.add(e.id);
    }
    return ids;
  });

  const matchCountBySection = $derived.by(() => {
    const counts = new Map<SectionId, number>();
    for (const id of matchedIds) {
      const section = entryById.get(id)?.section;
      if (section) counts.set(section, (counts.get(section) ?? 0) + 1);
    }
    return counts;
  });

  const visibleSections = $derived(
    searching
      ? SECTIONS.filter((s) => (matchCountBySection.get(s.id) ?? 0) > 0)
      : SECTIONS.filter((s) => s.id === activeSection)
  );

  function show(id: string): boolean {
    if (searching) return matchedIds.has(id);
    return entryById.get(id)?.section === activeSection;
  }

  function highlightParts(text: string): { text: string; match: boolean }[] {
    if (!searching) return [{ text, match: false }];
    const escaped = terms.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    const re = new RegExp(`(${escaped.join('|')})`, 'gi');
    return text
      .split(re)
      .filter(Boolean)
      .map((part) => ({ text: part, match: terms.includes(part.toLowerCase()) }));
  }

  $effect(() => {
    if (!searching) return;
    return untrack(() =>
      registerEscapeLayer('settings-search', () => {
        query = '';
        searchInputEl?.focus();
        return true;
      })
    );
  });

  function handleSearchKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' && searching) {
      const first = contentEl?.querySelector<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), [tabindex="0"]'
      );
      if (first) {
        e.preventDefault();
        first.focus();
      }
    }
  }

  async function jumpToSection(id: SectionId) {
    query = '';
    selectSection(id);
    await tick();
    contentEl?.scrollTo({ top: 0 });
  }

  /** Clears any search that hides the target, then focuses it. */
  async function focusSetting(section: SectionId, elementId: string) {
    if (!document.getElementById(elementId)) {
      query = '';
      selectSection(section);
      await tick();
    }
    document.getElementById(elementId)?.focus();
  }

  let navEl = $state<HTMLDivElement | null>(null);

  function handleNavKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') nextIdx = (idx + 1) % SECTIONS.length;
    else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') nextIdx = (idx - 1 + SECTIONS.length) % SECTIONS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = SECTIONS.length - 1;
    else return;

    e.preventDefault();
    void jumpToSection(SECTIONS[nextIdx].id);
    navEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[nextIdx]?.focus();
  }

  // --- Custom listbox dropdown (one open at a time) -------------------------

  interface MenuOption {
    id: string;
    name: string;
    description?: string;
  }

  let openMenuId = $state<string | null>(null);
  let menuActiveIndex = $state(0);
  let menuOptions: MenuOption[] = [];
  let menuOnSelect: ((id: string) => void) | null = null;
  let menuTrigger: HTMLElement | null = null;
  let menuPos = $state<{ top?: number; bottom?: number; right: number; width: number }>({
    right: 0,
    width: 260
  });

  const MENU_ROW_ESTIMATE_PX = 50;

  function openMenu(
    id: string,
    options: MenuOption[],
    value: string,
    onSelect: (id: string) => void,
    trigger: HTMLElement,
    activeIndex?: number
  ) {
    const rect = trigger.getBoundingClientRect();
    const estimated = options.length * MENU_ROW_ESTIMATE_PX + 12;
    const below = window.innerHeight - rect.bottom;
    const width = Math.max(rect.width, 260);
    menuPos =
      below < estimated && rect.top > below
        ? { bottom: window.innerHeight - rect.top + 4, right: window.innerWidth - rect.right, width }
        : { top: rect.bottom + 4, right: window.innerWidth - rect.right, width };
    menuOptions = options;
    menuOnSelect = onSelect;
    menuTrigger = trigger;
    const selected = options.findIndex((o) => o.id === value);
    menuActiveIndex = activeIndex ?? (selected >= 0 ? selected : 0);
    openMenuId = id;
  }

  function closeMenu(restoreFocus: boolean) {
    if (!openMenuId) return;
    openMenuId = null;
    if (restoreFocus) menuTrigger?.focus();
  }

  function chooseMenuOption(idx: number) {
    const opt = menuOptions[idx];
    const onSelect = menuOnSelect;
    closeMenu(true);
    if (opt && onSelect) onSelect(opt.id);
  }

  function handleMenuTriggerKeydown(
    e: KeyboardEvent,
    id: string,
    options: MenuOption[],
    value: string,
    onSelect: (id: string) => void
  ) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const selected = Math.max(0, options.findIndex((o) => o.id === value));
    const start =
      e.key === 'ArrowDown'
        ? Math.min(selected + 1, options.length - 1)
        : Math.max(selected - 1, 0);
    openMenu(id, options, value, onSelect, e.currentTarget as HTMLElement, start);
  }

  function handleListboxKeydown(e: KeyboardEvent) {
    const last = menuOptions.length - 1;
    if (e.key === 'ArrowDown') menuActiveIndex = Math.min(menuActiveIndex + 1, last);
    else if (e.key === 'ArrowUp') menuActiveIndex = Math.max(menuActiveIndex - 1, 0);
    else if (e.key === 'Home') menuActiveIndex = 0;
    else if (e.key === 'End') menuActiveIndex = last;
    else if (e.key === 'Enter' || e.key === ' ') chooseMenuOption(menuActiveIndex);
    else if (e.key === 'Tab') {
      closeMenu(false);
      return;
    } else return;
    e.preventDefault();
  }

  function focusOnMount(node: HTMLElement) {
    node.focus();
  }

  $effect(() => {
    if (!openMenuId) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (target && (menuTrigger?.contains(target) || document.getElementById(`${openMenuId}-list`)?.contains(target))) {
        return;
      }
      closeMenu(false);
    };
    const onViewportChange = () => closeMenu(false);
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('resize', onViewportChange);
    contentEl?.addEventListener('scroll', onViewportChange);
    const unregister = untrack(() =>
      registerEscapeLayer('settings-menu', () => {
        closeMenu(true);
        return true;
      })
    );
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('resize', onViewportChange);
      contentEl?.removeEventListener('scroll', onViewportChange);
      unregister();
    };
  });

  // Roving radiogroup used for segmented controls.
  function handleSegmentKeydown(e: KeyboardEvent, values: string[], current: string, onChange: (v: string) => void) {
    const idx = Math.max(0, values.indexOf(current));
    let next = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % values.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (idx - 1 + values.length) % values.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = values.length - 1;
    else return;
    e.preventDefault();
    onChange(values[next]);
    const group = (e.currentTarget as HTMLElement).closest('[role="radiogroup"]');
    group?.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
  }

  // --- General ---------------------------------------------------------------

  const THEME_OPTIONS = [
    { value: 'Follow system', label: 'System' },
    { value: 'Light', label: 'Light' },
    { value: 'Dark', label: 'Dark' }
  ];
  const ACCENT_OPTIONS = [
    { value: 'Indigo', label: 'Indigo', swatch: '#5e6ad2' },
    { value: 'Blue', label: 'Blue', swatch: '#2584f4' },
    { value: 'Graphite', label: 'Graphite', swatch: '#8e8e93' },
    { value: 'Amber', label: 'Amber', swatch: '#d99b52' }
  ];
  const currentAccent = $derived(
    ACCENT_OPTIONS.some((o) => o.value === store.settings.accent) ? store.settings.accent : 'Indigo'
  );

  const DETAIL_OPTIONS: { value: TranscriptDetailMode; label: string; description: string }[] = [
    { value: 'normal', label: 'Normal', description: 'Tools and thoughts collapsed.' },
    { value: 'thinking', label: 'Thinking', description: 'Thoughts inline, tools collapsed.' },
    { value: 'verbose', label: 'Verbose', description: 'All tools and thoughts expanded.' }
  ];
  const activeDetail = $derived(
    DETAIL_OPTIONS.find((o) => o.value === store.transcriptDetailMode) ?? DETAIL_OPTIONS[0]
  );

  // --- Quick entry (Electron only) ------------------------------------------

  const quickEntrySupported =
    typeof window !== 'undefined' &&
    typeof window.clankers?.getQuickEntryConfig === 'function' &&
    typeof window.clankers?.setQuickEntryConfig === 'function';
  let quickEntry = $state<QuickEntryStatus | null>(null);
  let quickEntryLoadError = $state<string | null>(null);
  let quickEntryBusy = $state(false);
  let recordingShortcut = $state(false);
  let recordHint = $state<string | null>(null);
  let recorderEl = $state<HTMLButtonElement | null>(null);

  async function loadQuickEntry() {
    if (!quickEntrySupported) return;
    try {
      quickEntry = (await window.clankers!.getQuickEntryConfig!()) ?? null;
      quickEntryLoadError = null;
    } catch (err: any) {
      quickEntryLoadError = err?.message || 'Could not read quick-entry settings.';
    }
  }

  $effect(() => {
    if (store.settingsOpen) untrack(() => void loadQuickEntry());
  });

  async function updateQuickEntry(patch: { enabled?: boolean; shortcut?: string }) {
    if (!quickEntrySupported || quickEntryBusy) return;
    quickEntryBusy = true;
    try {
      quickEntry = await window.clankers!.setQuickEntryConfig!(patch);
      quickEntryLoadError = null;
    } catch (err: any) {
      quickEntryLoadError = err?.message || 'Could not save quick-entry settings.';
    } finally {
      quickEntryBusy = false;
    }
  }

  async function openQuickEntryNow() {
    try {
      await window.clankers?.toggleQuickEntry?.();
    } catch (err: any) {
      store.showToast(err?.message || 'Could not open the quick-entry window', { variant: 'error' });
    }
  }

  function formatAccelerator(accel: string): string {
    const parts = accel.split('+').map((p) => p.trim()).filter(Boolean);
    const map: Record<string, string> = IS_MAC
      ? {
          commandorcontrol: '⌘',
          cmdorctrl: '⌘',
          command: '⌘',
          cmd: '⌘',
          control: '⌃',
          ctrl: '⌃',
          alt: '⌥',
          option: '⌥',
          shift: '⇧',
          space: 'Space'
        }
      : {
          commandorcontrol: 'Ctrl',
          cmdorctrl: 'Ctrl',
          control: 'Ctrl',
          ctrl: 'Ctrl',
          alt: 'Alt',
          shift: 'Shift',
          super: 'Win',
          space: 'Space'
        };
    const out = parts.map((p) => map[p.toLowerCase()] ?? p);
    return IS_MAC ? out.join('') : out.join('+');
  }

  function acceleratorKey(e: KeyboardEvent): string | null {
    const code = e.code;
    if (/^Key[A-Z]$/.test(code)) return code.slice(3);
    if (/^Digit\d$/.test(code)) return code.slice(5);
    if (/^F\d{1,2}$/.test(code)) return code;
    const named: Record<string, string> = {
      Space: 'Space',
      ArrowUp: 'Up',
      ArrowDown: 'Down',
      ArrowLeft: 'Left',
      ArrowRight: 'Right',
      Enter: 'Return',
      Backspace: 'Backspace',
      Delete: 'Delete',
      Comma: ',',
      Period: '.',
      Slash: '/',
      Semicolon: ';',
      Quote: "'",
      BracketLeft: '[',
      BracketRight: ']',
      Backslash: '\\',
      Minus: '-',
      Equal: '=',
      Backquote: '`'
    };
    return named[code] ?? null;
  }

  async function startRecording() {
    recordHint = null;
    recordingShortcut = true;
    await tick();
    recorderEl?.focus();
  }

  async function stopRecording() {
    recordingShortcut = false;
    recordHint = null;
    await tick();
    document.getElementById('quick-entry-change')?.focus();
  }

  $effect(() => {
    if (!recordingShortcut) return;
    return untrack(() =>
      registerEscapeLayer('settings-shortcut-recorder', () => {
        void stopRecording();
        return true;
      })
    );
  });

  function handleRecorderKeydown(e: KeyboardEvent) {
    if (e.key === 'Tab' || e.key === 'Escape') return;
    e.preventDefault();
    // App's window keydown ignores defaultPrevented, so a recorded combo would also fire its command.
    e.stopPropagation();
    if (['Meta', 'Control', 'Shift', 'Alt', 'OS'].includes(e.key)) return;
    const key = acceleratorKey(e);
    const mods: string[] = [];
    if (IS_MAC ? e.metaKey : e.ctrlKey) mods.push('CommandOrControl');
    if (IS_MAC && e.ctrlKey) mods.push('Control');
    if (e.altKey) mods.push('Alt');
    if (e.shiftKey) mods.push('Shift');
    if (!key) {
      recordHint = 'That key can’t be used. Try a letter, number, or Space.';
      return;
    }
    if (!mods.some((m) => m !== 'Shift')) {
      recordHint = `Include ${IS_MAC ? '⌘, ⌃, or ⌥' : 'Ctrl or Alt'} so the shortcut doesn’t clash with typing.`;
      return;
    }
    recordingShortcut = false;
    recordHint = null;
    void updateQuickEntry({ shortcut: [...mods, key].join('+') }).then(async () => {
      await tick();
      document.getElementById('quick-entry-change')?.focus();
    });
  }

  // --- Approvals -------------------------------------------------------------

  interface ApprovalGroup {
    projectId: string;
    projectName: string;
    rules: SavedApprovalRule[];
  }

  function groupByProject(rules: SavedApprovalRule[]): ApprovalGroup[] {
    const groups = new Map<string, ApprovalGroup>();
    for (const rule of rules) {
      const liveName = store.projects.find((p) => p.id === rule.projectId)?.name;
      const group = groups.get(rule.projectId) ?? {
        projectId: rule.projectId,
        projectName: liveName || rule.projectName || rule.projectId || 'No project',
        rules: []
      };
      group.rules.push(rule);
      groups.set(rule.projectId, group);
    }
    for (const g of groups.values()) g.rules.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
    return [...groups.values()].sort((a, b) => a.projectName.localeCompare(b.projectName));
  }

  const savedGroups = $derived(groupByProject(store.savedApprovals));
  const sessionRules = $derived(
    [...store.sessionApprovals].sort((a, b) => b.createdAt.localeCompare(a.createdAt))
  );

  function toolKind(rule: SavedApprovalRule): string {
    const idx = rule.toolKey.indexOf(':');
    return idx > 0 ? rule.toolKey.slice(0, idx) : rule.toolKey;
  }

  function formatDate(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
  }

  // The revoked row's button unmounts; keep focus inside the modal on its neighbour.
  async function focusAfterRemoval(listSelector: string, index: number) {
    await tick();
    const buttons = contentEl?.querySelectorAll<HTMLElement>(`${listSelector} [data-revoke]`);
    const next = buttons?.[Math.min(index, (buttons?.length ?? 1) - 1)];
    (next ?? document.getElementById('settings-section-heading-approvals') ?? searchInputEl)?.focus();
  }

  function revokeIndex(listSelector: string, trigger: EventTarget | null): number {
    const buttons = contentEl?.querySelectorAll(`${listSelector} [data-revoke]`);
    return Math.max(0, Array.from(buttons ?? []).indexOf(trigger as Element));
  }

  function revokeRule(rule: SavedApprovalRule, listSelector: string, trigger: EventTarget | null) {
    const index = revokeIndex(listSelector, trigger);
    store.revokeSavedApproval(rule.id);
    store.showToast(`Revoked “${rule.label}” — you’ll be asked again`);
    void focusAfterRemoval(listSelector, index);
  }

  function revokeProject(group: ApprovalGroup, trigger: EventTarget | null) {
    const index = revokeIndex('.approvals-saved', trigger);
    store.clearSavedApprovalsForProject(group.projectId);
    store.showToast(
      `Revoked ${group.rules.length} saved ${group.rules.length === 1 ? 'approval' : 'approvals'} for ${group.projectName}`
    );
    void focusAfterRemoval('.approvals-saved', index);
  }

  // --- Providers -------------------------------------------------------------

  type StatusTone = 'ok' | 'neutral' | 'warn' | 'error';
  interface ProviderStatus {
    tone: StatusTone;
    label: string;
  }

  function providerStatus(check: IntegrationCheck | undefined, bin: string, loginCmd: string): ProviderStatus {
    if (!check) return { tone: 'neutral', label: 'Checking…' };
    if (check.available) return { tone: 'ok', label: check.version ? `Connected · ${check.version}` : 'Connected' };
    if (!check.binary_path) return { tone: 'neutral', label: `Not found · Install ${bin}` };
    if (/sign(ed)? in|log ?in|authenticat/i.test(check.detail)) {
      return { tone: 'neutral', label: `Not signed in · Run ${loginCmd}` };
    }
    return { tone: 'error', label: 'Error · See details' };
  }

  const agyStatus = $derived(providerStatus(store.integrations?.antigravity, 'agy', 'agy acp --login'));
  const claudeStatus = $derived(providerStatus(store.integrations?.claude_code, 'claude', 'claude auth login'));

  function toMenuOptions(modes: PermissionModeOption[]): MenuOption[] {
    return modes.map((m) => ({ id: m.id, name: m.name, description: m.description }));
  }

  const agyModes = $derived(toMenuOptions(getPermissionModesForAgent('agy', store.providerModels, store.agents)));
  const claudeModes = $derived(
    toMenuOptions(getPermissionModesForAgent('claude', store.providerModels, store.agents))
  );

  // --- Existing form state ---------------------------------------------------

  let testingId = $state<'antigravity' | 'claude_code' | null>(null);
  let refreshingModels = $state(false);
  let refreshingUsage = $state(false);
  let refreshingExternal = $state(false);

  let linearKeyDraft = $state(store.settings.linear_api_key ?? '');
  let slackTokenDraft = $state(store.settings.slack_bot_token ?? '');
  let showLinearKey = $state(false);
  let showSlackToken = $state(false);
  let savingExternalKeys = $state(false);

  $effect(() => {
    linearKeyDraft = store.settings.linear_api_key ?? '';
    slackTokenDraft = store.settings.slack_bot_token ?? '';
  });

  let brainMode = $state<TeamBrainMode>(teamStore.brainConfig.mode);
  let brainUrl = $state(teamStore.brainConfig.remoteUrl);
  let brainToken = $state(teamStore.brainConfig.authToken);
  let showBrainToken = $state(false);
  let testingBrain = $state(false);
  let savingBrain = $state(false);
  let brainTestResult = $state<TeamConnectionTestResult | null>(null);
  let brainError = $state<string | null>(null);

  $effect(() => {
    const config = teamStore.brainConfig;
    brainMode = config.mode;
    brainUrl = config.remoteUrl;
    brainToken = config.authToken;
  });

  const brainDirty = $derived(
    brainMode !== teamStore.brainConfig.mode ||
      (brainMode === 'remote' &&
        (brainUrl.trim() !== teamStore.brainConfig.remoteUrl ||
          brainToken.trim() !== teamStore.brainConfig.authToken))
  );

  const BRAIN_STATUS_LABELS = {
    connected: 'Connected',
    connecting: 'Connecting…',
    disconnected: 'Disconnected',
    error: 'Connection error'
  } as const;

  const BRAIN_STATUS_TONES: Record<keyof typeof BRAIN_STATUS_LABELS, StatusTone> = {
    connected: 'ok',
    connecting: 'warn',
    disconnected: 'neutral',
    error: 'error'
  };

  function normalizeBrainUrl(raw: string): { url: string } | { error: string } {
    const trimmed = raw.trim();
    if (!trimmed) return { error: 'Enter the VM backend URL.' };
    let parsed: URL;
    try {
      parsed = new URL(trimmed);
    } catch {
      return { error: 'Enter a full URL, e.g. http://my-vm.tailnet:47821.' };
    }
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return { error: 'URL must use http:// or https://.' };
    }
    if (parsed.username || parsed.password) {
      return { error: 'Remove credentials from the URL; use the Auth Token field instead.' };
    }
    if (parsed.search || parsed.hash) {
      return { error: 'URL must not include a query string or #fragment.' };
    }
    return { url: `${parsed.origin}${parsed.pathname.replace(/\/+$/, '')}` };
  }

  function buildBrainConfig(): TeamBrainConfig | null {
    let remoteUrl = brainUrl.trim();
    if (brainMode === 'remote') {
      const result = normalizeBrainUrl(brainUrl);
      if ('error' in result) {
        brainError = result.error;
        return null;
      }
      remoteUrl = result.url;
    }
    brainError = null;
    return { mode: brainMode, remoteUrl, authToken: brainToken.trim() };
  }

  function resetBrainFeedback() {
    brainTestResult = null;
    brainError = null;
  }

  async function testBrainConnection() {
    const config = buildBrainConfig();
    if (!config) return;
    testingBrain = true;
    brainTestResult = null;
    try {
      brainTestResult = await teamStore.testConnection(config);
    } catch (err: any) {
      brainTestResult = { ok: false, latencyMs: 0, message: err?.message || 'Connection test failed' };
    } finally {
      testingBrain = false;
    }
  }

  async function saveBrainConfig(e: SubmitEvent) {
    e.preventDefault();
    const config = buildBrainConfig();
    if (!config) return;
    savingBrain = true;
    try {
      await teamStore.setBrainConfig(config);
      brainUrl = config.remoteUrl;
      brainToken = config.authToken;
      // setBrainConfig reports connection failures via connectionStatus rather than throwing.
      if (teamStore.connectionStatus === 'error') {
        brainError = teamStore.connectionError || 'Saved, but the team backend could not be reached.';
        store.showToast('Saved, but could not connect to the team backend', { variant: 'error' });
      } else if (teamStore.connectionStatus === 'connected') {
        store.showToast(
          config.mode === 'remote' ? 'Saved — Team connected to Cloud VM' : `Saved — Team running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      } else {
        store.showToast(
          config.mode === 'remote' ? 'Saved — connecting to Cloud VM…' : `Saved — Team running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      }
    } catch (err: any) {
      brainError = err?.message || 'Failed to save Cloud Brain settings';
    } finally {
      savingBrain = false;
    }
  }

  let agentId = $state('');
  let agentName = $state('');
  let agentDescription = $state('');
  const agentTransport = 'acp';
  let agentCommand = $state('');
  let agentArgs = $state('');
  let agentDefaultModel = $state('');
  let savingAgent = $state(false);
  let agentError = $state<string | null>(null);

  let confirmingDeleteId = $state<string | null>(null);
  let deletingAgentId = $state<string | null>(null);
  let cancelDeleteEl = $state<HTMLButtonElement | null>(null);
  let agentsRefreshEl = $state<HTMLButtonElement | null>(null);
  let destroyed = false;

  type AutoSaveKey = 'antigravity_cli_path' | 'antigravity_model' | 'claude_cli_path' | 'claude_model';
  const AUTO_SAVE_MS = 400;
  const SAVED_HINT_MS = 2000;

  // Local drafts so an in-flight save can't overwrite what the user is still typing.
  let fieldDrafts = $state<Record<AutoSaveKey, string>>({
    antigravity_cli_path: store.settings.antigravity_cli_path ?? '',
    antigravity_model: store.settings.antigravity_model ?? '',
    claude_cli_path: store.settings.claude_cli_path ?? '',
    claude_model: store.settings.claude_model ?? ''
  });
  type SavedFeedbackKey = AutoSaveKey | 'antigravity_permission_mode' | 'claude_permission_mode';
  let savedField = $state<SavedFeedbackKey | null>(null);
  const saveTimers = new Map<AutoSaveKey, ReturnType<typeof setTimeout>>();
  let savedHintTimer: ReturnType<typeof setTimeout> | null = null;

  const agentFormDirty = $derived(
    Boolean(
      agentId.trim() ||
        agentName.trim() ||
        agentDescription.trim() ||
        agentCommand.trim() ||
        agentArgs.trim() ||
        agentDefaultModel.trim()
    )
  );
  const credentialsDirty = $derived(
    linearKeyDraft !== (store.settings.linear_api_key ?? '') ||
      slackTokenDraft !== (store.settings.slack_bot_token ?? '')
  );
  const dirty = $derived(agentFormDirty || credentialsDirty || brainDirty);
  const submitting = $derived(savingAgent || savingExternalKeys || deletingAgentId !== null);

  function updateDraft(key: AutoSaveKey, value: string) {
    fieldDrafts[key] = value;
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.set(key, setTimeout(() => void flushSave(key), AUTO_SAVE_MS));
  }

  async function flushSave(key: AutoSaveKey) {
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.delete(key);
    const value = fieldDrafts[key];
    if (value === store.settings[key]) return;
    await store.patchSettings({ [key]: value });
    if (destroyed) return;
    // patchSettings reports its own failures; only confirm when the server echoed our value.
    if (store.settings[key] !== value) return;
    flashSaved(key);
  }

  function flashSaved(key: SavedFeedbackKey) {
    savedField = key;
    if (savedHintTimer) clearTimeout(savedHintTimer);
    savedHintTimer = setTimeout(() => {
      if (savedField === key) savedField = null;
    }, SAVED_HINT_MS);
  }

  async function savePermissionMode(
    key: 'antigravity_permission_mode' | 'claude_permission_mode',
    value: string
  ) {
    await store.patchSettings({ [key]: value });
    if (destroyed || store.settings[key] !== value) return;
    flashSaved(key);
  }

  function uniqueModels(models: ProviderModelOption[] | undefined): ProviderModelOption[] {
    const seen = new Set<string>();
    return (models ?? []).filter((m) => {
      if (!m.id || seen.has(m.id)) return false;
      seen.add(m.id);
      return true;
    });
  }

  // Datalist suggestions keep custom model ids possible while surfacing discovered ones.
  const antigravityModelOptions = $derived(uniqueModels(store.providerModels?.antigravity?.models));
  const claudeModelOptions = $derived(uniqueModels(store.providerModels?.claude_code?.models));
  const allModelOptions = $derived(uniqueModels([...antigravityModelOptions, ...claudeModelOptions]));

  interface ProviderSpec {
    entryId: string;
    integrationId: 'antigravity' | 'claude_code';
    title: string;
    idPrefix: string;
    status: ProviderStatus;
    check: IntegrationCheck | undefined;
    cliKey: AutoSaveKey;
    modelKey: AutoSaveKey;
    permKey: 'antigravity_permission_mode' | 'claude_permission_mode';
    cliPlaceholder: string;
    modelPlaceholder: string;
    modelOptions: ProviderModelOption[];
    modes: MenuOption[];
  }

  const providerSpecs = $derived<ProviderSpec[]>([
    {
      entryId: 'provider-antigravity',
      integrationId: 'antigravity',
      title: 'Antigravity',
      idPrefix: 'agy',
      status: agyStatus,
      check: store.integrations?.antigravity,
      cliKey: 'antigravity_cli_path',
      modelKey: 'antigravity_model',
      permKey: 'antigravity_permission_mode',
      cliPlaceholder: 'agy',
      modelPlaceholder: 'neon',
      modelOptions: antigravityModelOptions,
      modes: agyModes
    },
    {
      entryId: 'provider-claude',
      integrationId: 'claude_code',
      title: 'Claude Code',
      idPrefix: 'claude',
      status: claudeStatus,
      check: store.integrations?.claude_code,
      cliKey: 'claude_cli_path',
      modelKey: 'claude_model',
      permKey: 'claude_permission_mode',
      cliPlaceholder: 'claude',
      modelPlaceholder: 'sonnet',
      modelOptions: claudeModelOptions,
      modes: claudeModes
    }
  ]);


  onDestroy(() => {
    destroyed = true;
    for (const key of [...saveTimers.keys()]) void flushSave(key);
    if (savedHintTimer) clearTimeout(savedHintTimer);
  });

  const needsProviders = $derived(visibleSections.some((s) => s.id === 'providers'));
  const needsAgents = $derived(visibleSections.some((s) => s.id === 'agents'));
  const needsExternal = $derived(visibleSections.some((s) => s.id === 'integrations'));

  $effect(() => {
    if (!needsProviders) return;
    untrack(() => {
      void store.refreshIntegrations();
      if (!store.antigravityUsage) void store.refreshAntigravityUsage(false);
    });
  });

  $effect(() => {
    if (needsAgents) untrack(() => void store.refreshAgents());
  });

  $effect(() => {
    if (needsExternal) untrack(() => void store.refreshExternalStatus());
  });

  function close() {
    for (const key of [...saveTimers.keys()]) void flushSave(key);
    store.settingsOpen = false;
  }

  async function saveExternalCredentials(e: SubmitEvent) {
    e.preventDefault();
    savingExternalKeys = true;
    try {
      const linearKey = linearKeyDraft.trim();
      const slackToken = slackTokenDraft.trim();
      await store.patchSettings({
        linear_api_key: linearKey,
        slack_bot_token: slackToken
      });
      const saved =
        (store.settings.linear_api_key ?? '') === linearKey &&
        (store.settings.slack_bot_token ?? '') === slackToken;
      if (saved) {
        linearKeyDraft = linearKey;
        slackTokenDraft = slackToken;
        store.showToast('API credentials saved', { variant: 'success' });
      }
    } finally {
      savingExternalKeys = false;
    }
  }

  async function runTest(id: 'antigravity' | 'claude_code') {
    testingId = id;
    try {
      const check = await store.testIntegration(id);
      store.showToast(`${check.name}: ${check.available ? 'Connected' : 'Not ready — see details'}`, {
        variant: check.available ? 'success' : 'info'
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Test failed', { variant: 'error' });
    } finally {
      testingId = null;
    }
  }

  async function refreshModels() {
    refreshingModels = true;
    try {
      await store.refreshProviderModels(true);
      store.showToast('Models refreshed', { variant: 'success' });
    } finally {
      refreshingModels = false;
    }
  }

  async function refreshUsage() {
    refreshingUsage = true;
    try {
      await store.refreshAntigravityUsage(true);
    } finally {
      refreshingUsage = false;
    }
  }

  async function refreshExternal() {
    refreshingExternal = true;
    try {
      await store.refreshExternalStatus();
      store.showToast('Integration status refreshed', { variant: 'success' });
    } finally {
      refreshingExternal = false;
    }
  }

  async function toggleAgentEnabled(agent: AgentStatusView) {
    try {
      await store.upsertAgent({
        id: agent.id,
        name: agent.name,
        description: agent.description,
        transport: agent.transport,
        command: agent.command,
        args: agent.args,
        env: agent.env,
        default_model: agent.default_model,
        enabled: !agent.enabled
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update agent', { variant: 'error' });
    }
  }

  async function armDelete(id: string) {
    confirmingDeleteId = id;
    await tick();
    cancelDeleteEl?.focus();
  }

  async function cancelDelete() {
    const id = confirmingDeleteId;
    confirmingDeleteId = null;
    await tick();
    if (id) document.getElementById(`agent-delete-${id}`)?.focus();
  }

  // Sits above the Modal's Escape layer so Escape backs out of the delete confirmation first.
  $effect(() => {
    if (!confirmingDeleteId) return;
    return untrack(() =>
      registerEscapeLayer('settings-agent-delete-confirm', () => {
        if (deletingAgentId) return false;
        void cancelDelete();
        return true;
      })
    );
  });

  async function removeAgent(agent: AgentStatusView) {
    if (deletingAgentId) return;
    deletingAgentId = agent.id;
    try {
      await store.deleteAgent(agent.id);
      confirmingDeleteId = null;
      store.showToast(`Deleted agent ${agent.name}`, { variant: 'success' });
      // The deleted row held focus; keep it inside the modal so focusTrap still applies.
      await tick();
      (agentsRefreshEl ?? navEl?.querySelector<HTMLElement>('[aria-selected="true"]'))?.focus();
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete agent', { variant: 'error' });
    } finally {
      deletingAgentId = null;
    }
  }

  async function handleAddAgent(e: SubmitEvent) {
    e.preventDefault();
    agentError = null;
    const id = agentId.trim();
    const name = agentName.trim();
    const command = agentCommand.trim();
    if (!id || !name || !command) {
      agentError = 'ID, Name, and Command are required.';
      return;
    }
    const parsedArgs = agentArgs
      .trim()
      .split(/\s+/)
      .filter(Boolean);

    savingAgent = true;
    try {
      await store.upsertAgent({
        id,
        name,
        description: agentDescription.trim(),
        transport: agentTransport,
        command,
        args: parsedArgs,
        env: {},
        default_model: agentDefaultModel.trim(),
        enabled: true
      });
      store.showToast(`Added agent ${name}`, { variant: 'success' });
      agentId = '';
      agentName = '';
      agentDescription = '';
      agentCommand = '';
      agentArgs = '';
      agentDefaultModel = '';
    } catch (err: any) {
      agentError = err?.message || 'Failed to save agent';
    } finally {
      savingAgent = false;
    }
  }
</script>

{#snippet hl(text: string)}
  {#each highlightParts(text) as part, i (i)}
    {#if part.match}<mark class="search-hit">{part.text}</mark>{:else}{part.text}{/if}
  {/each}
{/snippet}

{#snippet rowText(entryId: string, labelId: string, forId?: string)}
  {@const entry = entryById.get(entryId)}
  {#if entry}
    <div class="setting-text">
      {#if forId}
        <label id={labelId} for={forId} class="setting-label">{@render hl(entry.label)}</label>
      {:else}
        <span id={labelId} class="setting-label">{@render hl(entry.label)}</span>
      {/if}
      <p id={`${labelId}-desc`} class="setting-desc">{@render hl(entry.description)}</p>
    </div>
  {/if}
{/snippet}

{#snippet statusPill(tone: StatusTone, label: string)}
  <span class="status-pill tone-{tone}">
    {#if tone === 'ok'}
      <CheckCircle2 size={11} aria-hidden="true" />
    {:else if tone === 'error'}
      <AlertCircle size={11} aria-hidden="true" />
    {:else}
      <span class="status-dot" aria-hidden="true"></span>
    {/if}
    {label}
  </span>
{/snippet}

{#snippet segmented(
  labelId: string,
  options: { value: string; label: string; swatch?: string; title?: string }[],
  value: string,
  onChange: (v: string) => void
)}
  {@const values = options.map((o) => o.value)}
  {@const current = values.includes(value) ? value : values[0]}
  <div class="segmented" role="radiogroup" aria-labelledby={labelId} aria-describedby={`${labelId}-desc`}>
    {#each options as opt (opt.value)}
      {@const checked = opt.value === current}
      <button
        type="button"
        role="radio"
        aria-checked={checked}
        tabindex={checked ? 0 : -1}
        class="segment"
        class:checked
        title={opt.title}
        onclick={() => onChange(opt.value)}
        onkeydown={(e) => handleSegmentKeydown(e, values, current, onChange)}
      >
        {#if opt.swatch}
          <span class="swatch" style:background={opt.swatch} aria-hidden="true"></span>
        {/if}
        {opt.label}
      </button>
    {/each}
  </div>
{/snippet}

{#snippet switchControl(
  id: string,
  labelledBy: string,
  checked: boolean,
  onToggle: () => void,
  disabled: boolean = false
)}
  <button
    {id}
    type="button"
    role="switch"
    class="switch"
    aria-checked={checked}
    aria-labelledby={labelledBy}
    aria-describedby={`${labelledBy}-desc`}
    {disabled}
    onclick={onToggle}
  >
    <span class="switch-thumb" aria-hidden="true"></span>
  </button>
{/snippet}

{#snippet selectMenu(
  id: string,
  labelId: string,
  options: MenuOption[],
  value: string,
  onSelect: (v: string) => void
)}
  {@const current = options.find((o) => o.id.toLowerCase() === (value || '').toLowerCase())}
  {@const isOpen = openMenuId === id}
  <button
    type="button"
    id={`${id}-trigger`}
    class="menu-trigger"
    aria-haspopup="listbox"
    aria-expanded={isOpen}
    aria-controls={isOpen ? `${id}-list` : undefined}
    aria-labelledby={`${labelId} ${id}-trigger`}
    onclick={(e) =>
      isOpen ? closeMenu(false) : openMenu(id, options, current?.id ?? value, onSelect, e.currentTarget)}
    onkeydown={(e) => handleMenuTriggerKeydown(e, id, options, current?.id ?? value, onSelect)}
  >
    <span class="menu-trigger-text">{current?.name ?? (value || 'Default')}</span>
    <ChevronDown size={13} aria-hidden="true" />
  </button>
  {#if isOpen}
    <div
      id={`${id}-list`}
      class="menu-list"
      role="listbox"
      tabindex="-1"
      aria-labelledby={labelId}
      aria-activedescendant={`${id}-opt-${menuActiveIndex}`}
      style:top={menuPos.top !== undefined ? `${menuPos.top}px` : undefined}
      style:bottom={menuPos.bottom !== undefined ? `${menuPos.bottom}px` : undefined}
      style:right={`${menuPos.right}px`}
      style:width={`${menuPos.width}px`}
      use:focusOnMount
      onkeydown={handleListboxKeydown}
    >
      {#each options as opt, i (opt.id)}
        {@const selected = opt.id === current?.id}
        <!-- Focus stays on the listbox (aria-activedescendant), which owns keyboard handling. -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
        <div
          id={`${id}-opt-${i}`}
          role="option"
          aria-selected={selected}
          class="menu-option"
          class:active={i === menuActiveIndex}
          onpointermove={() => (menuActiveIndex = i)}
          onclick={() => chooseMenuOption(i)}
        >
          <span class="menu-check" aria-hidden="true">
            {#if selected}<Check size={13} />{/if}
          </span>
          <span class="menu-option-text">
            <span class="menu-option-name">{opt.name}</span>
            {#if opt.description}
              <span class="menu-option-desc">{opt.description}</span>
            {/if}
          </span>
        </div>
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet generalSection()}
  {#if show('theme')}
    <div class="setting-row">
      {@render rowText('theme', 'setting-theme-label')}
      <div class="setting-control">
        {@render segmented('setting-theme-label', THEME_OPTIONS, store.settings.theme, (v) =>
          void store.patchSettings({ theme: v }))}
      </div>
    </div>
  {/if}

  {#if show('accent')}
    <div class="setting-row">
      {@render rowText('accent', 'setting-accent-label')}
      <div class="setting-control">
        {@render segmented('setting-accent-label', ACCENT_OPTIONS, currentAccent, (v) =>
          void store.patchSettings({ accent: v }))}
      </div>
    </div>
  {/if}

  {#if show('send-shortcut')}
    <div class="setting-row">
      {@render rowText('send-shortcut', 'setting-cmd-enter-label')}
      <div class="setting-control">
        {@render switchControl(
          'setting-cmd-enter',
          'setting-cmd-enter-label',
          store.settings.send_with_cmd_enter,
          () => void store.patchSettings({ send_with_cmd_enter: !store.settings.send_with_cmd_enter })
        )}
      </div>
    </div>
  {/if}

  {#if show('transcript-detail')}
    <div class="setting-row">
      {@render rowText('transcript-detail', 'setting-detail-label')}
      <div class="setting-control setting-control-stack">
        {@render segmented(
          'setting-detail-label',
          DETAIL_OPTIONS.map((o) => ({ value: o.value, label: o.label, title: o.description })),
          store.transcriptDetailMode,
          (v) => store.setTranscriptDetailMode(v as TranscriptDetailMode)
        )}
        <span class="control-caption" aria-live="polite">{activeDetail.description}</span>
      </div>
    </div>
  {/if}

  {#if show('quick-entry')}
    <div class="setting-row setting-row-wrap">
      {@render rowText('quick-entry', 'setting-quick-entry-label')}
      <div class="setting-control">
        {#if quickEntrySupported && quickEntry}
          {@render switchControl(
            'setting-quick-entry',
            'setting-quick-entry-label',
            quickEntry.enabled,
            () => void updateQuickEntry({ enabled: !quickEntry?.enabled }),
            quickEntryBusy
          )}
        {/if}
      </div>
      <div class="setting-extra">
        {#if !quickEntrySupported}
          <p class="muted-note">Available in the Roger desktop app.</p>
        {:else if quickEntry}
          <div class="qe-controls">
            <span class="qe-key-label" id="quick-entry-shortcut-label">Shortcut</span>
            {#if recordingShortcut}
              <button
                bind:this={recorderEl}
                type="button"
                class="shortcut-recorder"
                aria-labelledby="quick-entry-shortcut-label"
                aria-describedby="quick-entry-note"
                onkeydown={handleRecorderKeydown}
                onblur={() => {
                  recordingShortcut = false;
                  recordHint = null;
                }}
              >
                Press new shortcut… <span class="qe-esc">Esc to cancel</span>
              </button>
            {:else}
              <kbd class="shortcut-kbd" aria-labelledby="quick-entry-shortcut-label">
                {formatAccelerator(quickEntry.shortcut)}
              </kbd>
              <button
                id="quick-entry-change"
                type="button"
                class="btn btn-ghost btn-compact"
                disabled={quickEntryBusy}
                aria-label="Change quick-entry shortcut"
                onclick={() => void startRecording()}
              >
                Change
              </button>
            {/if}
            <button
              type="button"
              class="btn btn-secondary btn-compact qe-open"
              disabled={typeof window.clankers?.toggleQuickEntry !== 'function'}
              onclick={() => void openQuickEntryNow()}
            >
              Open now
            </button>
          </div>
          <p id="quick-entry-note" class="muted-note" class:warn-note={Boolean(recordHint || quickEntry.error)} role="status" aria-live="polite">
            {#if recordHint}
              {recordHint}
            {:else if quickEntry.error}
              {quickEntry.error} Try a different shortcut.
            {:else if quickEntry.enabled && quickEntry.registered}
              Press {formatAccelerator(quickEntry.shortcut)} from any app to open it.
            {:else if !quickEntry.enabled}
              The global shortcut is off. Open now still works.
            {/if}
          </p>
        {:else if quickEntryLoadError}
          <p class="muted-note warn-note" role="status">{quickEntryLoadError}</p>
        {:else}
          <p class="muted-note">Loading…</p>
        {/if}
      </div>
    </div>
  {/if}
{/snippet}

{#snippet ruleRow(rule: SavedApprovalRule, listSelector: string, scopeLabel: string)}
  <li class="rule-row">
    <div class="rule-text">
      <span class="rule-label selectable">{rule.label}</span>
      <span class="rule-meta">
        <span class="mono-pill">{toolKind(rule)}</span>
        <code class="rule-key selectable" title={rule.toolKey}>{rule.toolKey}</code>
        <span aria-hidden="true">·</span>
        <span>{scopeLabel} <time datetime={rule.createdAt}>{formatDate(rule.createdAt)}</time></span>
      </span>
    </div>
    <button
      type="button"
      class="btn btn-secondary btn-compact quiet-danger"
      data-revoke
      aria-label={`Revoke “${rule.label}”`}
      onclick={(e) => revokeRule(rule, listSelector, e.currentTarget)}
    >
      Revoke
    </button>
  </li>
{/snippet}

{#snippet approvalsSection()}
  {#if show('saved-approvals')}
    <div class="setting-block">
      {@render rowText('saved-approvals', 'saved-approvals-label')}
      {#if savedGroups.length === 0}
        <div class="empty-state">
          <ShieldCheck size={16} aria-hidden="true" />
          <p>
            No saved approvals yet. Choose <strong>Always allow</strong> on a permission prompt and
            Roger will stop asking for that exact action in that project.
          </p>
        </div>
      {:else}
        <div class="approvals-saved">
          {#each savedGroups as group (group.projectId)}
            {@const headingId = `approval-group-${group.projectId}`}
            <section class="approval-group" aria-labelledby={headingId}>
              <div class="approval-group-hdr">
                <h4 id={headingId} class="approval-group-title">{group.projectName}</h4>
                <span class="approval-count">
                  {group.rules.length}
                  {group.rules.length === 1 ? 'rule' : 'rules'}
                </span>
                <button
                  type="button"
                  class="btn btn-ghost btn-compact quiet-danger"
                  data-revoke
                  aria-label={`Revoke all saved approvals for ${group.projectName}`}
                  onclick={(e) => revokeProject(group, e.currentTarget)}
                >
                  Revoke all
                </button>
              </div>
              <ul class="rule-list">
                {#each group.rules as rule (rule.id)}
                  {@render ruleRow(rule, '.approvals-saved', 'Saved')}
                {/each}
              </ul>
            </section>
          {/each}
        </div>
      {/if}
    </div>
  {/if}

  {#if show('session-approvals')}
    <div class="setting-block">
      {@render rowText('session-approvals', 'session-approvals-label')}
      {#if sessionRules.length === 0}
        <p class="muted-note">
          Nothing allowed for this session. Rules you add with <strong>Allow for this session</strong>
          appear here until Roger restarts.
        </p>
      {:else}
        <ul class="rule-list approvals-session">
          {#each sessionRules as rule (rule.id)}
            {@render ruleRow(rule, '.approvals-session', `${rule.projectName || 'No project'} · since`)}
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet agentsSection()}
  {#if show('agents-list')}
    <div class="setting-block">
      {@render rowText('agents-list', 'agents-list-label')}
      <ul class="agent-list" role="list" aria-labelledby="agents-list-label">
        {#each store.agents as agent (agent.id)}
          <li class="provider-card">
            <div class="provider-hdr">
              <div class="provider-title">
                <Bot size={15} aria-hidden="true" />
                <strong>{agent.name}</strong>
                <span class="mono-pill">{agent.id}</span>
                {#if agent.available}
                  {@render statusPill('ok', 'Available')}
                {:else}
                  {@render statusPill('neutral', 'Not found · Check command')}
                {/if}
              </div>
              <div class="agent-row-controls">
                <span id={`agent-enable-label-${agent.id}`} class="sr-only">Enable {agent.name}</span>
                <span id={`agent-enable-label-${agent.id}-desc`} class="sr-only">
                  Disabled agents can’t be picked for new chats.
                </span>
                {@render switchControl(
                  `agent-enable-${agent.id}`,
                  `agent-enable-label-${agent.id}`,
                  agent.enabled,
                  () => void toggleAgentEnabled(agent)
                )}
                {#if !agent.builtin && confirmingDeleteId !== agent.id}
                  <button
                    type="button"
                    id={`agent-delete-${agent.id}`}
                    class="btn btn-ghost icon-danger"
                    onclick={() => void armDelete(agent.id)}
                    aria-label={`Delete agent ${agent.name}`}
                    title="Delete custom agent"
                  >
                    <Trash2 size={13} aria-hidden="true" />
                  </button>
                {/if}
              </div>
            </div>
            {#if confirmingDeleteId === agent.id}
              <div class="confirm-row" role="group" aria-labelledby={`agent-delete-consequence-${agent.id}`}>
                <p id={`agent-delete-consequence-${agent.id}`} class="confirm-text" role="alert">
                  Removes “{agent.name}” from agents.json. New chats can no longer use it.
                </p>
                <div class="confirm-actions">
                  <button
                    type="button"
                    class="btn btn-secondary"
                    bind:this={cancelDeleteEl}
                    disabled={deletingAgentId === agent.id}
                    onclick={() => void cancelDelete()}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    class="btn btn-danger"
                    aria-disabled={deletingAgentId === agent.id}
                    onclick={() => void removeAgent(agent)}
                  >
                    <Trash2 size={13} aria-hidden="true" />
                    <span>{deletingAgentId === agent.id ? 'Deleting…' : 'Delete agent'}</span>
                  </button>
                </div>
              </div>
            {/if}
            {#if agent.description}
              <p class="provider-detail">{agent.description}</p>
            {/if}
            <div class="agent-cmd-line">
              <span class="mono-pill">{agent.transport}</span>
              <code class="selectable">
                {agent.resolved_command || agent.command}
                {agent.args.length > 0 ? ` ${agent.args.join(' ')}` : ''}
              </code>
            </div>
          </li>
        {/each}
      </ul>
    </div>
  {/if}

  {#if show('agents-add')}
    <form class="provider-card" aria-labelledby="agents-add-label" onsubmit={(e) => void handleAddAgent(e)}>
      <div class="provider-title">
        <Plus size={14} aria-hidden="true" />
        {@render rowText('agents-add', 'agents-add-label')}
      </div>

      {#if agentError}
        <p class="form-err" role="alert">{agentError}</p>
      {/if}

      <div class="field-grid">
        <label for="new-agent-id">Agent ID</label>
        <input id="new-agent-id" type="text" placeholder="e.g. codex-acp" bind:value={agentId} required />

        <label for="new-agent-name">Display name</label>
        <input id="new-agent-name" type="text" placeholder="e.g. Codex ACP" bind:value={agentName} required />

        <span id="new-agent-transport-label">Transport</span>
        <span class="static-value" aria-labelledby="new-agent-transport-label">ACP (JSON-RPC stdio)</span>

        <label for="new-agent-command">Command</label>
        <input
          id="new-agent-command"
          type="text"
          placeholder="e.g. npx or /usr/local/bin/my-agent"
          bind:value={agentCommand}
          required
        />

        <label for="new-agent-args">Arguments</label>
        <input
          id="new-agent-args"
          type="text"
          placeholder="Space-separated args (e.g. acp --stdio)"
          bind:value={agentArgs}
        />

        <label for="new-agent-model">Default model</label>
        <input
          id="new-agent-model"
          type="text"
          placeholder="Optional default model"
          list="settings-all-models"
          autocomplete="off"
          bind:value={agentDefaultModel}
        />
        <datalist id="settings-all-models">
          {#each allModelOptions as m (m.id)}
            <option value={m.id}>{m.name}</option>
          {/each}
        </datalist>

        <label for="new-agent-desc">Description</label>
        <input id="new-agent-desc" type="text" placeholder="Short description" bind:value={agentDescription} />
      </div>

      <div class="form-actions">
        <button type="submit" class="btn btn-primary" disabled={savingAgent}>
          <Plus size={13} aria-hidden="true" />
          <span>{savingAgent ? 'Saving…' : 'Add Agent'}</span>
        </button>
      </div>
    </form>
  {/if}
{/snippet}

{#snippet savedHint(key: SavedFeedbackKey)}
  <span class="saved-hint" aria-live="polite">{savedField === key ? 'Saved ✓' : ''}</span>
{/snippet}

{#snippet providersSection()}
  {#each providerSpecs as spec (spec.entryId)}
    {#if show(spec.entryId)}
      {@const entry = entryById.get(spec.entryId)}
      {@const currentMode = spec.modes.find(
        (m) => m.id.toLowerCase() === (store.settings[spec.permKey] || 'default').toLowerCase()
      )}
      <section class="provider-card" aria-labelledby={`${spec.idPrefix}-card-title`}>
        <div class="provider-hdr">
          <div class="provider-title">
            {#if spec.integrationId === 'antigravity'}
              <Sparkles size={15} aria-hidden="true" />
            {:else}
              <Cpu size={15} aria-hidden="true" />
            {/if}
            <strong id={`${spec.idPrefix}-card-title`}>{@render hl(entry?.label ?? spec.title)}</strong>
            {@render statusPill(spec.status.tone, spec.status.label)}
          </div>
          <button
            type="button"
            class="btn btn-secondary btn-compact"
            disabled={testingId === spec.integrationId}
            aria-label={`Check ${spec.title} connection`}
            onclick={() => void runTest(spec.integrationId)}
          >
            {testingId === spec.integrationId ? 'Checking…' : 'Check again'}
          </button>
        </div>
        {#if spec.check?.detail}
          <p class="provider-detail">{spec.check.detail}</p>
        {/if}

        <div class="setting-rows">
          <div class="setting-row">
            <div class="setting-text">
              <label for={`${spec.idPrefix}-cli`} class="setting-label">CLI path</label>
              <p id={`${spec.idPrefix}-cli-desc`} class="setting-desc">
                Leave empty to use <code>{spec.cliPlaceholder}</code> from your PATH.
              </p>
            </div>
            <div class="setting-control">
              {@render savedHint(spec.cliKey)}
              <input
                id={`${spec.idPrefix}-cli`}
                class="text-input"
                type="text"
                placeholder={spec.cliPlaceholder}
                aria-describedby={`${spec.idPrefix}-cli-desc`}
                value={fieldDrafts[spec.cliKey]}
                oninput={(e) => updateDraft(spec.cliKey, e.currentTarget.value)}
                onblur={() => void flushSave(spec.cliKey)}
              />
            </div>
          </div>

          <div class="setting-row">
            <div class="setting-text">
              <label for={`${spec.idPrefix}-model`} class="setting-label">Default model</label>
              <p id={`${spec.idPrefix}-model-desc`} class="setting-desc">
                Used for new chats. Pick a discovered model or type any id.
              </p>
            </div>
            <div class="setting-control">
              {@render savedHint(spec.modelKey)}
              <input
                id={`${spec.idPrefix}-model`}
                class="text-input"
                type="text"
                placeholder={spec.modelPlaceholder}
                list={`settings-${spec.idPrefix}-models`}
                autocomplete="off"
                aria-describedby={`${spec.idPrefix}-model-desc`}
                value={fieldDrafts[spec.modelKey]}
                oninput={(e) => updateDraft(spec.modelKey, e.currentTarget.value)}
                onblur={() => void flushSave(spec.modelKey)}
              />
              <datalist id={`settings-${spec.idPrefix}-models`}>
                {#each spec.modelOptions as m (m.id)}
                  <option value={m.id}>{m.name}</option>
                {/each}
              </datalist>
            </div>
          </div>

          <div class="setting-row">
            <div class="setting-text">
              <span id={`${spec.idPrefix}-perm-label`} class="setting-label">Permission mode</span>
              <p id={`${spec.idPrefix}-perm-label-desc`} class="setting-desc">
                {currentMode?.description || 'How often the agent asks before acting.'}
              </p>
            </div>
            <div class="setting-control">
              {@render savedHint(spec.permKey)}
              {@render selectMenu(
                `${spec.idPrefix}-perm`,
                `${spec.idPrefix}-perm-label`,
                spec.modes,
                store.settings[spec.permKey],
                (v) => void savePermissionMode(spec.permKey, v)
              )}
            </div>
          </div>
        </div>

        {#if spec.integrationId === 'antigravity' && store.antigravityUsage?.available && store.antigravityUsage.groups.length > 0}
          <div class="quota-box">
            <div class="quota-hdr">
              <span>Antigravity quota</span>
              <button type="button" class="link-btn" disabled={refreshingUsage} onclick={() => void refreshUsage()}>
                {refreshingUsage ? 'Updating…' : 'Refresh'}
              </button>
            </div>
            {#each store.antigravityUsage.groups as grp}
              {#each grp.buckets as b}
                <div class="quota-row">
                  <span>{b.name}</span>
                  <span>{Math.round(b.remaining_pct)}% left</span>
                </div>
              {/each}
            {/each}
          </div>
        {/if}
      </section>
    {/if}
  {/each}
{/snippet}

{#snippet secretInput(
  id: string,
  placeholder: string,
  shown: boolean,
  toggle: () => void,
  name: string,
  value: string,
  onInput: (v: string) => void
)}
  <div class="secret-input-row">
    <input
      {id}
      class="text-input"
      type={shown ? 'text' : 'password'}
      {placeholder}
      autocomplete="off"
      spellcheck="false"
      aria-describedby={`${id}-label-desc`}
      {value}
      oninput={(e) => onInput(e.currentTarget.value)}
    />
    <button
      type="button"
      class="icon-toggle"
      onclick={toggle}
      aria-label={shown ? `Hide ${name}` : `Show ${name}`}
      aria-pressed={shown}
    >
      {#if shown}
        <EyeOff size={13} aria-hidden="true" />
      {:else}
        <Eye size={13} aria-hidden="true" />
      {/if}
    </button>
  </div>
{/snippet}

{#snippet integrationsSection()}
  {#if show('linear-key') || show('slack-token')}
    <form class="provider-card" aria-labelledby="credentials-title" onsubmit={(e) => void saveExternalCredentials(e)}>
      <div class="provider-title">
        <KeyRound size={14} aria-hidden="true" />
        <strong id="credentials-title">API credentials</strong>
      </div>
      <p class="provider-detail">
        Stored locally in Roger settings and never exposed to agent subprocesses. Environment variables
        <code>LINEAR_API_KEY</code> and <code>SLACK_BOT_TOKEN</code> also work as fallbacks.
      </p>

      <div class="setting-rows">
        {#if show('linear-key')}
          <div class="setting-row">
            {@render rowText('linear-key', 'setting-linear-api-key-label', 'setting-linear-api-key')}
            <div class="setting-control">
              {@render secretInput(
                'setting-linear-api-key',
                'lin_api_…',
                showLinearKey,
                () => (showLinearKey = !showLinearKey),
                'Linear API key',
                linearKeyDraft,
                (v) => (linearKeyDraft = v)
              )}
            </div>
          </div>
        {/if}
        {#if show('slack-token')}
          <div class="setting-row">
            {@render rowText('slack-token', 'setting-slack-bot-token-label', 'setting-slack-bot-token')}
            <div class="setting-control">
              {@render secretInput(
                'setting-slack-bot-token',
                'xoxb-…',
                showSlackToken,
                () => (showSlackToken = !showSlackToken),
                'Slack bot token',
                slackTokenDraft,
                (v) => (slackTokenDraft = v)
              )}
            </div>
          </div>
        {/if}
      </div>

      <div class="form-actions">
        <button type="submit" class="btn btn-primary" disabled={savingExternalKeys || !credentialsDirty}>
          <span>{savingExternalKeys ? 'Saving…' : 'Save credentials'}</span>
        </button>
      </div>
    </form>
  {/if}

  {#if show('integration-status')}
    <div class="setting-block">
      {@render rowText('integration-status', 'integration-status-label')}
      <div class="setting-rows">
        <div class="setting-row">
          <div class="setting-text">
            <span class="setting-label"><Plug size={12} aria-hidden="true" /> Linear</span>
            <p class="setting-desc">Issue search, detail lookup, comments, and updates.</p>
          </div>
          <div class="setting-control">
            {#if store.externalStatus?.linear.configured}
              {@render statusPill('ok', 'Configured')}
            {:else}
              {@render statusPill('neutral', 'Not configured')}
              <button
                type="button"
                class="btn btn-secondary btn-compact"
                onclick={() => void focusSetting('integrations', 'setting-linear-api-key')}
              >
                Connect
              </button>
            {/if}
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <span class="setting-label"><Plug size={12} aria-hidden="true" /> Slack</span>
            <p class="setting-desc">Channel listing, history and threads, and posting.</p>
          </div>
          <div class="setting-control">
            {#if store.externalStatus?.slack.configured}
              {@render statusPill('ok', 'Configured')}
            {:else}
              {@render statusPill('neutral', 'Not configured')}
              <button
                type="button"
                class="btn btn-secondary btn-compact"
                onclick={() => void focusSetting('integrations', 'setting-slack-bot-token')}
              >
                Connect
              </button>
            {/if}
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-text">
            <span class="setting-label"><Plug size={12} aria-hidden="true" /> Browser (Playwright)</span>
            <p class="setting-desc">Headless page capture and screenshot gallery.</p>
          </div>
          <div class="setting-control">
            {#if store.externalStatus?.browser.playwright_available}
              {@render statusPill('ok', 'Playwright ready')}
            {:else}
              {@render statusPill('neutral', 'Fallback mode · Install Playwright')}
            {/if}
          </div>
        </div>
      </div>
    </div>
  {/if}
{/snippet}

{#snippet brainSection()}
  {#if show('cloud-brain')}
    {#if teamStore.connectionStatus === 'error' && teamStore.connectionError}
      <p class="form-err" role="alert">{teamStore.connectionError}</p>
    {/if}

    <form class="provider-card" aria-labelledby="brain-card-title" onsubmit={(e) => void saveBrainConfig(e)}>
      <div class="provider-title">
        <Cloud size={14} aria-hidden="true" />
        {@render rowText('cloud-brain', 'brain-card-title')}
      </div>

      <fieldset class="brain-modes">
        <legend class="sr-only">Team brain location</legend>
        <label class="brain-mode" class:selected={brainMode === 'local'}>
          <input type="radio" name="brain-mode" value="local" bind:group={brainMode} onchange={resetBrainFeedback} />
          <span class="brain-mode-icon" aria-hidden="true"><Laptop size={15} /></span>
          <span class="brain-mode-text">
            <strong>Local backend</strong>
            <span>Runs personas {LOCAL_MACHINE}. Default — no setup required.</span>
          </span>
        </label>
        <label class="brain-mode" class:selected={brainMode === 'remote'}>
          <input type="radio" name="brain-mode" value="remote" bind:group={brainMode} onchange={resetBrainFeedback} />
          <span class="brain-mode-icon" aria-hidden="true"><Cloud size={15} /></span>
          <span class="brain-mode-text">
            <strong>Remote cloud VM</strong>
            <span>Team rail connects to your always-on VM over Tailscale/HTTPS; coding chats stay local.</span>
          </span>
        </label>
      </fieldset>

      {#if brainMode === 'remote'}
        <div class="field-grid">
          <label for="brain-url">VM backend URL</label>
          <input
            id="brain-url"
            type="url"
            inputmode="url"
            placeholder="http://my-vm.tailnet:47821"
            autocomplete="off"
            spellcheck="false"
            required
            aria-invalid={brainError ? 'true' : undefined}
            aria-describedby={brainError ? 'brain-error' : undefined}
            bind:value={brainUrl}
            oninput={resetBrainFeedback}
          />

          <label for="brain-token">Auth token</label>
          <div class="secret-input-row">
            <input
              id="brain-token"
              type={showBrainToken ? 'text' : 'password'}
              placeholder="Optional bearer token"
              autocomplete="off"
              spellcheck="false"
              bind:value={brainToken}
              oninput={resetBrainFeedback}
            />
            <button
              type="button"
              class="icon-toggle"
              onclick={() => (showBrainToken = !showBrainToken)}
              aria-label={showBrainToken ? 'Hide auth token' : 'Show auth token'}
              aria-pressed={showBrainToken}
            >
              {#if showBrainToken}
                <EyeOff size={13} aria-hidden="true" />
              {:else}
                <Eye size={13} aria-hidden="true" />
              {/if}
            </button>
          </div>
        </div>
      {/if}

      {#if brainError}
        <p id="brain-error" class="form-err" role="alert">{brainError}</p>
      {/if}

      <div class="form-actions brain-actions">
        <div class="brain-test-result" role="status" aria-live="polite">
          {#if testingBrain}
            <span class="hint">Testing connection…</span>
          {:else if brainTestResult}
            {@render statusPill(
              brainTestResult.ok ? 'ok' : 'error',
              brainTestResult.ok ? `Reachable · ${Math.round(brainTestResult.latencyMs)} ms` : 'Unreachable'
            )}
            {#if brainTestResult.message}
              <span class="hint">{brainTestResult.message}</span>
            {/if}
          {/if}
        </div>

        {#if brainMode === 'remote'}
          <button
            type="button"
            class="btn btn-secondary"
            disabled={testingBrain || savingBrain}
            aria-busy={testingBrain}
            onclick={() => void testBrainConnection()}
          >
            <Plug size={13} aria-hidden="true" />
            <span>{testingBrain ? 'Testing…' : 'Test connection'}</span>
          </button>
        {/if}
        <button
          type="submit"
          class="btn btn-primary"
          disabled={savingBrain || testingBrain || (!brainDirty && teamStore.connectionStatus === 'connected')}
          aria-busy={savingBrain}
        >
          <span>
            {savingBrain ? 'Saving…' : brainMode === 'remote' ? 'Save & connect' : 'Use local backend'}
          </span>
        </button>
      </div>
    </form>

    <p class="provider-detail brain-note">
      New to the Team VM? See <code>docs/team-vm-setup.md</code> to run the Roger backend on an
      always-on VM and reach it privately over Tailscale (or HTTPS behind an auth token).
    </p>
  {/if}
{/snippet}

{#snippet sectionActions(id: SectionId)}
  {#if id === 'agents'}
    <button
      type="button"
      class="btn btn-secondary btn-compact"
      bind:this={agentsRefreshEl}
      onclick={() => void store.refreshAgents()}
    >
      <RefreshCw size={12} aria-hidden="true" />
      <span>Refresh</span>
    </button>
  {:else if id === 'providers'}
    <button
      type="button"
      class="btn btn-secondary btn-compact"
      disabled={refreshingModels}
      onclick={() => void refreshModels()}
    >
      <RefreshCw size={12} aria-hidden="true" />
      <span>{refreshingModels ? 'Refreshing…' : 'Refresh models'}</span>
    </button>
  {:else if id === 'integrations'}
    <button
      type="button"
      class="btn btn-secondary btn-compact"
      disabled={refreshingExternal}
      onclick={() => void refreshExternal()}
    >
      <RefreshCw size={12} aria-hidden="true" />
      <span>{refreshingExternal ? 'Refreshing…' : 'Refresh'}</span>
    </button>
  {:else if id === 'brain'}
    <span role="status" aria-live="polite">
      {@render statusPill(
        BRAIN_STATUS_TONES[teamStore.connectionStatus],
        `${teamStore.brainConfig.mode === 'remote' ? 'Cloud VM' : 'Local'} · ${BRAIN_STATUS_LABELS[teamStore.connectionStatus]}`
      )}
    </span>
  {/if}
{/snippet}

<Modal open={store.settingsOpen} onClose={close} title="Settings" maxWidth="min(840px, 94vw)" {dirty} {submitting}>
  <div class="settings-shell">
    <nav class="settings-nav" aria-label="Settings">
      <div class="search-wrap">
        <Search size={13} aria-hidden="true" />
        <input
          bind:this={searchInputEl}
          type="search"
          class="search-input"
          aria-label="Search settings"
          aria-controls="settings-content"
          placeholder="Search settings"
          autocomplete="off"
          spellcheck="false"
          bind:value={query}
          onkeydown={handleSearchKeydown}
        />
        {#if query}
          <button type="button" class="search-clear" aria-label="Clear search" onclick={() => {
            query = '';
            searchInputEl?.focus();
          }}>
            <X size={12} aria-hidden="true" />
          </button>
        {/if}
      </div>
      <div bind:this={navEl} class="nav-list" role="tablist" aria-orientation="vertical" aria-label="Settings sections">
        {#each SECTIONS as section, idx (section.id)}
          {@const selected = !searching && activeSection === section.id}
          {@const count = matchCountBySection.get(section.id) ?? 0}
          <button
            type="button"
            role="tab"
            id={`settings-tab-${section.id}`}
            aria-selected={selected}
            aria-controls="settings-content"
            tabindex={activeSection === section.id ? 0 : -1}
            class="nav-item"
            class:active={selected}
            class:dim={searching && count === 0}
            onclick={() => void jumpToSection(section.id)}
            onkeydown={(e) => handleNavKeydown(e, idx)}
          >
            <span class="nav-icon" aria-hidden="true">
              {#if section.id === 'general'}<SlidersHorizontal size={14} />
              {:else if section.id === 'approvals'}<ShieldCheck size={14} />
              {:else if section.id === 'agents'}<Bot size={14} />
              {:else if section.id === 'providers'}<Cpu size={14} />
              {:else if section.id === 'integrations'}<Plug size={14} />
              {:else}<Cloud size={14} />{/if}
            </span>
            <span class="nav-label">{section.label}</span>
            {#if searching && count > 0}
              <span class="nav-count">{count}<span class="sr-only"> matches</span></span>
            {:else if !searching && section.id === 'approvals' && store.savedApprovals.length > 0}
              <span class="nav-count">{store.savedApprovals.length}<span class="sr-only"> saved</span></span>
            {/if}
          </button>
        {/each}
      </div>
    </nav>

    <div
      id="settings-content"
      bind:this={contentEl}
      class="settings-content"
      role={searching ? 'region' : 'tabpanel'}
      aria-labelledby={searching ? undefined : `settings-tab-${activeSection}`}
      aria-label={searching ? 'Settings search results' : undefined}
    >
      <p class="sr-only" role="status" aria-live="polite">
        {searching ? `${matchedIds.size} ${matchedIds.size === 1 ? 'setting matches' : 'settings match'}` : ''}
      </p>

      {#if searching && matchedIds.size === 0}
        <div class="empty-state search-empty">
          <Search size={16} aria-hidden="true" />
          <p>No settings match “{query.trim()}”.</p>
        </div>
      {/if}

      {#each visibleSections as section (section.id)}
        <section class="settings-section" aria-labelledby={`settings-section-heading-${section.id}`}>
          <header class="section-hdr">
            <div class="section-titles">
              <h3 id={`settings-section-heading-${section.id}`} class="section-title" tabindex="-1">
                {section.label}
              </h3>
              {#if !searching}
                <p class="section-desc">{SECTION_DESCRIPTIONS[section.id]}</p>
              {/if}
            </div>
            <div class="section-actions">
              {#if searching}
                <button type="button" class="link-btn" onclick={() => void jumpToSection(section.id)}>
                  Open {section.label}
                </button>
              {:else}
                {@render sectionActions(section.id)}
              {/if}
            </div>
          </header>

          <div class="section-body">
            {#if section.id === 'general'}
              {@render generalSection()}
            {:else if section.id === 'approvals'}
              {@render approvalsSection()}
            {:else if section.id === 'agents'}
              {@render agentsSection()}
            {:else if section.id === 'providers'}
              {@render providersSection()}
            {:else if section.id === 'integrations'}
              {@render integrationsSection()}
            {:else}
              {@render brainSection()}
            {/if}
          </div>
        </section>
      {/each}
    </div>
  </div>
</Modal>

<style>
  /* Fills Modal's body edge-to-edge (cancels its 18px padding) so the nav and pane own scrolling. */
  .settings-shell {
    display: grid;
    grid-template-columns: 210px minmax(0, 1fr);
    height: min(78vh, 660px, calc(100vh - 140px));
    margin: -18px;
    min-height: 0;
  }

  .settings-nav {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 10px;
    border-right: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    min-height: 0;
    overflow-y: auto;
  }

  .search-wrap {
    position: relative;
    display: flex;
    align-items: center;
    color: var(--text-muted);
  }

  .search-wrap :global(svg:first-child) {
    position: absolute;
    left: 9px;
    pointer-events: none;
  }

  .search-input {
    width: 100%;
    height: 30px;
    padding: 0 28px 0 28px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .search-input::-webkit-search-cancel-button {
    display: none;
  }

  .search-input:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -1px;
  }

  .search-clear {
    position: absolute;
    right: 4px;
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .search-clear:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .nav-item {
    display: flex;
    align-items: center;
    gap: 8px;
    height: var(--row-h, 32px);
    padding: 0 8px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease;
  }

  .nav-item:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .nav-item.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .nav-item.dim {
    opacity: 0.55;
  }

  .nav-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .nav-icon {
    display: inline-flex;
    flex: none;
  }

  .nav-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .nav-count {
    flex: none;
    min-width: 18px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
  }

  .settings-content {
    min-height: 0;
    overflow-y: auto;
    padding: 18px 22px 24px;
    display: flex;
    flex-direction: column;
    gap: 26px;
  }

  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .section-hdr {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .section-titles {
    min-width: 0;
  }

  .section-title {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .section-title:focus {
    outline: none;
  }

  .section-desc {
    margin: 3px 0 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .section-actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .section-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  /* --- Described rows --- */

  .setting-rows {
    display: flex;
    flex-direction: column;
  }

  .section-body > .setting-row + .setting-row,
  .setting-rows > .setting-row + .setting-row {
    border-top: 1px solid var(--border-subtle);
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 12px 0;
  }

  .setting-rows .setting-row {
    padding: 10px 0;
  }

  .setting-row-wrap {
    flex-wrap: wrap;
  }

  .setting-text {
    flex: 1 1 220px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .setting-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .setting-desc {
    margin: 0;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .setting-desc code,
  .provider-detail code {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .setting-control {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    max-width: 60%;
  }

  .setting-control-stack {
    flex-direction: column;
    align-items: flex-end;
    gap: 4px;
  }

  .control-caption {
    font-size: 11px;
    color: var(--text-muted);
  }

  .setting-extra {
    flex-basis: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .setting-block {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .setting-block > .setting-text {
    flex: none;
  }

  .section-body > .setting-block + .setting-block {
    padding-top: 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .search-hit {
    background: var(--accent-soft);
    color: inherit;
    border-radius: 3px;
    padding: 0 1px;
  }

  .text-input,
  .field-grid input {
    padding: 6px 10px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .text-input {
    width: 240px;
    max-width: 100%;
  }

  .static-value {
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .btn-compact {
    padding: 4px 10px;
    font-size: 12px;
  }

  /* Quiet until hovered: destructive intent shows on interaction, not at rest. */
  .quiet-danger:hover:not(:disabled) {
    background: var(--danger-soft) !important;
    border-color: var(--danger-border) !important;
    color: var(--danger) !important;
  }

  .muted-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .muted-note:empty {
    display: none;
  }

  .warn-note {
    color: var(--warning);
  }

  /* --- Segmented control --- */

  .segmented {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: var(--radius-md);
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
  }

  .segment {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color var(--dur-fast) ease, color var(--dur-fast) ease;
  }

  .segment:hover {
    color: var(--text-primary);
  }

  .segment.checked {
    background: var(--bg-surface-active);
    color: var(--text-strong);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.18);
  }

  .segment:focus-visible,
  .switch:focus-visible,
  .menu-trigger:focus-visible,
  .shortcut-recorder:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.18);
  }

  /* --- Switch --- */

  .switch {
    position: relative;
    width: 32px;
    height: 18px;
    flex: none;
    padding: 0;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface-active);
    cursor: pointer;
    transition: background-color var(--dur-fast) ease, border-color var(--dur-fast) ease;
  }

  .switch-thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--text-secondary);
    transition: transform var(--dur-fast) var(--ease-out), background-color var(--dur-fast) ease;
  }

  .switch[aria-checked='true'] {
    background: var(--accent-color);
    border-color: var(--accent-color);
  }

  .switch[aria-checked='true'] .switch-thumb {
    transform: translateX(14px);
    background: var(--text-on-accent);
  }

  .switch:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  /* --- Listbox dropdown --- */

  .menu-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 170px;
    height: 30px;
    padding: 0 8px 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
  }

  .menu-trigger:hover,
  .menu-trigger[aria-expanded='true'] {
    background: var(--bg-surface-hover);
  }

  .menu-trigger :global(svg) {
    color: var(--text-muted);
  }

  .menu-trigger-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu-list {
    position: fixed;
    z-index: var(--z-popover);
    max-height: 320px;
    overflow-y: auto;
    padding: 4px;
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    box-shadow: var(--shadow-pop);
    outline: none;
  }

  .menu-option {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 6px 8px 6px 4px;
    border-radius: var(--radius-md);
    cursor: pointer;
    user-select: none;
  }

  .menu-option.active {
    background: var(--bg-surface-hover);
  }

  .menu-list:focus-visible .menu-option.active {
    box-shadow: inset 0 0 0 1px var(--focus-ring);
  }

  .menu-check {
    flex: none;
    width: 16px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--accent-text);
  }

  .menu-option-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .menu-option-name {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    line-height: 18px;
  }

  .menu-option-desc {
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--text-secondary);
  }

  /* --- Quick entry --- */

  .qe-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .qe-key-label {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .shortcut-kbd {
    font-family: var(--font-mono);
    font-size: 12px;
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-medium);
    border-bottom-width: 2px;
    background: var(--bg-surface);
    color: var(--text-strong);
  }

  .shortcut-recorder {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 10px;
    border-radius: var(--radius-sm);
    border: 1px dashed var(--accent-border);
    background: var(--accent-soft);
    color: var(--text-strong);
    font-size: 12px;
    cursor: text;
  }

  .qe-esc {
    color: var(--text-muted);
    font-size: 11px;
  }

  .qe-open {
    margin-left: auto;
  }

  /* --- Approvals --- */

  .empty-state {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 14px;
    border-radius: 10px;
    border: 1px dashed var(--border-medium);
    color: var(--text-secondary);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .empty-state p {
    margin: 0;
  }

  .empty-state :global(svg) {
    flex: none;
    margin-top: 1px;
    color: var(--text-muted);
  }

  .search-empty {
    align-items: center;
  }

  .approvals-saved {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .approval-group {
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    overflow: hidden;
  }

  .approval-group-hdr {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px 8px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .approval-group-title {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .approval-count {
    margin-right: auto;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .rule-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .approvals-session {
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
  }

  .rule-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 10px 9px 14px;
  }

  .rule-row + .rule-row {
    border-top: 1px solid var(--border-subtle);
  }

  .rule-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .rule-label {
    font-size: 12.5px;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .rule-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .rule-key {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
  }

  /* --- Cards (agents / providers / integrations / brain) --- */

  .hint {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .agent-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .provider-card {
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .provider-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .provider-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    color: var(--text-strong);
    flex-wrap: wrap;
  }

  .provider-title .setting-text {
    flex: 1 1 auto;
  }

  .agent-row-controls {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .icon-danger {
    width: 26px;
    height: 26px;
    padding: 0;
    color: var(--text-secondary);
  }

  .icon-danger:hover:not(:disabled) {
    color: var(--danger);
  }

  .confirm-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
  }

  .confirm-text {
    margin: 0;
    font-size: 12px;
    color: var(--text-primary);
  }

  .confirm-actions {
    display: flex;
    gap: 6px;
    flex: none;
  }

  .saved-hint {
    font-size: 11px;
    color: var(--success);
    white-space: nowrap;
  }

  .agent-cmd-line {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow-x: auto;
  }

  .agent-cmd-line code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .mono-pill {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  /* Neutral by default; colour is reserved for live connected / error states. */
  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .status-pill.tone-ok {
    background: var(--success-soft);
    border-color: transparent;
    color: var(--success);
  }

  .status-pill.tone-warn {
    background: var(--warning-soft);
    border-color: transparent;
    color: var(--warning);
  }

  .status-pill.tone-warn .status-dot {
    background: var(--warning);
  }

  .status-pill.tone-error {
    background: var(--danger-soft);
    border-color: transparent;
    color: var(--danger);
  }

  .provider-detail {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .field-grid {
    display: grid;
    grid-template-columns: 140px 1fr;
    align-items: center;
    gap: 8px 12px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .form-err {
    margin: 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12px;
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
  }

  .quota-box {
    margin-top: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .quota-hdr {
    display: flex;
    justify-content: space-between;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .quota-row {
    display: flex;
    justify-content: space-between;
    color: var(--text-primary);
  }

  .link-btn {
    border: none;
    background: transparent;
    padding: 2px 0;
    color: var(--accent-text);
    font-size: 11.5px;
    cursor: pointer;
  }

  .link-btn:hover {
    text-decoration: underline;
  }

  .secret-input-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .secret-input-row input {
    flex: 1;
    min-width: 0;
  }

  .icon-toggle {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .brain-modes {
    margin: 0;
    padding: 0;
    border: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .brain-mode {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    cursor: pointer;
    transition: border-color 120ms ease, background-color 120ms ease;
  }

  .brain-mode:hover {
    background: var(--bg-surface-hover);
  }

  .brain-mode.selected {
    border-color: var(--accent-color);
    background: var(--accent-soft);
  }

  .brain-mode input {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
    margin: 0;
  }

  .brain-mode:has(input:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .brain-mode-icon {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .brain-mode.selected .brain-mode-icon {
    background: var(--accent-color);
    color: var(--text-on-accent);
  }

  .brain-mode-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .brain-mode-text strong {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .brain-mode-text span {
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .brain-test-result {
    margin-right: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .brain-actions {
    align-items: center;
    gap: 8px;
  }

  .brain-note {
    line-height: 1.45;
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

  @media (max-width: 640px) {
    .settings-shell {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }

    .settings-nav {
      border-right: none;
      border-bottom: 1px solid var(--border-subtle);
      padding: 10px;
      overflow: visible;
    }

    .nav-list {
      flex-direction: row;
      overflow-x: auto;
    }

    .nav-item {
      flex: none;
    }

    .setting-row {
      flex-wrap: wrap;
    }

    .setting-control {
      max-width: 100%;
    }

    .brain-modes {
      grid-template-columns: 1fr;
    }

    .field-grid {
      grid-template-columns: 1fr;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .switch,
    .switch-thumb,
    .segment,
    .nav-item {
      transition: none;
    }
  }
</style>
