import {
  cloneDefaultShortcuts,
  DEFAULT_SHORTCUTS,
  loadShortcuts,
  matchesAccelerator,
  normalizeAccelerator,
  saveShortcuts,
  type ShortcutAction,
  type ShortcutBinding,
  type ShortcutScope
} from '../shortcuts';

function getStorage(): Storage | null {
  try {
    return typeof window !== 'undefined' ? window.localStorage : null;
  } catch {
    return null;
  }
}

class ShortcutsStore {
  bindings = $state<ShortcutBinding[]>(loadShortcuts(getStorage()));

  private persist() {
    saveShortcuts(getStorage(), this.bindings);
  }

  get isDefault(): boolean {
    if (this.bindings.length !== DEFAULT_SHORTCUTS.length) return false;
    return this.bindings.every((b, idx) => {
      const def = DEFAULT_SHORTCUTS[idx];
      return (
        b.id === def.id &&
        normalizeAccelerator(b.keys) === normalizeAccelerator(def.keys) &&
        b.scope === def.scope &&
        b.enabled === def.enabled &&
        JSON.stringify(b.action) === JSON.stringify(def.action)
      );
    });
  }

  add(input: { keys: string; action: ShortcutAction; scope?: ShortcutScope }): ShortcutBinding {
    const scope: ShortcutScope = input.scope ?? (input.action.type === 'select-model' ? 'chat' : 'global');
    const binding: ShortcutBinding = {
      id: `custom-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
      keys: normalizeAccelerator(input.keys),
      scope,
      action: input.action,
      enabled: true
    };
    this.bindings = [...this.bindings, binding];
    this.persist();
    return binding;
  }

  update(
    id: string,
    patch: Partial<Pick<ShortcutBinding, 'keys' | 'action' | 'scope' | 'enabled'>>
  ): void {
    this.bindings = this.bindings.map((b) => {
      if (b.id !== id) return b;
      const nextAction = patch.action ?? b.action;
      const nextScope =
        patch.scope ?? (patch.action ? (nextAction.type === 'select-model' ? 'chat' : 'global') : b.scope);
      return {
        ...b,
        ...patch,
        keys: patch.keys !== undefined ? normalizeAccelerator(patch.keys) : b.keys,
        action: nextAction,
        scope: nextScope
      };
    });
    this.persist();
  }

  remove(id: string): void {
    this.bindings = this.bindings.filter((b) => b.id !== id);
    this.persist();
  }

  resetDefaults(): void {
    this.bindings = cloneDefaultShortcuts();
    this.persist();
  }

  findMatch(
    e: KeyboardEvent,
    opts: { isMac: boolean; inChat: boolean }
  ): ShortcutBinding | null {
    for (const b of this.bindings) {
      if (!b.enabled) continue;
      if (b.scope === 'chat' && !opts.inChat) continue;
      if (matchesAccelerator(e, b.keys, opts.isMac)) {
        return b;
      }
    }
    return null;
  }
}

export const shortcutsStore = new ShortcutsStore();
