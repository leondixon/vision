import { store } from '../../stores/app.svelte';
import { teamStore } from '../../stores/team.svelte';
import type { TeamBrainConfig, TeamBrainMode, TeamConnectionTestResult } from '../../teamTypes';
import type { AgentStatusView } from '../../types';
import { LOCAL_MACHINE } from './model';

// Draft state lives in the modal (not the section components) so it survives switching sections
// and feeds the modal's discard confirmation.

export class AgentFormState {
  id = $state('');
  name = $state('');
  description = $state('');
  command = $state('');
  args = $state('');
  defaultModel = $state('');
  saving = $state(false);
  error = $state<string | null>(null);
  deletingId = $state<string | null>(null);

  dirty = $derived(
    Boolean(
      this.id.trim() ||
        this.name.trim() ||
        this.description.trim() ||
        this.command.trim() ||
        this.args.trim() ||
        this.defaultModel.trim()
    )
  );

  async submit() {
    if (this.saving) return;
    this.error = null;
    const id = this.id.trim();
    const name = this.name.trim();
    const command = this.command.trim();
    if (!id || !name || !command) {
      this.error = 'ID, Name, and Command are required.';
      return;
    }
    this.saving = true;
    try {
      await store.upsertAgent({
        id,
        name,
        description: this.description.trim(),
        transport: 'acp',
        command,
        args: this.args.trim().split(/\s+/).filter(Boolean),
        env: {},
        default_model: this.defaultModel.trim(),
        enabled: true
      });
      store.showToast(`Added agent ${name}`, { variant: 'success' });
      this.id = '';
      this.name = '';
      this.description = '';
      this.command = '';
      this.args = '';
      this.defaultModel = '';
    } catch (err: any) {
      this.error = err?.message || 'Failed to save agent';
    } finally {
      this.saving = false;
    }
  }

  /** Resolves true when the agent was deleted. */
  async remove(agent: AgentStatusView): Promise<boolean> {
    if (this.deletingId) return false;
    this.deletingId = agent.id;
    try {
      await store.deleteAgent(agent.id);
      store.showToast(`Deleted agent ${agent.name}`, { variant: 'success' });
      return true;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete agent', { variant: 'error' });
      return false;
    } finally {
      this.deletingId = null;
    }
  }
}

export class CredentialsState {
  linear = $state(store.settings.linear_api_key ?? '');
  slack = $state(store.settings.slack_bot_token ?? '');
  saving = $state(false);

  dirty = $derived(
    this.linear !== (store.settings.linear_api_key ?? '') || this.slack !== (store.settings.slack_bot_token ?? '')
  );

  constructor() {
    $effect(() => {
      this.linear = store.settings.linear_api_key ?? '';
      this.slack = store.settings.slack_bot_token ?? '';
    });
  }

  async save() {
    this.saving = true;
    try {
      const linearKey = this.linear.trim();
      const slackToken = this.slack.trim();
      await store.patchSettings({ linear_api_key: linearKey, slack_bot_token: slackToken });
      const saved =
        (store.settings.linear_api_key ?? '') === linearKey && (store.settings.slack_bot_token ?? '') === slackToken;
      if (saved) {
        this.linear = linearKey;
        this.slack = slackToken;
        store.showToast('API credentials saved', { variant: 'success' });
      }
    } finally {
      this.saving = false;
    }
  }
}

export function normalizeBrainUrl(raw: string): { url: string } | { error: string } {
  const trimmed = raw.trim();
  if (!trimmed) return { error: 'Enter the VM backend URL.' };
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return { error: 'Enter a full URL, e.g. http://my-vm.tailnet:47821.' };
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return { error: 'URL must use http:// or https://.' };
  }
  if (parsed.username || parsed.password) {
    return { error: 'Remove credentials from the URL; use the Auth Token field instead.' };
  }
  if (parsed.search || parsed.hash) {
    return { error: 'URL must not include a query string or #fragment.' };
  }
  return { url: `${parsed.origin}${parsed.pathname.replace(/\/+$/, '')}` };
}

export class BrainState {
  mode = $state<TeamBrainMode>(teamStore.brainConfig.mode);
  url = $state(teamStore.brainConfig.remoteUrl);
  token = $state(teamStore.brainConfig.authToken);
  testing = $state(false);
  saving = $state(false);
  testResult = $state<TeamConnectionTestResult | null>(null);
  error = $state<string | null>(null);

  dirty = $derived(
    this.mode !== teamStore.brainConfig.mode ||
      (this.mode === 'remote' &&
        (this.url.trim() !== teamStore.brainConfig.remoteUrl || this.token.trim() !== teamStore.brainConfig.authToken))
  );

  constructor() {
    $effect(() => {
      const config = teamStore.brainConfig;
      this.mode = config.mode;
      this.url = config.remoteUrl;
      this.token = config.authToken;
    });
  }

  resetFeedback() {
    this.testResult = null;
    this.error = null;
  }

  private buildConfig(): TeamBrainConfig | null {
    let remoteUrl = this.url.trim();
    if (this.mode === 'remote') {
      const result = normalizeBrainUrl(this.url);
      if ('error' in result) {
        this.error = result.error;
        return null;
      }
      remoteUrl = result.url;
    }
    this.error = null;
    return { mode: this.mode, remoteUrl, authToken: this.token.trim() };
  }

  async test() {
    const config = this.buildConfig();
    if (!config) return;
    this.testing = true;
    this.testResult = null;
    try {
      this.testResult = await teamStore.testConnection(config);
    } catch (err: any) {
      this.testResult = { ok: false, latencyMs: 0, message: err?.message || 'Connection test failed' };
    } finally {
      this.testing = false;
    }
  }

  async save() {
    const config = this.buildConfig();
    if (!config) return;
    this.saving = true;
    try {
      await teamStore.setBrainConfig(config);
      this.url = config.remoteUrl;
      this.token = config.authToken;
      // setBrainConfig reports connection failures via connectionStatus rather than throwing.
      if (teamStore.connectionStatus === 'error') {
        this.error = teamStore.connectionError || 'Saved, but the bots backend could not be reached.';
        store.showToast('Saved, but could not connect to the bots backend', { variant: 'error' });
      } else if (teamStore.connectionStatus === 'connected') {
        store.showToast(
          config.mode === 'remote' ? 'Saved — Bots connected to Cloud VM' : `Saved — Bots running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      } else {
        store.showToast(
          config.mode === 'remote' ? 'Saved — connecting to Cloud VM…' : `Saved — Bots running ${LOCAL_MACHINE}`,
          { variant: 'success' }
        );
      }
    } catch (err: any) {
      this.error = err?.message || 'Failed to save Cloud Brain settings';
    } finally {
      this.saving = false;
    }
  }
}
