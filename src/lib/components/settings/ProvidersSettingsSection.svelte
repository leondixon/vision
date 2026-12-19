<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { Cpu, Layers, RefreshCw, Sparkles } from 'lucide-svelte';
  import {
    buildModelFamiliesForAgent,
    buildUnifiedModelFamilies,
    findFamilyForModel,
    isOrchestratorCapableFamily,
    resolveEffortForModel,
    resolveModelForEffort,
    type EffortLevel,
    type EffortVariant,
    type ModelFamily
  } from '../../models';
  import { getPermissionModesForAgent } from '../../permissions';
  import { store } from '../../stores/app.svelte';
  import type { IntegrationCheck } from '../../types';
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

  type AutoSaveKey = 'antigravity_cli_path' | 'claude_cli_path';
  type ModelKey = 'antigravity_model' | 'claude_model';
  type EffortFeedbackKey = 'antigravity_effort' | 'claude_effort';
  type PermissionKey = 'antigravity_permission_mode' | 'claude_permission_mode';
  type SavedFeedbackKey =
    | AutoSaveKey
    | ModelKey
    | EffortFeedbackKey
    | PermissionKey
    | 'orch_main'
    | 'orch_main_effort'
    | 'orch_sub'
    | 'orch_sub_effort';
  type IntegrationId = 'antigravity' | 'claude_code';

  interface ProviderStatus {
    tone: StatusTone;
    label: string;
  }

  interface ProviderSpec {
    entryId: string;
    integrationId: IntegrationId;
    agentId: 'agy' | 'claude';
    title: string;
    idPrefix: string;
    status: ProviderStatus;
    check: IntegrationCheck | undefined;
    cliKey: AutoSaveKey;
    modelKey: ModelKey;
    effortFeedbackKey: EffortFeedbackKey;
    permKey: PermissionKey;
    cliPlaceholder: string;
    families: ModelFamily[];
    activeFamily: ModelFamily | null;
    modelOptions: MenuOption[];
    selectedModelValue: string;
    activeEffort: EffortVariant | null;
    effortOptions: MenuOption[];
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
    claude_cli_path: store.settings.claude_cli_path ?? ''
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

  function buildProviderModelState(agentId: 'agy' | 'claude', modelKey: ModelKey) {
    const families = buildModelFamiliesForAgent(agentId, store.providerModels, store.agents);
    const storedModel = (store.settings[modelKey] ?? '').trim();
    const activeFamily = findFamilyForModel(storedModel, families, agentId);
    const modelOptions: MenuOption[] = families.map((fam) => ({
      id: fam.key,
      name: fam.label
    }));
    if (!activeFamily && storedModel) {
      modelOptions.unshift({
        id: storedModel,
        name: storedModel,
        description: 'Custom model ID'
      });
    }
    const supportedEfforts = activeFamily?.supportedEfforts ?? [];
    const activeEffort = resolveEffortForModel(storedModel, activeFamily, store.effort);
    const effortOptions: MenuOption[] =
      supportedEfforts.length >= 2
        ? supportedEfforts.map((v) => ({ id: v.id, name: v.label }))
        : [];
    return {
      families,
      activeFamily,
      modelOptions,
      selectedModelValue: activeFamily?.key ?? storedModel,
      activeEffort,
      effortOptions
    };
  }

  const unifiedFamilies = $derived(
    buildUnifiedModelFamilies(store.providerModels, store.agents, store.integrations)
  );
  const orchMainFamilies = $derived(unifiedFamilies.filter(isOrchestratorCapableFamily));
  const orchMainFamily = $derived(
    findFamilyForModel(
      store.settings.orchestration_main_model || 'gemini-4-neon-high',
      orchMainFamilies,
      store.settings.orchestration_main_agent || 'agy'
    ) ??
      orchMainFamilies[0] ??
      null
  );
  const orchMainEffort = $derived(
    resolveEffortForModel(
      store.settings.orchestration_main_model || 'gemini-4-neon-high',
      orchMainFamily,
      'high'
    )
  );
  const orchSubFamily = $derived(
    findFamilyForModel(
      store.settings.orchestration_sub_model || 'gemini-4-helium-xhigh',
      unifiedFamilies,
      store.settings.orchestration_sub_agent || 'agy'
    ) ??
      unifiedFamilies[0] ??
      null
  );
  const orchSubEffort = $derived(
    resolveEffortForModel(
      store.settings.orchestration_sub_model || 'gemini-4-helium-xhigh',
      orchSubFamily,
      'xhigh'
    )
  );
  const orchMainOptions = $derived<MenuOption[]>(
    orchMainFamilies.map((f) => ({ id: `${f.agentId ?? 'agy'}:${f.key}`, name: f.label }))
  );
  const orchSubOptions = $derived<MenuOption[]>(
    unifiedFamilies.map((f) => ({ id: `${f.agentId ?? 'agy'}:${f.key}`, name: f.label }))
  );
  const orchMainEffortOptions = $derived<MenuOption[]>(
    (orchMainFamily?.supportedEfforts.length ?? 0) >= 2
      ? orchMainFamily!.supportedEfforts.map((v) => ({ id: v.id, name: v.label }))
      : []
  );
  const orchSubEffortOptions = $derived<MenuOption[]>(
    (orchSubFamily?.supportedEfforts.length ?? 0) >= 2
      ? orchSubFamily!.supportedEfforts.map((v) => ({ id: v.id, name: v.label }))
      : []
  );

  async function saveOrchMainFamily(compositeId: string) {
    const family = orchMainFamilies.find((f) => `${f.agentId ?? 'agy'}:${f.key}` === compositeId);
    if (!family) return;
    const desired: EffortLevel = orchMainEffort?.id ?? 'high';
    const nextModel = resolveModelForEffort(family, desired);
    const nextAgent = family.agentId || 'agy';
    await store.patchSettings({
      orchestration_main_agent: nextAgent,
      orchestration_main_model: nextModel
    });
    if (!destroyed) flashSaved('orch_main');
  }

  async function saveOrchMainEffort(effortId: string) {
    if (!orchMainFamily) return;
    const nextModel = resolveModelForEffort(orchMainFamily, effortId as EffortLevel);
    await store.patchSettings({
      orchestration_main_agent: orchMainFamily.agentId || 'agy',
      orchestration_main_model: nextModel
    });
    if (!destroyed) flashSaved('orch_main_effort');
  }

  async function saveOrchSubFamily(compositeId: string) {
    const family = unifiedFamilies.find((f) => `${f.agentId ?? 'agy'}:${f.key}` === compositeId);
    if (!family) return;
    const desired: EffortLevel = orchSubEffort?.id ?? 'xhigh';
    const nextModel = resolveModelForEffort(family, desired);
    const nextAgent = family.agentId || 'agy';
    await store.patchSettings({
      orchestration_sub_agent: nextAgent,
      orchestration_sub_model: nextModel
    });
    if (!destroyed) flashSaved('orch_sub');
  }

  async function saveOrchSubEffort(effortId: string) {
    if (!orchSubFamily) return;
    const nextModel = resolveModelForEffort(orchSubFamily, effortId as EffortLevel);
    await store.patchSettings({
      orchestration_sub_agent: orchSubFamily.agentId || 'agy',
      orchestration_sub_model: nextModel
    });
    if (!destroyed) flashSaved('orch_sub_effort');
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
      agentId: 'agy',
      title: 'Antigravity',
      idPrefix: 'agy',
      status: providerStatus(store.integrations?.antigravity, 'agy', 'agy acp --login'),
      check: store.integrations?.antigravity,
      cliKey: 'antigravity_cli_path',
      modelKey: 'antigravity_model',
      effortFeedbackKey: 'antigravity_effort',
      permKey: 'antigravity_permission_mode',
      cliPlaceholder: 'agy',
      ...buildProviderModelState('agy', 'antigravity_model'),
      modes: permissionModes('agy')
    },
    {
      entryId: 'provider-claude',
      integrationId: 'claude_code',
      agentId: 'claude',
      title: 'Claude Code',
      idPrefix: 'claude',
      status: providerStatus(store.integrations?.claude_code, 'claude', 'claude auth login'),
      check: store.integrations?.claude_code,
      cliKey: 'claude_cli_path',
      modelKey: 'claude_model',
      effortFeedbackKey: 'claude_effort',
      permKey: 'claude_permission_mode',
      cliPlaceholder: 'claude',
      ...buildProviderModelState('claude', 'claude_model'),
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

  async function saveModelFamily(spec: ProviderSpec, familyKey: string) {
    const family = spec.families.find((f) => f.key === familyKey);
    if (!family) return;
    const desiredEffort: EffortLevel = spec.activeEffort?.id ?? store.effort;
    const nextModelId = resolveModelForEffort(family, desiredEffort);
    if (nextModelId === store.settings[spec.modelKey]) return;
    await store.patchSettings({ [spec.modelKey]: nextModelId });
    if (destroyed || store.settings[spec.modelKey] !== nextModelId) return;
    flashSaved(spec.modelKey);
  }

  async function saveEffort(spec: ProviderSpec, effortId: string) {
    if (!spec.activeFamily) return;
    const nextModelId = resolveModelForEffort(spec.activeFamily, effortId as EffortLevel);
    if (nextModelId === store.settings[spec.modelKey]) return;
    await store.patchSettings({ [spec.modelKey]: nextModelId });
    if (destroyed || store.settings[spec.modelKey] !== nextModelId) return;
    flashSaved(spec.effortFeedbackKey);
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
            label="Default model"
            description="Used for new chats."
          >
            {@render savedHint(spec.modelKey)}
            <SettingsSelectMenu
              id={`${spec.idPrefix}-model`}
              labelId={`${spec.idPrefix}-model-label`}
              options={spec.modelOptions}
              value={spec.selectedModelValue}
              onSelect={(v) => void saveModelFamily(spec, v)}
            />
          </SettingRow>

          {#if spec.effortOptions.length >= 2}
            <SettingRow
              labelId={`${spec.idPrefix}-effort-label`}
              label="Default effort"
              description="Reasoning effort for new chats with this model."
            >
              {@render savedHint(spec.effortFeedbackKey)}
              <SettingsSelectMenu
                id={`${spec.idPrefix}-effort`}
                labelId={`${spec.idPrefix}-effort-label`}
                options={spec.effortOptions}
                value={spec.activeEffort?.id ?? store.effort}
                onSelect={(v) => void saveEffort(spec, v)}
              />
            </SettingRow>
          {/if}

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

  <SettingsCard>
    {#snippet icon()}<Layers size={15} aria-hidden="true" />{/snippet}
    {#snippet heading()}
      <strong>Orchestration</strong>
    {/snippet}

    <p class="orch-desc">
      Pair a high-powered orchestrator with a fast sub-agent for delegated implementation.
    </p>

    <div class="setting-rows">
      <SettingRow
        label="Orchestrator model"
        labelId="orch-main-model-label"
        description="Plans work and coordinates sub-agents (Neon, Carbon, Fable, or Opus)."
      >
        {#if savedField === 'orch_main'}
          <span class="saved-hint" role="status">Saved</span>
        {/if}
        <SettingsSelectMenu
          id="orch-main-model"
          labelId="orch-main-model-label"
          options={orchMainOptions}
          value={orchMainFamily ? `${orchMainFamily.agentId ?? 'agy'}:${orchMainFamily.key}` : ''}
          onSelect={(v) => void saveOrchMainFamily(v)}
        />
      </SettingRow>

      {#if orchMainEffortOptions.length > 0 && orchMainEffort}
        <SettingRow
          label="Orchestrator effort"
          labelId="orch-main-effort-label"
          description="Reasoning depth for the orchestrator."
        >
          {#if savedField === 'orch_main_effort'}
            <span class="saved-hint" role="status">Saved</span>
          {/if}
          <SettingsSelectMenu
            id="orch-main-effort"
            labelId="orch-main-effort-label"
            options={orchMainEffortOptions}
            value={orchMainEffort.id}
            onSelect={(v) => void saveOrchMainEffort(v)}
          />
        </SettingRow>
      {/if}

      <SettingRow
        label="Sub-agent model"
        labelId="orch-sub-model-label"
        description="Worker model spawned by the orchestrator for coding and parallel lanes."
      >
        {#if savedField === 'orch_sub'}
          <span class="saved-hint" role="status">Saved</span>
        {/if}
        <SettingsSelectMenu
          id="orch-sub-model"
          labelId="orch-sub-model-label"
          options={orchSubOptions}
          value={orchSubFamily ? `${orchSubFamily.agentId ?? 'agy'}:${orchSubFamily.key}` : ''}
          onSelect={(v) => void saveOrchSubFamily(v)}
        />
      </SettingRow>

      {#if orchSubEffortOptions.length > 0 && orchSubEffort}
        <SettingRow
          label="Sub-agent effort"
          labelId="orch-sub-effort-label"
          description="Reasoning depth for spawned sub-agents."
        >
          {#if savedField === 'orch_sub_effort'}
            <span class="saved-hint" role="status">Saved</span>
          {/if}
          <SettingsSelectMenu
            id="orch-sub-effort"
            labelId="orch-sub-effort-label"
            options={orchSubEffortOptions}
            value={orchSubEffort.id}
            onSelect={(v) => void saveOrchSubEffort(v)}
          />
        </SettingRow>
      {/if}
    </div>
  </SettingsCard>
</SettingsSection>

<style>
  .setting-rows {
    display: flex;
    flex-direction: column;
  }

  .orch-desc {
    margin: 0 0 6px;
    font-size: 12px;
    color: var(--text-muted);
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
