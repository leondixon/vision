<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { Cpu, RefreshCw, Sparkles } from 'lucide-svelte';
  import { getPermissionModesForAgent } from '../../permissions';
  import { store } from '../../stores/app.svelte';
  import type { IntegrationCheck, ProviderModelOption } from '../../types';
  import Button from '../ui/Button.svelte';
  import HighlightText from './HighlightText.svelte';
  import type { SectionId, StatusTone } from './model';
  import type { SettingsSearch } from './search.svelte';
  import SettingRow from './SettingRow.svelte';
  import SettingsCard from './SettingsCard.svelte';
  import SettingsSection from './SettingsSection.svelte';
  import SettingsSelectMenu, { type MenuOption } from './SettingsSelectMenu.svelte';
  import StatusBadge from './StatusBadge.svelte';
  import TextInput from './TextInput.svelte';

  interface Props {
    search: SettingsSearch;
    onOpen: (id: SectionId) => void;
  }

  let { search, onOpen }: Props = $props();

  type AutoSaveKey = 'antigravity_cli_path' | 'antigravity_model' | 'claude_cli_path' | 'claude_model';
  type PermissionKey = 'antigravity_permission_mode' | 'claude_permission_mode';
  type SavedFeedbackKey = AutoSaveKey | PermissionKey;
  type IntegrationId = 'antigravity' | 'claude_code';

  interface ProviderStatus {
    tone: StatusTone;
    label: string;
  }

  interface ProviderSpec {
    entryId: string;
    integrationId: IntegrationId;
    title: string;
    idPrefix: string;
    status: ProviderStatus;
    check: IntegrationCheck | undefined;
    cliKey: AutoSaveKey;
    modelKey: AutoSaveKey;
    permKey: PermissionKey;
    cliPlaceholder: string;
    modelPlaceholder: string;
    modelOptions: ProviderModelOption[];
    modes: MenuOption[];
  }

  const AUTO_SAVE_MS = 400;
  const SAVED_HINT_MS = 2000;

  let testingId = $state<IntegrationId | null>(null);
  let refreshingModels = $state(false);
  let refreshingUsage = $state(false);
  let destroyed = false;

  // Local drafts so an in-flight save can't overwrite what the user is still typing.
  let fieldDrafts = $state<Record<AutoSaveKey, string>>({
    antigravity_cli_path: store.settings.antigravity_cli_path ?? '',
    antigravity_model: store.settings.antigravity_model ?? '',
    claude_cli_path: store.settings.claude_cli_path ?? '',
    claude_model: store.settings.claude_model ?? ''
  });
  let savedField = $state<SavedFeedbackKey | null>(null);
  const saveTimers = new Map<AutoSaveKey, ReturnType<typeof setTimeout>>();
  let savedHintTimer: ReturnType<typeof setTimeout> | null = null;

  function providerStatus(check: IntegrationCheck | undefined, bin: string, loginCmd: string): ProviderStatus {
    if (!check) return { tone: 'neutral', label: 'Checking…' };
    if (check.available) return { tone: 'ok', label: check.version ? `Connected · ${check.version}` : 'Connected' };
    if (!check.binary_path) return { tone: 'neutral', label: `Not found · Install ${bin}` };
    if (/sign(ed)? in|log ?in|authenticat/i.test(check.detail)) {
      return { tone: 'neutral', label: `Not signed in · Run ${loginCmd}` };
    }
    return { tone: 'error', label: 'Error · See details' };
  }

  function uniqueModels(models: ProviderModelOption[] | undefined): ProviderModelOption[] {
    const seen = new Set<string>();
    return (models ?? []).filter((m) => {
      if (!m.id || seen.has(m.id)) return false;
      seen.add(m.id);
      return true;
    });
  }

  function permissionModes(agent: 'agy' | 'claude'): MenuOption[] {
    return getPermissionModesForAgent(agent, store.providerModels, store.agents).map((m) => ({
      id: m.id,
      name: m.name,
      description: m.description
    }));
  }

  const providerSpecs = $derived<ProviderSpec[]>([
    {
      entryId: 'provider-antigravity',
      integrationId: 'antigravity',
      title: 'Antigravity',
      idPrefix: 'agy',
      status: providerStatus(store.integrations?.antigravity, 'agy', 'agy acp --login'),
      check: store.integrations?.antigravity,
      cliKey: 'antigravity_cli_path',
      modelKey: 'antigravity_model',
      permKey: 'antigravity_permission_mode',
      cliPlaceholder: 'agy',
      modelPlaceholder: 'neon',
      // Datalist suggestions keep custom model ids possible while surfacing discovered ones.
      modelOptions: uniqueModels(store.providerModels?.antigravity?.models),
      modes: permissionModes('agy')
    },
    {
      entryId: 'provider-claude',
      integrationId: 'claude_code',
      title: 'Claude Code',
      idPrefix: 'claude',
      status: providerStatus(store.integrations?.claude_code, 'claude', 'claude auth login'),
      check: store.integrations?.claude_code,
      cliKey: 'claude_cli_path',
      modelKey: 'claude_model',
      permKey: 'claude_permission_mode',
      cliPlaceholder: 'claude',
      modelPlaceholder: 'sonnet',
      modelOptions: uniqueModels(store.providerModels?.claude_code?.models),
      modes: permissionModes('claude')
    }
  ]);

  onMount(() => {
    void store.refreshIntegrations();
    if (!store.antigravityUsage) void store.refreshAntigravityUsage(false);
    if (!store.claudeUsage) void store.refreshClaudeUsage(false);
  });

  onDestroy(() => {
    destroyed = true;
    for (const key of [...saveTimers.keys()]) void flushSave(key);
    if (savedHintTimer) clearTimeout(savedHintTimer);
  });

  function updateDraft(key: AutoSaveKey, value: string) {
    fieldDrafts[key] = value;
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.set(key, setTimeout(() => void flushSave(key), AUTO_SAVE_MS));
  }

  async function flushSave(key: AutoSaveKey) {
    const pending = saveTimers.get(key);
    if (pending) clearTimeout(pending);
    saveTimers.delete(key);
    const value = fieldDrafts[key];
    if (value === store.settings[key]) return;
    await store.patchSettings({ [key]: value });
    if (destroyed) return;
    // patchSettings reports its own failures; only confirm when the server echoed our value.
    if (store.settings[key] !== value) return;
    flashSaved(key);
  }

  function flashSaved(key: SavedFeedbackKey) {
    savedField = key;
    if (savedHintTimer) clearTimeout(savedHintTimer);
    savedHintTimer = setTimeout(() => {
      if (savedField === key) savedField = null;
    }, SAVED_HINT_MS);
  }

  async function savePermissionMode(key: PermissionKey, value: string) {
    await store.patchSettings({ [key]: value });
    if (destroyed || store.settings[key] !== value) return;
    flashSaved(key);
  }

  async function runTest(id: IntegrationId) {
    testingId = id;
    try {
      const check = await store.testIntegration(id);
      store.showToast(`${check.name}: ${check.available ? 'Connected' : 'Not ready — see details'}`, {
        variant: check.available ? 'success' : 'info'
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Test failed', { variant: 'error' });
    } finally {
      testingId = null;
    }
  }

  async function refreshModels() {
    refreshingModels = true;
    try {
      await store.refreshProviderModels(true);
      store.showToast('Models refreshed', { variant: 'success' });
    } finally {
      refreshingModels = false;
    }
  }

  async function refreshUsage() {
    refreshingUsage = true;
    try {
      await store.refreshAllUsage(true);
    } finally {
      refreshingUsage = false;
    }
  }
</script>

{#snippet savedHint(key: SavedFeedbackKey)}
  <span class="saved-hint" aria-live="polite">{savedField === key ? 'Saved ✓' : ''}</span>
{/snippet}

<SettingsSection id="providers" {search} {onOpen}>
  {#snippet actions()}
    <Button variant="secondary" size="sm" loading={refreshingModels} onclick={() => void refreshModels()}>
      {#if !refreshingModels}<RefreshCw size={12} aria-hidden="true" />{/if}
      <span>{refreshingModels ? 'Refreshing…' : 'Refresh models'}</span>
    </Button>
  {/snippet}

  {#each providerSpecs as spec (spec.entryId)}
    {#if search.show(spec.entryId)}
      {@const currentMode = spec.modes.find(
        (m) => m.id.toLowerCase() === (store.settings[spec.permKey] || 'default').toLowerCase()
      )}
      <SettingsCard as="section" aria-labelledby={`${spec.idPrefix}-card-title`}>
        {#snippet icon()}
          {#if spec.integrationId === 'antigravity'}
            <Sparkles size={15} aria-hidden="true" />
          {:else}
            <Cpu size={15} aria-hidden="true" />
          {/if}
        {/snippet}
        {#snippet heading()}
          <strong id={`${spec.idPrefix}-card-title`}>
            <HighlightText text={search.entry(spec.entryId).label} {search} />
          </strong>
          <StatusBadge tone={spec.status.tone} label={spec.status.label} />
        {/snippet}
        {#snippet actions()}
          <Button
            variant="secondary"
            size="sm"
            loading={testingId === spec.integrationId}
            aria-label={`Check ${spec.title} connection`}
            onclick={() => void runTest(spec.integrationId)}
          >
            {testingId === spec.integrationId ? 'Checking…' : 'Check again'}
          </Button>
        {/snippet}

        {#if spec.check?.detail}
          <p class="card-detail">{spec.check.detail}</p>
        {/if}

        <div class="setting-rows">
          <SettingRow labelId={`${spec.idPrefix}-cli-label`} forId={`${spec.idPrefix}-cli`} label="CLI path">
            {#snippet description()}
              Leave empty to use <code>{spec.cliPlaceholder}</code> from your PATH.
            {/snippet}
            {@render savedHint(spec.cliKey)}
            <TextInput
              id={`${spec.idPrefix}-cli`}
              placeholder={spec.cliPlaceholder}
              aria-describedby={`${spec.idPrefix}-cli-label-desc`}
              value={fieldDrafts[spec.cliKey]}
              oninput={(e) => updateDraft(spec.cliKey, e.currentTarget.value)}
              onblur={() => void flushSave(spec.cliKey)}
            />
          </SettingRow>

          <SettingRow
            labelId={`${spec.idPrefix}-model-label`}
            forId={`${spec.idPrefix}-model`}
            label="Default model"
            description="Used for new chats. Pick a discovered model or type any id."
          >
            {@render savedHint(spec.modelKey)}
            <TextInput
              id={`${spec.idPrefix}-model`}
              placeholder={spec.modelPlaceholder}
              list={`settings-${spec.idPrefix}-models`}
              autocomplete="off"
              aria-describedby={`${spec.idPrefix}-model-label-desc`}
              value={fieldDrafts[spec.modelKey]}
              oninput={(e) => updateDraft(spec.modelKey, e.currentTarget.value)}
              onblur={() => void flushSave(spec.modelKey)}
            />
            <datalist id={`settings-${spec.idPrefix}-models`}>
              {#each spec.modelOptions as m (m.id)}
                <option value={m.id}>{m.name}</option>
              {/each}
            </datalist>
          </SettingRow>

          <SettingRow
            labelId={`${spec.idPrefix}-perm-label`}
            label="Permission mode"
            description={currentMode?.description || 'How often the agent asks before acting.'}
          >
            {@render savedHint(spec.permKey)}
            <SettingsSelectMenu
              id={`${spec.idPrefix}-perm`}
              labelId={`${spec.idPrefix}-perm-label`}
              options={spec.modes}
              value={store.settings[spec.permKey]}
              onSelect={(v) => void savePermissionMode(spec.permKey, v)}
            />
          </SettingRow>
        </div>

        {#if spec.integrationId === 'antigravity' && store.antigravityUsage?.available && store.antigravityUsage.groups.length > 0}
          <div class="quota-box">
            <div class="quota-hdr">
              <span>Antigravity quota</span>
              <Button variant="ghost" size="xs" loading={refreshingUsage} onclick={() => void refreshUsage()}>
                {refreshingUsage ? 'Updating…' : 'Refresh'}
              </Button>
            </div>
            {#each store.antigravityUsage.groups as grp}
              {#each grp.buckets as b}
                <div class="quota-row">
                  <span>{b.name}</span>
                  <span>{Math.round(b.remaining_pct)}% left</span>
                </div>
              {/each}
            {/each}
          </div>
        {:else if spec.integrationId === 'claude_code' && store.claudeUsage?.available && store.claudeUsage.groups.length > 0}
          <div class="quota-box">
            <div class="quota-hdr">
              <span>Claude subscription quota</span>
              <Button variant="ghost" size="xs" loading={refreshingUsage} onclick={() => void refreshUsage()}>
                {refreshingUsage ? 'Updating…' : 'Refresh'}
              </Button>
            </div>
            {#each store.claudeUsage.groups as grp}
              {#each grp.buckets as b}
                <div class="quota-row">
                  <span>{b.name}</span>
                  <span>{Math.round(b.remaining_pct)}% left</span>
                </div>
              {/each}
            {/each}
          </div>
        {/if}
      </SettingsCard>
    {/if}
  {/each}
</SettingsSection>

<style>
  .setting-rows {
    display: flex;
    flex-direction: column;
  }

  .saved-hint {
    font-size: 11px;
    color: var(--success);
    white-space: nowrap;
  }

  .quota-box {
    margin-top: 4px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }

  .quota-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .quota-row {
    display: flex;
    justify-content: space-between;
    color: var(--text-primary);
  }
</style>
