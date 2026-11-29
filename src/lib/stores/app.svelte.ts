import { api, initApiBase } from '../api';
import type {
  AppSettings,
  Attachment,
  Bot,
  BotMember,
  ComputerStateResponse,
  Connector,
  IntegrationsStatusResponse,
  LibraryResponse,
  MacAppStatus,
  Message,
  Routine,
  Skill,
  TeachTaskReq,
  Thread,
  ThreadMessage,
  VaultEntry
} from '../types';

export interface CreateBotExtras {
  description?: string;
  system_prompt?: string;
  role?: string;
  provider?: string | null;
  model?: string | null;
  working_dir?: string | null;
}

export interface ThreadThinkingBot {
  bot_id: string;
  bot_name: string;
  bot_shape: string;
  bot_color: string;
  bot_provider: string | null;
}

export class AppStore {
  ready = $state(false);
  activeView = $state<'bot' | 'thread'>('bot');
  bots = $state<Bot[]>([]);
  activeBotId = $state<string | null>(null);
  messages = $state<Message[]>([]);
  routines = $state<Routine[]>([]);
  skills = $state<Skill[]>([]);
  botConnectors = $state<Connector[]>([]);
  globalConnectors = $state<Connector[]>([]);
  botVault = $state<VaultEntry[]>([]);
  allVault = $state<VaultEntry[]>([]);
  library = $state<LibraryResponse>({ private_files: [], bot_files: [] });

  // Threads & Integrations state
  threads = $state<Thread[]>([]);
  activeThreadId = $state<string | null>(null);
  threadMessages = $state<ThreadMessage[]>([]);
  threadInfoOpen = $state(false);
  createThreadOpen = $state(false);
  deleteThreadTarget = $state<Thread | null>(null);
  integrationStatus = $state<IntegrationsStatusResponse | null>(null);
  activeThreadThinkingBot = $state<ThreadThinkingBot | null>(null);
  activeThreadStreamingText = $state('');
  threadReplyTo = $state<ThreadMessage | null>(null);
  threadPendingAttachments = $state<Attachment[]>([]);
  summarizingThread = $state(false);

  settings = $state<AppSettings>({
    user_name: 'Leon Dixon',
    user_email: 'leon@clankers.local',
    user_initials: 'LD',
    theme: 'Follow system',
    accent: 'Bot color',
    language: 'Follow system',
    spellcheck: true,
    send_with_cmd_enter: false,
    microphone: 'System default',
    hardware_acceleration: true,
    execution_mode: 'Ask every time',
    route_traffic: true,
    read_texts: false,
    send_texts: false,
    provider: 'local_smart',
    model: 'grok-3-mini',
    api_key: '',
    base_url: '',
    claude_cli_path: 'claude',
    claude_working_dir: '',
    claude_permission_mode: 'default',
    antigravity_mode: 'acp',
    antigravity_cli_path: 'agy',
    antigravity_address: '',
    antigravity_token: '',
    antigravity_model: 'flash',
    weekly_usage_pct: 1,
    messages_sent: 4
  });

  // Streaming & animation state
  thinkingBotId = $state<string | null>(null);
  onboardingBotId = $state<string | null>(null);
  streamingText = $state('');
  happyBotId = $state<string | null>(null);
  private happyTimer: ReturnType<typeof setTimeout> | null = null;

  // Layout & Drawer / Modal state
  inspectorOpen = $state(false);
  inspectorTab = $state<'activity' | 'library'>('activity');
  botSettingsOpen = $state(false);
  botSettingsTab = $state<'about' | 'general' | 'knowledge'>('general');

  createBotOpen = $state(false);
  searchOpen = $state(false);
  connectAppsOpen = $state(false);
  settingsOpen = $state(false);
  settingsTab = $state<'general' | 'models' | 'computer' | 'permissions' | 'vault' | 'usage' | 'updates'>('general');
  shortcutsOpen = $state(false);
  voiceOverlayOpen = $state(false);
  deleteTarget = $state<Bot | null>(null);
  lightboxAttachment = $state<Attachment | null>(null);

  // Computer, Teach, Team Bots, Members, Hidden Bots, macOS, Dictation & Polling
  computerModalOpen = $state(false);
  teachTaskOpen = $state(false);
  teamBotsOpen = $state(false);
  botMembers = $state<BotMember[]>([]);
  computerState = $state<ComputerStateResponse | null>(null);
  hiddenBots = $state<Bot[]>([]);
  macAppStatus = $state<MacAppStatus[]>([]);
  dictationTriggerCount = $state(0);
  pendingApprovalsCount = $state(0);
  lastPollTime = $state<string>(new Date().toISOString());

  // Composer state
  replyTo = $state<Message | null>(null);
  pendingAttachments = $state<Attachment[]>([]);
  unreadBannerCount = $state(0);

  // Toast
  toastText = $state<string | null>(null);
  private toastTimer: ReturnType<typeof setTimeout> | null = null;

  activeBot = $derived.by(() => {
    if (!this.activeBotId) return this.bots[0] ?? null;
    return this.bots.find((b) => b.id === this.activeBotId) ?? this.bots[0] ?? null;
  });

  chiefOfStaffBot = $derived.by(
    () => this.bots.find((b) => b.role === 'chief_of_staff') ?? null
  );

  specialistBots = $derived.by(() =>
    this.bots.filter((b) => b.role !== 'chief_of_staff')
  );

  activeThread = $derived.by(() => {
    if (!this.activeThreadId) return null;
    return this.threads.find((t) => t.id === this.activeThreadId) ?? null;
  });

  hasOpenCard = $derived.by(() =>
    this.messages.some((m) => m.card && !m.card.dismissed && m.card.answered_index === null)
  );

  showToast(text: string) {
    this.toastText = text;
    if (this.toastTimer) clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => {
      this.toastText = null;
    }, 2400);
  }

  triggerHappyEyes(botId: string) {
    this.happyBotId = botId;
    if (this.happyTimer) clearTimeout(this.happyTimer);
    this.happyTimer = setTimeout(() => {
      if (this.happyBotId === botId) this.happyBotId = null;
    }, 3200);
  }

  async init() {
    await initApiBase();
    const [bots, threads, settings, connectors, vault, integrationStatus] = await Promise.all([
      api.listBots(),
      api.listThreads().catch(() => [] as Thread[]),
      api.getSettings(),
      api.listConnectors(),
      api.listVault(),
      api.getIntegrationsStatus().catch(() => null)
    ]);
    this.bots = bots;
    this.threads = threads;
    this.settings = { ...this.settings, ...settings };
    this.globalConnectors = connectors;
    this.allVault = vault;
    this.integrationStatus = integrationStatus;

    this.loadHiddenBots().catch(() => {});
    this.loadMacStatus().catch(() => {});

    const params = new URLSearchParams(window.location.search);
    const paramBot = params.get('botId');
    const paramThread = params.get('threadId');
    if (paramThread && threads.some((t) => t.id === paramThread)) {
      await this.selectThread(paramThread);
    } else {
      const initial =
        (paramBot && bots.find((b) => b.id === paramBot)?.id) ||
        this.chiefOfStaffBot?.id ||
        bots[0]?.id ||
        null;

      if (initial) {
        await this.selectBot(initial);
      }
    }
    this.ready = true;
  }

  async refreshIntegrationStatus() {
    try {
      this.integrationStatus = await api.getIntegrationsStatus();
    } catch {
      // keep previous status if backend unreachable
    }
  }

  async refreshBots() {
    this.bots = await api.listBots();
  }

  async selectBot(id: string) {
    this.activeView = 'bot';
    this.activeBotId = id;
    this.botSettingsOpen = false;
    this.threadInfoOpen = false;
    this.replyTo = null;
    this.pendingAttachments = [];
    this.streamingText = '';

    const bot = this.bots.find((b) => b.id === id);
    this.unreadBannerCount = bot?.unread_count ?? 0;

    const [messages, routines, skills, library, botConnectors, botVault, botMembers, computerState] =
      await Promise.all([
        api.listMessages(id),
        api.listRoutines(id),
        api.listSkills(id),
        api.getLibrary(id),
        api.listBotConnectors(id),
        api.listVault(id),
        api.listBotMembers(id).catch(() => [] as BotMember[]),
        api.getComputerState(id).catch(() => null)
      ]);

    if (this.activeBotId !== id) return;
    this.messages = messages;
    this.routines = routines;
    this.skills = skills;
    this.library = library;
    this.botConnectors = botConnectors;
    this.botVault = botVault;
    this.botMembers = botMembers;
    this.computerState = computerState;
    if (computerState) {
      this.pendingApprovalsCount = computerState.pending_count;
    }

    if (bot && bot.unread_count > 0) {
      const updated = await api.updateBot(id, { unread_count: 0 });
      this.patchBotInList(updated);
    }
  }

  patchBotInList(updated: Bot) {
    const idx = this.bots.findIndex((b) => b.id === updated.id);
    if (idx >= 0) {
      this.bots[idx] = updated;
    } else {
      this.bots = [updated, ...this.bots];
    }
    // Keep pinned first, then most recent last_message_at
    this.bots = [...this.bots].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      return b.last_message_at.localeCompare(a.last_message_at);
    });
  }

  async createBot(name: string, shape: string, color: string, extra?: CreateBotExtras) {
    const bot = await api.createBot({ name, shape, color, ...(extra || {}) });
    this.bots = [bot, ...this.bots];
    this.createBotOpen = false;
    this.activeView = 'bot';
    this.activeBotId = bot.id;
    this.botSettingsOpen = false;
    this.inspectorOpen = false;
    this.threadInfoOpen = false;
    this.messages = [];
    this.routines = [];
    this.skills = [];
    this.botConnectors = [];
    this.botVault = [];
    this.library = { private_files: [], bot_files: [] };
    this.unreadBannerCount = 0;

    // Trigger authentic onboarding stream (pulsing dot -> greeting -> interactive card)
    this.onboardingBotId = bot.id;
    this.thinkingBotId = bot.id;
    this.streamingText = '';

    try {
      await api.streamSse(`/api/bots/${bot.id}/onboarding/stream`, {}, (ev) => {
        if (this.activeBotId !== bot.id) return;
        if (ev.type === 'delta') {
          this.streamingText += ev.text;
        } else if (ev.type === 'done') {
          this.streamingText = '';
          this.messages = [...this.messages, ev.message];
          this.patchBotInList(ev.bot);
        } else if (ev.type === 'card') {
          this.messages = [...this.messages, ev.message];
          this.patchBotInList(ev.bot);
          this.onboardingBotId = null;
          this.thinkingBotId = null;
        }
      });
    } catch {
      this.onboardingBotId = null;
      this.thinkingBotId = null;
    }
  }

  async sendMessage(content: string) {
    const bot = this.activeBot;
    if (!bot) return;
    const trimmed = content.trim();
    if (!trimmed && this.pendingAttachments.length === 0) return;

    const replyId = this.replyTo?.id ?? null;
    const attachments = [...this.pendingAttachments];
    this.replyTo = null;
    this.pendingAttachments = [];
    this.unreadBannerCount = 0;

    // Optimistically dim any open interactive card
    this.messages = this.messages.map((m) =>
      m.card && !m.card.dismissed
        ? {
            ...m,
            card: {
              ...m.card,
              dismissed: true,
              options: m.card.options.filter((o) => !o.is_other)
            }
          }
        : m
    );

    this.thinkingBotId = bot.id;
    this.streamingText = '';

    try {
      await api.streamSse(
        `/api/bots/${bot.id}/messages/stream`,
        { content: trimmed, reply_to_id: replyId, attachments },
        (ev) => {
          if (this.activeBotId !== bot.id) return;
          if (ev.type === 'user_message') {
            this.messages = [...this.messages, ev.message];
          } else if (ev.type === 'delta') {
            this.streamingText += ev.text;
          } else if (ev.type === 'thread_created' && ev.thread) {
            this.patchThreadInList(ev.thread);
            this.showToast(`Created thread #${ev.thread.slug}`);
          } else if (ev.type === 'done') {
            this.streamingText = '';
            this.thinkingBotId = null;
            this.messages = [...this.messages, ev.message];
            this.patchBotInList(ev.bot);
            this.triggerHappyEyes(bot.id);
            api.getSettings().then((s) => (this.settings = { ...this.settings, ...s }));
            if (attachments.length > 0) {
              api.getLibrary(bot.id).then((lib) => (this.library = lib));
            }
          } else if (ev.type === 'error') {
            this.thinkingBotId = null;
            this.streamingText = '';
            this.showToast(`Error: ${ev.error}`);
          }
        }
      );
    } catch (e: any) {
      this.thinkingBotId = null;
      this.streamingText = '';
      this.showToast(e?.message || 'Failed to send message');
    }
  }

  async answerCard(msg: Message, optionIndex: number) {
    const opt = msg.card?.options[optionIndex];
    if (!opt) return;
    if (opt.is_other) {
      // Focus composer
      const el = document.querySelector<HTMLTextAreaElement>('.composer-input');
      el?.focus();
      return;
    }
    const res = await api.answerCard(msg.id, optionIndex);
    this.messages = this.messages.map((m) => (m.id === msg.id ? res.message : m));
    await this.sendMessage(res.label);
  }

  async toggleReaction(msgId: string, emoji: string) {
    const updated = await api.toggleReaction(msgId, emoji);
    this.messages = this.messages.map((m) => (m.id === msgId ? updated : m));
  }

  async updateBot(id: string, patch: Record<string, unknown>) {
    const updated = await api.updateBot(id, patch);
    if (updated.hidden) {
      this.bots = this.bots.filter((b) => b.id !== id);
      if (!this.hiddenBots.some((b) => b.id === updated.id)) {
        this.hiddenBots = [updated, ...this.hiddenBots];
      }
      if (this.activeBotId === id) {
        const next = this.bots[0];
        if (next) await this.selectBot(next.id);
        else this.activeBotId = null;
      }
      this.showToast(`Hidden "${updated.name}" from sidebar`);
      return;
    }
    this.patchBotInList(updated);
  }

  async deleteBot(id: string) {
    await api.deleteBot(id);
    this.bots = this.bots.filter((b) => b.id !== id);
    this.deleteTarget = null;
    if (this.activeBotId === id) {
      const next = this.bots[0];
      if (next) await this.selectBot(next.id);
      else {
        this.activeBotId = null;
        this.messages = [];
      }
    }
  }

  async addFilesFromDialog() {
    const bot = this.activeBot;
    if (!bot) return;
    if (window.clankers?.pickFiles) {
      const picked = await window.clankers.pickFiles();
      for (const f of picked) {
        const att = await api.uploadAttachment(bot.id, {
          name: f.name,
          mime: f.mime,
          base64: f.base64
        });
        this.pendingAttachments = [...this.pendingAttachments, att];
      }
    } else {
      // Browser fallback file input
      const input = document.createElement('input');
      input.type = 'file';
      input.multiple = true;
      input.onchange = async () => {
        if (!input.files) return;
        for (const file of Array.from(input.files)) {
          const buf = await file.arrayBuffer();
          const bytes = new Uint8Array(buf);
          let binary = '';
          bytes.forEach((b) => (binary += String.fromCharCode(b)));
          const att = await api.uploadAttachment(bot.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: btoa(binary)
          });
          this.pendingAttachments = [...this.pendingAttachments, att];
        }
      };
      input.click();
    }
  }

  async toggleRoutine(r: Routine) {
    const updated = await api.updateRoutine(r.id, { enabled: !r.enabled });
    this.routines = this.routines.map((x) => (x.id === r.id ? updated : x));
  }

  async createRoutine(title: string, schedule_label: string, prompt: string) {
    if (!this.activeBot) return;
    const r = await api.createRoutine(this.activeBot.id, { title, schedule_label, prompt });
    this.routines = [r, ...this.routines];
  }

  async runRoutineNow(r: Routine) {
    const res = await api.runRoutine(r.id);
    if (this.activeBotId === res.bot.id) {
      this.messages = [...this.messages, res.message];
      // Reset unread since we're viewing it
      const cleared = await api.updateBot(res.bot.id, { unread_count: 0 });
      this.patchBotInList(cleared);
    } else {
      this.patchBotInList(res.bot);
    }
    this.showToast(`Ran "${r.title}"`);
  }

  async deleteRoutine(id: string) {
    await api.deleteRoutine(id);
    this.routines = this.routines.filter((r) => r.id !== id);
  }

  async createSkill(name: string, description: string, instructions: string) {
    if (!this.activeBot) return;
    const s = await api.createSkill(this.activeBot.id, { name, description, instructions });
    this.skills = [s, ...this.skills];
  }

  async toggleSkill(s: Skill) {
    const updated = await api.updateSkill(s.id, { enabled: !s.enabled });
    this.skills = this.skills.map((x) => (x.id === s.id ? updated : x));
  }

  async deleteSkill(id: string) {
    await api.deleteSkill(id);
    this.skills = this.skills.filter((s) => s.id !== id);
  }

  async toggleGlobalConnector(id: string) {
    const updated = await api.toggleConnector(id);
    this.globalConnectors = this.globalConnectors.map((c) => (c.id === id ? updated : c));
  }

  async addBotConnector(app: Connector) {
    if (!this.activeBot) return;
    const created = await api.addBotConnector(this.activeBot.id, {
      app_id: app.app_id,
      name: app.name,
      subtitle: app.subtitle,
      category: app.category,
      icon_key: app.icon_key
    });
    this.botConnectors = [...this.botConnectors, created];
  }

  async deleteBotConnector(id: string) {
    await api.deleteConnector(id);
    this.botConnectors = this.botConnectors.filter((c) => c.id !== id);
  }

  async addVaultEntry(entry: { bot_id?: string | null; label: string; url?: string; username: string; password: string }) {
    const created = await api.createVault(entry);
    this.allVault = [created, ...this.allVault];
    if (entry.bot_id && entry.bot_id === this.activeBotId) {
      this.botVault = [created, ...this.botVault];
    }
  }

  async deleteVaultEntry(id: string) {
    await api.deleteVault(id);
    this.allVault = this.allVault.filter((v) => v.id !== id);
    this.botVault = this.botVault.filter((v) => v.id !== id);
  }

  // ---- Threads ----

  patchThreadInList(updated: Thread) {
    const idx = this.threads.findIndex((t) => t.id === updated.id);
    if (idx >= 0) {
      this.threads[idx] = updated;
    } else {
      this.threads = [updated, ...this.threads];
    }
    this.threads = [...this.threads].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      return b.last_message_at.localeCompare(a.last_message_at);
    });
  }

  async selectThread(id: string) {
    this.activeView = 'thread';
    this.activeThreadId = id;
    this.botSettingsOpen = false;
    this.inspectorOpen = false;
    this.threadReplyTo = null;
    this.threadPendingAttachments = [];
    this.activeThreadThinkingBot = null;
    this.activeThreadStreamingText = '';

    const [thread, messages] = await Promise.all([
      api.getThread(id).catch(() => this.threads.find((t) => t.id === id) ?? null),
      api.listThreadMessages(id)
    ]);

    if (this.activeThreadId !== id) return;
    if (thread) {
      this.patchThreadInList(thread);
    }
    this.threadMessages = messages;

    const current = thread ?? this.threads.find((t) => t.id === id);
    if (current && current.unread_count > 0) {
      const cleared = await api.updateThread(id, { unread_count: 0 });
      this.patchThreadInList(cleared);
    }
  }

  async createThread(body: {
    title: string;
    slug?: string;
    topic?: string;
    participant_ids: string[];
    created_by_bot_id?: string | null;
    origin_message_id?: string | null;
    initial_message?: string;
  }) {
    const created = await api.createThread(body);
    this.patchThreadInList(created);
    this.createThreadOpen = false;
    await this.selectThread(created.id);
    this.showToast(`Created #${created.slug}`);
    return created;
  }

  async updateThread(id: string, patch: Record<string, unknown>) {
    const updated = await api.updateThread(id, patch);
    this.patchThreadInList(updated);
    return updated;
  }

  async deleteThread(id: string) {
    await api.deleteThread(id);
    this.threads = this.threads.filter((t) => t.id !== id);
    this.deleteThreadTarget = null;
    if (this.activeThreadId === id) {
      this.activeThreadId = null;
      this.threadMessages = [];
      this.threadInfoOpen = false;
      const nextThread = this.threads[0];
      if (nextThread) {
        await this.selectThread(nextThread.id);
      } else {
        const fallbackBot = this.chiefOfStaffBot ?? this.bots[0];
        if (fallbackBot) await this.selectBot(fallbackBot.id);
        else this.activeView = 'bot';
      }
    }
  }

  async addThreadParticipant(threadId: string, botId: string, isLead = false) {
    const res = await api.addThreadParticipant(threadId, botId, isLead);
    this.patchThreadInList(res.thread);
    if (this.activeThreadId === threadId && res.system_message) {
      this.threadMessages = [...this.threadMessages, res.system_message];
    }
  }

  async removeThreadParticipant(threadId: string, botId: string) {
    const res = await api.removeThreadParticipant(threadId, botId);
    this.patchThreadInList(res.thread);
    if (this.activeThreadId === threadId && res.system_message) {
      this.threadMessages = [...this.threadMessages, res.system_message];
    }
  }

  async sendThreadMessage(content: string, targetBotIds: string[] = []) {
    const thread = this.activeThread;
    if (!thread) return;
    const trimmed = content.trim();
    if (!trimmed && this.threadPendingAttachments.length === 0) return;

    const replyId = this.threadReplyTo?.id ?? null;
    const attachments = [...this.threadPendingAttachments];
    this.threadReplyTo = null;
    this.threadPendingAttachments = [];
    this.activeThreadStreamingText = '';

    try {
      await api.streamSse(
        `/api/threads/${thread.id}/messages/stream`,
        {
          content: trimmed,
          reply_to_id: replyId,
          attachments,
          target_bot_ids: targetBotIds
        },
        (ev) => {
          if (this.activeThreadId !== thread.id) return;
          if (ev.type === 'user_message' && ev.message) {
            this.threadMessages = [...this.threadMessages, ev.message];
          } else if (ev.type === 'system_message' && ev.message) {
            this.threadMessages = [...this.threadMessages, ev.message];
          } else if (ev.type === 'participant_added' && ev.thread) {
            this.patchThreadInList(ev.thread);
          } else if (ev.type === 'bot_thinking') {
            this.activeThreadThinkingBot = {
              bot_id: ev.bot_id,
              bot_name: ev.bot_name,
              bot_shape: ev.bot_shape,
              bot_color: ev.bot_color,
              bot_provider: ev.bot_provider ?? null
            };
            this.activeThreadStreamingText = '';
          } else if (ev.type === 'bot_delta') {
            this.activeThreadStreamingText += ev.text || '';
          } else if (ev.type === 'bot_done') {
            this.activeThreadThinkingBot = null;
            this.activeThreadStreamingText = '';
            if (ev.message) {
              this.threadMessages = [...this.threadMessages, ev.message];
            }
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
            if (ev.message?.sender_bot_id) {
              this.triggerHappyEyes(ev.message.sender_bot_id);
            }
          } else if (ev.type === 'stream_complete') {
            this.activeThreadThinkingBot = null;
            this.activeThreadStreamingText = '';
            if (ev.thread) {
              this.patchThreadInList(ev.thread);
            }
            api.getSettings().then((s) => (this.settings = { ...this.settings, ...s }));
          } else if (ev.type === 'error') {
            this.activeThreadThinkingBot = null;
            this.activeThreadStreamingText = '';
            this.showToast(`Error: ${ev.error}`);
          }
        }
      );
    } catch (e: any) {
      this.activeThreadThinkingBot = null;
      this.activeThreadStreamingText = '';
      this.showToast(e?.message || 'Failed to send thread message');
    }
  }

  async toggleThreadReaction(msgId: string, emoji: string) {
    const updated = await api.toggleThreadReaction(msgId, emoji);
    this.threadMessages = this.threadMessages.map((m) => (m.id === msgId ? updated : m));
  }

  async addThreadFilesFromDialog() {
    const thread = this.activeThread;
    if (!thread) return;
    if (window.clankers?.pickFiles) {
      const picked = await window.clankers.pickFiles();
      for (const f of picked) {
        const att = await api.uploadThreadAttachment(thread.id, {
          name: f.name,
          mime: f.mime,
          base64: f.base64
        });
        this.threadPendingAttachments = [...this.threadPendingAttachments, att];
      }
    } else {
      const input = document.createElement('input');
      input.type = 'file';
      input.multiple = true;
      input.onchange = async () => {
        if (!input.files) return;
        for (const file of Array.from(input.files)) {
          const buf = await file.arrayBuffer();
          const bytes = new Uint8Array(buf);
          let binary = '';
          bytes.forEach((b) => (binary += String.fromCharCode(b)));
          const att = await api.uploadThreadAttachment(thread.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: btoa(binary)
          });
          this.threadPendingAttachments = [...this.threadPendingAttachments, att];
        }
      };
      input.click();
    }
  }

  async summarizeActiveThread() {
    const thread = this.activeThread;
    if (!thread || this.summarizingThread) return;
    this.summarizingThread = true;
    try {
      const res = await api.summarizeThread(thread.id);
      if (this.activeThreadId === thread.id && res.message) {
        this.threadMessages = [...this.threadMessages, res.message];
      }
      if (res.thread) {
        this.patchThreadInList(res.thread);
      }
      this.showToast('Summary posted');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to summarize thread');
    } finally {
      this.summarizingThread = false;
    }
  }

  async spinUpThreadFromMessage(msg: Message) {
    const firstLine = (msg.content || '').split('\n')[0].replace(/[#*`]/g, '').trim();
    const title = firstLine ? firstLine.slice(0, 52) : 'New Initiative';
    const participantIds: string[] = [];
    if (this.chiefOfStaffBot) participantIds.push(this.chiefOfStaffBot.id);
    for (const b of this.bots) {
      if (
        (b.provider === 'claude_code' || b.provider === 'antigravity') &&
        !participantIds.includes(b.id)
      ) {
        participantIds.push(b.id);
      }
    }
    if (participantIds.length === 0 && this.activeBot) {
      participantIds.push(this.activeBot.id);
    }

    await this.createThread({
      title,
      topic: msg.content.slice(0, 240),
      participant_ids: participantIds,
      created_by_bot_id: this.chiefOfStaffBot?.id ?? this.activeBot?.id ?? null,
      origin_message_id: msg.id,
      initial_message: msg.content
    });
  }

  async updateSettings(patch: Partial<AppSettings>) {
    this.settings = await api.patchSettings(patch);
  }

  // ---- Bot Computer Sandbox ----

  async loadComputerState(botId: string) {
    try {
      const state = await api.getComputerState(botId);
      if (this.activeBotId === botId) {
        this.computerState = state;
      }
      this.pendingApprovalsCount = state.pending_count;
      return state;
    } catch {
      return null;
    }
  }

  async execComputerCommand(botId: string, command: string, workingDir?: string) {
    const res = await api.execComputer(botId, {
      command,
      working_dir: workingDir || undefined
    });
    if (res.bot) {
      this.patchBotInList(res.bot);
    }
    await this.loadComputerState(botId);
    if (res.requires_approval) {
      this.showToast('Command queued for approval');
    } else if (res.log.status === 'completed') {
      this.showToast('Command completed');
    } else if (res.log.status === 'failed') {
      this.showToast('Command failed');
    }
    return res;
  }

  async approveComputerLog(botId: string, logId: string) {
    const res = await api.approveComputerLog(botId, logId);
    if (res.bot) {
      this.patchBotInList(res.bot);
    }
    await this.loadComputerState(botId);
    this.showToast(res.log.status === 'completed' ? 'Command approved & executed' : 'Command executed with errors');
    return res;
  }

  async rejectComputerLog(botId: string, logId: string) {
    const res = await api.rejectComputerLog(botId, logId);
    await this.loadComputerState(botId);
    this.showToast('Command rejected');
    return res;
  }

  // ---- Bot Members ----

  async loadBotMembers(botId: string) {
    try {
      const members = await api.listBotMembers(botId);
      if (this.activeBotId === botId) {
        this.botMembers = members;
      }
      return members;
    } catch {
      return [];
    }
  }

  async addBotMember(botId: string, name: string, email = '', role = 'member') {
    const created = await api.addBotMember(botId, { name, email, role });
    if (this.activeBotId === botId) {
      this.botMembers = [created, ...this.botMembers];
    }
    this.showToast(`Added ${created.name} as ${created.role}`);
    return created;
  }

  async removeBotMember(botId: string, memberId: string) {
    await api.deleteBotMember(botId, memberId);
    if (this.activeBotId === botId) {
      this.botMembers = this.botMembers.filter((m) => m.id !== memberId);
    }
    this.showToast('Member removed');
  }

  // ---- Hidden Bots ----

  async loadHiddenBots() {
    try {
      const all = await api.listBots(true);
      this.hiddenBots = all.filter((b) => b.hidden);
    } catch {
      // ignore if backend doesn't support yet
    }
  }

  async unhideBot(botId: string) {
    const updated = await api.updateBot(botId, { hidden: false });
    this.hiddenBots = this.hiddenBots.filter((b) => b.id !== botId);
    this.patchBotInList(updated);
    this.showToast(`Restored "${updated.name}" to sidebar`);
    return updated;
  }

  // ---- Teach Task ----

  async teachTask(botId: string, req: TeachTaskReq) {
    const res = await api.teachTask(botId, req);
    if (this.activeBotId === botId) {
      if (res.skill) {
        this.skills = [res.skill, ...this.skills];
      }
      if (res.routine) {
        this.routines = [res.routine, ...this.routines];
      }
    }
    this.showToast(
      res.routine
        ? `Taught "${res.skill.name}" + scheduled routine`
        : `Taught "${res.skill.name}"`
    );
    return res;
  }

  // ---- Regenerate Assistant Message ----

  async regenerateMessage(messageId: string) {
    const bot = this.activeBot;
    if (!bot || this.thinkingBotId) return;

    this.messages = this.messages.filter((m) => m.id !== messageId);
    this.thinkingBotId = bot.id;
    this.streamingText = '';

    try {
      await api.streamSse(
        `/api/bots/${bot.id}/messages/regenerate/stream`,
        { message_id: messageId },
        (ev) => {
          if (this.activeBotId !== bot.id) return;
          if (ev.type === 'delta') {
            this.streamingText += ev.text;
          } else if (ev.type === 'done') {
            this.streamingText = '';
            this.thinkingBotId = null;
            this.messages = [...this.messages, ev.message];
            this.patchBotInList(ev.bot);
            this.triggerHappyEyes(bot.id);
          } else if (ev.type === 'error') {
            this.thinkingBotId = null;
            this.streamingText = '';
            this.showToast(`Error: ${ev.error}`);
          }
        }
      );
    } catch (e: any) {
      this.thinkingBotId = null;
      this.streamingText = '';
      this.showToast(e?.message || 'Failed to regenerate message');
    }
  }

  // ---- macOS Apps Status ----

  async loadMacStatus() {
    try {
      this.macAppStatus = await api.getMacStatus();
    } catch {
      // ignore on non-macos or older backend
    }
  }

  // ---- Drag & Drop Attachments ----

  async uploadDroppedFiles(files: FileList | File[], target: 'bot' | 'thread') {
    const list = Array.from(files);
    if (list.length === 0) return;

    if (target === 'bot') {
      const bot = this.activeBot;
      if (!bot) return;
      for (const file of list) {
        try {
          const buf = await file.arrayBuffer();
          const bytes = new Uint8Array(buf);
          let binary = '';
          bytes.forEach((b) => (binary += String.fromCharCode(b)));
          const att = await api.uploadAttachment(bot.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: btoa(binary)
          });
          this.pendingAttachments = [...this.pendingAttachments, att];
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
      this.showToast(`Attached ${list.length} ${list.length === 1 ? 'file' : 'files'}`);
    } else {
      const thread = this.activeThread;
      if (!thread) return;
      for (const file of list) {
        try {
          const buf = await file.arrayBuffer();
          const bytes = new Uint8Array(buf);
          let binary = '';
          bytes.forEach((b) => (binary += String.fromCharCode(b)));
          const att = await api.uploadThreadAttachment(thread.id, {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            base64: btoa(binary)
          });
          this.threadPendingAttachments = [...this.threadPendingAttachments, att];
        } catch (e: any) {
          this.showToast(e?.message || `Failed to upload ${file.name}`);
        }
      }
      this.showToast(`Attached ${list.length} ${list.length === 1 ? 'file' : 'files'}`);
    }
  }

  // ---- Notifications, Polling & Dictation ----

  async sendDesktopNotification(title: string, body: string) {
    if (!document.hidden) return;
    if (window.clankers?.notify) {
      await window.clankers.notify(title, body);
      return;
    }
    if (typeof Notification !== 'undefined') {
      if (Notification.permission === 'granted') {
        new Notification(title, { body });
      } else if (Notification.permission === 'default') {
        const perm = await Notification.requestPermission();
        if (perm === 'granted') {
          new Notification(title, { body });
        }
      }
    }
  }

  async pollUpdates() {
    if (!this.ready) return;
    try {
      const res = await api.getUpdates(this.lastPollTime);
      this.lastPollTime = res.server_time || new Date().toISOString();
      this.pendingApprovalsCount = res.pending_approvals ?? 0;

      for (const updatedBot of res.updated_bots ?? []) {
        if (updatedBot.hidden) continue;
        const prev = this.bots.find((b) => b.id === updatedBot.id);
        const isViewing = this.activeView === 'bot' && this.activeBotId === updatedBot.id;
        this.patchBotInList(updatedBot);
        if (
          updatedBot.unread_count > (prev?.unread_count ?? 0) &&
          (document.hidden || !isViewing)
        ) {
          this.sendDesktopNotification(
            updatedBot.name,
            updatedBot.last_message_preview || 'New message'
          );
        }
      }

      for (const updatedThread of res.updated_threads ?? []) {
        const prev = this.threads.find((t) => t.id === updatedThread.id);
        const isViewing = this.activeView === 'thread' && this.activeThreadId === updatedThread.id;
        this.patchThreadInList(updatedThread);
        if (
          updatedThread.unread_count > (prev?.unread_count ?? 0) &&
          (document.hidden || !isViewing)
        ) {
          this.sendDesktopNotification(
            `#${updatedThread.slug}`,
            updatedThread.last_message_preview || 'New thread activity'
          );
        }
      }
    } catch {
      // silent background polling failure
    }
  }

  triggerDictation() {
    this.dictationTriggerCount += 1;
  }

  async copyText(text: string, label = 'Copied') {
    if (window.clankers?.copyText) {
      await window.clankers.copyText(text);
    } else if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
    }
    this.showToast(label);
  }
}

export const store = new AppStore();
