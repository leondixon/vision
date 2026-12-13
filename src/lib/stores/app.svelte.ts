import { api, initApiBase } from '../api';
import type {
  AntigravityUsageResponse,
  AppSettings,
  Attachment,
  Chat,
  ChatMessage,
  IntegrationCheck,
  IntegrationsModelsResponse,
  IntegrationsStatusResponse,
  Project
} from '../types';

const DEFAULT_SETTINGS: AppSettings = {
  user_name: 'Local User',
  theme: 'Follow system',
  accent: 'Indigo',
  send_with_cmd_enter: false,
  execution_mode: 'Ask every time',
  antigravity_cli_path: '',
  antigravity_model: 'neon',
  antigravity_agent: '',
  antigravity_minimal_customizations: false,
  antigravity_working_dir: '',
  antigravity_permission_mode: 'default',
  claude_cli_path: '',
  claude_model: '',
  claude_permission_mode: 'default',
  claude_minimal_mode: false
};

class AppStore {
  ready = $state(false);
  initError = $state<string | null>(null);

  chats = $state<Chat[]>([]);
  activeChatId = $state<string | null>(null);
  messages = $state<ChatMessage[]>([]);
  projects = $state<Project[]>([]);
  settings = $state<AppSettings>({ ...DEFAULT_SETTINGS });

  integrations = $state<IntegrationsStatusResponse | null>(null);
  providerModels = $state<IntegrationsModelsResponse | null>(null);
  antigravityUsage = $state<AntigravityUsageResponse | null>(null);

  streamingChatId = $state<string | null>(null);
  streamingContent = $state('');

  /** Model selected for the next turn / new chat */
  pendingModel = $state<string>('neon');
  /** Project selected when starting a new chat */
  pendingProjectId = $state<string | null>(null);

  // Modals & UI state
  searchOpen = $state(false);
  settingsOpen = $state(false);
  projectModalOpen = $state(false);
  editingProject = $state<Project | null>(null);
  lightboxAttachment = $state<Attachment | null>(null);
  toastText = $state<string | null>(null);

  private toastTimer: ReturnType<typeof setTimeout> | null = null;
  private streamAbort: AbortController | null = null;

  get activeChat(): Chat | null {
    if (!this.activeChatId) return null;
    return this.chats.find((c) => c.id === this.activeChatId) ?? null;
  }

  get activeModel(): string {
    return this.activeChat?.model || this.pendingModel || this.settings.antigravity_model || 'neon';
  }

  get activeProjectId(): string | null {
    return this.activeChat ? this.activeChat.project_id : this.pendingProjectId;
  }

  get activeProject(): Project | null {
    const pid = this.activeProjectId;
    if (!pid) return null;
    return this.projects.find((p) => p.id === pid) ?? null;
  }

  get isStreaming(): boolean {
    return this.streamingChatId !== null;
  }

  get isActiveChatStreaming(): boolean {
    return this.streamingChatId !== null && this.streamingChatId === this.activeChatId;
  }

  get anyProviderAvailable(): boolean {
    return Boolean(
      this.integrations?.antigravity?.available || this.integrations?.claude_code?.available
    );
  }

  showToast(text: string) {
    this.toastText = text;
    if (this.toastTimer) clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => {
      this.toastText = null;
    }, 2600);
  }

  async init() {
    this.initError = null;
    try {
      await initApiBase();
      const [chats, projects, settings] = await Promise.all([
        api.listChats(),
        api.listProjects(),
        api.getSettings()
      ]);
      this.chats = chats;
      this.projects = projects;
      this.settings = settings;
      this.pendingModel = settings.antigravity_model || 'neon';
      this.ready = true;

      // Load integrations & models in background so initial render is instant
      void this.refreshIntegrations();
      void this.refreshProviderModels(false);
    } catch (e: any) {
      this.initError = e?.message || 'Failed to connect to Clankers backend';
      this.ready = true;
    }
  }

  async retryInit() {
    await this.init();
  }

  newChat(presetProjectId: string | null = null) {
    this.activeChatId = null;
    this.messages = [];
    this.pendingProjectId = presetProjectId;
  }

  async selectChat(chatId: string) {
    if (this.activeChatId === chatId && this.messages.length > 0) return;
    this.activeChatId = chatId;
    try {
      const msgs = await api.listMessages(chatId);
      if (this.activeChatId === chatId) {
        this.messages = msgs;
      }
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to load messages');
    }
  }

  private upsertChat(chat: Chat) {
    const idx = this.chats.findIndex((c) => c.id === chat.id);
    if (idx >= 0) {
      this.chats = [...this.chats.slice(0, idx), chat, ...this.chats.slice(idx + 1)];
    } else {
      this.chats = [chat, ...this.chats];
    }
    this.sortChats();
  }

  private sortChats() {
    this.chats = [...this.chats].sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      const ta = a.last_message_at || a.updated_at || '';
      const tb = b.last_message_at || b.updated_at || '';
      return tb.localeCompare(ta);
    });
  }

  async setModel(modelId: string) {
    const trimmed = modelId.trim() || 'neon';
    this.pendingModel = trimmed;
    if (this.activeChatId) {
      try {
        const updated = await api.updateChat(this.activeChatId, { model: trimmed });
        this.upsertChat(updated);
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to update model');
      }
    }
  }

  async setProject(projectId: string | null) {
    if (!this.activeChatId) {
      this.pendingProjectId = projectId;
      return;
    }
    try {
      const updated = await api.updateChat(this.activeChatId, {
        project_id: projectId ?? ''
      });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update repo');
    }
  }

  async renameChat(chatId: string, title: string) {
    const trimmed = title.trim();
    if (!trimmed) return;
    try {
      const updated = await api.updateChat(chatId, { title: trimmed });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to rename chat');
    }
  }

  async togglePinChat(chatId: string) {
    const chat = this.chats.find((c) => c.id === chatId);
    if (!chat) return;
    try {
      const updated = await api.updateChat(chatId, { pinned: !chat.pinned });
      this.upsertChat(updated);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update chat');
    }
  }

  async deleteChat(chatId: string) {
    try {
      if (this.streamingChatId === chatId) {
        await this.stopGeneration();
      }
      await api.deleteChat(chatId);
      this.chats = this.chats.filter((c) => c.id !== chatId);
      if (this.activeChatId === chatId) {
        this.activeChatId = null;
        this.messages = [];
      }
      this.showToast('Chat deleted');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete chat');
    }
  }

  async clearChat(chatId: string) {
    try {
      if (this.streamingChatId === chatId) {
        await this.stopGeneration();
      }
      await api.clearMessages(chatId);
      if (this.activeChatId === chatId) {
        this.messages = [];
      }
      const chat = this.chats.find((c) => c.id === chatId);
      if (chat) {
        this.upsertChat({ ...chat, last_message_preview: '', last_message_at: '' });
      }
      this.showToast('Messages cleared');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to clear messages');
    }
  }

  async resetChatContext(chatId: string) {
    try {
      await api.resetChatContext(chatId);
      this.showToast('Session context reset');
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to reset context');
    }
  }

  async sendMessage(content: string, attachments: Attachment[] = []) {
    const trimmed = content.trim();
    if (!trimmed && attachments.length === 0) return;
    if (this.streamingChatId) return;

    let chatId = this.activeChatId;
    const model = this.activeModel;

    if (!chatId) {
      try {
        const created = await api.createChat({
          title: 'New Chat',
          model,
          project_id: this.pendingProjectId
        });
        this.upsertChat(created);
        this.activeChatId = created.id;
        this.messages = [];
        chatId = created.id;
      } catch (e: any) {
        this.showToast(e?.message || 'Failed to create chat');
        return;
      }
    }

    this.streamingChatId = chatId;
    this.streamingContent = '';
    const abort = new AbortController();
    this.streamAbort = abort;

    try {
      await api.streamMessage(
        chatId,
        { content, model, attachments },
        {
          onUserMessage: (msg) => {
            if (this.activeChatId === chatId) {
              this.messages = [...this.messages, msg];
            }
          },
          onChatUpdated: (updated) => {
            this.upsertChat(updated);
          },
          onDelta: (text) => {
            if (this.streamingChatId === chatId) {
              this.streamingContent += text;
            }
          },
          onDone: (assistantMsg) => {
            if (assistantMsg && this.activeChatId === chatId) {
              this.messages = [...this.messages, assistantMsg];
            }
            const existing = this.chats.find((c) => c.id === chatId);
            if (existing && assistantMsg) {
              this.upsertChat({
                ...existing,
                last_message_preview: assistantMsg.content.slice(0, 120),
                last_message_at: assistantMsg.created_at,
                updated_at: assistantMsg.created_at
              });
            }
          },
          onError: (err) => {
            this.showToast(err);
          }
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Streaming failed');
      }
    } finally {
      if (this.streamAbort === abort) {
        this.streamAbort = null;
      }
      if (this.streamingChatId === chatId) {
        this.streamingChatId = null;
        this.streamingContent = '';
      }
      // Refresh messages from DB if aborted mid-stream so partial saved message appears
      if (abort.signal.aborted && this.activeChatId === chatId) {
        try {
          this.messages = await api.listMessages(chatId);
        } catch {
          // ignore
        }
      }
    }
  }

  async regenerateLastMessage() {
    const chatId = this.activeChatId;
    if (!chatId || this.streamingChatId) return;

    // Optimistically drop last assistant message
    if (this.messages.length > 0 && this.messages[this.messages.length - 1].role === 'assistant') {
      this.messages = this.messages.slice(0, -1);
    }

    this.streamingChatId = chatId;
    this.streamingContent = '';
    const abort = new AbortController();
    this.streamAbort = abort;

    try {
      await api.regenerateMessage(
        chatId,
        { model: this.activeModel },
        {
          onChatUpdated: (updated) => this.upsertChat(updated),
          onDelta: (text) => {
            if (this.streamingChatId === chatId) {
              this.streamingContent += text;
            }
          },
          onDone: (assistantMsg) => {
            if (assistantMsg && this.activeChatId === chatId) {
              this.messages = [...this.messages, assistantMsg];
            }
          },
          onError: (err) => this.showToast(err)
        },
        abort.signal
      );
    } catch (e: any) {
      if (e?.name !== 'AbortError') {
        this.showToast(e?.message || 'Regeneration failed');
      }
    } finally {
      if (this.streamAbort === abort) this.streamAbort = null;
      if (this.streamingChatId === chatId) {
        this.streamingChatId = null;
        this.streamingContent = '';
      }
    }
  }

  async stopGeneration() {
    const chatId = this.streamingChatId;
    if (!chatId) return;
    try {
      await api.stopChat(chatId);
    } catch {
      // ignore
    }
    this.streamAbort?.abort();
  }

  async editMessage(messageId: string, content: string) {
    try {
      const updated = await api.updateMessage(messageId, content);
      this.messages = this.messages.map((m) => (m.id === messageId ? updated : m));
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to update message');
    }
  }

  async deleteMessage(messageId: string) {
    try {
      await api.deleteMessage(messageId);
      this.messages = this.messages.filter((m) => m.id !== messageId);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to delete message');
    }
  }

  async uploadAttachment(file: { name: string; mime: string; base64: string }): Promise<Attachment> {
    return api.uploadAttachment(file);
  }

  // Projects
  openCreateProject() {
    this.editingProject = null;
    this.projectModalOpen = true;
  }

  openEditProject(project: Project) {
    this.editingProject = project;
    this.projectModalOpen = true;
  }

  async createProject(body: {
    name: string;
    description?: string;
    path?: string | null;
    color?: string;
  }) {
    const created = await api.createProject(body);
    this.projects = [...this.projects, created].sort((a, b) => a.name.localeCompare(b.name));
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast(`Added repo "${created.name}"`);
    return created;
  }

  async updateProject(
    id: string,
    body: { name?: string; description?: string; path?: string; color?: string }
  ) {
    const updated = await api.updateProject(id, body);
    this.projects = this.projects
      .map((p) => (p.id === id ? updated : p))
      .sort((a, b) => a.name.localeCompare(b.name));
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast(`Updated repo "${updated.name}"`);
    return updated;
  }

  async deleteProject(id: string) {
    await api.deleteProject(id);
    this.projects = this.projects.filter((p) => p.id !== id);
    this.chats = this.chats.map((c) => (c.project_id === id ? { ...c, project_id: null } : c));
    if (this.pendingProjectId === id) this.pendingProjectId = null;
    this.projectModalOpen = false;
    this.editingProject = null;
    this.showToast('Repo removed');
  }

  // Settings & Integrations
  async patchSettings(patch: Partial<AppSettings>) {
    try {
      this.settings = await api.patchSettings(patch);
    } catch (e: any) {
      this.showToast(e?.message || 'Failed to save settings');
    }
  }

  async refreshIntegrations() {
    try {
      this.integrations = await api.getIntegrationsStatus();
    } catch {
      // ignore background error
    }
  }

  async refreshProviderModels(refresh = false) {
    try {
      this.providerModels = await api.getIntegrationsModels(refresh);
    } catch {
      // ignore background error
    }
  }

  async testIntegration(id: 'antigravity' | 'claude_code'): Promise<IntegrationCheck> {
    const check = await api.testIntegration(id);
    if (this.integrations) {
      this.integrations = {
        ...this.integrations,
        [id]: check
      };
    } else {
      await this.refreshIntegrations();
    }
    return check;
  }

  async refreshAntigravityUsage(refresh = false) {
    try {
      this.antigravityUsage = await api.getAntigravityUsage(refresh);
    } catch {
      // ignore
    }
  }
}

export const store = new AppStore();
