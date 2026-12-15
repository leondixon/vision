import { api } from '../../api';
import { store } from '../../stores/app.svelte';
import type { LinearIssue, SlackChannel, SlackMessage } from '../../types';

export interface LinearTabSnapshot {
  query: string;
  status: string;
  selectedIssue: LinearIssue | null;
}

export interface SlackTabSnapshot {
  selectedChannel: string;
  selectedThreadTs: string | null;
  threadMessages: SlackMessage[];
}

export function issueCode(issue: LinearIssue): string {
  return issue.identifier || issue.id;
}

export function issueStateText(issue: LinearIssue): string {
  if (typeof issue.status === 'string' && issue.status) return issue.status;
  if (typeof issue.state === 'string' && issue.state) return issue.state;
  if (issue.state && typeof issue.state === 'object' && issue.state.name) return issue.state.name;
  return '';
}

function issueAssigneeText(issue: LinearIssue): string {
  if (!issue.assignee) return '';
  if (typeof issue.assignee === 'string') return issue.assignee;
  return issue.assignee.name || '';
}

export function slackAuthor(msg: SlackMessage): string {
  return msg.username || msg.author || msg.user || 'user';
}

function errorMessage(e: unknown, fallback: string): string {
  return (e as { message?: string } | null)?.message || fallback;
}

export class LinearTabState {
  query = $state('');
  status = $state('');
  loading = $state(false);
  issues = $state<LinearIssue[]>([]);
  error = $state<string | null>(null);
  selectedIssue = $state<LinearIssue | null>(null);
  loadingDetail = $state(false);
  loadedVersion = $state(-1);

  // Monotonic request ids: a slower, older response must never overwrite a newer one.
  #listSeq = 0;
  #issueSeq = 0;

  needsSetup = $derived(
    Boolean(
      (store.externalStatus && !store.externalStatus.linear.configured) ||
        (this.error && /not configured|LINEAR_API_KEY/i.test(this.error))
    )
  );

  snapshot(): LinearTabSnapshot {
    return { query: this.query, status: this.status, selectedIssue: this.selectedIssue };
  }

  /** In-flight responses belong to the previous chat; drop them so they can't overwrite this chat's state. */
  restore(saved: LinearTabSnapshot | undefined) {
    this.#listSeq++;
    this.#issueSeq++;
    this.loading = false;
    this.loadingDetail = false;
    this.query = saved?.query ?? '';
    this.status = saved?.status ?? '';
    this.selectedIssue = saved?.selectedIssue ?? null;
  }

  async load() {
    const seq = ++this.#listSeq;
    this.loading = true;
    this.error = null;
    try {
      const res = await api.listLinearIssues({
        q: this.query.trim() || undefined,
        status: this.status || undefined
      });
      if (seq !== this.#listSeq) return;
      this.issues = res.issues ?? [];
    } catch (e) {
      if (seq !== this.#listSeq) return;
      this.issues = [];
      this.selectedIssue = null;
      this.error = errorMessage(e, 'Failed to load Linear issues');
    } finally {
      if (seq === this.#listSeq) this.loading = false;
    }
  }

  async toggleIssue(issue: LinearIssue) {
    const seq = ++this.#issueSeq;
    const code = issueCode(issue);
    if (this.selectedIssue && issueCode(this.selectedIssue) === code) {
      this.selectedIssue = null;
      this.loadingDetail = false;
      return;
    }
    this.selectedIssue = issue;
    this.loadingDetail = true;
    try {
      const detail = await api.getLinearIssue(code);
      if (seq !== this.#issueSeq) return;
      this.selectedIssue = detail.issue;
    } catch {
      // Detail is an enhancement; the summary row already shown stays usable.
    } finally {
      if (seq === this.#issueSeq) this.loadingDetail = false;
    }
  }

  attach(issue: LinearIssue) {
    const code = issueCode(issue);
    const state = issueStateText(issue);
    const commentsSnippet = (issue.comments ?? [])
      .slice(-3)
      .map((c) => `${c.author || c.user || 'User'}: ${c.body}`)
      .join('\n');
    const snippetParts = [
      `${code}: ${issue.title}`,
      state ? `Status: ${state}` : '',
      issue.description ? issue.description : '',
      commentsSnippet ? `Recent comments:\n${commentsSnippet}` : ''
    ].filter(Boolean);

    store.attachContextItem({
      id: `linear:${code}`,
      kind: 'linear',
      ref_id: code,
      title: `${code} ${issue.title}`,
      subtitle: state || 'Linear issue',
      url: issue.url ?? null,
      snippet: snippetParts.join('\n\n'),
      metadata: {
        status: state,
        priority: issue.priority_label ?? issue.priority,
        assignee: issueAssigneeText(issue)
      }
    });
  }
}

export class SlackTabState {
  loading = $state(false);
  channels = $state<SlackChannel[]>([]);
  selectedChannel = $state('');
  messages = $state<SlackMessage[]>([]);
  error = $state<string | null>(null);
  selectedThreadTs = $state<string | null>(null);
  threadMessages = $state<SlackMessage[]>([]);
  loadingThread = $state(false);
  loadedVersion = $state(-1);

  #chanSeq = 0;
  #histSeq = 0;
  #threadSeq = 0;

  needsSetup = $derived(
    Boolean(
      (store.externalStatus && !store.externalStatus.slack.configured) ||
        (this.error && /not configured|SLACK_BOT_TOKEN/i.test(this.error))
    )
  );

  snapshot(): SlackTabSnapshot {
    return {
      selectedChannel: this.selectedChannel,
      selectedThreadTs: this.selectedThreadTs,
      threadMessages: [...this.threadMessages]
    };
  }

  /** The channel list is workspace-wide, so only in-flight history/thread requests are dropped. */
  restore(saved: SlackTabSnapshot | undefined) {
    this.#histSeq++;
    this.#threadSeq++;
    this.loading = false;
    this.loadingThread = false;
    this.selectedChannel = saved?.selectedChannel ?? '';
    this.selectedThreadTs = saved?.selectedThreadTs ?? null;
    this.threadMessages = saved ? [...saved.threadMessages] : [];
  }

  async loadChannels() {
    const seq = ++this.#chanSeq;
    this.loading = true;
    this.error = null;
    // Once history loading starts, loadHistory owns `loading` (a channel switch may supersede it).
    let delegated = false;
    try {
      const res = await api.listSlackChannels();
      if (seq !== this.#chanSeq) return;
      this.channels = res.channels ?? [];
      if (!this.selectedChannel && this.channels.length > 0) {
        this.selectedChannel = this.channels[0].id || this.channels[0].name;
      }
      if (this.selectedChannel) {
        delegated = true;
        await this.loadHistory(this.selectedChannel);
      }
    } catch (e) {
      if (seq !== this.#chanSeq) return;
      this.channels = [];
      this.selectedChannel = '';
      this.messages = [];
      this.error = errorMessage(e, 'Failed to load Slack channels');
    } finally {
      if (!delegated && seq === this.#chanSeq) this.loading = false;
    }
  }

  async loadHistory(channel: string) {
    const seq = ++this.#histSeq;
    this.#threadSeq++;
    this.selectedChannel = channel;
    this.selectedThreadTs = null;
    this.threadMessages = [];
    this.loadingThread = false;
    if (!channel) return;
    this.loading = true;
    this.error = null;
    try {
      const res = await api.getSlackHistory(channel, { limit: 25 });
      if (seq !== this.#histSeq) return;
      this.messages = res.messages ?? [];
    } catch (e) {
      if (seq !== this.#histSeq) return;
      this.error = errorMessage(e, 'Failed to load Slack history');
    } finally {
      if (seq === this.#histSeq) this.loading = false;
    }
  }

  /** Reloads the restored channel after a chat switch, falling back to the first channel. */
  reloadSelectedChannel() {
    if (this.selectedChannel) {
      void this.loadHistory(this.selectedChannel);
    } else if (this.channels.length > 0) {
      void this.loadHistory(this.channels[0].id || this.channels[0].name);
    }
  }

  async toggleThread(msg: SlackMessage) {
    const seq = ++this.#threadSeq;
    const ts = msg.thread_ts || msg.ts;
    if (this.selectedThreadTs === ts) {
      this.selectedThreadTs = null;
      this.threadMessages = [];
      this.loadingThread = false;
      return;
    }
    this.selectedThreadTs = ts;
    this.threadMessages = [];
    this.loadingThread = true;
    try {
      const res = await api.getSlackHistory(this.selectedChannel, { thread_ts: ts, limit: 25 });
      if (seq !== this.#threadSeq) return;
      this.threadMessages = res.messages ?? [];
    } catch {
      if (seq !== this.#threadSeq) return;
      this.threadMessages = [msg];
    } finally {
      if (seq === this.#threadSeq) this.loadingThread = false;
    }
  }

  channelLabel(idOrName: string): string {
    const ch = this.channels.find((c) => c.id === idOrName || c.name === idOrName);
    return ch ? `#${ch.name}` : `#${idOrName}`;
  }

  attachChannel() {
    const channel = this.selectedChannel;
    if (!channel) return;
    const label = this.channelLabel(channel);
    const snippet = this.messages
      .slice(0, 10)
      .map((m) => `${slackAuthor(m)}: ${m.text}`)
      .join('\n');

    store.attachContextItem({
      id: `slack:${channel}`,
      kind: 'slack',
      ref_id: channel,
      title: `Slack ${label}`,
      subtitle: `${this.messages.length} recent messages`,
      url: null,
      snippet: snippet || `Channel ${label}`,
      metadata: { channel }
    });
  }

  attachMessage(msg: SlackMessage, replies?: SlackMessage[]) {
    const channel = this.selectedChannel;
    const label = this.channelLabel(channel);
    const ts = msg.thread_ts || msg.ts;
    const list = replies && replies.length > 0 ? replies : [msg];
    const snippet = list.map((m) => `${slackAuthor(m)}: ${m.text}`).join('\n');

    store.attachContextItem({
      id: `slack:${channel}:${ts}`,
      kind: 'slack',
      ref_id: `${channel}:${ts}`,
      title: `${label} thread`,
      subtitle: msg.text.slice(0, 60),
      url: null,
      snippet,
      metadata: { channel, thread_ts: ts }
    });
  }
}
