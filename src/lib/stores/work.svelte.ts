import { api } from '../api';
import type {
  UpsertWorkItemInput,
  WorkActivityEntry,
  WorkItem,
  WorkNote,
  WorkStatus
} from '../types';

class WorkStore {
  items = $state<WorkItem[]>([]);
  recentNotes = $state<WorkActivityEntry[]>([]);
  notesByItem = $state<Record<string, WorkNote[]>>({});
  loading = $state(false);
  loaded = $state(false);
  error = $state<string | null>(null);

  activeItems = $derived(this.items.filter((w) => w.status !== 'done'));
  activeCount = $derived(this.activeItems.length);

  async refresh(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const snap = await api.listWork({ includeDone: true });
      this.items = snap.items;
      this.recentNotes = snap.recent_notes;
      this.loaded = true;
    } catch (e: unknown) {
      this.error = e instanceof Error ? e.message : 'Failed to load Work Board';
    } finally {
      this.loading = false;
    }
  }

  async loadNotes(workItemId: string): Promise<WorkNote[]> {
    const detail = await api.getWorkItem(workItemId);
    this.notesByItem = { ...this.notesByItem, [workItemId]: detail.notes };
    return detail.notes;
  }

  async upsert(input: UpsertWorkItemInput): Promise<WorkItem> {
    const item = await api.upsertWorkItem(input);
    await this.refresh();
    return item;
  }

  async updateStatus(workItemId: string, status: WorkStatus): Promise<void> {
    this.items = this.items.map((w) => (w.id === workItemId ? { ...w, status } : w));
    await api.updateWorkItem(workItemId, { status });
    await this.refresh();
  }

  async addNote(workItemId: string, text: string, author = 'user'): Promise<WorkNote> {
    const note = await api.addWorkNote(workItemId, text, author);
    const prev = this.notesByItem[workItemId] ?? [];
    this.notesByItem = { ...this.notesByItem, [workItemId]: [...prev, note] };
    await this.refresh();
    return note;
  }

  async remove(workItemId: string): Promise<void> {
    this.items = this.items.filter((w) => w.id !== workItemId);
    await api.deleteWorkItem(workItemId);
    await this.refresh();
  }
}

export const workStore = new WorkStore();
