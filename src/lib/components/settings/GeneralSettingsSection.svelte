<script lang="ts">
  import { store } from '../../stores/app.svelte';
  import type { TranscriptDetailMode } from '../../types';
  import Button from '../ui/Button.svelte';
  import SegmentedControl from '../ui/SegmentedControl.svelte';
  import Switch from '../ui/Switch.svelte';
  import type { SegmentedOption } from '../ui/types';
  import type { SectionId } from './model';
  import QuickEntrySetting from './QuickEntrySetting.svelte';
  import type { SettingsSearch } from './search.svelte';
  import SettingRow from './SettingRow.svelte';
  import SettingsSection from './SettingsSection.svelte';

  interface Props {
    search: SettingsSearch;
    onOpen: (id: SectionId) => void;
  }

  let { search, onOpen }: Props = $props();

  const THEME_OPTIONS: SegmentedOption[] = [
    { value: 'Follow system', label: 'System' },
    { value: 'Light', label: 'Light' },
    { value: 'Dark', label: 'Dark' }
  ];
  const ACCENT_OPTIONS: SegmentedOption[] = [
    { value: 'Indigo', label: 'Indigo', swatch: '#5e6ad2' },
    { value: 'Blue', label: 'Blue', swatch: '#2584f4' },
    { value: 'Graphite', label: 'Graphite', swatch: '#8e8e93' },
    { value: 'Amber', label: 'Amber', swatch: '#d99b52' }
  ];
  const DETAIL_OPTIONS: (SegmentedOption<TranscriptDetailMode> & { description: string })[] = [
    { value: 'normal', label: 'Normal', title: 'Tools and thoughts collapsed.', description: 'Tools and thoughts collapsed.' },
    {
      value: 'thinking',
      label: 'Thinking',
      title: 'Thoughts inline, tools collapsed.',
      description: 'Thoughts inline, tools collapsed.'
    },
    { value: 'verbose', label: 'Verbose', title: 'All tools and thoughts expanded.', description: 'All tools and thoughts expanded.' }
  ];

  // Unknown stored values fall back to the first option so the radiogroup always has a checked item.
  function known(options: SegmentedOption[], value: string): string {
    return options.some((o) => o.value === value) ? value : options[0].value;
  }

  const theme = $derived(known(THEME_OPTIONS, store.settings.theme));
  const accent = $derived(known(ACCENT_OPTIONS, store.settings.accent));
  const activeDetail = $derived(DETAIL_OPTIONS.find((o) => o.value === store.transcriptDetailMode) ?? DETAIL_OPTIONS[0]);

  const themeEntry = $derived(search.entry('theme'));
  const accentEntry = $derived(search.entry('accent'));
  const sendEntry = $derived(search.entry('send-shortcut'));
  const setupEntry = $derived(search.entry('setup-updates'));
  let checkingUpdate = $state(false);

  function openSetup() {
    store.settingsOpen = false;
    store.openSetup();
  }

  async function checkForUpdate() {
    checkingUpdate = true;
    try {
      await store.checkForAppUpdate();
    } finally {
      checkingUpdate = false;
    }
  }
  const detailEntry = $derived(search.entry('transcript-detail'));
</script>

<SettingsSection id="general" {search} {onOpen}>
  {#if search.show('theme')}
    <SettingRow labelId="setting-theme-label" label={themeEntry.label} description={themeEntry.description} {search}>
      <SegmentedControl
        options={THEME_OPTIONS}
        value={theme}
        ariaLabelledBy="setting-theme-label"
        ariaDescribedBy="setting-theme-label-desc"
        onChange={(v) => void store.patchSettings({ theme: v })}
      />
    </SettingRow>
  {/if}

  {#if search.show('accent')}
    <SettingRow labelId="setting-accent-label" label={accentEntry.label} description={accentEntry.description} {search}>
      <SegmentedControl
        options={ACCENT_OPTIONS}
        value={accent}
        ariaLabelledBy="setting-accent-label"
        ariaDescribedBy="setting-accent-label-desc"
        onChange={(v) => void store.patchSettings({ accent: v })}
      />
    </SettingRow>
  {/if}

  {#if search.show('setup-updates')}
    <SettingRow label={setupEntry.label} description={setupEntry.description} {search}>
      {#if store.appUpdate?.enabled}
        <Button variant="secondary" size="sm" loading={checkingUpdate} onclick={() => void checkForUpdate()}>
          <span>Check for updates</span>
        </Button>
      {/if}
      <Button variant="secondary" size="sm" onclick={openSetup}>
        <span>Open setup</span>
      </Button>
    </SettingRow>
  {/if}

  {#if search.show('send-shortcut')}
    <SettingRow labelId="setting-cmd-enter-label" label={sendEntry.label} description={sendEntry.description} {search}>
      <Switch
        id="setting-cmd-enter"
        labelledBy="setting-cmd-enter-label"
        describedBy="setting-cmd-enter-label-desc"
        checked={store.settings.send_with_cmd_enter}
        onChange={(checked) => void store.patchSettings({ send_with_cmd_enter: checked })}
      />
    </SettingRow>
  {/if}

  {#if search.show('transcript-detail')}
    <SettingRow
      labelId="setting-detail-label"
      label={detailEntry.label}
      description={detailEntry.description}
      {search}
      stack
    >
      <SegmentedControl
        options={DETAIL_OPTIONS}
        value={activeDetail.value}
        ariaLabelledBy="setting-detail-label"
        ariaDescribedBy="setting-detail-label-desc"
        onChange={(v) => store.setTranscriptDetailMode(v)}
      />
      <span class="control-caption" aria-live="polite">{activeDetail.description}</span>
    </SettingRow>
  {/if}

  {#if search.show('quick-entry')}
    <QuickEntrySetting {search} />
  {/if}
</SettingsSection>

<style>
  .control-caption {
    font-size: 11px;
    color: var(--text-muted);
  }
</style>
