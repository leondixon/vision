import { api } from '../api';
import { wsClient } from '../ws';
import type { TerminalSessionInfo } from '../types';

export interface InlineTerminalEntry {
  sessionId: string;
  messageId: string;
  blockIndex: number;
  rawCommand: string;
  chatId: string | null;
}

type OutputListener = (chunk: Uint8Array) => void;

function decodeBase64Bytes(b64: string): Uint8Array {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

function extractRunnableCommand(raw: string): string {
  const lines = raw
    .replace(/\r\n/g, '\n')
    .split('\n')
    .map((l) => l.trimEnd())
    .filter((l) => {
      const t = l.trim();
      return t.length > 0 && !t.startsWith('#');
    });
  return lines.join('\n');
}

class TerminalStore {
  sessions = $state<TerminalSessionInfo[]>([]);
  inlineEntries = $state<InlineTerminalEntry[]>([]);
  activeSessionId = $state<string | null>(null);
  fullscreen = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);

  private outputListeners = new Map<string, Set<OutputListener>>();
  private wsBound = false;

  constructor() {
    this.bindWs();
  }

  private bindWs() {
    if (this.wsBound) return;
    this.wsBound = true;
    wsClient.onEvent((event) => {
      if (event.type === 'terminal:output') {
        const listeners = this.outputListeners.get(event.payload.id);
        if (!listeners || listeners.size === 0) return;
        let bytes: Uint8Array;
        try {
          bytes = decodeBase64Bytes(event.payload.data_b64);
        } catch {
          return;
        }
        for (const fn of listeners) {
          try {
            fn(bytes);
          } catch {
            // isolate listener errors
          }
        }
      } else if (event.type === 'terminal:exit') {
        const { id, exit_code } = event.payload;
        this.sessions = this.sessions.map((s) =>
          s.id === id ? { ...s, status: 'exited', exit_code } : s
        );
      }
    });
  }

  subscribeOutput(sessionId: string, listener: OutputListener): () => void {
    this.bindWs();
    let set = this.outputListeners.get(sessionId);
    if (!set) {
      set = new Set();
      this.outputListeners.set(sessionId, set);
    }
    set.add(listener);
    return () => {
      const current = this.outputListeners.get(sessionId);
      if (!current) return;
      current.delete(listener);
      if (current.size === 0) {
        this.outputListeners.delete(sessionId);
      }
    };
  }

  async refresh(): Promise<void> {
    try {
      const res = await api.listTerminals();
      this.sessions = res.sessions ?? [];
      if (this.activeSessionId && !this.sessions.some((s) => s.id === this.activeSessionId)) {
        this.activeSessionId = this.sessions[0]?.id ?? null;
      }
      const validIds = new Set(this.sessions.map((s) => s.id));
      this.inlineEntries = this.inlineEntries.filter((e) => validIds.has(e.sessionId));
    } catch {
      // ignore transient network errors on initial load
    }
  }

  sessionsForChat(chatId: string | null): TerminalSessionInfo[] {
    if (!chatId) return this.sessions;
    const matched = this.sessions.filter((s) => s.chat_id === chatId || s.chat_id === null);
    return matched.length > 0 ? matched : this.sessions;
  }

  runningCountForChat(chatId: string | null): number {
    return this.sessionsForChat(chatId).filter((s) => s.status === 'running').length;
  }

  getSession(id: string | null): TerminalSessionInfo | null {
    if (!id) return null;
    return this.sessions.find((s) => s.id === id) ?? null;
  }

  inlineEntriesForMessage(messageId: string): InlineTerminalEntry[] {
    return this.inlineEntries.filter((e) => e.messageId === messageId);
  }

  hasInlineAnchor(sessionId: string): boolean {
    return this.inlineEntries.some((e) => e.sessionId === sessionId);
  }

  async createSession(opts: {
    chatId?: string | null;
    cwd?: string | null;
    initialCommand?: string | null;
    cols?: number;
    rows?: number;
    selectInPanel?: boolean;
  }): Promise<TerminalSessionInfo | null> {
    this.loading = true;
    this.error = null;
    try {
      const info = await api.createTerminal({
        chat_id: opts.chatId ?? null,
        cwd: opts.cwd ?? null,
        initial_command: opts.initialCommand ?? null,
        cols: opts.cols,
        rows: opts.rows
      });
      this.sessions = [...this.sessions.filter((s) => s.id !== info.id), info];
      if (opts.selectInPanel !== false) {
        this.activeSessionId = info.id;
      }
      return info;
    } catch (e: unknown) {
      this.error = e instanceof Error ? e.message : 'Failed to start terminal';
      return null;
    } finally {
      this.loading = false;
    }
  }

  async runInlineCommand(opts: {
    messageId: string;
    blockIndex: number;
    code: string;
    chatId: string | null;
  }): Promise<TerminalSessionInfo | null> {
    const existing = this.inlineEntries.find(
      (e) => e.messageId === opts.messageId && e.blockIndex === opts.blockIndex
    );
    if (existing) {
      const sess = this.getSession(existing.sessionId);
      if (sess && sess.status === 'running') {
        const runnable = extractRunnableCommand(opts.code);
        if (runnable) {
          this.sendInput(sess.id, `${runnable}\n`);
        }
        return sess;
      }
      // Previous session exited or gone: clean it up and spawn fresh
      this.inlineEntries = this.inlineEntries.filter((e) => e.sessionId !== existing.sessionId);
      if (sess) {
        void api.deleteTerminal(sess.id).catch(() => {});
        this.sessions = this.sessions.filter((s) => s.id !== sess.id);
      }
    }

    const info = await this.createSession({
      chatId: opts.chatId,
      initialCommand: opts.code,
      cols: 84,
      rows: 14,
      selectInPanel: false
    });
    if (!info) return null;

    this.inlineEntries = [
      ...this.inlineEntries,
      {
        sessionId: info.id,
        messageId: opts.messageId,
        blockIndex: opts.blockIndex,
        rawCommand: opts.code,
        chatId: opts.chatId
      }
    ];
    return info;
  }

  async rerunInlineEntry(entry: InlineTerminalEntry): Promise<TerminalSessionInfo | null> {
    const sess = this.getSession(entry.sessionId);
    if (sess && sess.status === 'running') {
      const runnable = extractRunnableCommand(entry.rawCommand);
      if (runnable) {
        this.sendInput(sess.id, `${runnable}\n`);
      }
      return sess;
    }
    return this.runInlineCommand({
      messageId: entry.messageId,
      blockIndex: entry.blockIndex,
      code: entry.rawCommand,
      chatId: entry.chatId
    });
  }

  sendInput(sessionId: string, data: string): void {
    if (!wsClient.sendTerminalInput(sessionId, data)) {
      void api.writeTerminalInput(sessionId, data).catch(() => {});
    }
  }

  resize(sessionId: string, cols: number, rows: number): void {
    const c = Math.max(10, Math.min(500, Math.floor(cols)));
    const r = Math.max(2, Math.min(200, Math.floor(rows)));
    if (!wsClient.sendTerminalResize(sessionId, c, r)) {
      void api.resizeTerminal(sessionId, c, r).catch(() => {});
    }
  }

  async closeSession(sessionId: string): Promise<void> {
    this.inlineEntries = this.inlineEntries.filter((e) => e.sessionId !== sessionId);
    this.sessions = this.sessions.filter((s) => s.id !== sessionId);
    if (this.activeSessionId === sessionId) {
      this.activeSessionId = this.sessions[0]?.id ?? null;
    }
    if (this.sessions.length === 0) {
      this.fullscreen = false;
    }
    try {
      await api.deleteTerminal(sessionId);
    } catch {
      // session may already be gone
    }
  }

  setFullscreen(value: boolean, sessionId?: string | null): void {
    if (sessionId) {
      this.activeSessionId = sessionId;
    }
    this.fullscreen = value && Boolean(this.activeSessionId);
  }
}

export const terminalStore = new TerminalStore();
