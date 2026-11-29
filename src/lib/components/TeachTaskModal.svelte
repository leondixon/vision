<script lang="ts">
  import { X, Plus, ArrowUp, ArrowDown, Trash2, Clock, Sparkles } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';

  let name = $state('');
  let description = $state('');
  let steps = $state<string[]>(['', '']);
  let createRoutine = $state(false);
  let scheduleLabel = $state('Weekdays around 9:00 AM');
  let intervalMinutes = $state(1440);
  let submitting = $state(false);

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent));

  const validSteps = $derived(steps.map((s) => s.trim()).filter(Boolean));
  const canSubmit = $derived(Boolean(bot && name.trim() && !submitting));

  function addStep() {
    steps = [...steps, ''];
  }

  function removeStep(idx: number) {
    if (steps.length <= 1) {
      steps = [''];
      return;
    }
    steps = steps.filter((_, i) => i !== idx);
  }

  function moveStep(idx: number, delta: -1 | 1) {
    const target = idx + delta;
    if (target < 0 || target >= steps.length) return;
    const copy = [...steps];
    const tmp = copy[idx];
    copy[idx] = copy[target];
    copy[target] = tmp;
    steps = copy;
  }

  async function handleSubmit() {
    if (!bot || !name.trim() || submitting) return;
    submitting = true;
    try {
      await store.teachTask(bot.id, {
        name: name.trim(),
        description: description.trim(),
        steps: validSteps,
        create_routine: createRoutine,
        schedule_label: createRoutine ? scheduleLabel.trim() || 'Daily' : null,
        interval_minutes: createRoutine ? intervalMinutes : null
      });
      store.teachTaskOpen = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to teach task');
    } finally {
      submitting = false;
    }
  }
</script>

{#if bot}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (store.teachTaskOpen = false)}>
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      <div class="modal-header">
        <div class="header-left">
          <BotAvatar shape={bot.shape} color={bot.color} size={34} />
          <div>
            <h2>Show {bot.name} how it's done</h2>
            <p class="subtitle">Turn a repeatable workflow into a reusable skill and optional routine.</p>
          </div>
        </div>
        <button
          class="close-x"
          onclick={() => (store.teachTaskOpen = false)}
          aria-label="Close"
        >
          <X size={16} />
        </button>
      </div>

      <form
        class="form-body"
        onsubmit={(e) => {
          e.preventDefault();
          handleSubmit();
        }}
      >
        <div class="field">
          <label for="teach-name">Task Name</label>
          <input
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
            placeholder="What outcome should {bot.name} produce when running this task?"
            bind:value={description}
          ></textarea>
        </div>

        <div class="field">
          <div class="steps-head">
            <span class="field-lbl">Steps</span>
            <button type="button" class="add-step-btn" onclick={addStep}>
              <Plus size={13} />
              <span>Add step</span>
            </button>
          </div>

          <div class="steps-list">
            {#each steps as _, idx}
              <div class="step-row">
                <span class="step-num">{idx + 1}</span>
                <input
                  class="text-in selectable"
                  placeholder={`Step ${idx + 1} instruction...`}
                  bind:value={steps[idx]}
                />
                <div class="step-controls">
                  <button
                    type="button"
                    class="step-ico"
                    disabled={idx === 0}
                    onclick={() => moveStep(idx, -1)}
                    title="Move up"
                    aria-label="Move step up"
                  >
                    <ArrowUp size={13} />
                  </button>
                  <button
                    type="button"
                    class="step-ico"
                    disabled={idx === steps.length - 1}
                    onclick={() => moveStep(idx, 1)}
                    title="Move down"
                    aria-label="Move step down"
                  >
                    <ArrowDown size={13} />
                  </button>
                  <button
                    type="button"
                    class="step-ico del"
                    onclick={() => removeStep(idx)}
                    title="Remove step"
                    aria-label="Remove step"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
              </div>
            {/each}
          </div>
        </div>

        <!-- Routine toggle -->
        <div class="routine-card">
          <div class="routine-toggle-row">
            <div class="routine-title-wrap">
              <Clock size={15} />
              <div>
                <div class="routine-title">Also schedule as a Routine</div>
                <div class="routine-sub">Automatically run this workflow on a recurring interval</div>
              </div>
            </div>
            <button
              type="button"
              class="toggle-switch"
              class:on={createRoutine}
              style:background={createRoutine ? swatch.btnBg : undefined}
              onclick={() => (createRoutine = !createRoutine)}
              aria-label="Also schedule as a Routine"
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
          <button
            type="button"
            class="btn-ghost"
            onclick={() => (store.teachTaskOpen = false)}
          >
            Cancel
          </button>
          <button
            type="submit"
            class="btn-primary"
            style:background={swatch.btnBg}
            style:color={swatch.textOnAccent}
            disabled={!canSubmit}
          >
            <Sparkles size={14} />
            <span>{submitting ? 'Saving...' : `Teach ${bot.name}`}</span>
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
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
    width: 600px;
    max-width: calc(100vw - 48px);
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.65);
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

  .close-x:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .form-body {
    flex: 1;
    overflow-y: auto;
    padding: 16px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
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
    gap: 8px;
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
    color: #f04d58;
  }

  .step-ico:disabled {
    opacity: 0.3;
    cursor: default;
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
    background: #35353a;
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

  .btn-ghost:hover {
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
</style>
