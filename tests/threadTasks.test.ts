import { describe, expect, test } from 'bun:test';
import { deriveThreadTasks } from '../src/lib/threadTasks';
import type {
  Bot,
  ThreadMessage,
  ThreadParticipant,
  ThreadWorkflow,
  WorkingBot
} from '../src/lib/types';

const participants: ThreadParticipant[] = [
  {
    bot_id: 'bot-builder',
    name: 'Builder',
    shape: 'hexagon',
    color: '#22c55e',
    role: 'specialist',
    provider: 'antigravity',
    is_lead: false,
    joined_at: '2026-12-06T10:00:00Z'
  },
  {
    bot_id: 'bot-lead',
    name: 'Tech Lead',
    shape: 'star',
    color: '#3b82f6',
    role: 'chief_of_staff',
    provider: 'antigravity',
    is_lead: true,
    joined_at: '2026-12-06T10:00:00Z'
  },
  {
    bot_id: 'bot-qa',
    name: 'QA Reviewer',
    shape: 'circle',
    color: '#f59e0b',
    role: 'specialist',
    provider: 'antigravity',
    is_lead: false,
    joined_at: '2026-12-06T10:00:00Z'
  }
];

function makeMsg(overrides: Partial<ThreadMessage>): ThreadMessage {
  return {
    id: overrides.id ?? 'msg-1',
    thread_id: 'thread-1',
    sender_type: 'bot',
    sender_bot_id: 'bot-builder',
    sender_name: 'Builder',
    sender_shape: 'hexagon',
    sender_color: '#22c55e',
    sender_provider: 'antigravity',
    content: '',
    reply_to_id: null,
    mentions: [],
    attachments: [],
    reactions: [],
    metadata: null,
    request_id: '',
    created_at: '2026-12-06T12:00:00Z',
    ...overrides
  };
}

describe('deriveThreadTasks', () => {
  test('returns empty list for plain conversational threads', () => {
    const messages = [
      makeMsg({ id: 'm1', sender_type: 'user', sender_bot_id: null, sender_name: 'Leon', content: 'Hello team' }),
      makeMsg({ id: 'm2', content: 'Hi Leon! How can we help?' })
    ];
    expect(deriveThreadTasks(messages, [], participants)).toEqual([]);
  });

  test('maps handoff_pickup statuses, strips ACP markers, and sorts by priority then recency', () => {
    const messages: ThreadMessage[] = [
      makeMsg({
        id: 'h-done-old',
        sender_bot_id: 'bot-lead',
        sender_name: 'Tech Lead',
        created_at: '2026-12-06T12:01:00Z',
        request_id: 'req-1',
        metadata: {
          kind: 'handoff_pickup',
          status: 'completed',
          to_bot_id: 'bot-lead',
          to_bot_name: 'Tech Lead',
          task_summary: '_[Thinking...]_ Draft API contract',
          outcome_summary: 'API contract finalized with schemas'
        }
      }),
      makeMsg({
        id: 'h-done-new',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        created_at: '2026-12-06T12:05:00Z',
        request_id: 'req-2',
        metadata: {
          kind: 'handoff_pickup',
          status: 'completed',
          to_bot_id: 'bot-builder',
          to_bot_name: 'Builder',
          task_summary: '',
          outcome_summary: '_[Using tool: write_file]_ Built parser module'
        }
      }),
      makeMsg({
        id: 'h-failed',
        sender_bot_id: 'bot-qa',
        sender_name: 'QA Reviewer',
        created_at: '2026-12-06T12:03:00Z',
        request_id: 'req-3',
        metadata: {
          kind: 'handoff_pickup',
          status: 'cancelled',
          to_bot_id: 'bot-qa',
          to_bot_name: 'QA Reviewer',
          task_summary: 'Run flaky integration suite'
        }
      }),
      makeMsg({
        id: 'h-blocked',
        sender_bot_id: 'bot-lead',
        sender_name: 'Tech Lead',
        created_at: '2026-12-06T12:04:00Z',
        request_id: 'req-4',
        metadata: {
          kind: 'handoff_pickup',
          status: 'blocked',
          to_bot_id: 'bot-lead',
          to_bot_name: 'Tech Lead',
          task_summary: 'Confirm OAuth redirect URI'
        }
      }),
      makeMsg({
        id: 'h-running',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        created_at: '2026-12-06T12:06:00Z',
        request_id: 'req-5',
        metadata: {
          kind: 'handoff_pickup',
          status: 'in_progress',
          to_bot_id: 'bot-builder',
          to_bot_name: 'Builder',
          task_summary: '_[Using tool: edit_file]_ Wire Tasks card into ThreadPane'
        }
      })
    ];

    const tasks = deriveThreadTasks(messages, [], participants);
    expect(tasks.map((t) => [t.messageId, t.status])).toEqual([
      ['h-running', 'in_progress'],
      ['h-blocked', 'needs_input'],
      ['h-failed', 'failed'],
      ['h-done-new', 'done'],
      ['h-done-old', 'done']
    ]);

    expect(tasks[0].title).toBe('Wire Tasks card into ThreadPane');
    expect(tasks[0].botShape).toBe('hexagon');
    expect(tasks[0].botColor).toBe('#22c55e');
    expect(tasks[3].title).toBe('Built parser module');
    expect(tasks[4].title).toBe('Draft API contract');
    expect(tasks[4].detail).toBe('API contract finalized with schemas');

    const doneCount = tasks.filter((t) => t.status === 'done').length;
    expect(doneCount).toBe(2);
    expect(tasks.length).toBe(5);
  });

  test('includes status_update tasks and skips turns already covered by handoff_pickup with same request_id', () => {
    const messages: ThreadMessage[] = [
      makeMsg({
        id: 'h1',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        request_id: 'req-shared',
        created_at: '2026-12-06T12:00:00Z',
        metadata: {
          kind: 'handoff_pickup',
          status: 'completed',
          to_bot_id: 'bot-builder',
          to_bot_name: 'Builder',
          task_summary: 'Implement login handler'
        }
      }),
      // Duplicate turn for same bot + same request_id -> should be skipped
      makeMsg({
        id: 's-dup',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        request_id: 'req-shared',
        created_at: '2026-12-06T12:00:30Z',
        metadata: {
          kind: 'status_update',
          status: 'completed',
          summary: 'Implement login handler'
        }
      }),
      // Independent status_update -> should be included and deduplicated by (botId, request_id)
      makeMsg({
        id: 's-qa-early',
        sender_bot_id: 'bot-qa',
        sender_name: 'QA Reviewer',
        request_id: 'req-qa',
        created_at: '2026-12-06T12:01:00Z',
        metadata: {
          kind: 'status_update',
          status: 'working',
          summary: 'Checking accessibility tree'
        }
      }),
      makeMsg({
        id: 's-qa-final',
        sender_bot_id: 'bot-qa',
        sender_name: 'QA Reviewer',
        request_id: 'req-qa',
        created_at: '2026-12-06T12:02:00Z',
        metadata: {
          kind: 'status_update',
          status: 'needs_input',
          summary: 'Need confirmation on keyboard shortcut'
        }
      }),
      makeMsg({
        id: 's-fail',
        sender_bot_id: 'bot-lead',
        sender_name: 'Tech Lead',
        request_id: 'req-lead-fail',
        created_at: '2026-12-06T12:01:30Z',
        metadata: {
          kind: 'status_update',
          status: 'failed',
          summary: 'Migration dry-run failed'
        }
      })
    ];

    const tasks = deriveThreadTasks(messages, [], participants);
    expect(tasks.map((t) => [t.messageId, t.status, t.title])).toEqual([
      ['s-qa-final', 'needs_input', 'Need confirmation on keyboard shortcut'],
      ['s-fail', 'failed', 'Migration dry-run failed'],
      ['h1', 'done', 'Implement login handler']
    ]);
  });

  test('merges live workingBots: upgrades generic in_progress title and prepends missing live bots', () => {
    const messages: ThreadMessage[] = [
      makeMsg({
        id: 'h-generic',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        created_at: '2026-12-06T12:00:00Z',
        metadata: {
          kind: 'handoff_pickup',
          status: 'in_progress',
          to_bot_id: 'bot-builder',
          to_bot_name: 'Builder',
          task_summary: 'Working on task'
        }
      }),
      makeMsg({
        id: 'h-specific',
        sender_bot_id: 'bot-lead',
        sender_name: 'Tech Lead',
        created_at: '2026-12-06T12:01:00Z',
        metadata: {
          kind: 'handoff_pickup',
          status: 'in_progress',
          to_bot_id: 'bot-lead',
          to_bot_name: 'Tech Lead',
          task_summary: 'Reviewing PR architecture'
        }
      })
    ];

    const workingBots: WorkingBot[] = [
      {
        id: 'bot-builder',
        bot_id: 'bot-builder',
        name: 'Builder',
        shape: 'hexagon',
        color: '#22c55e',
        provider: 'antigravity',
        status: 'working',
        activity: 'Implementing ThreadTasksCard.svelte'
      },
      {
        id: 'bot-lead',
        bot_id: 'bot-lead',
        name: 'Tech Lead',
        shape: 'star',
        color: '#3b82f6',
        provider: 'antigravity',
        status: 'working',
        activity: 'Reading diff'
      },
      {
        id: 'bot-qa',
        bot_id: 'bot-qa',
        name: 'QA Reviewer',
        shape: 'circle',
        color: '#f59e0b',
        provider: 'antigravity',
        status: 'working',
        activity: null
      },
      // Duplicate live entry for bot-qa should deduplicate
      {
        id: 'bot-qa',
        bot_id: 'bot-qa',
        name: 'QA Reviewer',
        shape: 'circle',
        color: '#f59e0b',
        provider: 'antigravity',
        status: 'working',
        activity: null
      }
    ];

    const tasks = deriveThreadTasks(messages, workingBots, participants);
    expect(tasks.length).toBe(3);

    const qaLive = tasks.find((t) => t.botId === 'bot-qa')!;
    expect(qaLive.status).toBe('in_progress');
    expect(qaLive.title).toBe('Working in thread…');
    expect(qaLive.messageId).toBeUndefined();
    // Prepended live task should sort at the top (most recent in_progress)
    expect(tasks[0].botId).toBe('bot-qa');

    const builderTask = tasks.find((t) => t.botId === 'bot-builder')!;
    expect(builderTask.title).toBe('Implementing ThreadTasksCard.svelte');
    expect(builderTask.messageId).toBe('h-generic');

    // Specific existing title should be preserved
    const leadTask = tasks.find((t) => t.botId === 'bot-lead')!;
    expect(leadTask.title).toBe('Reviewing PR architecture');
    expect(leadTask.messageId).toBe('h-specific');
  });

  test('uses workflow.tasks in exact logical plan order without reshuffling completed items', () => {
    const workflow: ThreadWorkflow = {
      stage: 'implementing',
      goal: 'Build a 25:00 focus timer widget',
      context_summary: '',
      difficulty: 'moderate',
      risk: 'low',
      needs_grill: true,
      rationale: '',
      recommended_team_id: null,
      recommended_team_name: null,
      recommended_bot_ids: [],
      recommended_bot_names: [],
      team_applied: true,
      spec_markdown: '',
      spec_message_id: null,
      spec_approved_at: null,
      updated_at: '2026-12-06T12:10:00Z',
      tasks: [
        {
          id: 'task-1',
          title: 'Clarify key decisions & lock spec',
          status: 'done',
          owner_bot_id: 'bot-lead',
          owner_bot_name: 'Tech Lead'
        },
        {
          id: 'task-2',
          title: 'Implement countdown state & UI',
          status: 'in_progress',
          owner_bot_id: 'bot-builder',
          owner_bot_name: 'Builder'
        },
        {
          id: 'task-3',
          title: 'Verify keyboard accessibility & edge cases',
          status: 'pending',
          owner_bot_id: 'bot-qa',
          owner_bot_name: 'QA Reviewer'
        }
      ]
    };

    const messages: ThreadMessage[] = [
      makeMsg({
        id: 'm-lead-1',
        sender_bot_id: 'bot-lead',
        sender_name: 'Tech Lead',
        created_at: '2026-12-06T12:01:00Z',
        content: 'Spec locked.'
      }),
      makeMsg({
        id: 'm-builder-1',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        created_at: '2026-12-06T12:04:00Z',
        metadata: {
          kind: 'handoff_pickup',
          status: 'in_progress',
          to_bot_id: 'bot-builder',
          to_bot_name: 'Builder',
          task_summary: 'Raw handoff chatter that should NOT replace high-level tasks'
        }
      }),
      makeMsg({
        id: 'm-builder-2',
        sender_bot_id: 'bot-builder',
        sender_name: 'Builder',
        created_at: '2026-12-06T12:06:00Z',
        content: 'Implemented countdown controls.'
      })
    ];

    const tasks = deriveThreadTasks(messages, [], participants, workflow);
    expect(tasks.map((t) => [t.id, t.status, t.title])).toEqual([
      ['task-1', 'done', 'Clarify key decisions & lock spec'],
      ['task-2', 'in_progress', 'Implement countdown state & UI'],
      ['task-3', 'pending', 'Verify keyboard accessibility & edge cases']
    ]);
    // Links each task to owner's latest message for click-to-jump
    expect(tasks[0].messageId).toBe('m-lead-1');
    expect(tasks[1].messageId).toBe('m-builder-2');
    expect(tasks[2].messageId).toBeUndefined();
    // Resolves bot avatar identity from participants
    expect(tasks[0].botShape).toBe('star');
    expect(tasks[1].botColor).toBe('#22c55e');
    expect(tasks[2].botColor).toBe('#f59e0b');
  });

  test('overlays live workingBots onto pending workflow tasks and updates tooltip detail', () => {
    const extraBots: Bot[] = [
      {
        id: 'bot-qa',
        name: 'QA Reviewer',
        shape: 'circle',
        color: '#f59e0b',
        description: '',
        system_prompt: '',
        role: 'specialist',
        provider: 'antigravity',
        model: null,
        working_dir: null,
        is_private: true,
        pinned: false,
        section: null,
        hidden: false,
        unread_count: 0,
        voice: '',
        voice_speed: '1.0x',
        language: 'Auto-detect',
        computer_status: 'asleep',
        last_message_preview: '',
        last_message_at: '',
        created_at: '',
        updated_at: ''
      }
    ];

    const workflow: ThreadWorkflow = {
      stage: 'implementing',
      goal: 'Ship focus timer',
      context_summary: '',
      difficulty: 'simple',
      risk: 'low',
      needs_grill: false,
      rationale: '',
      recommended_team_id: null,
      recommended_team_name: null,
      recommended_bot_ids: [],
      recommended_bot_names: [],
      team_applied: true,
      spec_markdown: '',
      spec_message_id: null,
      spec_approved_at: null,
      updated_at: '2026-12-06T12:15:00Z',
      tasks: [
        {
          id: 'task-1',
          title: 'Plan approach for Focus Timer',
          status: 'done',
          owner_bot_id: 'bot-lead',
          owner_bot_name: 'Tech Lead'
        },
        {
          id: 'task-2',
          title: 'Implement Focus Timer',
          status: 'pending',
          owner_bot_id: 'bot-builder',
          owner_bot_name: 'Builder'
        },
        {
          id: 'task-3',
          title: 'Add sound chime',
          status: 'pending',
          owner_bot_id: 'bot-builder',
          owner_bot_name: 'Builder'
        },
        {
          id: 'task-4',
          title: 'Verify & review outcome',
          status: 'pending',
          owner_bot_id: 'bot-qa',
          owner_bot_name: 'QA Reviewer'
        }
      ]
    };

    const workingBots: WorkingBot[] = [
      {
        id: 'bot-builder',
        bot_id: 'bot-builder',
        name: 'Builder',
        shape: 'hexagon',
        color: '#22c55e',
        provider: 'antigravity',
        status: 'working',
        activity: 'Editing FocusTimer.svelte'
      }
    ];

    // QA Reviewer not yet in participants, resolved via allBots fallback
    const subsetParticipants = participants.filter((p) => p.bot_id !== 'bot-qa');
    const tasks = deriveThreadTasks([], workingBots, subsetParticipants, workflow, extraBots);

    expect(tasks.map((t) => [t.id, t.status])).toEqual([
      ['task-1', 'done'],
      ['task-2', 'in_progress'],
      ['task-3', 'pending'],
      ['task-4', 'pending']
    ]);
    // Only the FIRST pending task for Builder is promoted to live in_progress with activity detail
    expect(tasks[1].detail).toBe('Editing FocusTimer.svelte');
    expect(tasks[2].status).toBe('pending');
    expect(tasks[3].botShape).toBe('circle');
    expect(tasks[3].botColor).toBe('#f59e0b');
  });
});
