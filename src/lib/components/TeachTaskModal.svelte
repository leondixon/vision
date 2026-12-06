<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import {
    X,
    Plus,
    ArrowUp,
    ArrowDown,
    Trash2,
    Clock,
    Sparkles,
    Play,
    CheckCircle2,
    Video,
    Mic,
    Upload,
    Square,
    ShieldCheck,
    ShieldAlert,
    FileAudio,
    FileVideo,
    ChevronDown,
    ChevronUp,
    KeyRound,
    Loader2
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import type { TeachTaskResponse } from '../types';
  import {
    SUPPORTED_MEDIA_ACCEPT,
    analyzeTeachMedia,
    blobToBase64,
    formatDuration,
    formatMediaSize,
    formatTeachStepsForSubmission,
    isMissingGeminiKeyError,
    isVideoMime,
    startAudioRecording,
    startScreenRecording,
    validateTeachMediaFile,
    type AnalyzeTeachMediaResponse,
    type ExtractedTeachStep,
    type RecordedMediaResult,
    type TeachRecorderController,
    type TeachRecordingMode
  } from '../teachMedia';

  type ModalTab = 'media' | 'manual';

  interface EditableStep {
    instruction: string;
    requires_approval: boolean;
    approval_reason: string;
    accessibility_target: string;
  }

  function makeEmptyStep(): EditableStep {
    return {
      instruction: '',
      requires_approval: false,
      approval_reason: '',
      accessibility_target: ''
    };
  }

  let activeTab = $state<ModalTab>('media');

  // Shared editable workflow form state
  let name = $state('');
  let description = $state('');
  let steps = $state<EditableStep[]>([makeEmptyStep(), makeEmptyStep()]);
  let createRoutine = $state(false);
  let scheduleLabel = $state('Weekdays around 9:00 AM');
  let intervalMinutes = $state(1440);
  let submitting = $state(false);
  let savedResult = $state<TeachTaskResponse | null>(null);
  let runningNow = $state(false);

  // Media recording / upload & Gemini analysis state
  let selectedBlob = $state<Blob | null>(null);
  let selectedFilename = $state('');
  let selectedMimeType = $state('');
  let selectedSizeBytes = $state(0);
  let previewUrl = $state<string | null>(null);
  let isDragging = $state(false);

  let includeMic = $state(true);
  let recorder = $state<TeachRecorderController | null>(null);
  let recordingMode = $state<TeachRecordingMode | null>(null);
  let recordingDuration = $state(0);
  let stoppingRecording = $state(false);

  let mediaHint = $state('');
  let enforceAccessibility = $state(true);
  let fromMediaAnalysis = $state(false);
  let showApiKeyOverride = $state(false);
  let apiKeyOverride = $state('');

  let analyzing = $state(false);
  let mediaError = $state('');
  let analysisResult = $state<AnalyzeTeachMediaResponse | null>(null);
  let statusAnnouncement = $state('');

  let fileInputEl = $state<HTMLInputElement | null>(null);
  let formBodyEl = $state<HTMLFormElement | null>(null);
  let nameInputEl = $state<HTMLInputElement | null>(null);
  let mediaTabBtnEl = $state<HTMLButtonElement | null>(null);
  let manualTabBtnEl = $state<HTMLButtonElement | null>(null);

  let analyzeAbort: AbortController | null = null;

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent));

  const validSteps = $derived(
    steps.filter((s) => s.instruction.trim().length > 0)
  );
  const canSubmit = $derived(
    Boolean(bot && name.trim() && validSteps.length > 0 && !submitting && !analyzing)
  );
  const isRecording = $derived(recorder !== null);
  const canAnalyze = $derived(
    Boolean(bot && selectedBlob && !analyzing && !isRecording && !stoppingRecording)
  );
  const selectedIsVideo = $derived(isVideoMime(selectedMimeType));

  function announce(msg: string) {
    statusAnnouncement = msg;
  }

  function revokePreviewUrl() {
    if (previewUrl) {
      URL.revokeObjectURL(previewUrl);
      previewUrl = null;
    }
  }

  function clearSelectedMedia() {
    revokePreviewUrl();
    selectedBlob = null;
    selectedFilename = '';
    selectedMimeType = '';
    selectedSizeBytes = 0;
    mediaError = '';
    if (fileInputEl) {
      fileInputEl.value = '';
    }
    announce('Removed selected recording.');
  }

  function setMediaBlob(blob: Blob, filename: string, mimeType: string) {
    revokePreviewUrl();
    selectedBlob = blob;
    selectedFilename = filename;
    selectedMimeType = mimeType;
    selectedSizeBytes = blob.size;
    previewUrl = URL.createObjectURL(blob);
    mediaError = '';
  }

  function handleIncomingFile(file: File | null | undefined) {
    if (!file) return;
    const check = validateTeachMediaFile(file);
    if (!check.ok) {
      mediaError = check.error;
      announce(check.error);
      return;
    }
    setMediaBlob(file, file.name, check.mimeType);
    announce(`Selected ${file.name} (${formatMediaSize(file.size)}). Ready to analyze.`);
  }

  function handleFileInputChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    handleIncomingFile(input.files?.[0]);
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    isDragging = false;
    if (isRecording || analyzing) return;
    handleIncomingFile(e.dataTransfer?.files?.[0]);
  }

  function handleDragOver(e: DragEvent) {
    e.preventDefault();
    if (!isRecording && !analyzing) {
      isDragging = true;
    }
  }

  function handleDragLeave(e: DragEvent) {
    e.preventDefault();
    isDragging = false;
  }

  function acceptRecordedMedia(result: RecordedMediaResult) {
    recorder = null;
    recordingMode = null;
    stoppingRecording = false;
    if (!result.blob || result.blob.size === 0) {
      mediaError = 'The recording was empty. Please try recording again.';
      announce(mediaError);
      return;
    }
    setMediaBlob(result.blob, result.filename, result.mimeType);
    announce(
      `Finished ${result.mode} recording (${formatDuration(result.durationSeconds)}, ${formatMediaSize(result.blob.size)}). Ready to analyze.`
    );
  }

  async function beginRecording(mode: TeachRecordingMode) {
    if (isRecording || analyzing) return;
    mediaError = '';
    recordingDuration = 0;

    try {
      const ctrl =
        mode === 'screen'
          ? await startScreenRecording({
              includeMic,
              onDuration: (secs) => {
                recordingDuration = secs;
              },
              onAutoStop: (res) => {
                acceptRecordedMedia(res);
              },
              onError: (msg) => {
                recorder = null;
                recordingMode = null;
                stoppingRecording = false;
                mediaError = msg;
                announce(msg);
              }
            })
          : await startAudioRecording({
              onDuration: (secs) => {
                recordingDuration = secs;
              },
              onAutoStop: (res) => {
                acceptRecordedMedia(res);
              },
              onError: (msg) => {
                recorder = null;
                recordingMode = null;
                stoppingRecording = false;
                mediaError = msg;
                announce(msg);
              }
            });

      recorder = ctrl;
      recordingMode = mode;
      announce(
        mode === 'screen'
          ? ctrl.micIncluded
            ? 'Screen and microphone recording started.'
            : 'Screen recording started without microphone.'
          : 'Audio recording started.'
      );
    } catch (err: any) {
      mediaError = err?.message || `Failed to start ${mode} recording.`;
      announce(mediaError);
    }
  }

  async function stopActiveRecording() {
    if (!recorder || stoppingRecording) return;
    stoppingRecording = true;
    try {
      const result = await recorder.stop();
      acceptRecordedMedia(result);
    } catch (err: any) {
      recorder = null;
      recordingMode = null;
      stoppingRecording = false;
      mediaError = err?.message || 'Failed to finish recording.';
      announce(mediaError);
    }
  }

  function cancelActiveRecording() {
    if (!recorder) return;
    recorder.cancel();
    recorder = null;
    recordingMode = null;
    recordingDuration = 0;
    stoppingRecording = false;
    announce('Recording cancelled.');
  }

  async function handleAnalyzeMedia() {
    if (!bot || !selectedBlob || analyzing || isRecording) return;
    analyzing = true;
    mediaError = '';
    announce(`Analyzing ${selectedFilename} with Gemini...`);

    const controller = new AbortController();
    analyzeAbort = controller;

    try {
      const base64_data = await blobToBase64(selectedBlob);
      const res = await analyzeTeachMedia(
        bot.id,
        {
          filename: selectedFilename || 'recording.webm',
          mime_type: selectedMimeType || 'video/webm',
          base64_data,
          hint: mediaHint.trim() || null,
          api_key: apiKeyOverride.trim() || null,
          enforce_accessibility: enforceAccessibility
        },
        controller.signal
      );

      analysisResult = res;
      fromMediaAnalysis = true;
      enforceAccessibility = res.enforce_accessibility;
      name = res.name;
      description = res.description;
      steps =
        res.steps.length > 0
          ? res.steps.map((s) => ({
              instruction: s.instruction,
              requires_approval: Boolean(s.requires_approval),
              approval_reason: s.approval_reason || '',
              accessibility_target: s.accessibility_target || ''
            }))
          : [makeEmptyStep()];

      if (res.suggested_schedule_label || res.suggested_interval_minutes) {
        createRoutine = true;
        if (res.suggested_schedule_label) {
          scheduleLabel = res.suggested_schedule_label;
        }
        if (res.suggested_interval_minutes && res.suggested_interval_minutes > 0) {
          intervalMinutes = res.suggested_interval_minutes;
        }
      }

      activeTab = 'manual';
      announce(
        `Extracted ${res.steps.length} workflow step${res.steps.length === 1 ? '' : 's'} for "${res.name}". Review and edit before saving.`
      );

      await tick();
      formBodyEl?.scrollTo({ top: 0, behavior: 'smooth' });
      nameInputEl?.focus();
    } catch (err: any) {
      if (err?.name === 'AbortError') {
        announce('Analysis cancelled.');
        return;
      }
      const msg = err?.message || 'Failed to analyze recording.';
      mediaError = msg;
      if (isMissingGeminiKeyError(msg)) {
        showApiKeyOverride = true;
      }
      announce(msg);
    } finally {
      analyzing = false;
      analyzeAbort = null;
    }
  }

  function closeModal() {
    if (submitting || runningNow) return;
    if (analyzeAbort) {
      analyzeAbort.abort();
      analyzeAbort = null;
    }
    if (recorder) {
      recorder.cancel();
      recorder = null;
      recordingMode = null;
    }
    revokePreviewUrl();
    store.teachTaskOpen = false;
  }

  onDestroy(() => {
    if (analyzeAbort) {
      analyzeAbort.abort();
      analyzeAbort = null;
    }
    if (recorder) {
      recorder.cancel();
      recorder = null;
    }
    revokePreviewUrl();
  });

  function addStep() {
    steps = [...steps, makeEmptyStep()];
    announce(`Added step ${steps.length}.`);
  }

  function removeStep(idx: number) {
    if (steps.length <= 1) {
      steps = [makeEmptyStep()];
      announce('Cleared step 1.');
      return;
    }
    steps = steps.filter((_, i) => i !== idx);
    announce(`Removed step ${idx + 1}.`);
  }

  function moveStep(idx: number, delta: -1 | 1) {
    const target = idx + delta;
    if (target < 0 || target >= steps.length) return;
    const copy = [...steps];
    const tmp = copy[idx];
    copy[idx] = copy[target];
    copy[target] = tmp;
    steps = copy;
    announce(`Moved step ${idx + 1} to position ${target + 1}.`);
  }

  function toggleStepApproval(idx: number) {
    steps = steps.map((step, i) =>
      i === idx ? { ...step, requires_approval: !step.requires_approval } : step
    );
    const enabled = steps[idx]?.requires_approval;
    announce(
      enabled
        ? `Step ${idx + 1} marked as requiring approval.`
        : `Step ${idx + 1} approval requirement removed.`
    );
  }

  function clearStepTarget(idx: number) {
    steps = steps.map((step, i) =>
      i === idx ? { ...step, accessibility_target: '' } : step
    );
  }

  function selectTab(tab: ModalTab) {
    activeTab = tab;
    announce(
      tab === 'media'
        ? 'Switched to From Video or Audio tab.'
        : 'Switched to Manual Steps tab.'
    );
  }

  function handleTabKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || e.key === 'ArrowLeft' || e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      let next: ModalTab = activeTab;
      if (e.key === 'Home') {
        next = 'media';
      } else if (e.key === 'End') {
        next = 'manual';
      } else {
        next = activeTab === 'media' ? 'manual' : 'media';
      }
      selectTab(next);
      if (next === 'media') {
        mediaTabBtnEl?.focus();
      } else {
        manualTabBtnEl?.focus();
      }
    }
  }

  async function handleSubmit() {
    if (!bot || !name.trim() || validSteps.length === 0 || submitting) return;
    submitting = true;
    try {
      const structuredSteps: ExtractedTeachStep[] = validSteps.map((s) => ({
        instruction: s.instruction.trim(),
        requires_approval: s.requires_approval,
        approval_reason: s.approval_reason.trim() || null,
        accessibility_target: s.accessibility_target.trim() || null
      }));

      const shouldIncludeA11yRule = fromMediaAnalysis && enforceAccessibility;
      const serializedSteps = formatTeachStepsForSubmission(
        structuredSteps,
        shouldIncludeA11yRule
      );

      const res = await store.teachTask(bot.id, {
        name: name.trim(),
        description: description.trim(),
        steps: serializedSteps,
        create_routine: createRoutine,
        schedule_label: createRoutine ? scheduleLabel.trim() || 'Daily' : null,
        interval_minutes: createRoutine ? intervalMinutes : null
      });
      savedResult = res;
      announce(`Saved workflow "${res.skill.name}" for ${bot.name}.`);
    } catch (e: any) {
      const msg = e?.message || 'Failed to teach task';
      store.showToast(msg);
      announce(msg);
    } finally {
      submitting = false;
    }
  }

  async function handleRunNow() {
    if (!savedResult || !bot || runningNow) return;
    runningNow = true;
    try {
      if (savedResult.routine) {
        await store.runRoutineNow(savedResult.routine);
      } else {
        const prompt = `Run the "${savedResult.skill.name}" workflow now.`;
        closeModal();
        void store.sendMessage(prompt);
        return;
      }
      closeModal();
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to run task');
    } finally {
      runningNow = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      closeModal();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={closeModal}>
  <div
    class="modal"
    role="dialog"
    aria-modal="true"
    aria-labelledby="teach-modal-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
      {statusAnnouncement}
    </div>

    {#if !bot}
      <div class="modal-header">
        <div class="header-left">
          <div>
            <h2 id="teach-modal-title">Teach a workflow</h2>
            <p class="subtitle">Select or create a Bot before teaching a workflow.</p>
          </div>
        </div>
        <button type="button" class="close-x" onclick={closeModal} aria-label="Close modal">
          <X size={16} />
        </button>
      </div>
      <div class="empty-body">
        <p>No active Bot is available yet. Create a Bot first to teach it reusable steps and routines.</p>
        <div class="modal-footer">
          <button type="button" class="btn-ghost" onclick={closeModal}>Close</button>
          <button
            type="button"
            class="btn-primary"
            style:background={swatch.btnBg}
            style:color={swatch.textOnAccent}
            onclick={() => {
              closeModal();
              store.createBotOpen = true;
            }}
          >
            Create a Bot
          </button>
        </div>
      </div>
    {:else if savedResult}
      <div class="modal-header">
        <div class="header-left">
          <BotAvatar shape={bot.shape} color={bot.color} size={34} />
          <div>
            <h2 id="teach-modal-title">Workflow saved for {bot.name}</h2>
            <p class="subtitle">Your workflow is ready to run anytime.</p>
          </div>
        </div>
        <button
          type="button"
          class="close-x"
          disabled={runningNow}
          onclick={closeModal}
          aria-label="Close modal"
        >
          <X size={16} />
        </button>
      </div>

      <div class="saved-body">
        <div class="saved-card">
          <span class="saved-ico" aria-hidden="true"><CheckCircle2 size={18} /></span>
          <div class="saved-meta">
            <div class="saved-title">{savedResult.skill.name}</div>
            <div class="saved-sub">
              {#if savedResult.routine}
                Saved as a skill and scheduled routine ({savedResult.routine.schedule_label}).
              {:else}
                Saved as a reusable skill for {bot.name}.
              {/if}
            </div>
          </div>
        </div>

        <div class="modal-footer">
          <button type="button" class="btn-ghost" disabled={runningNow} onclick={closeModal}>
            Done
          </button>
          <button
            type="button"
            class="btn-primary"
            style:background={swatch.btnBg}
            style:color={swatch.textOnAccent}
            disabled={runningNow}
            onclick={handleRunNow}
          >
            <Play size={13} aria-hidden="true" />
            <span>{runningNow ? 'Running...' : 'Run now'}</span>
          </button>
        </div>
      </div>
    {:else}
      <div class="modal-header">
        <div class="header-left">
          <BotAvatar shape={bot.shape} color={bot.color} size={34} />
          <div>
            <h2 id="teach-modal-title">Teach {bot.name} a workflow</h2>
            <p class="subtitle">
              Record or upload a video/audio walkthrough, or write step-by-step instructions manually.
            </p>
          </div>
        </div>
        <button
          type="button"
          class="close-x"
          disabled={submitting}
          onclick={closeModal}
          aria-label="Close modal"
        >
          <X size={16} />
        </button>
      </div>

      <div class="tab-bar-wrap">
        <div
          class="tab-list"
          role="tablist"
          aria-label="Workflow input method"
        >
          <button
            bind:this={mediaTabBtnEl}
            id="teach-tab-media"
            type="button"
            role="tab"
            class="tab-btn"
            class:active={activeTab === 'media'}
            aria-selected={activeTab === 'media'}
            aria-controls="teach-panel-media"
            tabindex={activeTab === 'media' ? 0 : -1}
            onclick={() => selectTab('media')}
            onkeydown={handleTabKeydown}
          >
            <Video size={14} aria-hidden="true" />
            <span>From Video / Audio</span>
          </button>
          <button
            bind:this={manualTabBtnEl}
            id="teach-tab-manual"
            type="button"
            role="tab"
            class="tab-btn"
            class:active={activeTab === 'manual'}
            aria-selected={activeTab === 'manual'}
            aria-controls="teach-panel-manual"
            tabindex={activeTab === 'manual' ? 0 : -1}
            onclick={() => selectTab('manual')}
            onkeydown={handleTabKeydown}
          >
            <Sparkles size={14} aria-hidden="true" />
            <span>
              Manual Steps
              {#if fromMediaAnalysis && validSteps.length > 0}
                ({validSteps.length})
              {/if}
            </span>
          </button>
        </div>
      </div>

      {#if activeTab === 'media'}
        <div
          id="teach-panel-media"
          class="form-body"
          role="tabpanel"
          aria-labelledby="teach-tab-media"
        >
          <!-- Record in-app controls -->
          <div class="capture-card">
            <div class="capture-head">
              <div>
                <div class="capture-title">Record a walkthrough</div>
                <div class="capture-sub">
                  Show your screen or explain the task aloud — Gemini extracts editable steps automatically.
                </div>
              </div>
            </div>

            {#if isRecording}
              <div class="recording-live-bar" role="status" aria-live="polite">
                <div class="rec-live-left">
                  <span class="rec-dot" aria-hidden="true"></span>
                  <span class="rec-live-label">
                    {recordingMode === 'screen' ? 'Recording screen' : 'Recording audio'}
                  </span>
                  <span class="rec-timer" aria-label="Recording duration">
                    {formatDuration(recordingDuration)}
                  </span>
                </div>
                <div class="rec-live-actions">
                  <button
                    type="button"
                    class="btn-ghost compact"
                    disabled={stoppingRecording}
                    onclick={cancelActiveRecording}
                  >
                    Cancel
                  </button>
                  <button
                    type="button"
                    class="btn-stop"
                    disabled={stoppingRecording}
                    onclick={stopActiveRecording}
                  >
                    <Square size={12} aria-hidden="true" />
                    <span>{stoppingRecording ? 'Finishing...' : 'Stop recording'}</span>
                  </button>
                </div>
              </div>
            {:else}
              <div class="capture-actions">
                <button
                  type="button"
                  class="capture-btn"
                  disabled={analyzing}
                  onclick={() => beginRecording('screen')}
                  aria-label="Record screen walkthrough"
                >
                  <Video size={14} aria-hidden="true" />
                  <span>Record Screen</span>
                </button>
                <button
                  type="button"
                  class="capture-btn"
                  disabled={analyzing}
                  onclick={() => beginRecording('audio')}
                  aria-label="Record audio walkthrough"
                >
                  <Mic size={14} aria-hidden="true" />
                  <span>Record Audio</span>
                </button>
                <label class="mic-opt" for="teach-include-mic">
                  <input
                    id="teach-include-mic"
                    type="checkbox"
                    bind:checked={includeMic}
                    disabled={analyzing}
                  />
                  <span>Include mic with screen</span>
                </label>
              </div>
            {/if}
          </div>

          <!-- Drag & drop / file picker -->
          <div
            class="drop-zone"
            class:dragging={isDragging}
            ondragover={handleDragOver}
            ondragleave={handleDragLeave}
            ondrop={handleDrop}
            role="region"
            aria-label="Upload video or audio recording"
          >
            <input
              bind:this={fileInputEl}
              id="teach-media-file"
              type="file"
              class="sr-only"
              accept={SUPPORTED_MEDIA_ACCEPT}
              disabled={isRecording || analyzing}
              onchange={handleFileInputChange}
            />

            {#if selectedBlob && previewUrl}
              <div class="media-preview-wrap">
                <div class="media-file-meta">
                  <div class="media-file-left">
                    <span class="media-file-ico" aria-hidden="true">
                      {#if selectedIsVideo}
                        <FileVideo size={16} />
                      {:else}
                        <FileAudio size={16} />
                      {/if}
                    </span>
                    <div class="media-file-text">
                      <div class="media-file-name">{selectedFilename}</div>
                      <div class="media-file-sub">
                        {selectedMimeType} &middot; {formatMediaSize(selectedSizeBytes)}
                      </div>
                    </div>
                  </div>
                  <div class="media-file-actions">
                    <button
                      type="button"
                      class="btn-ghost compact"
                      disabled={analyzing}
                      onclick={() => fileInputEl?.click()}
                    >
                      Replace
                    </button>
                    <button
                      type="button"
                      class="step-ico del"
                      disabled={analyzing}
                      onclick={clearSelectedMedia}
                      aria-label="Remove selected recording"
                      title="Remove recording"
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </div>

                {#if selectedIsVideo}
                  <!-- svelte-ignore a11y_media_has_caption -->
                  <video
                    class="media-player video"
                    src={previewUrl}
                    controls
                    aria-label={`Preview of ${selectedFilename}`}
                  ></video>
                {:else}
                  <audio
                    class="media-player audio"
                    src={previewUrl}
                    controls
                    aria-label={`Preview of ${selectedFilename}`}
                  ></audio>
                {/if}
              </div>
            {:else}
              <div class="drop-empty">
                <span class="drop-ico" aria-hidden="true"><Upload size={18} /></span>
                <div class="drop-copy">
                  <div class="drop-title">Drop a video or audio clip here</div>
                  <div class="drop-sub">Supports .mp4, .mov, .webm, .m4a, .mp3, .wav, .ogg (up to 100 MB)</div>
                </div>
                <button
                  type="button"
                  class="capture-btn"
                  disabled={isRecording || analyzing}
                  onclick={() => fileInputEl?.click()}
                >
                  <Upload size={13} aria-hidden="true" />
                  <span>Choose file</span>
                </button>
              </div>
            {/if}
          </div>

          <!-- Context note -->
          <div class="field">
            <label for="teach-hint">Context note <span class="req-hint">(optional)</span></label>
            <textarea
              id="teach-hint"
              class="text-area selectable"
              rows="2"
              placeholder="e.g. Focus on how I triage urgent PRs and pause for approval before posting replies."
              bind:value={mediaHint}
              disabled={analyzing}
            ></textarea>
          </div>

          <!-- Accessibility-first UI checkbox -->
          <div class="a11y-card">
            <label class="a11y-check-row" for="teach-enforce-a11y">
              <input
                id="teach-enforce-a11y"
                type="checkbox"
                bind:checked={enforceAccessibility}
                disabled={analyzing}
              />
              <span class="a11y-check-copy">
                <span class="a11y-check-title">
                  <ShieldCheck size={14} aria-hidden="true" />
                  <span>Enforce accessibility-first UI interaction</span>
                </span>
                <span class="a11y-check-sub">
                  Instructs {bot.name} to interact via semantic roles, ARIA labels, macOS Accessibility API, or Playwright locators instead of brittle x/y pixel clicks, and pause for approval if a control lacks accessible labels.
                </span>
              </span>
            </label>
          </div>

          <!-- Collapsible one-time Gemini API key fallback -->
          <div class="key-override-wrap">
            <button
              type="button"
              class="key-toggle-btn"
              aria-expanded={showApiKeyOverride}
              aria-controls="teach-api-key-panel"
              onclick={() => (showApiKeyOverride = !showApiKeyOverride)}
            >
              <span class="key-toggle-left">
                <KeyRound size={13} aria-hidden="true" />
                <span>Use a one-time Gemini API key (optional override)</span>
              </span>
              {#if showApiKeyOverride}
                <ChevronUp size={14} aria-hidden="true" />
              {:else}
                <ChevronDown size={14} aria-hidden="true" />
              {/if}
            </button>

            {#if showApiKeyOverride}
              <div id="teach-api-key-panel" class="key-panel field">
                <label for="teach-gemini-key">Gemini API Key</label>
                <input
                  id="teach-gemini-key"
                  type="password"
                  class="text-in selectable"
                  autocomplete="off"
                  placeholder="AIza... (used only for this analysis request)"
                  bind:value={apiKeyOverride}
                  disabled={analyzing}
                />
                <span class="req-hint">
                  Leave blank to use your saved Settings key or <code>GEMINI_API_KEY</code> environment variable.
                </span>
              </div>
            {/if}
          </div>

          {#if mediaError}
            <div class="media-error" role="alert">
              <ShieldAlert size={15} aria-hidden="true" />
              <span>{mediaError}</span>
            </div>
          {/if}

          <div class="modal-footer">
            <button type="button" class="btn-ghost" disabled={submitting} onclick={closeModal}>
              Cancel
            </button>
            <button
              type="button"
              class="btn-primary"
              style:background={swatch.btnBg}
              style:color={swatch.textOnAccent}
              disabled={!canAnalyze}
              onclick={handleAnalyzeMedia}
            >
              {#if analyzing}
                <Loader2 size={14} class="spin" aria-hidden="true" />
                <span>Analyzing recording...</span>
              {:else}
                <Sparkles size={14} aria-hidden="true" />
                <span>Analyze recording</span>
              {/if}
            </button>
          </div>
        </div>
      {:else}
        <div
          id="teach-panel-manual"
          class="tabpanel-shell"
          role="tabpanel"
          aria-labelledby="teach-tab-manual"
        >
        <form
          bind:this={formBodyEl}
          class="form-body"
          onsubmit={(e) => {
            e.preventDefault();
            handleSubmit();
          }}
        >
          {#if analysisResult}
            <div class="analysis-banner" role="region" aria-label="Extracted recording summary">
              <div class="analysis-banner-top">
                <span class="analysis-badge">
                  <Sparkles size={12} aria-hidden="true" />
                  <span>Extracted via {analysisResult.model_used}</span>
                </span>
                <button
                  type="button"
                  class="link-btn"
                  onclick={() => selectTab('media')}
                >
                  Back to recording
                </button>
              </div>
              <p class="analysis-summary">{analysisResult.summary}</p>
            </div>
          {/if}

          <div class="field">
            <label for="teach-name">Task Name</label>
            <input
              bind:this={nameInputEl}
              id="teach-name"
              class="text-in selectable"
              placeholder="e.g. Weekly PR Triage, Morning Inbox Digest"
              bind:value={name}
              required
            />
          </div>

          <div class="field">
            <label for="teach-desc">Goal / Description</label>
            <textarea
              id="teach-desc"
              class="text-area selectable"
              rows="2"
              placeholder="What outcome should {bot.name} produce when running this workflow?"
              bind:value={description}
            ></textarea>
          </div>

          <div class="field">
            <div class="steps-head">
              <span class="field-lbl" id="teach-steps-heading">
                Workflow Steps <span class="req-hint">(at least 1 required)</span>
              </span>
              <button
                type="button"
                class="add-step-btn"
                onclick={addStep}
                aria-label="Add workflow step"
              >
                <Plus size={13} aria-hidden="true" />
                <span>Add step</span>
              </button>
            </div>

            <div class="steps-list" role="list" aria-labelledby="teach-steps-heading">
              {#each steps as step, idx}
                <div class="step-item" role="listitem">
                  <div class="step-row">
                    <span class="step-num" aria-hidden="true">{idx + 1}</span>
                    <label for={`teach-step-${idx}`} class="sr-only">
                      Step {idx + 1} instruction
                    </label>
                    <input
                      id={`teach-step-${idx}`}
                      class="text-in selectable"
                      placeholder={`Step ${idx + 1} instruction...`}
                      bind:value={steps[idx].instruction}
                    />
                    <div class="step-controls">
                      <button
                        type="button"
                        class="step-ico"
                        disabled={idx === 0}
                        onclick={() => moveStep(idx, -1)}
                        title={`Move step ${idx + 1} up`}
                        aria-label={`Move step ${idx + 1} up`}
                      >
                        <ArrowUp size={13} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        class="step-ico"
                        disabled={idx === steps.length - 1}
                        onclick={() => moveStep(idx, 1)}
                        title={`Move step ${idx + 1} down`}
                        aria-label={`Move step ${idx + 1} down`}
                      >
                        <ArrowDown size={13} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        class="step-ico del"
                        onclick={() => removeStep(idx)}
                        title={`Remove step ${idx + 1}`}
                        aria-label={`Remove step ${idx + 1}`}
                      >
                        <Trash2 size={13} aria-hidden="true" />
                      </button>
                    </div>
                  </div>

                  <div class="step-meta-row">
                    <button
                      type="button"
                      class="approval-chip"
                      class:active={step.requires_approval}
                      aria-pressed={step.requires_approval}
                      aria-label={`Require approval before step ${idx + 1}`}
                      onclick={() => toggleStepApproval(idx)}
                    >
                      <ShieldAlert size={11} aria-hidden="true" />
                      <span>{step.requires_approval ? 'Approval required' : 'Require approval'}</span>
                    </button>

                    {#if step.requires_approval}
                      <label for={`teach-step-reason-${idx}`} class="sr-only">
                        Approval reason for step {idx + 1}
                      </label>
                      <input
                        id={`teach-step-reason-${idx}`}
                        class="reason-in selectable"
                        placeholder="Reason (e.g. sends external email)"
                        bind:value={steps[idx].approval_reason}
                      />
                    {/if}

                    {#if step.accessibility_target.trim()}
                      <span class="a11y-target-pill" title="Semantic accessibility target">
                        <span class="a11y-target-text">Target: {step.accessibility_target}</span>
                        <button
                          type="button"
                          class="a11y-target-clear"
                          onclick={() => clearStepTarget(idx)}
                          aria-label={`Clear accessibility target for step ${idx + 1}`}
                        >
                          <X size={10} aria-hidden="true" />
                        </button>
                      </span>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>

            {#if validSteps.length === 0}
              <div class="step-validation" role="status">
                Enter at least one non-empty step to save this workflow.
              </div>
            {/if}
          </div>

          {#if fromMediaAnalysis}
            <div class="a11y-card compact">
              <label class="a11y-check-row" for="teach-review-a11y">
                <input
                  id="teach-review-a11y"
                  type="checkbox"
                  bind:checked={enforceAccessibility}
                />
                <span class="a11y-check-copy">
                  <span class="a11y-check-title">
                    <ShieldCheck size={14} aria-hidden="true" />
                    <span>Include accessibility-first UI rule in saved skill</span>
                  </span>
                  <span class="a11y-check-sub">
                    Prefers semantic accessibility roles/labels over raw x/y pixel coordinates.
                  </span>
                </span>
              </label>
            </div>
          {/if}

          <!-- Routine toggle -->
          <div class="routine-card">
            <div class="routine-toggle-row">
              <div class="routine-title-wrap">
                <Clock size={15} aria-hidden="true" />
                <div>
                  <div class="routine-title" id="teach-routine-label">Also schedule as a Routine</div>
                  <div class="routine-sub">Automatically run this workflow on a recurring interval</div>
                </div>
              </div>
              <button
                type="button"
                role="switch"
                class="toggle-switch"
                class:on={createRoutine}
                style:background={createRoutine ? swatch.btnBg : undefined}
                onclick={() => (createRoutine = !createRoutine)}
                aria-checked={createRoutine}
                aria-labelledby="teach-routine-label"
              >
                <span class="toggle-knob"></span>
              </button>
            </div>

            {#if createRoutine}
              <div class="routine-fields">
                <div class="field">
                  <label for="teach-sched">Schedule Label</label>
                  <input
                    id="teach-sched"
                    class="text-in selectable"
                    placeholder="Weekdays around 9:00 AM"
                    bind:value={scheduleLabel}
                  />
                </div>
                <div class="field">
                  <label for="teach-interval">Interval</label>
                  <select id="teach-interval" class="select-in" bind:value={intervalMinutes}>
                    <option value={60}>Hourly (60m)</option>
                    <option value={360}>Every 6 hours (360m)</option>
                    <option value={1440}>Daily (1440m)</option>
                    <option value={10080}>Weekly (10080m)</option>
                  </select>
                </div>
              </div>
            {/if}
          </div>

          <div class="modal-footer">
            <button type="button" class="btn-ghost" disabled={submitting} onclick={closeModal}>
              Cancel
            </button>
            <button
              type="submit"
              class="btn-primary"
              style:background={swatch.btnBg}
              style:color={swatch.textOnAccent}
              disabled={!canSubmit}
            >
              <Sparkles size={14} aria-hidden="true" />
              <span>{submitting ? 'Saving...' : `Teach ${bot.name}`}</span>
            </button>
          </div>
        </form>
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.12s ease-out;
  }

  .modal {
    width: 640px;
    max-width: calc(100vw - 48px);
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5);
  }

  .modal-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 18px 20px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .header-left h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .subtitle {
    margin: 2px 0 0;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .close-x {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .close-x:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tab-bar-wrap {
    padding: 10px 20px 0;
  }

  .tab-list {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    padding: 4px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .tab-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    padding: 7px 12px;
    border-radius: 9px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.14s ease, color 0.14s ease;
  }

  .tab-btn:hover {
    color: var(--text-strong);
  }

  .tab-btn.active {
    background: var(--bg-chat);
    color: var(--text-strong);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.2);
  }

  .tab-btn:focus-visible,
  .capture-btn:focus-visible,
  .approval-chip:focus-visible,
  .key-toggle-btn:focus-visible,
  .toggle-switch:focus-visible,
  .close-x:focus-visible,
  .btn-primary:focus-visible,
  .btn-ghost:focus-visible,
  .btn-stop:focus-visible {
    outline: 2px solid rgba(77, 155, 255, 0.75);
    outline-offset: 2px;
  }

  .empty-body,
  .saved-body {
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .empty-body p {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .saved-card {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 14px;
    border-radius: 13px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .saved-ico {
    color: #14a862;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .saved-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .saved-sub {
    margin-top: 3px;
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .tabpanel-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .form-body {
    flex: 1;
    overflow-y: auto;
    padding: 14px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .capture-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 13px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .capture-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .capture-sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .capture-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .capture-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    border-radius: 999px;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .capture-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .capture-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .mic-opt {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
    font-size: 12px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .recording-live-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 10px;
    background: rgba(239, 68, 68, 0.1);
    border: 1px solid rgba(239, 68, 68, 0.35);
  }

  .rec-live-left {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .rec-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: #ef4444;
    animation: rec-pulse 1.2s ease-in-out infinite;
  }

  @keyframes rec-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.45;
      transform: scale(0.88);
    }
  }

  .rec-live-label {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .rec-timer {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .rec-live-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .btn-stop {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-radius: 999px;
    background: #dc2626;
    color: #ffffff;
    font-size: 12px;
    font-weight: 600;
  }

  .btn-stop:hover:not(:disabled) {
    background: #b91c1c;
  }

  .drop-zone {
    border: 1.5px dashed var(--border-medium);
    border-radius: 13px;
    padding: 14px;
    background: var(--bg-surface);
    transition: border-color 0.14s ease, background 0.14s ease;
  }

  .drop-zone.dragging {
    border-color: rgba(77, 155, 255, 0.8);
    background: rgba(77, 155, 255, 0.08);
  }

  .drop-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 8px;
    padding: 8px 4px;
  }

  .drop-ico {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .drop-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .drop-sub {
    margin-top: 2px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .media-preview-wrap {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .media-file-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .media-file-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .media-file-ico {
    width: 32px;
    height: 32px;
    border-radius: 9px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .media-file-text {
    min-width: 0;
  }

  .media-file-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .media-file-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .media-file-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .media-player.video {
    width: 100%;
    max-height: 200px;
    border-radius: 10px;
    background: #000000;
  }

  .media-player.audio {
    width: 100%;
    height: 36px;
  }

  .a11y-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 13px;
    padding: 11px 13px;
  }

  .a11y-card.compact {
    padding: 9px 12px;
  }

  .a11y-check-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    cursor: pointer;
  }

  .a11y-check-row input[type='checkbox'] {
    margin-top: 2px;
    flex-shrink: 0;
  }

  .a11y-check-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .a11y-check-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .a11y-check-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .key-override-wrap {
    border: 1px solid var(--border-subtle);
    border-radius: 12px;
    background: var(--bg-surface);
    overflow: hidden;
  }

  .key-toggle-btn {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 12px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .key-toggle-btn:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .key-toggle-left {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .key-panel {
    padding: 0 12px 12px;
    border-top: 1px solid var(--border-subtle);
    padding-top: 10px;
  }

  .media-error {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 11px;
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.35);
    color: #fca5a5;
    font-size: 12px;
    line-height: 1.45;
  }

  .analysis-banner {
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 12px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .analysis-banner-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .analysis-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .analysis-summary {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .link-btn {
    font-size: 11.5px;
    color: var(--text-secondary);
    text-decoration: underline;
  }

  .link-btn:hover {
    color: var(--text-strong);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field label,
  .field-lbl {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .req-hint {
    font-size: 11.5px;
    font-weight: 400;
    color: var(--text-muted);
  }

  .text-in,
  .text-area,
  .select-in {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    padding: 8px 11px;
    font-size: 13px;
    color: var(--text-strong);
    outline: none;
  }

  .text-in:focus,
  .text-area:focus,
  .select-in:focus {
    border-color: rgba(77, 155, 255, 0.6);
  }

  .text-area {
    resize: vertical;
    min-height: 54px;
  }

  .steps-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .add-step-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .add-step-btn:hover {
    background: var(--bg-surface-hover);
  }

  .steps-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .step-item {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .step-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .step-num {
    width: 22px;
    height: 22px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .step-controls {
    display: flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .step-ico {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .step-ico:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .step-ico.del:hover:not(:disabled) {
    color: var(--danger);
  }

  .step-ico:disabled {
    opacity: 0.3;
    cursor: default;
  }

  .step-meta-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding-left: 30px;
  }

  .approval-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .approval-chip:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .approval-chip.active {
    background: rgba(245, 158, 11, 0.16);
    border-color: rgba(245, 158, 11, 0.45);
    color: #fbbf24;
  }

  .reason-in {
    flex: 1;
    min-width: 160px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    padding: 3px 8px;
    font-size: 11.5px;
    color: var(--text-strong);
    outline: none;
  }

  .reason-in:focus {
    border-color: rgba(245, 158, 11, 0.6);
  }

  .a11y-target-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(77, 155, 255, 0.12);
    border: 1px solid rgba(77, 155, 255, 0.3);
    font-size: 11px;
    color: var(--text-primary);
  }

  .a11y-target-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 240px;
  }

  .a11y-target-clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .a11y-target-clear:hover {
    color: var(--text-strong);
  }

  .step-validation {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .routine-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 13px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .routine-toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .routine-title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-secondary);
  }

  .routine-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .routine-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .toggle-switch {
    width: 38px;
    height: 22px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    padding: 2px;
    display: flex;
    align-items: center;
    flex-shrink: 0;
    transition: background 0.16s ease;
  }

  .toggle-knob {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform 0.16s ease;
  }

  .toggle-switch.on .toggle-knob {
    transform: translateX(16px);
  }

  .routine-fields {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding-top: 6px;
  }

  .btn-ghost {
    padding: 8px 14px;
    border-radius: 999px;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .btn-ghost.compact {
    padding: 5px 10px;
    font-size: 12px;
  }

  .btn-ghost:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .btn-primary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 600;
  }

  .btn-primary:disabled {
    opacity: 0.45;
    cursor: default;
  }

  :global(.spin) {
    animation: spin-anim 0.9s linear infinite;
  }

  @keyframes spin-anim {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
