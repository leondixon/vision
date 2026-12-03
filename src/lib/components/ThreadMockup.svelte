<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Hash,
    MessagesSquare,
    ListChecks,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    ArrowLeft,
    CheckCircle2,
    Circle,
    AlertTriangle,
    Send,
    Play,
    RotateCcw,
    Sparkles,
    ArrowRight,
    Square,
    MessageSquare,
    Layers,
    Bot as BotIcon,
    Settings,
    Check,
    Cpu,
    FolderOpen,
    Plus
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import { BOT_SHAPES, BOT_SWATCHES } from '../colors';
  import { navHistory } from '../navigation.svelte';

  type TaskStatus = 'in_progress' | 'queued' | 'needs_input' | 'done';

  type MainView =
    | { kind: 'thread_chat'; threadSlug: string }
    | {
        kind: 'card_focus';
        cardId: string;
        scope: 'thread' | 'global';
        returnView: 'thread_chat' | 'action_cards' | 'global_agents';
        returnThreadSlug: string;
      }
    | { kind: 'agents_chat'; threadSlug: string }
    | { kind: 'global_agents'; filterBotId: string | null }
    | { kind: 'action_cards' }
    | {
        kind: 'agent_settings';
        botId: string | null;
        returnView: 'global_agents' | 'thread_chat';
        returnThreadSlug: string;
      };

  interface MockBot {
    id: string;
    name: string;
    roleLabel: string;
    shape: string;
    color: string;
    description: string;
    model: string;
    workingDir: string;
    systemPrompt: string;
  }

  interface MockChannel {
    slug: string;
    title: string;
    agentIds: string[];
  }

  interface MockTask {
    id: string;
    threadSlug: string;
    botId: string;
    title: string;
    status: TaskStatus;
    summary: string;
    detail: string;
  }

  interface MockMainItem {
    id: string;
    threadSlug: string;
    kind: 'user' | 'status' | 'decision' | 'outcome';
    senderName: string;
    botId?: string;
    timestamp: string;
    title?: string;
    content: string;
    detail?: string;
    choices?: string[];
    resolved?: boolean;
    resolution?: string;
  }

  interface CardThreadReply {
    id: string;
    senderType: 'bot' | 'user';
    botId?: string;
    senderName: string;
    timestamp: string;
    content: string;
  }

  interface MockAgentMsg {
    id: string;
    threadSlug: string;
    fromBotId: string;
    toBotId?: string;
    timestamp: string;
    handoffLabel?: string;
    content: string;
  }

  function createInitialBots(): MockBot[] {
    return [
      {
        id: 'bot-chief-of-staff',
        name: 'Chief of Staff',
        roleLabel: 'Coordinator',
        shape: 'star',
        color: '#f69412',
        description: 'Coordinates multi-agent threads, delegates work, and delivers concise executive summaries.',
        model: 'Gemini 4 Neon (High)',
        workingDir: '~/Documents/coding/clankers',
        systemPrompt: 'Break incoming goals into clear per-agent tasks, delegate engineering to @Tech Lead, and post concise status summaries for the user.'
      },
      {
        id: 'bot-researcher',
        name: 'Researcher',
        roleLabel: 'Research',
        shape: 'diamond',
        color: '#13b8a3',
        description: 'Explores repositories, benchmarks options, and gathers crisp evidence before implementation.',
        model: 'Gemini 4 Flash',
        workingDir: '~/Documents/coding/clankers',
        systemPrompt: 'Investigate read-only first, cite concrete file paths and observations, and hand off recommendations cleanly.'
      },
      {
        id: 'bot-tech-lead',
        name: 'Tech Lead',
        roleLabel: 'Planner & Reviewer',
        shape: 'flower',
        color: '#1884fc',
        description: 'Designs system architecture, writes step-by-step plans, and reviews diffs and test output.',
        model: 'Gemini 4 Neon (High)',
        workingDir: '~/Documents/coding/clankers',
        systemPrompt: 'Inspect read-only, produce concrete plans with exact target files and verification commands, and surface open product trade-offs.'
      },
      {
        id: 'bot-builder',
        name: 'Builder',
        roleLabel: 'Implementation',
        shape: 'hexagon',
        color: '#f9670e',
        description: 'Implements backend & frontend changes cleanly, writes unit tests, and verifies builds.',
        model: 'Claude Opus 4.6',
        workingDir: '~/Documents/coding/clankers',
        systemPrompt: 'Execute Tech Lead plans faithfully, write clean tested code, run cargo test and svelte-check, and report exact outputs.'
      },
      {
        id: 'bot-qa-reviewer',
        name: 'QA Reviewer',
        roleLabel: 'Verification',
        shape: 'square',
        color: '#fc2c3e',
        description: 'Verifies edge cases, runs end-to-end checks, and signs off on build and UI readiness.',
        model: 'Default (Gemini 4 Flash)',
        workingDir: '~/Documents/coding/clankers',
        systemPrompt: 'Verify all changes with real builds, checks, and live UI inspection before signing off.'
      }
    ];
  }

  const CHANNELS: MockChannel[] = [
    {
      slug: 'quick-team-task',
      title: 'Quick Team Task',
      agentIds: ['bot-chief-of-staff', 'bot-researcher', 'bot-tech-lead', 'bot-builder', 'bot-qa-reviewer']
    },
    {
      slug: 'architecture-review',
      title: 'Architecture Review',
      agentIds: ['bot-researcher', 'bot-tech-lead', 'bot-builder']
    },
    {
      slug: 'launch-readiness',
      title: 'Launch Readiness',
      agentIds: ['bot-qa-reviewer', 'bot-chief-of-staff']
    }
  ];

  function createInitialTasks(): MockTask[] {
    return [
      // #quick-team-task
      {
        id: 'task-1',
        threadSlug: 'quick-team-task',
        botId: 'bot-chief-of-staff',
        title: 'Break down request & assign team',
        status: 'done',
        summary: 'Delegated workspace scan & 2-step plan',
        detail:
          'Split the task into a read-only workspace scan for Researcher, a 2-step plan for Tech Lead, and downstream implementation & verification for Builder and QA Reviewer.'
      },
      {
        id: 'task-2',
        threadSlug: 'quick-team-task',
        botId: 'bot-researcher',
        title: 'Scan workspace for low-risk improvement',
        status: 'done',
        summary: 'Suggested status-summary sanitizer check',
        detail:
          'Reviewed the Rust backend and Svelte UI structure and identified the status-summary extraction path as the highest-impact, lowest-risk improvement area.'
      },
      {
        id: 'task-3',
        threadSlug: 'quick-team-task',
        botId: 'bot-tech-lead',
        title: 'Finalize 2-step backend & test plan',
        status: 'needs_input',
        summary: 'Waiting on baseline scope preference',
        detail:
          'Drafted the 2-step read-only baseline check targeting backend/src/orchestrator.rs and Svelte type checking. Paused to confirm whether cargo clippy should be included.'
      },
      {
        id: 'task-4',
        threadSlug: 'quick-team-task',
        botId: 'bot-builder',
        title: 'Implement backend status sanitizer',
        status: 'in_progress',
        summary: 'Preparing clean summary filter module',
        detail:
          'Stripping internal stream markers before status summaries are saved and ensuring per-agent task cards always emit crisp, user-readable titles.'
      },
      {
        id: 'task-5',
        threadSlug: 'quick-team-task',
        botId: 'bot-builder',
        title: 'Add Rust unit tests for task & summary extraction',
        status: 'queued',
        summary: 'Not picked up yet',
        detail:
          'Will add unit tests covering clean status summaries, false-positive "Needs input" prevention, and task queue state transitions.'
      },
      {
        id: 'task-6',
        threadSlug: 'quick-team-task',
        botId: 'bot-qa-reviewer',
        title: 'Verify cargo test, svelte-check, and live thread UI',
        status: 'queued',
        summary: 'Not picked up yet',
        detail:
          'Queued behind Builder: will run full Rust tests, verify svelte-check passes cleanly, and confirm the thread cards render without raw markers.'
      },

      // #architecture-review
      {
        id: 'task-arch-1',
        threadSlug: 'architecture-review',
        botId: 'bot-researcher',
        title: 'Audit existing thread_decisions table schema',
        status: 'in_progress',
        summary: 'Comparing foreign keys & cascade rules',
        detail:
          'Checking how thread_decisions and thread_messages store card state in backend/src/db.rs so per-agent tasks follow the same migration pattern.'
      },
      {
        id: 'task-arch-2',
        threadSlug: 'architecture-review',
        botId: 'bot-tech-lead',
        title: 'Finalize persistence model for thread tasks',
        status: 'needs_input',
        summary: 'Waiting on SQLite table vs metadata decision',
        detail:
          'Proposed a dedicated thread_tasks table for live queries and global agent views, awaiting confirmation before Builder writes the migration.'
      },
      {
        id: 'task-arch-3',
        threadSlug: 'architecture-review',
        botId: 'bot-builder',
        title: 'Implement SQLite migration & CRUD endpoints',
        status: 'queued',
        summary: 'Not picked up yet',
        detail:
          'Will add schema migration, list/create/update helpers in db.rs, and SSE TasksUpdated broadcasts once the schema choice is confirmed.'
      },

      // #launch-readiness
      {
        id: 'task-launch-1',
        threadSlug: 'launch-readiness',
        botId: 'bot-qa-reviewer',
        title: 'Run packaged DMG smoke checks',
        status: 'done',
        summary: 'macOS arm64 DMG & health checks passed',
        detail:
          'Verified Electron launches the Rust sidecar cleanly, SQLite initializes on fresh boot, and window state persists across restarts.'
      },
      {
        id: 'task-launch-2',
        threadSlug: 'launch-readiness',
        botId: 'bot-chief-of-staff',
        title: 'Prepare release checklist',
        status: 'done',
        summary: 'All pre-release items signed off',
        detail:
          'Confirmed release notes, build artifacts, and smoke verification results are ready for the next packaged build.'
      }
    ];
  }

  function createInitialMainItems(): MockMainItem[] {
    return [
      // #quick-team-task
      {
        id: 'main-1',
        threadSlug: 'quick-team-task',
        kind: 'user',
        senderName: 'Local User',
        timestamp: '08:12',
        content:
          'Quick team task: coordinate the team to suggest one small, concrete check or improvement for this workspace, have Tech Lead outline a tiny 2-step plan, and hand off execution to Builder.'
      },
      {
        id: 'main-2',
        threadSlug: 'quick-team-task',
        kind: 'status',
        senderName: 'Chief of Staff',
        botId: 'bot-chief-of-staff',
        timestamp: '08:13',
        title: 'Team aligned on a read-only workspace check & status cleanup',
        content:
          'Researcher scanned the workspace and flagged status-summary filtering as the cleanest win. Tech Lead has a 2-step plan ready and Builder is starting implementation while QA waits to verify.',
        detail:
          'Breakdown assigned:\n• Researcher: scanned repo structure and highlighted status extraction cleanup (done).\n• Tech Lead: outlined a 2-step baseline verification & sanitizer plan (awaiting your preference on clippy).\n• Builder: implementing the status sanitizer and unit tests.\n• QA Reviewer: queued to run final checks once Builder finishes.'
      },
      {
        id: 'main-3',
        threadSlug: 'quick-team-task',
        kind: 'decision',
        senderName: 'Tech Lead',
        botId: 'bot-tech-lead',
        timestamp: '08:14',
        title:
          'Should Builder also include `cargo clippy` in the baseline check, or keep it fast with `cargo test` + `svelte-check`?',
        content:
          'Including clippy catches extra lints across the Rust crate (~15s slower), whereas `cargo test` + `svelte-check` keeps the verification loop near-instant.',
        choices: ['Fast: cargo test + svelte-check', 'Thorough: include cargo clippy'],
        resolved: false,
        resolution: ''
      },

      // #architecture-review
      {
        id: 'arch-1',
        threadSlug: 'architecture-review',
        kind: 'user',
        senderName: 'Local User',
        timestamp: '07:55',
        content:
          'Decide on persistence for per-agent tasks and review how SQLite migrations should handle existing threads.'
      },
      {
        id: 'arch-2',
        threadSlug: 'architecture-review',
        kind: 'decision',
        senderName: 'Tech Lead',
        botId: 'bot-tech-lead',
        timestamp: '07:58',
        title:
          'Store per-agent tasks in a dedicated `thread_tasks` SQLite table or inside `thread_messages.metadata`?',
        content:
          'A dedicated `thread_tasks` table makes global cross-thread agent views and live status queries fast and strongly typed, while `metadata` avoids a schema migration.',
        choices: ['Dedicated thread_tasks table (Recommended)', 'Embed in message metadata'],
        resolved: false,
        resolution: ''
      },

      // #launch-readiness
      {
        id: 'launch-1',
        threadSlug: 'launch-readiness',
        kind: 'user',
        senderName: 'Local User',
        timestamp: '07:30',
        content: 'Run final smoke checks on the packaged macOS arm64 DMG build and confirm release checklist is green.'
      },
      {
        id: 'launch-2',
        threadSlug: 'launch-readiness',
        kind: 'outcome',
        senderName: 'QA Reviewer',
        botId: 'bot-qa-reviewer',
        timestamp: '07:42',
        title: 'macOS arm64 DMG build and smoke checks passed',
        content:
          'Packaged DMG boots cleanly, Rust backend sidecar passes health checks on startup, and all release checklist items are green.',
        detail:
          'Verified:\n• Electron launches bundled `clankers-backend` binary.\n• Fresh SQLite database initializes with zero warnings.\n• Window bounds and theme preferences persist across relaunch.'
      }
    ];
  }

  function createInitialCardThreads(): Record<string, CardThreadReply[]> {
    return {
      'main-2': [
        {
          id: 'ctr-2-1',
          senderType: 'bot',
          botId: 'bot-researcher',
          senderName: 'Researcher',
          timestamp: '08:13',
          content:
            'Scanned `backend/src/orchestrator.rs` and `integrations.rs` — stripping stream markers before summary extraction fixes both the chopped `_[Thinking. .` cards and noisy tool lines.'
        },
        {
          id: 'ctr-2-2',
          senderType: 'bot',
          botId: 'bot-chief-of-staff',
          senderName: 'Chief of Staff',
          timestamp: '08:13',
          content:
            'Assigned Step 1 (sanitizer) and Step 2 (unit tests) to Builder, with QA Reviewer queued behind them once your baseline scope preference is locked.'
        }
      ],
      'main-3': [
        {
          id: 'ctr-3-1',
          senderType: 'bot',
          botId: 'bot-tech-lead',
          senderName: 'Tech Lead',
          timestamp: '08:14',
          content:
            'If we want fast iteration while tweaking the thread UI, `cargo test` + `svelte-check` gives us full test coverage without waiting on crate-wide lints.'
        },
        {
          id: 'ctr-3-2',
          senderType: 'bot',
          botId: 'bot-builder',
          senderName: 'Builder',
          timestamp: '08:14',
          content:
            'Benchmark note: `cargo test` runs in ~4s here vs ~18s with `cargo clippy`. Ready to run whichever you prefer as soon as Step 1 wraps.'
        }
      ],
      'arch-2': [
        {
          id: 'ctr-arch-1',
          senderType: 'bot',
          botId: 'bot-researcher',
          senderName: 'Researcher',
          timestamp: '07:57',
          content:
            'Confirmed `thread_decisions` uses its own table with `ON DELETE CASCADE` on `thread_id`, so a `thread_tasks` table fits the existing `db.rs` pattern cleanly.'
        },
        {
          id: 'ctr-arch-2',
          senderType: 'bot',
          botId: 'bot-tech-lead',
          senderName: 'Tech Lead',
          timestamp: '07:58',
          content:
            'A dedicated table also powers the Global All Agents view in one indexed query instead of scanning JSON blobs across every message.'
        }
      ],
      'launch-2': [
        {
          id: 'ctr-launch-1',
          senderType: 'bot',
          botId: 'bot-chief-of-staff',
          senderName: 'Chief of Staff',
          timestamp: '07:43',
          content:
            'Release checklist signed off — ready whenever we want to cut the next build.'
        }
      ]
    };
  }

  function createInitialAgentMessages(): MockAgentMsg[] {
    return [
      {
        id: 'ag-1',
        threadSlug: 'quick-team-task',
        fromBotId: 'bot-chief-of-staff',
        toBotId: 'bot-researcher',
        timestamp: '08:12',
        handoffLabel: 'Task assigned',
        content:
          'Scan the Clankers workspace read-only and pick one concrete, low-risk improvement that makes multi-agent threads easier to follow.'
      },
      {
        id: 'ag-2',
        threadSlug: 'quick-team-task',
        fromBotId: 'bot-researcher',
        toBotId: 'bot-tech-lead',
        timestamp: '08:13',
        handoffLabel: 'Scan complete',
        content:
          'Workspace looks healthy overall. Highest-leverage fix is in `orchestrator.rs`: strip internal stream markers before building status cards and tighten blocked-keyword detection so `"0 failed"` never triggers `Needs input`.'
      },
      {
        id: 'ag-3',
        threadSlug: 'quick-team-task',
        fromBotId: 'bot-tech-lead',
        toBotId: 'bot-builder',
        timestamp: '08:14',
        handoffLabel: '2-step plan ready',
        content:
          'Step 1: Add a clean prose sanitizer + task extraction helper in `backend/src/orchestrator.rs`.\nStep 2: Add unit tests for summary cleanup and run the baseline check once the user confirms clippy scope.'
      },
      {
        id: 'ag-4',
        threadSlug: 'quick-team-task',
        fromBotId: 'bot-builder',
        toBotId: 'bot-tech-lead',
        timestamp: '08:15',
        handoffLabel: 'Picked up Step 1',
        content:
          'Picked up the status sanitizer task. Starting with the clean prose filter while waiting on the user decision for clippy in Step 2.'
      },
      {
        id: 'ag-arch-1',
        threadSlug: 'architecture-review',
        fromBotId: 'bot-researcher',
        toBotId: 'bot-tech-lead',
        timestamp: '07:56',
        handoffLabel: 'Schema audit',
        content:
          'Audited `thread_decisions` in `db.rs`. Recommend mirroring its `CREATE TABLE IF NOT EXISTS` migration and cascade indexing for `thread_tasks`.'
      },
      {
        id: 'ag-arch-2',
        threadSlug: 'architecture-review',
        fromBotId: 'bot-tech-lead',
        toBotId: 'bot-builder',
        timestamp: '07:58',
        handoffLabel: 'Awaiting user pick',
        content:
          'Raised the `thread_tasks` vs `metadata` question for the user. Hold off on writing the migration until confirmed.'
      },
      {
        id: 'ag-launch-1',
        threadSlug: 'launch-readiness',
        fromBotId: 'bot-qa-reviewer',
        toBotId: 'bot-chief-of-staff',
        timestamp: '07:42',
        handoffLabel: 'Smoke checks green',
        content:
          'Packaged DMG boot, sidecar health check, and persistence checks all passed on arm64.'
      }
    ];
  }

  let bots = $state<MockBot[]>(createInitialBots());
  let tasks = $state<MockTask[]>(createInitialTasks());
  let mainItems = $state<MockMainItem[]>(createInitialMainItems());
  let cardThreads = $state<Record<string, CardThreadReply[]>>(createInitialCardThreads());
  let agentMessages = $state<MockAgentMsg[]>(createInitialAgentMessages());

  const INITIAL_VIEW: MainView = {
    kind: 'card_focus',
    cardId: 'main-3',
    scope: 'global',
    returnView: 'thread_chat',
    returnThreadSlug: 'quick-team-task'
  };

  let mainView = $state<MainView>(INITIAL_VIEW);
  let viewHistory = $state<MainView[]>([INITIAL_VIEW]);
  let viewHistoryIdx = $state(0);
  const canGoBack = $derived(viewHistoryIdx > 0);
  const canGoForward = $derived(viewHistoryIdx < viewHistory.length - 1);

  let cardNavMode = $state<'actions' | 'all'>('actions');
  let agentChatFilter = $state<string>('all');
  let globalThreadFilter = $state<string>('all');
  let expandedTaskIds = $state<Record<string, boolean>>({});
  let expandedDetailIds = $state<Record<string, boolean>>({});
  let threadReplyDraft = $state('');
  let composerDraft = $state('');
  let simStep = $state(0);
  let stopped = $state(false);
  let hoveredAgent = $state<{ botId: string; top: number } | null>(null);
  let hoverCloseTimer: ReturnType<typeof setTimeout> | null = null;

  // Agent settings draft state
  let editName = $state('');
  let editRole = $state('');
  let editDesc = $state('');
  let editModel = $state('Default (Gemini 4 Flash)');
  let editWorkingDir = $state('');
  let editPrompt = $state('');
  let editShape = $state('hexagon');
  let editColor = $state('#f9670e');
  let settingsSaved = $state(false);

  onMount(() => {
    const detachNav = navHistory.attachListeners((dir) => {
      if (dir === 'back') {
        historyBack();
      } else {
        historyForward();
      }
    });
    return () => {
      detachNav();
      if (hoverCloseTimer) {
        clearTimeout(hoverCloseTimer);
        hoverCloseTimer = null;
      }
    };
  });

  function botById(id: string): MockBot {
    return bots.find((b) => b.id === id) ?? bots[0];
  }

  function channelBySlug(slug: string): MockChannel {
    return CHANNELS.find((c) => c.slug === slug) ?? CHANNELS[0];
  }

  // Global counts across all threads
  const globalWorkingTasks = $derived(
    stopped ? [] : tasks.filter((t) => t.status === 'in_progress')
  );
  const globalOpenDecisions = $derived(
    mainItems.filter((m) => m.kind === 'decision' && !m.resolved)
  );
  const globalRecentUpdates = $derived(
    mainItems.filter((m) => m.kind === 'status' || m.kind === 'outcome' || (m.kind === 'decision' && m.resolved))
  );
  const isGlobalWorking = $derived(globalWorkingTasks.length > 0);

  // Active thread slug for sidebar THREAD AGENTS & hover
  const focusedCard = $derived.by(() => {
    const view = mainView;
    if (view.kind !== 'card_focus') return null;
    return mainItems.find((m) => m.id === view.cardId) ?? null;
  });

  const activeThreadSlug = $derived.by(() => {
    const view = mainView;
    if (view.kind === 'thread_chat' || view.kind === 'agents_chat') {
      return view.threadSlug;
    }
    if (view.kind === 'card_focus') {
      return focusedCard?.threadSlug ?? view.returnThreadSlug;
    }
    if (view.kind === 'agent_settings') {
      return view.returnThreadSlug;
    }
    return 'quick-team-task';
  });

  const activeChannel = $derived(channelBySlug(activeThreadSlug));

  const activeThreadAgents = $derived(
    activeChannel.agentIds.map((id) => botById(id))
  );

  const activeThreadItems = $derived(
    mainItems.filter((m) => m.threadSlug === activeThreadSlug)
  );

  const activeThreadOpenDecisions = $derived(
    activeThreadItems.filter((m) => m.kind === 'decision' && !m.resolved)
  );

  const activeThreadTasks = $derived(
    tasks.filter((t) => t.threadSlug === activeThreadSlug)
  );

  const activeThreadWorkingTasks = $derived(
    stopped ? [] : activeThreadTasks.filter((t) => t.status === 'in_progress')
  );

  const activeThreadAgentMessages = $derived(
    agentMessages.filter((m) => m.threadSlug === activeThreadSlug)
  );

  const filteredAgentMessages = $derived(
    agentChatFilter === 'all'
      ? activeThreadAgentMessages
      : activeThreadAgentMessages.filter(
          (m) => m.fromBotId === agentChatFilter || m.toBotId === agentChatFilter
        )
  );

  // Card Focus navigation list (Prev / Next card)
  const cardNavList = $derived.by(() => {
    const view = mainView;
    if (view.kind !== 'card_focus') return [];
    const pool =
      view.scope === 'thread'
        ? mainItems.filter((m) => m.threadSlug === (focusedCard?.threadSlug ?? view.returnThreadSlug))
        : mainItems;
    const filtered =
      cardNavMode === 'actions'
        ? pool.filter((m) => m.kind === 'decision')
        : pool.filter((m) => m.kind !== 'user');
    if (focusedCard && !filtered.some((m) => m.id === focusedCard.id)) {
      return [focusedCard, ...filtered];
    }
    return filtered;
  });

  const cardNavIndex = $derived.by(() => {
    if (!focusedCard) return -1;
    return cardNavList.findIndex((m) => m.id === focusedCard.id);
  });

  const prevNavCard = $derived(cardNavIndex > 0 ? cardNavList[cardNavIndex - 1] : null);
  const nextNavCard = $derived(
    cardNavIndex >= 0 && cardNavIndex < cardNavList.length - 1
      ? cardNavList[cardNavIndex + 1]
      : null
  );

  const activeCardReplies = $derived.by(() => {
    if (!focusedCard) return [];
    return cardThreads[focusedCard.id] ?? [];
  });

  // Global All Agents view bots & filtered tasks
  const globalVisibleBots = $derived.by(() => {
    const view = mainView;
    if (view.kind === 'global_agents' && view.filterBotId) {
      return [botById(view.filterBotId)];
    }
    return bots;
  });

  function getThreadReplies(itemId: string): CardThreadReply[] {
    return cardThreads[itemId] ?? [];
  }

  function getThreadParticipants(itemId: string): MockBot[] {
    const replies = cardThreads[itemId] ?? [];
    const seen = new Set<string>();
    const out: MockBot[] = [];
    for (const r of replies) {
      if (r.botId && !seen.has(r.botId)) {
        seen.add(r.botId);
        out.push(botById(r.botId));
      }
    }
    return out;
  }

  function getBotStatusMeta(bot: MockBot, threadSlug?: string) {
    const botTasks = tasks.filter(
      (t) => t.botId === bot.id && (!threadSlug || t.threadSlug === threadSlug)
    );
    const active = botTasks.find((t) => t.status === 'in_progress');
    const needsInput = botTasks.find((t) => t.status === 'needs_input');
    const queued = botTasks.filter((t) => t.status === 'queued');
    const done = botTasks.filter((t) => t.status === 'done');
    const total = botTasks.length;

    if (active && !stopped) {
      return {
        state: 'working' as const,
        line: active.title,
        progress: `${done.length + 1}/${total}`
      };
    }
    if (needsInput) {
      return {
        state: 'needs_input' as const,
        line: 'Needs input',
        progress: `${done.length}/${total}`
      };
    }
    if (queued.length > 0) {
      return {
        state: 'queued' as const,
        line: `${queued.length} not picked up`,
        progress: `${done.length}/${total}`
      };
    }
    if (total > 0 && done.length === total) {
      return {
        state: 'done' as const,
        line: done[done.length - 1]?.summary || 'Done',
        progress: `${done.length}/${total}`
      };
    }
    return {
      state: 'idle' as const,
      line: 'Idle',
      progress: '0/0'
    };
  }

  function getChannelStatus(slug: string): 'needs_input' | 'working' | 'done' | 'idle' {
    const open = mainItems.some((m) => m.threadSlug === slug && m.kind === 'decision' && !m.resolved);
    if (open) return 'needs_input';
    const working = !stopped && tasks.some((t) => t.threadSlug === slug && t.status === 'in_progress');
    if (working) return 'working';
    const chTasks = tasks.filter((t) => t.threadSlug === slug);
    if (chTasks.length > 0 && chTasks.every((t) => t.status === 'done')) return 'done';
    return 'idle';
  }

  function orderedBotTasks(botId: string): MockTask[] {
    const order: Record<TaskStatus, number> = {
      in_progress: 0,
      needs_input: 1,
      queued: 2,
      done: 3
    };
    return tasks
      .filter(
        (t) =>
          t.botId === botId &&
          (globalThreadFilter === 'all' || t.threadSlug === globalThreadFilter)
      )
      .slice()
      .sort((a, b) => order[a.status] - order[b.status]);
  }

  // Hover card helpers
  function showAgentHover(botId: string, el: HTMLElement) {
    if (hoverCloseTimer) {
      clearTimeout(hoverCloseTimer);
      hoverCloseTimer = null;
    }
    const rect = el.getBoundingClientRect();
    const maxTop = typeof window !== 'undefined' ? window.innerHeight - 280 : rect.top;
    const top = Math.max(12, Math.min(rect.top - 6, maxTop));
    hoveredAgent = { botId, top };
  }

  function scheduleHideAgentHover() {
    if (hoverCloseTimer) clearTimeout(hoverCloseTimer);
    hoverCloseTimer = setTimeout(() => {
      hoveredAgent = null;
      hoverCloseTimer = null;
    }, 140);
  }

  function cancelHideAgentHover() {
    if (hoverCloseTimer) {
      clearTimeout(hoverCloseTimer);
      hoverCloseTimer = null;
    }
  }

  // Navigation & History helpers
  function viewsEqual(a: MainView | undefined, b: MainView): boolean {
    if (!a || a.kind !== b.kind) return false;
    if (a.kind === 'thread_chat' && b.kind === 'thread_chat') return a.threadSlug === b.threadSlug;
    if (a.kind === 'agents_chat' && b.kind === 'agents_chat') return a.threadSlug === b.threadSlug;
    if (a.kind === 'global_agents' && b.kind === 'global_agents') {
      return a.filterBotId === b.filterBotId;
    }
    if (a.kind === 'action_cards' && b.kind === 'action_cards') return true;
    if (a.kind === 'card_focus' && b.kind === 'card_focus') {
      return (
        a.cardId === b.cardId &&
        a.scope === b.scope &&
        a.returnView === b.returnView &&
        a.returnThreadSlug === b.returnThreadSlug
      );
    }
    if (a.kind === 'agent_settings' && b.kind === 'agent_settings') {
      return (
        a.botId === b.botId &&
        a.returnView === b.returnView &&
        a.returnThreadSlug === b.returnThreadSlug
      );
    }
    return false;
  }

  function syncDraftsForView(view: MainView) {
    hoveredAgent = null;
    if (view.kind === 'agent_settings' && view.botId) {
      const target = botById(view.botId);
      editName = target.name;
      editRole = target.roleLabel;
      editDesc = target.description;
      editModel = target.model;
      editWorkingDir = target.workingDir;
      editPrompt = target.systemPrompt;
      editShape = target.shape;
      editColor = target.color;
      settingsSaved = false;
    }
  }

  function navigateTo(next: MainView) {
    const current = viewHistory[viewHistoryIdx];
    if (viewsEqual(current, next)) {
      mainView = next;
      return;
    }
    const truncated = viewHistory.slice(0, viewHistoryIdx + 1);
    truncated.push(next);
    if (truncated.length > 100) {
      truncated.splice(0, truncated.length - 100);
    }
    viewHistory = truncated;
    viewHistoryIdx = truncated.length - 1;
    mainView = next;
    syncDraftsForView(next);
  }

  function historyBack() {
    if (!canGoBack) return;
    viewHistoryIdx -= 1;
    const target = viewHistory[viewHistoryIdx];
    mainView = target;
    syncDraftsForView(target);
  }

  function historyForward() {
    if (!canGoForward) return;
    viewHistoryIdx += 1;
    const target = viewHistory[viewHistoryIdx];
    mainView = target;
    syncDraftsForView(target);
  }

  function openThreadChat(threadSlug: string) {
    navigateTo({ kind: 'thread_chat', threadSlug });
  }

  function openCardFocus(
    cardId: string,
    scope: 'thread' | 'global',
    returnView: 'thread_chat' | 'action_cards' | 'global_agents',
    returnThreadSlug: string,
    defaultNavMode?: 'actions' | 'all'
  ) {
    const item = mainItems.find((m) => m.id === cardId);
    if (defaultNavMode) {
      cardNavMode = defaultNavMode;
    } else if (item && item.kind !== 'decision') {
      cardNavMode = 'all';
    }
    threadReplyDraft = '';
    navigateTo({
      kind: 'card_focus',
      cardId,
      scope,
      returnView,
      returnThreadSlug
    });
  }

  function goBackFromView() {
    const view = mainView;
    if (view.kind === 'card_focus') {
      if (view.returnView === 'action_cards') {
        navigateTo({ kind: 'action_cards' });
      } else if (view.returnView === 'global_agents') {
        navigateTo({ kind: 'global_agents', filterBotId: null });
      } else {
        navigateTo({ kind: 'thread_chat', threadSlug: view.returnThreadSlug });
      }
      return;
    }
    if (view.kind === 'agents_chat') {
      navigateTo({ kind: 'thread_chat', threadSlug: view.threadSlug });
      return;
    }
    if (view.kind === 'agent_settings') {
      if (view.returnView === 'global_agents') {
        navigateTo({ kind: 'global_agents', filterBotId: null });
      } else {
        navigateTo({ kind: 'thread_chat', threadSlug: view.returnThreadSlug });
      }
    }
  }

  function openAgentSettings(
    botId: string,
    returnView: 'global_agents' | 'thread_chat' = 'global_agents',
    returnThreadSlug = activeThreadSlug
  ) {
    const target = botById(botId);
    navigateTo({ kind: 'agent_settings', botId: target.id, returnView, returnThreadSlug });
  }

  function openNewAgent() {
    hoveredAgent = null;
    editName = '';
    editRole = 'Specialist';
    editDesc = '';
    editModel = 'Default (Gemini 4 Flash)';
    editWorkingDir = '~/Documents/coding/clankers';
    editPrompt = '';
    editShape = 'clover';
    editColor = '#905afb';
    settingsSaved = false;
    navigateTo({
      kind: 'agent_settings',
      botId: null,
      returnView: 'global_agents',
      returnThreadSlug: activeThreadSlug
    });
  }

  function saveAgentSettings(botId: string | null) {
    if (botId === null) {
      const nextName = editName.trim();
      if (!nextName) return;
      const newBot: MockBot = {
        id: `bot-${Date.now()}`,
        name: nextName,
        roleLabel: editRole.trim() || 'Specialist',
        shape: editShape,
        color: editColor,
        description: editDesc.trim(),
        model: editModel,
        workingDir: editWorkingDir.trim() || '~/Documents/coding/clankers',
        systemPrompt: editPrompt.trim()
      };
      bots = [...bots, newBot];
      navigateTo({ kind: 'global_agents', filterBotId: null });
      return;
    }

    const nextName = editName.trim() || botById(botId).name;
    const nextRole = editRole.trim() || botById(botId).roleLabel;
    bots = bots.map((b) =>
      b.id === botId
        ? {
            ...b,
            name: nextName,
            roleLabel: nextRole,
            description: editDesc.trim(),
            model: editModel,
            workingDir: editWorkingDir.trim(),
            systemPrompt: editPrompt.trim(),
            shape: editShape,
            color: editColor
          }
        : b
    );
    settingsSaved = true;
    setTimeout(() => {
      settingsSaved = false;
    }, 1800);
  }

  function getReturnLabel(): string {
    const view = mainView;
    if (view.kind !== 'card_focus') return 'Back';
    if (view.returnView === 'action_cards') return 'Back to Action Cards';
    if (view.returnView === 'global_agents') return 'Back to All Agents';
    return `Back to #${view.returnThreadSlug}`;
  }

  function stepCard(target: MockMainItem | null) {
    if (!target || mainView.kind !== 'card_focus') return;
    threadReplyDraft = '';
    navigateTo({
      ...mainView,
      cardId: target.id,
      returnThreadSlug: target.threadSlug
    });
  }

  function openGlobalAgents(filterBotId: string | null) {
    navigateTo({ kind: 'global_agents', filterBotId });
  }

  function openActionCards() {
    navigateTo({ kind: 'action_cards' });
  }

  function openAgentsChat(threadSlug: string, filterBotId = 'all') {
    agentChatFilter = filterBotId;
    navigateTo({ kind: 'agents_chat', threadSlug });
  }

  function toggleTaskExpand(taskId: string) {
    expandedTaskIds = { ...expandedTaskIds, [taskId]: !expandedTaskIds[taskId] };
  }

  function toggleDetailExpand(msgId: string) {
    expandedDetailIds = { ...expandedDetailIds, [msgId]: !expandedDetailIds[msgId] };
  }

  function nowClock(): string {
    const mins = 15 + simStep + mainItems.length;
    return `08:${String(Math.min(59, mins)).padStart(2, '0')}`;
  }

  function sendCardThreadReply(itemId: string) {
    const text = threadReplyDraft.trim();
    if (!text) return;

    const item = mainItems.find((m) => m.id === itemId);
    const existing = cardThreads[itemId] ?? [];
    const userReply: CardThreadReply = {
      id: `ctr-u-${Date.now()}`,
      senderType: 'user',
      senderName: 'Local User',
      timestamp: nowClock(),
      content: text
    };

    const replyBot = botById(item?.botId || 'bot-chief-of-staff');
    const botAck: CardThreadReply = {
      id: `ctr-b-${Date.now() + 1}`,
      senderType: 'bot',
      botId: replyBot.id,
      senderName: replyBot.name,
      timestamp: nowClock(),
      content:
        item?.kind === 'decision' && !item.resolved
          ? `Got it — click "Use as answer & resolve" on your reply if you'd like to lock this in and unblock the team.`
          : `Noted in this thread — keeping the team aligned on "${text}".`
    };

    cardThreads = {
      ...cardThreads,
      [itemId]: [...existing, userReply, botAck]
    };
    threadReplyDraft = '';
  }

  function resolveDecision(itemId: string, answerText: string) {
    const clean = answerText.trim();
    if (!clean) return;
    stopped = false;

    const targetItem = mainItems.find((m) => m.id === itemId);
    const slug = targetItem?.threadSlug ?? 'quick-team-task';

    mainItems = mainItems.map((item) =>
      item.id === itemId ? { ...item, resolved: true, resolution: clean } : item
    );

    const existingReplies = cardThreads[itemId] ?? [];
    cardThreads = {
      ...cardThreads,
      [itemId]: [
        ...existingReplies,
        {
          id: `ctr-res-${Date.now()}`,
          senderType: 'bot',
          botId: 'bot-tech-lead',
          senderName: 'Tech Lead',
          timestamp: nowClock(),
          content: `Locked in "${clean}". Unblocking Builder to continue execution.`
        }
      ]
    };

    mainItems = [
      ...mainItems,
      {
        id: `main-user-${Date.now()}`,
        threadSlug: slug,
        kind: 'user',
        senderName: 'Local User',
        timestamp: nowClock(),
        content: clean
      }
    ];

    if (itemId === 'main-3') {
      tasks = tasks.map((t) => {
        if (t.id === 'task-3') {
          return {
            ...t,
            status: 'done',
            summary: `Confirmed: ${clean}`,
            detail: `Plan locked with user input ("${clean}"). Handed final verification instructions to Builder and QA Reviewer.`
          };
        }
        if (t.id === 'task-4') {
          return {
            ...t,
            status: 'done',
            summary: 'Status sanitizer implemented',
            detail:
              'Implemented clean status-summary sanitization and separated behind-the-scenes agent chatter from the main chat.'
          };
        }
        if (t.id === 'task-5') {
          return {
            ...t,
            status: 'in_progress',
            summary: 'Writing unit tests for task & summary extraction',
            detail:
              'Adding Rust tests covering clean summary generation, false-positive input guardrails, and task status updates.'
          };
        }
        return t;
      });

      agentMessages = [
        ...agentMessages,
        {
          id: `ag-res-${Date.now()}`,
          threadSlug: 'quick-team-task',
          fromBotId: 'bot-tech-lead',
          toBotId: 'bot-builder',
          timestamp: nowClock(),
          handoffLabel: 'Input received',
          content: `User confirmed "${clean}". Builder: finish the status sanitizer unit tests and hand over to QA Reviewer.`
        }
      ];
      simStep = Math.max(simStep, 1);
    } else if (itemId === 'arch-2') {
      tasks = tasks.map((t) => {
        if (t.id === 'task-arch-2') {
          return { ...t, status: 'done', summary: `Confirmed: ${clean}` };
        }
        if (t.id === 'task-arch-3') {
          return { ...t, status: 'in_progress', summary: 'Writing thread_tasks migration' };
        }
        return t;
      });
      agentMessages = [
        ...agentMessages,
        {
          id: `ag-arch-res-${Date.now()}`,
          threadSlug: 'architecture-review',
          fromBotId: 'bot-tech-lead',
          toBotId: 'bot-builder',
          timestamp: nowClock(),
          handoffLabel: 'Schema locked',
          content: `User confirmed "${clean}". Builder: proceed with the SQLite migration and CRUD endpoints.`
        }
      ];
    }
  }

  function simulateNextStep() {
    stopped = false;
    const openDecision = globalOpenDecisions[0];
    if (openDecision) {
      const choice = openDecision.choices?.[0] ?? 'Proceed with recommended option';
      resolveDecision(openDecision.id, choice);
      return;
    }

    if (simStep <= 1) {
      simStep = 2;
      tasks = tasks.map((t) => {
        if (t.id === 'task-5') {
          return {
            ...t,
            status: 'done',
            summary: 'Unit tests added & passing',
            detail: 'Added 4 unit tests in orchestrator.rs verifying clean status extraction and task tracking.'
          };
        }
        if (t.id === 'task-6') {
          return {
            ...t,
            status: 'in_progress',
            summary: 'Running cargo test & svelte-check',
            detail: 'Running the full verification pass across Rust unit tests and Svelte type checks.'
          };
        }
        return t;
      });
      agentMessages = [
        ...agentMessages,
        {
          id: `ag-step2-${Date.now()}`,
          threadSlug: 'quick-team-task',
          fromBotId: 'bot-builder',
          toBotId: 'bot-qa-reviewer',
          timestamp: nowClock(),
          handoffLabel: 'Ready for QA',
          content:
            'Status sanitizer and unit tests are in place. Handing off to QA Reviewer to run cargo test and svelte-check.'
        }
      ];
      return;
    }

    if (simStep === 2) {
      simStep = 3;
      tasks = tasks.map((t) =>
        t.id === 'task-6' || t.id === 'task-arch-1' || t.id === 'task-arch-3'
          ? { ...t, status: 'done', summary: 'All checks passed cleanly' }
          : t
      );
      agentMessages = [
        ...agentMessages,
        {
          id: `ag-step3-${Date.now()}`,
          threadSlug: 'quick-team-task',
          fromBotId: 'bot-qa-reviewer',
          toBotId: 'bot-chief-of-staff',
          timestamp: nowClock(),
          handoffLabel: 'Verified',
          content:
            'Verified: cargo test and svelte-check both passed with zero errors. Ready for Chief of Staff rollup.'
        }
      ];
      const doneId = `main-done-${Date.now()}`;
      mainItems = [
        ...mainItems,
        {
          id: doneId,
          threadSlug: 'quick-team-task',
          kind: 'outcome',
          senderName: 'Chief of Staff',
          botId: 'bot-chief-of-staff',
          timestamp: nowClock(),
          title: 'Baseline check & status cleanup complete',
          content:
            'The team completed all 6 tasks: status summaries are sanitized, Rust unit tests and `svelte-check` pass cleanly, and raw chatter stays out of Main Chat.',
          detail:
            'Final team summary:\n• Researcher identified status-summary filtering as the cleanest workspace improvement.\n• Tech Lead planned the 2-step change and incorporated your fast-check preference.\n• Builder implemented the sanitizer + unit tests.\n• QA Reviewer verified `cargo test` and `svelte-check` passed with zero regressions.'
        }
      ];
      cardThreads = {
        ...cardThreads,
        [doneId]: [
          {
            id: `ctr-done-${Date.now()}`,
            senderType: 'bot',
            botId: 'bot-qa-reviewer',
            senderName: 'QA Reviewer',
            timestamp: nowClock(),
            content:
              'Confirmed: `cargo test` and `svelte-check` both exited 0 with zero warnings, and all status cards render clean summaries.'
          }
        ]
      };
    }
  }

  function resetDemo() {
    bots = createInitialBots();
    tasks = createInitialTasks();
    mainItems = createInitialMainItems();
    cardThreads = createInitialCardThreads();
    agentMessages = createInitialAgentMessages();
    mainView = INITIAL_VIEW;
    viewHistory = [INITIAL_VIEW];
    viewHistoryIdx = 0;
    cardNavMode = 'actions';
    agentChatFilter = 'all';
    globalThreadFilter = 'all';
    expandedTaskIds = {};
    expandedDetailIds = {};
    threadReplyDraft = '';
    composerDraft = '';
    simStep = 0;
    stopped = false;
    hoveredAgent = null;
  }

  function sendComposerMessage(e?: SubmitEvent) {
    e?.preventDefault();
    const text = composerDraft.trim();
    if (!text) return;
    mainItems = [
      ...mainItems,
      {
        id: `main-msg-${Date.now()}`,
        threadSlug: activeThreadSlug,
        kind: 'user',
        senderName: 'Local User',
        timestamp: nowClock(),
        content: text
      }
    ];
    composerDraft = '';
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (
      e.key === 'Escape' &&
      (mainView.kind === 'card_focus' ||
        mainView.kind === 'agents_chat' ||
        mainView.kind === 'agent_settings')
    ) {
      goBackFromView();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="mockup-shell">
  <!-- Left Sidebar with GLOBAL, THREADS, THREAD AGENTS -->
  <aside class="mock-sidebar">
    <div class="sb-brand">
      <div class="sb-brand-left">
        <span class="sb-logo">Clankers</span>
        <span class="sb-pill">Dev Mockup</span>
      </div>
      <div class="sb-nav-arrows">
        <button
          type="button"
          class="sb-nav-btn"
          disabled={!canGoBack}
          onclick={historyBack}
          title="Back (Mouse Back / ⌘[)"
          aria-label="Back"
        >
          <ChevronLeft size={13} />
        </button>
        <button
          type="button"
          class="sb-nav-btn"
          disabled={!canGoForward}
          onclick={historyForward}
          title="Forward (Mouse Forward / ⌘])"
          aria-label="Forward"
        >
          <ChevronRight size={13} />
        </button>
      </div>
    </div>

    <div class="sb-section">
      <div class="sb-label">Global</div>
      <button
        type="button"
        class="sb-item"
        class:active={mainView.kind === 'action_cards' || (mainView.kind === 'card_focus' && mainView.returnView === 'action_cards')}
        onclick={openActionCards}
      >
        <Layers size={13} />
        <span class="sb-item-text">Action Cards</span>
        {#if globalOpenDecisions.length > 0}
          <span class="sb-badge warn">{globalOpenDecisions.length}</span>
        {:else}
          <CheckCircle2 size={12} color="#22c55e" />
        {/if}
      </button>

      <button
        type="button"
        class="sb-item"
        class:active={mainView.kind === 'global_agents' || (mainView.kind === 'agent_settings' && mainView.returnView === 'global_agents')}
        onclick={() => openGlobalAgents(null)}
      >
        <BotIcon size={13} />
        <span class="sb-item-text">All Agents</span>
        {#if isGlobalWorking}
          <span class="sb-dots"><TypingDots size={3.5} color="#f59e0b" /></span>
        {:else}
          <span class="sb-badge">{bots.length}</span>
        {/if}
      </button>
    </div>

    <div class="sb-section">
      <div class="sb-label">Threads</div>
      {#each CHANNELS as ch (ch.slug)}
        {@const chStatus = getChannelStatus(ch.slug)}
        {@const isChannelActive =
          (mainView.kind === 'thread_chat' && mainView.threadSlug === ch.slug) ||
          (mainView.kind === 'agents_chat' && mainView.threadSlug === ch.slug) ||
          (mainView.kind === 'card_focus' && activeThreadSlug === ch.slug)}
        <button
          type="button"
          class="sb-item"
          class:active={isChannelActive}
          onclick={() => openThreadChat(ch.slug)}
        >
          <Hash size={13} />
          <span class="sb-item-text">{ch.slug}</span>
          {#if chStatus === 'needs_input'}
            <span class="sb-warn-dot" title="Needs input"></span>
          {:else if chStatus === 'working'}
            <span class="sb-dots"><TypingDots size={3.5} color="#f59e0b" /></span>
          {:else if chStatus === 'done'}
            <CheckCircle2 size={12} color="#22c55e" />
          {/if}
        </button>
      {/each}
    </div>

    <div class="sb-section">
      <div class="sb-label">Thread Agents ({activeThreadAgents.length})</div>
      {#each activeThreadAgents as bot (bot.id)}
        {@const meta = getBotStatusMeta(bot, activeThreadSlug)}
        <button
          type="button"
          class="sb-bot-row"
          class:selected={mainView.kind === 'global_agents' && mainView.filterBotId === bot.id}
          onclick={() => openGlobalAgents(bot.id)}
          onmouseenter={(e) => showAgentHover(bot.id, e.currentTarget as HTMLElement)}
          onmouseleave={scheduleHideAgentHover}
          onfocus={(e) => showAgentHover(bot.id, e.currentTarget as HTMLElement)}
          onblur={scheduleHideAgentHover}
        >
          <BotAvatar
            shape={bot.shape}
            color={bot.color}
            size={20}
            animate={meta.state === 'working' ? 'think' : 'none'}
          />
          <span class="sb-bot-name">{bot.name}</span>
          {#if meta.state === 'working'}
            <span class="sb-dots"><TypingDots size={3.5} color="#f59e0b" /></span>
          {:else if meta.state === 'needs_input'}
            <span class="sb-warn-dot" title="Needs input"></span>
          {:else if meta.state === 'done'}
            <CheckCircle2 size={12} color="#22c55e" />
          {:else if meta.state === 'queued'}
            <Circle size={10} color="var(--text-muted)" />
          {/if}
        </button>
      {/each}
    </div>

    <div class="sb-controls">
      <div class="sb-controls-title">Mockup Controls</div>
      <p class="sb-controls-hint">
        Step through action cards with Prev / Next, go Back to full chat, or check Global → All Agents.
      </p>
      <div class="sb-controls-btns">
        <button
          type="button"
          class="ctrl-btn primary"
          onclick={simulateNextStep}
          disabled={simStep >= 3 && globalOpenDecisions.length === 0}
        >
          <Play size={12} />
          <span>{simStep >= 3 && globalOpenDecisions.length === 0 ? 'All done' : 'Simulate step'}</span>
        </button>
        <button type="button" class="ctrl-btn" onclick={resetDemo}>
          <RotateCcw size={12} />
          <span>Reset</span>
        </button>
      </div>
    </div>
  </aside>

  <!-- Full-Width Main Workspace Column -->
  <section class="thread-col">
    {#if mainView.kind === 'card_focus' && focusedCard}
      {@const parentBot = focusedCard.botId ? botById(focusedCard.botId) : null}
      <!-- Full-Width Card Action View -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <button type="button" class="back-btn" onclick={goBackFromView}>
            <ArrowLeft size={14} />
            <span>{getReturnLabel()}</span>
          </button>
          <button
            type="button"
            class="thread-tag-pill"
            onclick={() => openThreadChat(focusedCard.threadSlug)}
            title="Open #{focusedCard.threadSlug}"
          >
            <Hash size={12} />
            <span>{focusedCard.threadSlug}</span>
          </button>
        </div>

        <div class="hdr-right">
          <div class="seg-toggle" role="group" aria-label="Card filter">
            <button
              type="button"
              class="seg-opt"
              class:active={cardNavMode === 'actions'}
              onclick={() => (cardNavMode = 'actions')}
            >
              Actions only
            </button>
            <button
              type="button"
              class="seg-opt"
              class:active={cardNavMode === 'all'}
              onclick={() => (cardNavMode = 'all')}
            >
              All cards
            </button>
          </div>

          <span class="nav-counter">
            Card {cardNavIndex + 1} of {cardNavList.length}
          </span>

          <div class="nav-arrows">
            <button
              type="button"
              class="nav-step-btn"
              disabled={!prevNavCard}
              onclick={() => stepCard(prevNavCard)}
            >
              <ChevronLeft size={14} />
              <span>Prev</span>
            </button>
            <button
              type="button"
              class="nav-step-btn primary"
              disabled={!nextNavCard}
              onclick={() => stepCard(nextNavCard)}
            >
              <span>Next card</span>
              <ChevronRight size={14} />
            </button>
          </div>
        </div>
      </header>

      <div class="main-scroll">
        <div class="focus-wrap">
          <!-- Full-Width Focused Card -->
          <div
            class="focus-card"
            class:is-decision={focusedCard.kind === 'decision' && !focusedCard.resolved}
            class:is-resolved={focusedCard.kind === 'decision' && focusedCard.resolved}
            class:is-outcome={focusedCard.kind === 'outcome'}
          >
            <div class="big-card-head">
              <div class="big-actor">
                {#if focusedCard.kind === 'decision'}
                  {#if focusedCard.resolved}
                    <span class="dec-badge ok">
                      <CheckCircle2 size={12} />
                      <span>Resolved</span>
                    </span>
                  {:else}
                    <span class="dec-badge warn">
                      <AlertTriangle size={12} />
                      <span>Needs your input</span>
                    </span>
                  {/if}
                {:else if focusedCard.kind === 'outcome'}
                  <span class="kind-pill outcome">
                    <Sparkles size={11} />
                    <span>Summary</span>
                  </span>
                {:else if focusedCard.kind === 'status'}
                  <span class="kind-pill">
                    <CheckCircle2 size={11} />
                    <span>Big Update</span>
                  </span>
                {/if}

                {#if parentBot}
                  <BotAvatar shape={parentBot.shape} color={parentBot.color} size={22} />
                  <span class="actor-name">{parentBot.name}</span>
                {:else}
                  <div class="user-av sm">LU</div>
                  <span class="actor-name">{focusedCard.senderName}</span>
                {/if}
                <span class="card-thread-chip">#{focusedCard.threadSlug}</span>
              </div>
              <span class="msg-time">{focusedCard.timestamp}</span>
            </div>

            {#if focusedCard.title}
              <h2 class="focus-title">{focusedCard.title}</h2>
            {/if}
            <p class="focus-body selectable">{focusedCard.content}</p>

            {#if focusedCard.detail}
              <pre class="detail-pre selectable">{focusedCard.detail}</pre>
            {/if}

            {#if focusedCard.kind === 'decision' && focusedCard.resolved}
              <div class="resolved-action-banner">
                <div class="dec-resolved-line">
                  <CheckCircle2 size={14} color="#22c55e" />
                  <span>Your answer: <strong>{focusedCard.resolution}</strong></span>
                </div>
                {#if nextNavCard}
                  <button
                    type="button"
                    class="next-action-cta"
                    onclick={() => stepCard(nextNavCard)}
                  >
                    <span>Next card</span>
                    <ArrowRight size={12} />
                  </button>
                {/if}
              </div>
            {/if}
          </div>

          <div class="slack-divider">
            <span>
              {activeCardReplies.length}
              {activeCardReplies.length === 1 ? 'reply' : 'replies'}
            </span>
            <span class="sd-line"></span>
          </div>

          <div class="focus-replies">
            {#each activeCardReplies as rep (rep.id)}
              {@const rBot = rep.botId ? botById(rep.botId) : null}
              <div class="tp-reply-row">
                {#if rBot}
                  <BotAvatar shape={rBot.shape} color={rBot.color} size={28} />
                {:else}
                  <div class="user-av sm lg">LU</div>
                {/if}
                <div class="tp-reply-body">
                  <div class="tp-reply-head">
                    <span class="tp-name">{rep.senderName}</span>
                    <span class="tp-time">{rep.timestamp}</span>
                  </div>
                  <p class="tp-reply-text selectable">{rep.content}</p>
                  {#if rep.senderType === 'user' && focusedCard.kind === 'decision' && !focusedCard.resolved}
                    <button
                      type="button"
                      class="use-answer-btn"
                      onclick={() => resolveDecision(focusedCard.id, rep.content)}
                    >
                      <CheckCircle2 size={11} />
                      <span>Use as answer & resolve</span>
                    </button>
                  {/if}
                </div>
              </div>
            {/each}

            {#if activeCardReplies.length === 0}
              <div class="tp-empty">
                No replies yet. Start the discussion or use the quick replies below.
              </div>
            {/if}
          </div>
        </div>
      </div>

      {#if focusedCard.kind === 'decision' && !focusedCard.resolved && focusedCard.choices && focusedCard.choices.length > 0}
        <div class="focus-suggestions">
          <div class="focus-suggestions-inner">
            <span class="ts-label">Suggested replies</span>
            <div class="ts-chips">
              {#each focusedCard.choices as choice}
                <button
                  type="button"
                  class="choice-chip"
                  onclick={() => resolveDecision(focusedCard.id, choice)}
                >
                  {choice}
                </button>
              {/each}
            </div>
          </div>
        </div>
      {/if}

      <form
        class="composer-wrap"
        onsubmit={(e) => {
          e.preventDefault();
          sendCardThreadReply(focusedCard.id);
        }}
      >
        <div class="composer-pill">
          <input
            type="text"
            class="composer-input selectable"
            placeholder="Reply in this card…"
            bind:value={threadReplyDraft}
          />
          <button
            type="submit"
            class="send-btn"
            disabled={!threadReplyDraft.trim()}
            aria-label="Send reply"
          >
            <Send size={14} />
          </button>
        </div>
      </form>
    {:else if mainView.kind === 'thread_chat'}
      {@const chStatus = getChannelStatus(activeThreadSlug)}
      <!-- Full-Width Thread Main Chat -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <span class="hash-badge"><Hash size={14} strokeWidth={2.2} /></span>
          <h1 class="hdr-slug">{activeThreadSlug}</h1>
          <span class="active-badge" class:done={chStatus === 'done'}>
            {chStatus === 'done' ? 'Completed' : 'Active'}
          </span>
        </div>

        <div class="hdr-right">
          <button
            type="button"
            class="hdr-pill"
            class:has-warn={activeThreadOpenDecisions.length > 0}
            onclick={() => {
              const firstOpen = activeThreadOpenDecisions[0] ?? activeThreadItems.find((m) => m.kind !== 'user');
              if (firstOpen) {
                openCardFocus(firstOpen.id, 'thread', 'thread_chat', activeThreadSlug);
              }
            }}
          >
            {#if activeThreadOpenDecisions.length > 0}
              <AlertTriangle size={13} color="#f59e0b" />
              <span>Needs input ({activeThreadOpenDecisions.length})</span>
            {:else}
              <CheckCircle2 size={13} color="#22c55e" />
              <span>All resolved</span>
            {/if}
          </button>

          <button
            type="button"
            class="hdr-pill"
            onclick={() => openAgentsChat(activeThreadSlug)}
          >
            <MessagesSquare size={14} />
            <span>Agents Chat</span>
            {#if activeThreadWorkingTasks.length > 0}
              <TypingDots size={3.5} color="var(--accent-color)" />
            {/if}
            <span class="hdr-count">{activeThreadAgentMessages.length}</span>
          </button>

          {#if activeThreadWorkingTasks.length > 0}
            <button
              type="button"
              class="stop-btn"
              onclick={() => (stopped = true)}
              title="Pause active work"
            >
              <Square size={9} fill="currentColor" />
              <span>Stop</span>
            </button>
          {/if}
        </div>
      </header>

      <div class="main-scroll">
        <div class="main-stream">
          {#each activeThreadItems as item (item.id)}
            {@const replies = getThreadReplies(item.id)}
            {@const participants = getThreadParticipants(item.id)}

            {#if item.kind === 'user'}
              <div class="chat-row">
                <div class="user-av">LU</div>
                <div class="chat-body">
                  <div class="speaker-meta">
                    <span class="speaker-name">{item.senderName}</span>
                    <span class="msg-time">{item.timestamp}</span>
                    <button
                      type="button"
                      class="hover-thread-btn"
                      onclick={() => openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'all')}
                    >
                      <MessageSquare size={11} />
                      <span>{replies.length > 0 ? `${replies.length} replies` : 'Open card'}</span>
                    </button>
                  </div>
                  <div class="msg-prose selectable">{item.content}</div>
                  {#if replies.length > 0}
                    <button
                      type="button"
                      class="slack-reply-bar compact"
                      onclick={() => openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'all')}
                    >
                      <div class="srb-left">
                        <span class="srb-avatars">
                          {#each participants.slice(0, 3) as p (p.id)}
                            <span class="srb-av">
                              <BotAvatar shape={p.shape} color={p.color} size={16} outlined={true} />
                            </span>
                          {/each}
                        </span>
                        <span class="srb-count">
                          {replies.length} {replies.length === 1 ? 'reply' : 'replies'}
                        </span>
                        <span class="srb-last">Last reply {replies[replies.length - 1].timestamp}</span>
                      </div>
                      <span class="srb-cta">
                        <span>Open card</span>
                        <ChevronRight size={13} />
                      </span>
                    </button>
                  {/if}
                </div>
              </div>
            {:else if item.kind === 'status' || item.kind === 'outcome'}
              {@const bot = botById(item.botId || 'bot-chief-of-staff')}
              {@const isExpanded = !!expandedDetailIds[item.id]}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div
                class="big-card clickable-card"
                class:is-outcome={item.kind === 'outcome'}
                role="button"
                tabindex="0"
                onclick={() => openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'all')}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'all');
                  }
                }}
              >
                <div class="big-card-head">
                  <div class="big-actor">
                    <BotAvatar shape={bot.shape} color={bot.color} size={22} />
                    <span class="actor-name">{bot.name}</span>
                    <span class="kind-pill" class:outcome={item.kind === 'outcome'}>
                      {#if item.kind === 'outcome'}
                        <Sparkles size={11} />
                        <span>Summary</span>
                      {:else}
                        <CheckCircle2 size={11} />
                        <span>Big Update</span>
                      {/if}
                    </span>
                  </div>
                  <span class="msg-time">{item.timestamp}</span>
                </div>
                {#if item.title}
                  <div class="big-title">{item.title}</div>
                {/if}
                <p class="big-body selectable">{item.content}</p>
                {#if item.detail}
                  <button
                    type="button"
                    class="expand-btn"
                    onclick={(e) => {
                      e.stopPropagation();
                      toggleDetailExpand(item.id);
                    }}
                  >
                    <span>{isExpanded ? 'Hide details' : 'Show details'}</span>
                    {#if isExpanded}
                      <ChevronDown size={13} />
                    {:else}
                      <ChevronRight size={13} />
                    {/if}
                  </button>
                  {#if isExpanded}
                    <pre class="detail-pre selectable">{item.detail}</pre>
                  {/if}
                {/if}

                <div class="slack-reply-bar">
                  <div class="srb-left">
                    {#if participants.length > 0}
                      <span class="srb-avatars">
                        {#each participants.slice(0, 3) as p (p.id)}
                          <span class="srb-av">
                            <BotAvatar shape={p.shape} color={p.color} size={17} outlined={true} />
                          </span>
                        {/each}
                      </span>
                    {:else}
                      <MessageSquare size={12} color="var(--accent-color)" />
                    {/if}
                    <span class="srb-count">
                      {replies.length > 0
                        ? `${replies.length} ${replies.length === 1 ? 'reply' : 'replies'}`
                        : 'Start thread'}
                    </span>
                    {#if replies.length > 0}
                      <span class="srb-last">Last reply {replies[replies.length - 1].timestamp}</span>
                    {/if}
                  </div>
                  <span class="srb-cta">
                    <span>Open card</span>
                    <ChevronRight size={13} />
                  </span>
                </div>
              </div>
            {:else if item.kind === 'decision'}
              {@const bot = botById(item.botId || 'bot-tech-lead')}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div
                class="decision-card clickable-card"
                class:resolved={item.resolved}
                role="button"
                tabindex="0"
                onclick={() => openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'actions')}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    openCardFocus(item.id, 'thread', 'thread_chat', activeThreadSlug, 'actions');
                  }
                }}
              >
                <div class="big-card-head">
                  <div class="big-actor">
                    {#if item.resolved}
                      <span class="dec-badge ok">
                        <CheckCircle2 size={12} />
                        <span>Resolved</span>
                      </span>
                    {:else}
                      <span class="dec-badge warn">
                        <AlertTriangle size={12} />
                        <span>Needs your input</span>
                      </span>
                    {/if}
                    <BotAvatar shape={bot.shape} color={bot.color} size={18} />
                    <span class="actor-name">{bot.name}</span>
                  </div>
                  <span class="msg-time">{item.timestamp}</span>
                </div>

                <div class="dec-question">{item.title}</div>
                <p class="dec-context">{item.content}</p>

                {#if item.resolved}
                  <div class="dec-resolved-line">
                    <CheckCircle2 size={13} color="#22c55e" />
                    <span>Your answer: <strong>{item.resolution}</strong></span>
                  </div>
                {/if}

                <div class="slack-reply-bar">
                  <div class="srb-left">
                    {#if participants.length > 0}
                      <span class="srb-avatars">
                        {#each participants.slice(0, 3) as p (p.id)}
                          <span class="srb-av">
                            <BotAvatar shape={p.shape} color={p.color} size={17} outlined={true} />
                          </span>
                        {/each}
                      </span>
                    {:else}
                      <MessageSquare size={12} color="var(--accent-color)" />
                    {/if}
                    <span class="srb-count">
                      {replies.length > 0
                        ? `${replies.length} ${replies.length === 1 ? 'reply' : 'replies'}`
                        : 'Open card to answer'}
                    </span>
                    {#if replies.length > 0}
                      <span class="srb-last">Last reply {replies[replies.length - 1].timestamp}</span>
                    {/if}
                  </div>
                  <span class="srb-cta">
                    <span>{item.resolved ? 'Open card' : 'Reply in card'}</span>
                    <ChevronRight size={13} />
                  </span>
                </div>
              </div>
            {/if}
          {/each}

          {#if activeThreadWorkingTasks.length > 0}
            {@const activeBot = botById(activeThreadWorkingTasks[0].botId)}
            <div class="live-typing-row">
              <BotAvatar shape={activeBot.shape} color={activeBot.color} size={24} animate="think" />
              <span class="live-typing-name">{activeBot.name}</span>
              <TypingDots size={5} color="var(--text-secondary)" />
            </div>
          {/if}
        </div>
      </div>

      <form class="composer-wrap" onsubmit={sendComposerMessage}>
        <div class="composer-pill">
          <input
            type="text"
            class="composer-input selectable"
            placeholder="Message #{activeThreadSlug}… (click any card to open full view)"
            bind:value={composerDraft}
          />
          <button type="submit" class="send-btn" disabled={!composerDraft.trim()} aria-label="Send">
            <Send size={14} />
          </button>
        </div>
      </form>
    {:else if mainView.kind === 'agents_chat'}
      <!-- Full-Width Agents Chat View -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <button type="button" class="back-btn" onclick={goBackFromView}>
            <ArrowLeft size={14} />
            <span>Back to #{mainView.threadSlug}</span>
          </button>
          <span class="hdr-title-strong">
            <MessagesSquare size={14} />
            <span>Agents Chat</span>
          </span>
        </div>

        <div class="hdr-right">
          <div class="filter-pills">
            <button
              type="button"
              class="ap-filter-pill"
              class:active={agentChatFilter === 'all'}
              onclick={() => (agentChatFilter = 'all')}
            >
              All
            </button>
            {#each activeThreadAgents as bot (bot.id)}
              <button
                type="button"
                class="ap-filter-pill"
                class:active={agentChatFilter === bot.id}
                onclick={() => (agentChatFilter = bot.id)}
              >
                <BotAvatar shape={bot.shape} color={bot.color} size={14} />
                <span>{bot.name}</span>
              </button>
            {/each}
          </div>
        </div>
      </header>

      <div class="main-scroll">
        <div class="main-stream">
          {#each filteredAgentMessages as msg (msg.id)}
            {@const fromBot = botById(msg.fromBotId)}
            {@const toBot = msg.toBotId ? botById(msg.toBotId) : null}
            <div class="ap-msg">
              <div class="ap-msg-head">
                <div class="ap-trail">
                  <BotAvatar shape={fromBot.shape} color={fromBot.color} size={20} />
                  <span class="ap-name">{fromBot.name}</span>
                  {#if toBot}
                    <ArrowRight size={13} color="var(--text-muted)" />
                    <BotAvatar shape={toBot.shape} color={toBot.color} size={20} />
                    <span class="ap-name">{toBot.name}</span>
                  {/if}
                </div>
                <span class="ap-time">{msg.timestamp}</span>
              </div>
              {#if msg.handoffLabel}
                <span class="ap-tag">{msg.handoffLabel}</span>
              {/if}
              <p class="ap-body selectable">{msg.content}</p>
            </div>
          {/each}

          {#if activeThreadWorkingTasks.length > 0}
            {@const activeBot = botById(activeThreadWorkingTasks[0].botId)}
            <div class="ap-live">
              <BotAvatar shape={activeBot.shape} color={activeBot.color} size={20} animate="think" />
              <span>{activeBot.name}</span>
              <TypingDots size={4.5} color="var(--text-secondary)" />
            </div>
          {/if}
        </div>
      </div>
    {:else if mainView.kind === 'global_agents'}
      <!-- Global All Agents View across all threads -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <span class="hash-badge"><BotIcon size={14} /></span>
          <h1 class="hdr-slug">All Agents</h1>
          <span class="hdr-sub-inline">Live status & tasks across all threads</span>
        </div>

        <div class="hdr-right">
          <div class="filter-pills">
            <button
              type="button"
              class="ap-filter-pill"
              class:active={globalThreadFilter === 'all'}
              onclick={() => (globalThreadFilter = 'all')}
            >
              All threads
            </button>
            {#each CHANNELS as ch (ch.slug)}
              <button
                type="button"
                class="ap-filter-pill"
                class:active={globalThreadFilter === ch.slug}
                onclick={() => (globalThreadFilter = ch.slug)}
              >
                <span>#{ch.slug}</span>
              </button>
            {/each}
          </div>
          <button
            type="button"
            class="new-agent-btn"
            onclick={openNewAgent}
          >
            <Plus size={13} />
            <span>New Agent</span>
          </button>
        </div>
      </header>

      <div class="global-filter-bar">
        <button
          type="button"
          class="ap-filter-pill"
          class:active={mainView.filterBotId === null}
          onclick={() => openGlobalAgents(null)}
        >
          All agents ({bots.length})
        </button>
        {#each bots as bot (bot.id)}
          {@const meta = getBotStatusMeta(bot)}
          <button
            type="button"
            class="ap-filter-pill"
            class:active={mainView.filterBotId === bot.id}
            onclick={() => openGlobalAgents(bot.id)}
          >
            <BotAvatar shape={bot.shape} color={bot.color} size={14} />
            <span>{bot.name}</span>
            {#if meta.state === 'working'}
              <TypingDots size={3} color="#f59e0b" />
            {/if}
          </button>
        {/each}
      </div>

      <div class="main-scroll">
        <div class="global-agents-grid" class:single={globalVisibleBots.length === 1}>
          {#each globalVisibleBots as bot (bot.id)}
            {@const botTasks = orderedBotTasks(bot.id)}
            {@const meta = getBotStatusMeta(bot, globalThreadFilter === 'all' ? undefined : globalThreadFilter)}
            <div class="agent-global-card">
              <div class="agc-head">
                <button
                  type="button"
                  class="agc-actor-btn"
                  onclick={() => openAgentSettings(bot.id, 'global_agents')}
                  title="Edit {bot.name} settings"
                >
                  <BotAvatar
                    shape={bot.shape}
                    color={bot.color}
                    size={28}
                    animate={meta.state === 'working' ? 'think' : 'none'}
                  />
                  <div class="agc-actor-copy">
                    <div class="agc-name">
                      <span>{bot.name}</span>
                      <span class="agc-edit-cue">
                        <Settings size={11} />
                        <span>Edit</span>
                      </span>
                    </div>
                    <div class="agc-role">{bot.roleLabel} · {bot.model}</div>
                  </div>
                </button>

                {#if meta.state === 'working'}
                  <span class="ahc-badge work">
                    <TypingDots size={3.5} color="#f59e0b" />
                    <span>Working</span>
                  </span>
                {:else if meta.state === 'needs_input'}
                  <span class="ahc-badge warn">
                    <AlertTriangle size={12} />
                    <span>Needs input</span>
                  </span>
                {:else if meta.state === 'queued'}
                  <span class="ahc-badge queue">
                    <Circle size={11} />
                    <span>Queued</span>
                  </span>
                {:else}
                  <span class="ahc-badge done">
                    <CheckCircle2 size={12} />
                    <span>Done</span>
                  </span>
                {/if}
              </div>

              <div class="agc-tasks">
                {#each botTasks as task (task.id)}
                  {@const expanded = !!expandedTaskIds[task.id]}
                  <div class="agc-task-item" class:expanded>
                    <button
                      type="button"
                      class="agc-task-btn"
                      onclick={() => toggleTaskExpand(task.id)}
                    >
                      <div class="agc-task-top">
                        <span class="agc-task-state">
                          {#if task.status === 'in_progress' && !stopped}
                            <TypingDots size={3.5} color="#f59e0b" />
                          {:else if task.status === 'needs_input'}
                            <AlertTriangle size={12} color="#f59e0b" />
                          {:else if task.status === 'done'}
                            <CheckCircle2 size={12} color="#22c55e" />
                          {:else}
                            <Circle size={11} color="var(--text-muted)" />
                          {/if}
                        </span>
                        <span class="agc-task-title">{task.title}</span>
                        <span class="card-thread-chip">#{task.threadSlug}</span>
                      </div>
                      <div class="agc-task-summary">{task.summary}</div>
                    </button>

                    {#if expanded}
                      <div class="agc-task-detail">
                        <p>{task.detail}</p>
                        <div class="agc-task-links">
                          <button
                            type="button"
                            class="td-link"
                            onclick={() => openThreadChat(task.threadSlug)}
                          >
                            <span>Open #{task.threadSlug}</span>
                            <ArrowRight size={11} />
                          </button>
                          <button
                            type="button"
                            class="td-link"
                            onclick={() => openAgentsChat(task.threadSlug, bot.id)}
                          >
                            <span>Agents Chat</span>
                            <ArrowRight size={11} />
                          </button>
                        </div>
                      </div>
                    {/if}
                  </div>
                {/each}

                {#if botTasks.length === 0}
                  <div class="tp-empty">No tasks in this thread filter.</div>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      </div>
    {:else if mainView.kind === 'action_cards'}
      <!-- Global Action Cards Inbox View -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <span class="hash-badge"><Layers size={14} /></span>
          <h1 class="hdr-slug">Action Cards</h1>
          <span class="hdr-sub-inline">Decisions & big updates across all threads</span>
        </div>

        <div class="hdr-right">
          {#if globalOpenDecisions.length > 0}
            <button
              type="button"
              class="nav-step-btn primary"
              onclick={() =>
                openCardFocus(
                  globalOpenDecisions[0].id,
                  'global',
                  'action_cards',
                  globalOpenDecisions[0].threadSlug,
                  'actions'
                )}
            >
              <span>Start reviewing ({globalOpenDecisions.length})</span>
              <ChevronRight size={14} />
            </button>
          {/if}
        </div>
      </header>

      <div class="main-scroll">
        <div class="main-stream">
          {#if globalOpenDecisions.length > 0}
            <div class="ac-section-label">
              Needs your input ({globalOpenDecisions.length})
            </div>
            {#each globalOpenDecisions as item (item.id)}
              {@const bot = botById(item.botId || 'bot-tech-lead')}
              {@const replies = getThreadReplies(item.id)}
              {@const participants = getThreadParticipants(item.id)}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div
                class="decision-card clickable-card"
                role="button"
                tabindex="0"
                onclick={() => openCardFocus(item.id, 'global', 'action_cards', item.threadSlug, 'actions')}
                onkeydown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    openCardFocus(item.id, 'global', 'action_cards', item.threadSlug, 'actions');
                  }
                }}
              >
                <div class="big-card-head">
                  <div class="big-actor">
                    <span class="dec-badge warn">
                      <AlertTriangle size={12} />
                      <span>Needs your input</span>
                    </span>
                    <BotAvatar shape={bot.shape} color={bot.color} size={18} />
                    <span class="actor-name">{bot.name}</span>
                    <span class="card-thread-chip">#{item.threadSlug}</span>
                  </div>
                  <span class="msg-time">{item.timestamp}</span>
                </div>
                <div class="dec-question">{item.title}</div>
                <p class="dec-context">{item.content}</p>
                <div class="slack-reply-bar">
                  <div class="srb-left">
                    {#if participants.length > 0}
                      <span class="srb-avatars">
                        {#each participants.slice(0, 3) as p (p.id)}
                          <span class="srb-av">
                            <BotAvatar shape={p.shape} color={p.color} size={17} outlined={true} />
                          </span>
                        {/each}
                      </span>
                    {/if}
                    <span class="srb-count">
                      {replies.length} {replies.length === 1 ? 'reply' : 'replies'}
                    </span>
                  </div>
                  <span class="srb-cta">
                    <span>Open card</span>
                    <ChevronRight size={13} />
                  </span>
                </div>
              </div>
            {/each}
          {/if}

          <div class="ac-section-label">
            Recent updates & resolved ({globalRecentUpdates.length})
          </div>
          {#each globalRecentUpdates as item (item.id)}
            {@const bot = botById(item.botId || 'bot-chief-of-staff')}
            {@const replies = getThreadReplies(item.id)}
            {@const participants = getThreadParticipants(item.id)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <div
              class="big-card clickable-card"
              class:is-outcome={item.kind === 'outcome' || item.resolved}
              role="button"
              tabindex="0"
              onclick={() => openCardFocus(item.id, 'global', 'action_cards', item.threadSlug, 'all')}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  openCardFocus(item.id, 'global', 'action_cards', item.threadSlug, 'all');
                }
              }}
            >
              <div class="big-card-head">
                <div class="big-actor">
                  <BotAvatar shape={bot.shape} color={bot.color} size={22} />
                  <span class="actor-name">{bot.name}</span>
                  {#if item.resolved}
                    <span class="dec-badge ok">
                      <CheckCircle2 size={11} />
                      <span>Resolved</span>
                    </span>
                  {:else if item.kind === 'outcome'}
                    <span class="kind-pill outcome">
                      <Sparkles size={11} />
                      <span>Summary</span>
                    </span>
                  {:else}
                    <span class="kind-pill">
                      <CheckCircle2 size={11} />
                      <span>Big Update</span>
                    </span>
                  {/if}
                  <span class="card-thread-chip">#{item.threadSlug}</span>
                </div>
                <span class="msg-time">{item.timestamp}</span>
              </div>
              {#if item.title}
                <div class="big-title">{item.title}</div>
              {/if}
              <p class="big-body">{item.content}</p>
              <div class="slack-reply-bar">
                <div class="srb-left">
                  {#if participants.length > 0}
                    <span class="srb-avatars">
                      {#each participants.slice(0, 3) as p (p.id)}
                        <span class="srb-av">
                          <BotAvatar shape={p.shape} color={p.color} size={17} outlined={true} />
                        </span>
                      {/each}
                    </span>
                  {/if}
                  <span class="srb-count">
                    {replies.length} {replies.length === 1 ? 'reply' : 'replies'}
                  </span>
                </div>
                <span class="srb-cta">
                  <span>Open card</span>
                  <ChevronRight size={13} />
                </span>
              </div>
            </div>
          {/each}
        </div>
      </div>
    {:else if mainView.kind === 'agent_settings'}
      {@const targetBot = mainView.botId ? botById(mainView.botId) : null}
      {@const isCreating = targetBot === null}
      <!-- Full-Width Agent Settings / New Agent View -->
      <header class="thread-hdr">
        <div class="hdr-left">
          <button type="button" class="back-btn" onclick={goBackFromView}>
            <ArrowLeft size={14} />
            <span>{mainView.returnView === 'global_agents' ? 'Back to All Agents' : `Back to #${mainView.returnThreadSlug}`}</span>
          </button>
          <BotAvatar shape={editShape} color={editColor} size={22} />
          <h1 class="hdr-slug">
            {editName.trim() || (isCreating ? 'New Agent' : targetBot?.name || 'Agent')}
          </h1>
          <span class="sb-pill">{isCreating ? 'New Agent' : 'Agent Settings'}</span>
        </div>

        <div class="hdr-right">
          <button
            type="button"
            class="save-settings-btn"
            class:saved={settingsSaved}
            disabled={isCreating && !editName.trim()}
            onclick={() => saveAgentSettings(mainView.kind === 'agent_settings' ? mainView.botId : null)}
          >
            <Check size={13} />
            <span>{isCreating ? 'Create agent' : settingsSaved ? 'Saved' : 'Save changes'}</span>
          </button>
        </div>
      </header>

      <div class="main-scroll">
        <form
          class="settings-wrap"
          onsubmit={(e) => {
            e.preventDefault();
            saveAgentSettings(mainView.kind === 'agent_settings' ? mainView.botId : null);
          }}
        >
          <!-- Identity & Avatar -->
          <div class="settings-card">
            <div class="sc-head">
              <span class="sc-title">Identity & Avatar</span>
              <span class="sc-sub">Customize how this agent appears across threads & tasks</span>
            </div>

            <div class="sc-avatar-row">
              <div class="sc-avatar-preview">
                <BotAvatar shape={editShape} color={editColor} size={52} />
              </div>
              <div class="sc-pickers">
                <div class="picker-group">
                  <span class="field-lbl">Shape</span>
                  <div class="shape-grid">
                    {#each BOT_SHAPES.slice(0, 8) as shape (shape)}
                      <button
                        type="button"
                        class="shape-opt"
                        class:active={editShape === shape}
                        onclick={() => (editShape = shape)}
                        title={shape}
                      >
                        <BotAvatar {shape} color={editColor} size={20} />
                      </button>
                    {/each}
                  </div>
                </div>

                <div class="picker-group">
                  <span class="field-lbl">Color</span>
                  <div class="swatch-grid">
                    {#each BOT_SWATCHES.slice(0, 8) as sw (sw.id)}
                      <button
                        type="button"
                        class="swatch-opt"
                        class:active={editColor.toLowerCase() === sw.hex.toLowerCase()}
                        style:background={sw.hex}
                        onclick={() => (editColor = sw.hex)}
                        aria-label="Color {sw.id}"
                      ></button>
                    {/each}
                  </div>
                </div>
              </div>
            </div>

            <div class="fields-row">
              <label class="field-col">
                <span class="field-lbl">Name</span>
                <input
                  type="text"
                  class="sc-input selectable"
                  placeholder="e.g. Security Auditor"
                  bind:value={editName}
                />
              </label>
              <label class="field-col">
                <span class="field-lbl">Role</span>
                <input
                  type="text"
                  class="sc-input selectable"
                  placeholder="e.g. Security & Compliance"
                  bind:value={editRole}
                />
              </label>
            </div>

            <label class="field-col">
              <span class="field-lbl">Description</span>
              <input
                type="text"
                class="sc-input selectable"
                placeholder="Short summary of what this agent specializes in…"
                bind:value={editDesc}
              />
            </label>
          </div>

          <!-- Model & Workspace -->
          <div class="settings-card">
            <div class="sc-head">
              <span class="sc-title">Model & Workspace</span>
              <span class="sc-sub">Choose which model and working folder this agent uses</span>
            </div>

            <div class="fields-row">
              <label class="field-col">
                <span class="field-lbl">
                  <Cpu size={12} />
                  <span>Model</span>
                </span>
                <select class="sc-input" bind:value={editModel}>
                  <option value="Default (Gemini 4 Flash)">Default (Gemini 4 Flash)</option>
                  <option value="Gemini 4 Neon (High)">Gemini 4 Neon (High)</option>
                  <option value="Gemini 4 Flash">Gemini 4 Flash</option>
                  <option value="Claude Opus 4.6">Claude Opus 4.6</option>
                </select>
              </label>

              <label class="field-col">
                <span class="field-lbl">
                  <FolderOpen size={12} />
                  <span>Working Directory</span>
                </span>
                <input type="text" class="sc-input selectable" bind:value={editWorkingDir} />
              </label>
            </div>
          </div>

          <!-- System Prompt -->
          <div class="settings-card">
            <div class="sc-head">
              <span class="sc-title">System Prompt</span>
              <span class="sc-sub">Instructions that guide how this agent collaborates</span>
            </div>

            <textarea
              class="sc-textarea selectable"
              rows="4"
              placeholder="Instructions that guide how this agent collaborates…"
              bind:value={editPrompt}
            ></textarea>
          </div>
        </form>
      </div>
    {/if}
  </section>

  <!-- Floating Hover Card for Sidebar Thread Agents -->
  {#if hoveredAgent}
    {@const hBot = botById(hoveredAgent.botId)}
    {@const hMeta = getBotStatusMeta(hBot, activeThreadSlug)}
    {@const hTasks = tasks.filter((t) => t.botId === hBot.id && t.threadSlug === activeThreadSlug)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="agent-hover-card"
      role="tooltip"
      style:top="{hoveredAgent.top}px"
      onmouseenter={cancelHideAgentHover}
      onmouseleave={scheduleHideAgentHover}
    >
      <div class="ahc-head">
        <div class="ahc-actor">
          <BotAvatar
            shape={hBot.shape}
            color={hBot.color}
            size={22}
            animate={hMeta.state === 'working' ? 'think' : 'none'}
          />
          <div>
            <div class="ahc-name">{hBot.name}</div>
            <div class="ahc-role">{hBot.roleLabel} · #{activeThreadSlug}</div>
          </div>
        </div>
        <span class="ahc-prog">{hMeta.progress}</span>
      </div>

      <div class="ahc-list">
        {#each hTasks as t (t.id)}
          <div class="ahc-task">
            <div class="ahc-task-top">
              {#if t.status === 'in_progress' && !stopped}
                <span class="ahc-badge work">
                  <TypingDots size={3.5} color="#f59e0b" />
                  <span>Working</span>
                </span>
              {:else if t.status === 'needs_input'}
                <span class="ahc-badge warn">
                  <AlertTriangle size={11} />
                  <span>Needs input</span>
                </span>
              {:else if t.status === 'done'}
                <span class="ahc-badge done">
                  <CheckCircle2 size={11} />
                  <span>Done</span>
                </span>
              {:else}
                <span class="ahc-badge queue">
                  <Circle size={10} />
                  <span>Not picked up</span>
                </span>
              {/if}
            </div>
            <div class="ahc-task-title">{t.title}</div>
            {#if t.status !== 'queued' && t.summary}
              <div class="ahc-task-summary">{t.summary}</div>
            {/if}
          </div>
        {/each}
      </div>

      <div class="ahc-foot">
        <button
          type="button"
          class="ahc-link"
          onclick={() => {
            const id = hBot.id;
            openAgentSettings(id, 'thread_chat', activeThreadSlug);
          }}
        >
          <Settings size={11} />
          <span>Settings</span>
        </button>
        <button
          type="button"
          class="ahc-link"
          onclick={() => {
            const id = hBot.id;
            hoveredAgent = null;
            openAgentsChat(activeThreadSlug, id);
          }}
        >
          <span>Agents Chat</span>
          <ArrowRight size={11} />
        </button>
      </div>
    </div>
  {/if}
</div>

<style>
  .mockup-shell {
    width: 100%;
    height: 100%;
    display: flex;
    overflow: hidden;
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  /* Sidebar */
  .mock-sidebar {
    width: 220px;
    flex-shrink: 0;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border-sidebar);
    display: flex;
    flex-direction: column;
    padding: 14px 10px 12px;
    gap: 15px;
    overflow-y: auto;
  }

  .sb-brand {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 2px 4px;
  }

  .sb-brand-left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .sb-nav-arrows {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .sb-nav-btn {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .sb-nav-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .sb-nav-btn:disabled {
    opacity: 0.32;
    cursor: default;
  }

  .sb-logo {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-strong);
    letter-spacing: -0.01em;
  }

  .sb-pill {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
  }

  .sb-section {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sb-label {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    padding: 0 8px 4px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .sb-item,
  .sb-bot-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
    text-align: left;
  }

  .sb-item:hover,
  .sb-bot-row:hover {
    background: var(--bg-surface);
    color: var(--text-strong);
  }

  .sb-item.active,
  .sb-bot-row.selected {
    background: var(--bg-selected);
    color: var(--text-strong);
    font-weight: 600;
  }

  .sb-item-text,
  .sb-bot-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-badge {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .sb-badge.warn {
    background: rgba(245, 158, 11, 0.16);
    color: #fbbf24;
    border: 1px solid rgba(245, 158, 11, 0.35);
  }

  .sb-dots {
    display: inline-flex;
    align-items: center;
  }

  .sb-warn-dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: #f59e0b;
    flex-shrink: 0;
  }

  .sb-controls {
    margin-top: auto;
    padding: 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .sb-controls-title {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .sb-controls-hint {
    margin: 0;
    font-size: 11px;
    line-height: 1.38;
    color: var(--text-secondary);
  }

  .sb-controls-btns {
    display: flex;
    gap: 6px;
  }

  .ctrl-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 5px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
  }

  .ctrl-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .ctrl-btn.primary {
    flex: 1;
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .ctrl-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  /* Full-Width Workspace Column */
  .thread-col {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-chat);
  }

  .thread-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 20px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .hdr-left {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }

  .hash-badge {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: var(--bg-surface);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .hdr-slug {
    margin: 0;
    font-size: 14.5px;
    font-weight: 700;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .hdr-sub-inline {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .hdr-title-strong {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
  }

  .active-badge {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
    color: #22c55e;
  }

  .back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }

  .back-btn:hover {
    background: var(--bg-surface-hover);
  }

  .thread-tag-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
  }

  .thread-tag-pill:hover {
    color: var(--text-strong);
  }

  .hdr-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .hdr-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
  }

  .hdr-pill:hover {
    background: var(--bg-surface-hover);
  }

  .hdr-pill.has-warn {
    border-color: rgba(245, 158, 11, 0.36);
    background: rgba(245, 158, 11, 0.1);
    color: #fbbf24;
  }

  .hdr-count {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
  }

  .stop-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 8px;
    border: 1px solid rgba(239, 68, 68, 0.35);
    background: rgba(239, 68, 68, 0.12);
    color: #f87171;
    font-size: 11.5px;
    font-weight: 600;
  }

  /* Card View Header Navigation */
  .seg-toggle {
    display: inline-flex;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .seg-opt {
    padding: 3px 9px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .seg-opt.active {
    background: var(--bg-selected);
    color: var(--text-strong);
    font-weight: 600;
  }

  .nav-counter {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .nav-arrows {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .nav-step-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }

  .nav-step-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .nav-step-btn.primary {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .nav-step-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  /* Scroll & Stream */
  .main-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 24px 16px;
  }

  .main-stream,
  .focus-wrap {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  /* Full-Width Card Focus */
  .focus-card {
    padding: 16px 18px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .focus-card.is-decision {
    border-color: rgba(245, 158, 11, 0.42);
    border-left: 3px solid #f59e0b;
  }

  .focus-card.is-resolved,
  .focus-card.is-outcome {
    border-color: rgba(34, 197, 94, 0.34);
    border-left: 3px solid #22c55e;
  }

  .focus-title {
    margin: 0;
    font-size: 15.5px;
    font-weight: 700;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .focus-body {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  .card-thread-chip {
    font-size: 11px;
    font-weight: 500;
    padding: 1.5px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .resolved-action-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .next-action-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 8px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
  }

  .slack-divider {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    margin-top: 2px;
  }

  .sd-line {
    flex: 1;
    height: 1px;
    background: var(--border-subtle);
  }

  .focus-replies {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .tp-reply-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .tp-reply-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .tp-reply-head {
    display: flex;
    align-items: baseline;
    gap: 7px;
  }

  .tp-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tp-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .tp-reply-text {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .use-answer-btn {
    align-self: flex-start;
    margin-top: 4px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: 7px;
    border: 1px solid rgba(34, 197, 94, 0.34);
    background: rgba(34, 197, 94, 0.12);
    color: #22c55e;
    font-size: 11.5px;
    font-weight: 600;
  }

  .tp-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 6px 2px;
  }

  .focus-suggestions {
    padding: 9px 24px;
    border-top: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.015);
    flex-shrink: 0;
  }

  .focus-suggestions-inner {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .ts-label {
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    margin-right: 4px;
  }

  .ts-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .choice-chip {
    padding: 5px 11px;
    border-radius: 8px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
  }

  .choice-chip:hover {
    border-color: var(--accent-color);
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  /* Main Chat Stream Cards */
  .chat-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 4px 6px;
    border-radius: 10px;
  }

  .user-av {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    background: var(--bg-surface-active);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 700;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .user-av.sm {
    width: 22px;
    height: 22px;
    border-radius: 7px;
    font-size: 9.5px;
  }

  .user-av.sm.lg {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    font-size: 10.5px;
  }

  .chat-body {
    flex: 1;
    min-width: 0;
  }

  .speaker-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 2px;
  }

  .speaker-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .msg-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .hover-thread-btn {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 6px;
    font-size: 11px;
    color: var(--text-secondary);
    opacity: 0;
    transition: opacity 0.12s ease, background-color 0.12s ease;
  }

  .chat-row:hover .hover-thread-btn {
    opacity: 1;
  }

  .hover-thread-btn:hover {
    background: var(--bg-surface);
    color: var(--accent-color);
  }

  .msg-prose {
    font-size: 13.5px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .clickable-card {
    cursor: pointer;
    transition: border-color 0.14s ease, background-color 0.14s ease;
  }

  .clickable-card:hover {
    background: #232326;
  }

  .big-card {
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .big-card.is-outcome {
    border-color: rgba(34, 197, 94, 0.34);
    border-left: 3px solid #22c55e;
  }

  .big-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .big-actor {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .actor-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .kind-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1.5px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-color);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }

  .kind-pill.outcome {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.3);
  }

  .big-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .big-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .expand-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .detail-pre {
    margin: 2px 0 0;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-sans);
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
    white-space: pre-wrap;
  }

  .slack-reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-top: 2px;
    padding: 6px 8px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid transparent;
    transition: border-color 0.12s ease, background-color 0.12s ease;
  }

  .slack-reply-bar.compact {
    width: 100%;
    margin-top: 7px;
  }

  .clickable-card:hover .slack-reply-bar,
  .slack-reply-bar:hover {
    background: rgba(255, 255, 255, 0.05);
    border-color: var(--border-subtle);
  }

  .srb-left {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .srb-avatars {
    display: inline-flex;
    align-items: center;
  }

  .srb-av {
    display: inline-flex;
    margin-left: -4px;
  }

  .srb-av:first-child {
    margin-left: 0;
  }

  .srb-count {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .srb-last {
    font-size: 11px;
    color: var(--text-muted);
  }

  .srb-cta {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  /* Decision Card */
  .decision-card {
    padding: 13px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid rgba(245, 158, 11, 0.42);
    border-left: 3px solid #f59e0b;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .decision-card.resolved {
    border-color: rgba(34, 197, 94, 0.3);
    border-left-color: #22c55e;
  }

  .dec-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .dec-badge.warn {
    color: #fbbf24;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.34);
  }

  .dec-badge.ok {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .dec-question {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.4;
  }

  .dec-context {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .dec-resolved-line {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: #22c55e;
  }

  .live-typing-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 2px;
    color: var(--text-secondary);
    font-size: 12px;
  }

  .live-typing-name {
    font-weight: 600;
    color: var(--text-secondary);
  }

  /* Bottom Composer */
  .composer-wrap {
    padding: 10px 24px 14px;
    flex-shrink: 0;
  }

  .composer-pill {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px 7px 14px;
    border-radius: 14px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
  }

  .composer-input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 13.5px;
    outline: none;
  }

  .send-btn {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    background: var(--accent-color);
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .send-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

  /* Agents Chat & Filter Pills */
  .filter-pills {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .global-filter-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 9px 20px;
    border-bottom: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.015);
    overflow-x: auto;
    flex-shrink: 0;
  }

  .ap-filter-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .ap-filter-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .ap-msg {
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .ap-msg-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ap-trail {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .ap-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .ap-time {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .ap-tag {
    align-self: flex-start;
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-secondary);
  }

  .ap-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
    white-space: pre-wrap;
  }

  .ap-live {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  /* Global All Agents Grid */
  .global-agents-grid {
    max-width: 980px;
    margin: 0 auto;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 14px;
  }

  .global-agents-grid.single {
    max-width: 780px;
    grid-template-columns: 1fr;
  }

  .agent-global-card {
    padding: 13px 14px;
    border-radius: 13px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .agc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .agc-actor-btn {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    flex: 1;
    text-align: left;
    padding: 4px 6px;
    margin: -4px -6px;
    border-radius: 9px;
    transition: background-color 0.14s ease;
  }

  .agc-actor-btn:hover {
    background: var(--bg-surface-hover);
  }

  .agc-actor-copy {
    min-width: 0;
    flex: 1;
  }

  .agc-name {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
    line-height: 1.2;
  }

  .agc-edit-cue {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 10.5px;
    font-weight: 600;
    padding: 1.5px 6px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-muted);
    transition: color 0.14s ease, background-color 0.14s ease;
  }

  .agc-actor-btn:hover .agc-edit-cue {
    color: var(--accent-color);
    background: var(--accent-soft);
  }

  .agc-role {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .agc-tasks {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .agc-task-item {
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
  }

  .agc-task-btn {
    width: 100%;
    padding: 8px 10px;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .agc-task-btn:hover {
    background: rgba(255, 255, 255, 0.03);
  }

  .agc-task-top {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .agc-task-state {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .agc-task-title {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .agc-task-summary {
    font-size: 11.5px;
    color: var(--text-secondary);
    padding-left: 19px;
  }

  .agc-task-detail {
    padding: 8px 10px 10px 29px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .agc-task-detail p {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .agc-task-links {
    display: flex;
    align-items: center;
    gap: 14px;
  }

  .td-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .td-link:hover {
    text-decoration: underline;
  }

  /* Action Cards Inbox */
  .ac-section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    margin-top: 4px;
  }

  /* Agent Hover Tasks Card */
  .agent-hover-card {
    position: fixed;
    left: 228px;
    width: 310px;
    z-index: 400;
    border-radius: 12px;
    background: #1b1b1e;
    border: 1px solid var(--border-medium);
    box-shadow: 0 18px 42px rgba(0, 0, 0, 0.58);
    padding: 11px 12px;
    display: flex;
    flex-direction: column;
    gap: 9px;
    animation: fade-in 0.1s ease-out;
  }

  .ahc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-bottom: 7px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .ahc-actor {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .ahc-name {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--text-strong);
    line-height: 1.2;
  }

  .ahc-role {
    font-size: 11px;
    color: var(--text-muted);
  }

  .ahc-prog {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .ahc-list {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .ahc-task {
    padding: 7px 9px;
    border-radius: 9px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .ahc-task-top {
    display: flex;
    align-items: center;
  }

  .ahc-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11px;
    font-weight: 600;
  }

  .ahc-badge.work,
  .ahc-badge.warn {
    color: #fbbf24;
  }

  .ahc-badge.done {
    color: #22c55e;
  }

  .ahc-badge.queue {
    color: var(--text-muted);
  }

  .ahc-task-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.35;
  }

  .ahc-task-summary {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.35;
  }

  .ahc-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .ahc-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-color);
  }

  .ahc-link:hover {
    text-decoration: underline;
  }

  /* Agent Settings View */
  .new-agent-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 8px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
  }

  .new-agent-btn:hover {
    filter: brightness(1.08);
  }

  .save-settings-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 13px;
    border-radius: 8px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
    transition: background-color 0.15s ease;
  }

  .save-settings-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .save-settings-btn.saved {
    background: #22c55e;
  }

  .settings-wrap {
    max-width: 720px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .settings-card {
    padding: 16px 18px;
    border-radius: 13px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 13px;
  }

  .sc-head {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sc-title {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
  }

  .sc-sub {
    font-size: 12px;
    color: var(--text-muted);
  }

  .sc-avatar-row {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
  }

  .sc-avatar-preview {
    width: 72px;
    height: 72px;
    border-radius: 16px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .sc-pickers {
    display: flex;
    flex-direction: column;
    gap: 9px;
    flex: 1;
    min-width: 240px;
  }

  .picker-group {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .shape-grid,
  .swatch-grid {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .shape-opt {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .shape-opt.active {
    border-color: var(--accent-color);
    background: var(--accent-soft);
  }

  .swatch-opt {
    width: 22px;
    height: 22px;
    border-radius: 999px;
    border: 2px solid transparent;
  }

  .swatch-opt.active {
    border-color: #ffffff;
    box-shadow: 0 0 0 2px var(--accent-color);
  }

  .fields-row {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .field-col {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .field-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .sc-input,
  .sc-textarea {
    width: 100%;
    padding: 8px 10px;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
  }

  .sc-input:focus,
  .sc-textarea:focus {
    border-color: var(--accent-color);
  }

  .sc-textarea {
    resize: vertical;
    line-height: 1.48;
  }
</style>
