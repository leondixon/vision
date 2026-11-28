import { api, initApiBase } from '../api';
import type {
  AppSettings,
  Attachment,
  Bot,
  Connector,
  LibraryResponse,
  Message,
  Routine,
  Skill,
  VaultEntry
} from '../types';

export class AppStore {
  ready = $state(false);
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
    const [bots, settings, connectors, vault] = await Promise.all([
      api.listBots(),
      api.getSettings(),
      api.listConnectors(),
      api.listVault()
    ]);
    this.bots = bots;
    this.settings = settings;
    this.globalConnectors = connectors;
    this.allVault = vault;

    const params = new URLSearchParams(window.location.search);
    const paramBot = params.get('botId');
    const initial =
      (paramBot && bots.find((b) => b.id === paramBot)?.id) ||
      bots.find((b) => b.id === 'bot-qa-tester')?.id ||
      bots[0]?.id ||
      null;

    if (initial) {
      await this.selectBot(initial);
    }
    this.ready = true;
  }

  async refreshBots() {
    this.bots = await api.listBots();
  }

  async selectBot(id: string) {
    this.activeBotId = id;
    this.botSettingsOpen = false;
    this.replyTo = null;
    this.pendingAttachments = [];
    this.streamingText = '';

    const bot = this.bots.find((b) => b.id === id);
    this.unreadBannerCount = bot?.unread_count ?? 0;

    const [messages, routines, skills, library, botConnectors, botVault] = await Promise.all([
      api.listMessages(id),
      api.listRoutines(id),
      api.listSkills(id),
      api.getLibrary(id),
      api.listBotConnectors(id),
      api.listVault(id)
    ]);

    if (this.activeBotId !== id) return;
    this.messages = messages;
    this.routines = routines;
    this.skills = skills;
    this.library = library;
    this.botConnectors = botConnectors;
    this.botVault = botVault;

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

  async createBot(name: string, shape: string, color: string) {
    const bot = await api.createBot({ name, shape, color });
    this.bots = [bot, ...this.bots];
    this.createBotOpen = false;
    this.activeBotId = bot.id;
    this.botSettingsOpen = false;
    this.inspectorOpen = false;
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
          } else if (ev.type === 'done') {
            this.streamingText = '';
            this.thinkingBotId = null;
            this.messages = [...this.messages, ev.message];
            this.patchBotInList(ev.bot);
            this.triggerHappyEyes(bot.id);
            api.getSettings().then((s) => (this.settings = s));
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

  async updateSettings(patch: Partial<AppSettings>) {
    this.settings = await api.patchSettings(patch);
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
