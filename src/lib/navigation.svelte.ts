import { tick, untrack } from 'svelte';

export type NavDirection = 'back' | 'forward';

export type NavEntry =
  | {
      view: 'bot';
      botId: string;
      botSettingsOpen: boolean;
      botSettingsTab: 'about' | 'general' | 'knowledge';
      botSettingsReturnView?: 'bot' | 'all_agents' | 'thread';
    }
  | {
      view: 'thread';
      threadId: string;
      subView: 'chat' | 'card_focus' | 'agents_chat' | 'decisions' | 'pr_guide';
      sideThreadId: string | null;
      decisionId?: string | null;
      cardFocusKind?: 'decision' | 'message' | null;
      cardFocusId?: string | null;
      cardFocusScope?: 'thread' | 'global';
      cardReturnView?: 'thread' | 'decisions' | 'action_cards' | 'all_agents';
    }
  | {
      view: 'action_cards';
    }
  | {
      view: 'all_agents';
      filterBotId: string | null;
    };

const MAX_HISTORY_ENTRIES = 100;
const NAV_DEDUP_MS = 120;

function entriesEqual(a: NavEntry | undefined, b: NavEntry): boolean {
  if (!a || a.view !== b.view) return false;
  if (a.view === 'bot' && b.view === 'bot') {
    return (
      a.botId === b.botId &&
      a.botSettingsOpen === b.botSettingsOpen &&
      a.botSettingsTab === b.botSettingsTab &&
      (a.botSettingsReturnView ?? 'bot') === (b.botSettingsReturnView ?? 'bot')
    );
  }
  if (a.view === 'thread' && b.view === 'thread') {
    return (
      a.threadId === b.threadId &&
      a.subView === b.subView &&
      a.sideThreadId === b.sideThreadId &&
      (a.decisionId ?? null) === (b.decisionId ?? null) &&
      (a.cardFocusKind ?? null) === (b.cardFocusKind ?? null) &&
      (a.cardFocusId ?? null) === (b.cardFocusId ?? null) &&
      (a.cardFocusScope ?? 'thread') === (b.cardFocusScope ?? 'thread') &&
      (a.cardReturnView ?? 'thread') === (b.cardReturnView ?? 'thread')
    );
  }
  if (a.view === 'action_cards' && b.view === 'action_cards') {
    return true;
  }
  if (a.view === 'all_agents' && b.view === 'all_agents') {
    return a.filterBotId === b.filterBotId;
  }
  return false;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (target.isContentEditable) return true;
  return Boolean(target.closest('[contenteditable="true"], [contenteditable=""]'));
}

export class NavigationHistory {
  entries = $state<NavEntry[]>([]);
  index = $state(-1);

  private _isRestoring = false;
  private _restoreDepth = 0;

  get canGoBack(): boolean {
    return this.index > 0;
  }

  get canGoForward(): boolean {
    return this.index >= 0 && this.index < this.entries.length - 1;
  }

  get isRestoring(): boolean {
    return this._isRestoring;
  }

  record(entry: NavEntry): void {
    if (this._isRestoring) return;
    untrack(() => {
      const current = this.index >= 0 ? this.entries[this.index] : undefined;
      if (entriesEqual(current, entry)) return;

      const nextEntries = this.entries.slice(0, this.index + 1);
      nextEntries.push(entry);
      if (nextEntries.length > MAX_HISTORY_ENTRIES) {
        nextEntries.splice(0, nextEntries.length - MAX_HISTORY_ENTRIES);
      }
      this.entries = nextEntries;
      this.index = nextEntries.length - 1;
    });
  }

  async back(apply: (entry: NavEntry) => Promise<void> | void): Promise<boolean> {
    if (!this.canGoBack) return false;
    this.index -= 1;
    const target = this.entries[this.index];
    await this.runRestore(target, apply);
    return true;
  }

  async forward(apply: (entry: NavEntry) => Promise<void> | void): Promise<boolean> {
    if (!this.canGoForward) return false;
    this.index += 1;
    const target = this.entries[this.index];
    await this.runRestore(target, apply);
    return true;
  }

  private async runRestore(
    entry: NavEntry,
    apply: (entry: NavEntry) => Promise<void> | void
  ): Promise<void> {
    this._restoreDepth += 1;
    this._isRestoring = true;
    try {
      await apply(entry);
    } finally {
      await tick();
      await new Promise<void>((resolve) => {
        if (typeof requestAnimationFrame === 'function') {
          requestAnimationFrame(() => resolve());
        } else {
          setTimeout(resolve, 0);
        }
      });
      this._restoreDepth = Math.max(0, this._restoreDepth - 1);
      if (this._restoreDepth === 0) {
        this._isRestoring = false;
      }
    }
  }

  attachListeners(onDirection: (dir: NavDirection) => void): () => void {
    const lastTriggered: Record<NavDirection, number> = { back: 0, forward: 0 };

    const trigger = (dir: NavDirection) => {
      const now = Date.now();
      if (now - lastTriggered[dir] < NAV_DEDUP_MS) return;
      lastTriggered[dir] = now;
      onDirection(dir);
    };

    const getMouseDirection = (e: MouseEvent): NavDirection | null => {
      if (e.button === 3) return 'back';
      if (e.button === 4) return 'forward';
      return null;
    };

    const handleMouseDown = (e: MouseEvent) => {
      if (getMouseDirection(e)) {
        e.preventDefault();
        e.stopPropagation();
      }
    };

    const handleMouseUp = (e: MouseEvent) => {
      const dir = getMouseDirection(e);
      if (dir) {
        e.preventDefault();
        e.stopPropagation();
        trigger(dir);
      }
    };

    const handleAuxClick = (e: MouseEvent) => {
      if (getMouseDirection(e)) {
        e.preventDefault();
        e.stopPropagation();
      }
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey) {
        if (e.key === '[') {
          e.preventDefault();
          trigger('back');
          return;
        }
        if (e.key === ']') {
          e.preventDefault();
          trigger('forward');
          return;
        }
      }

      if (e.altKey && !e.metaKey && !e.ctrlKey && !e.shiftKey) {
        if (isEditableTarget(e.target) || isEditableTarget(document.activeElement)) {
          return;
        }
        if (e.key === 'ArrowLeft') {
          e.preventDefault();
          trigger('back');
        } else if (e.key === 'ArrowRight') {
          e.preventDefault();
          trigger('forward');
        }
      }
    };

    window.addEventListener('mousedown', handleMouseDown, true);
    window.addEventListener('mouseup', handleMouseUp, true);
    window.addEventListener('auxclick', handleAuxClick, true);
    window.addEventListener('keydown', handleKeyDown);

    const clankers = (window as unknown as {
      clankers?: {
        onNavCommand?: (cb: (dir: string) => void) => () => void;
      };
    }).clankers;

    const unsubNavCommand = clankers?.onNavCommand?.((dir) => {
      if (dir === 'back' || dir === 'forward') {
        trigger(dir);
      }
    });

    return () => {
      window.removeEventListener('mousedown', handleMouseDown, true);
      window.removeEventListener('mouseup', handleMouseUp, true);
      window.removeEventListener('auxclick', handleAuxClick, true);
      window.removeEventListener('keydown', handleKeyDown);
      unsubNavCommand?.();
    };
  }
}

export const navHistory = new NavigationHistory();
