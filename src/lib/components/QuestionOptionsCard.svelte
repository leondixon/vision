<script lang="ts">
  import {
    CircleHelp,
    ArrowLeft,
    ArrowRight,
    ChevronDown,
    ChevronUp,
    X,
    CornerDownLeft,
    MessagesSquare
  } from 'lucide-svelte';
  import { renderMarkdown } from '../markdown';
  import { insertInlineQuote } from '../sideChat';
  import {
    clearQuestionCardState,
    formatQuestionAnswers,
    getQuestionCardState,
    saveQuestionCardState,
    type ExtractedQuestion,
    type QuestionAnswer
  } from '../questionOptions';

  interface IncomingQuestionOutcome {
    seq: number;
    questionId: string;
    outcomeText: string;
  }

  interface SideChatRequest {
    questionId: string;
    question: string;
    options: string[];
    selectedOption?: string | null;
  }

  interface Props {
    messageId: string;
    questions: ExtractedQuestion[];
    disabled?: boolean;
    incomingOutcome?: IncomingQuestionOutcome | null;
    onSubmit: (replyText: string) => Promise<void> | void;
    onDismiss: () => void;
    onSideChat?: (payload: SideChatRequest) => void;
    onOutcomeConsumed?: (seq: number) => void;
  }

  let {
    messageId,
    questions,
    disabled = false,
    incomingOutcome = null,
    onSubmit,
    onDismiss,
    onSideChat,
    onOutcomeConsumed
  }: Props = $props();

  let currentIndex = $state(0);
  let collapsed = $state(false);
  let submitting = $state(false);
  let answers = $state<Record<string, QuestionAnswer>>({});
  let otherDrafts = $state<Record<string, string>>({});
  let otherInputEl = $state<HTMLTextAreaElement | null>(null);
  let lastHandledOutcomeSeq = $state(0);
  let rowEls = $state<HTMLButtonElement[]>([]);
  let expandBtnEl = $state<HTMLButtonElement | null>(null);

  function persistState() {
    saveQuestionCardState(messageId, {
      currentIndex,
      collapsed,
      answers,
      otherDrafts
    });
  }

  // Hydrate persisted state when switching chats / messages
  let prevStateKey = $state('');
  $effect(() => {
    const key = `${messageId}::${questions.map((q) => `${q.id}:${q.question}:${q.options.length}`).join('|')}`;
    if (key !== prevStateKey) {
      prevStateKey = key;
      submitting = false;
      const saved = getQuestionCardState(messageId);
      if (saved) {
        const questionMap = new Map(questions.map((q) => [q.id, q]));
        const restoredAnswers: Record<string, QuestionAnswer> = {};
        for (const [qId, ans] of Object.entries(saved.answers)) {
          const q = questionMap.get(qId);
          if (!q) continue;
          if (ans.kind === 'preset') {
            if (
              ans.optionIndex !== undefined &&
              ans.optionIndex >= 0 &&
              ans.optionIndex < q.options.length
            ) {
              restoredAnswers[qId] = ans;
            }
          } else {
            restoredAnswers[qId] = ans;
          }
        }
        const restoredOtherDrafts: Record<string, string> = {};
        for (const [qId, text] of Object.entries(saved.otherDrafts)) {
          if (questionMap.has(qId)) {
            restoredOtherDrafts[qId] = text;
          }
        }
        currentIndex = Math.min(Math.max(0, saved.currentIndex), Math.max(0, questions.length - 1));
        collapsed = saved.collapsed;
        answers = restoredAnswers;
        otherDrafts = restoredOtherDrafts;
      } else {
        currentIndex = 0;
        collapsed = false;
        answers = {};
        otherDrafts = {};
      }
    }
  });

  // Apply refined answer sent back from a linked side chat
  $effect(() => {
    const outcome = incomingOutcome;
    if (!outcome || outcome.seq === lastHandledOutcomeSeq) return;
    const targetIdx = questions.findIndex((q) => q.id === outcome.questionId);
    if (targetIdx === -1) return;
    lastHandledOutcomeSeq = outcome.seq;
    const targetQuestion = questions[targetIdx];
    const normalizedText = outcome.outcomeText.trim();
    if (!normalizedText) return;
    currentIndex = targetIdx;
    collapsed = false;
    otherDrafts = { ...otherDrafts, [targetQuestion.id]: normalizedText };
    answers = {
      ...answers,
      [targetQuestion.id]: {
        kind: 'other',
        text: normalizedText
      }
    };
    persistState();
    onOutcomeConsumed?.(outcome.seq);
    requestAnimationFrame(() => {
      autoResizeOther();
      otherInputEl?.focus();
    });
  });

  const currentQuestion = $derived(questions[currentIndex] ?? questions[0]);
  const hasOptions = $derived((currentQuestion?.options.length ?? 0) > 0);
  const currentDescriptionHtml = $derived(
    currentQuestion?.description ? renderMarkdown(currentQuestion.description) : ''
  );
  const totalQuestions = $derived(questions.length);
  const isLastQuestion = $derived(currentIndex >= totalQuestions - 1);
  const currentAnswer = $derived(currentQuestion ? answers[currentQuestion.id] : undefined);
  const currentOtherText = $derived(currentQuestion ? (otherDrafts[currentQuestion.id] ?? '') : '');
  const isOtherSelected = $derived(currentAnswer?.kind === 'other');

  const hasCurrentAnswer = $derived.by(() => {
    if (!currentAnswer) return false;
    return currentAnswer.text.trim().length > 0;
  });

  const hasAnyAnswer = $derived.by(() =>
    questions.some((q) => (answers[q.id]?.text.trim().length ?? 0) > 0)
  );

  // Roving tabindex: the selected preset row is the group's single Tab stop.
  const focusableRow = $derived.by(() => {
    if (currentAnswer?.kind === 'preset' && currentAnswer.optionIndex !== undefined) {
      return currentAnswer.optionIndex;
    }
    return currentAnswer?.kind === 'other' ? -1 : 0;
  });

  const shortcutMax = $derived(
    currentQuestion ? Math.min(9, currentQuestion.options.length + 1) : 0
  );

  const canContinue = $derived(
    !disabled && !submitting && (isLastQuestion ? hasAnyAnswer || hasCurrentAnswer : hasCurrentAnswer)
  );

  function selectPreset(optionIndex: number, moveFocus = false) {
    if (!currentQuestion || disabled || submitting) return;
    const opt = currentQuestion.options[optionIndex];
    if (!opt) return;
    answers = {
      ...answers,
      [currentQuestion.id]: {
        kind: 'preset',
        optionIndex,
        text: opt.label
      }
    };
    persistState();
    if (moveFocus) rowEls[optionIndex]?.focus();
  }

  function collapse() {
    collapsed = true;
    persistState();
    requestAnimationFrame(() => expandBtnEl?.focus());
  }

  function selectOther() {
    if (!currentQuestion || disabled || submitting) return;
    const draft = otherDrafts[currentQuestion.id] ?? '';
    answers = {
      ...answers,
      [currentQuestion.id]: {
        kind: 'other',
        text: draft
      }
    };
    persistState();
    requestAnimationFrame(() => otherInputEl?.focus());
  }

  const OTHER_TEXTAREA_MAX_HEIGHT = 160;

  function autoResizeOther() {
    if (!otherInputEl) return;
    otherInputEl.style.height = 'auto';
    otherInputEl.style.height = `${Math.min(otherInputEl.scrollHeight, OTHER_TEXTAREA_MAX_HEIGHT)}px`;
  }

  $effect(() => {
    void currentOtherText;
    if (!collapsed && otherInputEl) {
      autoResizeOther();
    }
  });

  function handleOtherInput(e: Event) {
    if (!currentQuestion) return;
    const val = (e.currentTarget as HTMLTextAreaElement).value;
    otherDrafts = { ...otherDrafts, [currentQuestion.id]: val };
    answers = {
      ...answers,
      [currentQuestion.id]: {
        kind: 'other',
        text: val
      }
    };
    persistState();
    autoResizeOther();
  }

  function focusOpenAnswerIfNeeded() {
    requestAnimationFrame(() => {
      if (!collapsed && currentQuestion && currentQuestion.options.length === 0) {
        autoResizeOther();
        otherInputEl?.focus();
      }
    });
  }

  function goPrev() {
    if (currentIndex > 0) {
      currentIndex -= 1;
      persistState();
      focusOpenAnswerIfNeeded();
    }
  }

  function goNext() {
    if (currentIndex < totalQuestions - 1) {
      currentIndex += 1;
      persistState();
      focusOpenAnswerIfNeeded();
    }
  }

  function toggleCollapsed() {
    collapsed = !collapsed;
    persistState();
  }

  function handleDismiss() {
    clearQuestionCardState(messageId);
    onDismiss();
  }

  function openOptionSideChat(selectedOption?: string | null) {
    if (!currentQuestion || !onSideChat || disabled || submitting) return;
    onSideChat({
      questionId: currentQuestion.id,
      question: currentQuestion.question,
      options: currentQuestion.options.map((o) => o.label),
      selectedOption: selectedOption ?? null
    });
  }

  export function getCurrentSideChatContext(): SideChatRequest | null {
    if (!currentQuestion || disabled || submitting) return null;
    const selectedOption =
      currentAnswer?.kind === 'preset'
        ? currentAnswer.text
        : currentAnswer?.text?.trim() || null;
    return {
      questionId: currentQuestion.id,
      question: currentQuestion.question,
      options: currentQuestion.options.map((o) => o.label),
      selectedOption
    };
  }

  export function insertQuote(quotedText: string) {
    if (!currentQuestion || disabled || submitting) return;
    const draft = otherDrafts[currentQuestion.id] ?? '';
    const applied = insertInlineQuote(
      draft,
      quotedText,
      otherInputEl?.selectionStart,
      otherInputEl?.selectionEnd
    );
    if (!applied.inserted) return;
    collapsed = false;
    otherDrafts = { ...otherDrafts, [currentQuestion.id]: applied.text };
    answers = {
      ...answers,
      [currentQuestion.id]: {
        kind: 'other',
        text: applied.text
      }
    };
    persistState();
    requestAnimationFrame(() => {
      autoResizeOther();
      otherInputEl?.focus();
      otherInputEl?.setSelectionRange(applied.cursorPos, applied.cursorPos);
    });
  }

  async function handleContinue() {
    if (!currentQuestion || disabled || submitting) return;
    if (!isLastQuestion) {
      currentIndex += 1;
      persistState();
      focusOpenAnswerIfNeeded();
      return;
    }
    const formatted = formatQuestionAnswers(questions, answers);
    if (!formatted) return;
    submitting = true;
    try {
      clearQuestionCardState(messageId);
      await onSubmit(formatted);
    } finally {
      submitting = false;
    }
  }

  async function handleSkip() {
    if (!currentQuestion || disabled || submitting) return;
    // Clear answer for the skipped question
    const nextAnswers = { ...answers };
    delete nextAnswers[currentQuestion.id];
    answers = nextAnswers;

    if (!isLastQuestion) {
      currentIndex += 1;
      persistState();
      focusOpenAnswerIfNeeded();
      return;
    }

    const formatted = formatQuestionAnswers(questions, nextAnswers);
    if (formatted) {
      submitting = true;
      try {
        clearQuestionCardState(messageId);
        await onSubmit(formatted);
      } finally {
        submitting = false;
      }
    } else {
      handleDismiss();
    }
  }

  function handleCardKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      // Escape collapses rather than dismissing so the card can't be lost by accident.
      if (collapsed) return;
      e.preventDefault();
      collapse();
      return;
    }
    if (!currentQuestion || collapsed) return;
    const target = e.target as HTMLElement | null;
    const isTypingInInput = target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA';

    if (e.key === 'Enter' && !e.shiftKey) {
      if (e.isComposing) return;
      if (isTypingInInput) {
        e.preventDefault();
        if (currentOtherText.trim()) {
          void handleContinue();
        }
        return;
      }
      if (canContinue) {
        e.preventDefault();
        void handleContinue();
      }
      return;
    }

    const isArrow = e.key === 'ArrowDown' || e.key === 'ArrowUp';
    if (isTypingInInput && !isArrow) return;

    if (isTypingInInput && target instanceof HTMLTextAreaElement && isArrow) {
      const atStart = target.selectionStart === 0 && target.selectionEnd === 0;
      const atEnd =
        target.selectionStart === target.value.length &&
        target.selectionEnd === target.value.length;
      if ((e.key === 'ArrowUp' && !atStart) || (e.key === 'ArrowDown' && !atEnd)) {
        return;
      }
    }

    if (!hasOptions) return;

    const totalRows = currentQuestion.options.length + 1; // +1 for Other
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const currentRow =
        currentAnswer?.kind === 'other'
          ? currentQuestion.options.length
          : currentAnswer?.kind === 'preset' && currentAnswer.optionIndex !== undefined
            ? currentAnswer.optionIndex
            : -1;
      const delta = e.key === 'ArrowDown' ? 1 : -1;
      const nextRow =
        currentRow === -1
          ? delta > 0
            ? 0
            : totalRows - 1
          : (currentRow + delta + totalRows) % totalRows;
      if (nextRow === currentQuestion.options.length) {
        selectOther();
      } else {
        selectPreset(nextRow, true);
      }
      return;
    }

    // Number keys 1..9 select corresponding option
    if (/^[1-9]$/.test(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const idx = Number.parseInt(e.key, 10) - 1;
      if (idx < currentQuestion.options.length) {
        e.preventDefault();
        selectPreset(idx, true);
      } else if (idx === currentQuestion.options.length) {
        e.preventDefault();
        selectOther();
      }
    }
  }
</script>

{#if currentQuestion}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    class="options-card"
    aria-label={`Suggested options: ${currentQuestion.question}`}
    onkeydown={handleCardKeydown}
  >
    <div class="options-header">
      <div class="options-title-wrap">
        <span class="options-icon-wrap" aria-hidden="true">
          <CircleHelp size={15} />
          <span class="options-icon-dot"></span>
        </span>
        <h2 class="options-question">{currentQuestion.question}</h2>
      </div>

      <div class="options-header-controls">
        {#if totalQuestions > 1}
          <div class="options-pager" role="group" aria-label="Question navigation">
            <button
              type="button"
              class="hdr-icon-btn"
              onclick={goPrev}
              disabled={currentIndex === 0}
              aria-label="Previous question"
              title="Previous question"
            >
              <ArrowLeft size={13} aria-hidden="true" />
            </button>
            <span class="pager-count" aria-live="polite">
              {currentIndex + 1}/{totalQuestions}
            </span>
            <button
              type="button"
              class="hdr-icon-btn"
              onclick={goNext}
              disabled={currentIndex >= totalQuestions - 1}
              aria-label="Next question"
              title="Next question"
            >
              <ArrowRight size={13} aria-hidden="true" />
            </button>
          </div>
        {/if}

        <button
          bind:this={expandBtnEl}
          type="button"
          class="hdr-icon-btn"
          onclick={toggleCollapsed}
          aria-expanded={!collapsed}
          aria-label={collapsed ? 'Expand options' : 'Collapse options'}
          title={collapsed ? 'Expand' : 'Collapse'}
        >
          {#if collapsed}
            <ChevronUp size={14} aria-hidden="true" />
          {:else}
            <ChevronDown size={14} aria-hidden="true" />
          {/if}
        </button>

        <button
          type="button"
          class="hdr-icon-btn"
          onclick={handleDismiss}
          aria-label="Dismiss options"
          title="Dismiss"
        >
          <X size={14} aria-hidden="true" />
        </button>
      </div>
    </div>

    {#if !collapsed}
      {#if currentDescriptionHtml}
        <div class="question-description">
          {@html currentDescriptionHtml}
        </div>
      {/if}

      {#if hasOptions}
        <div
          class="options-list"
          role="radiogroup"
          aria-label={currentQuestion.question}
        >
          {#each currentQuestion.options as opt, idx (`${currentQuestion.id}-${idx}`)}
            {@const selected =
              currentAnswer?.kind === 'preset' && currentAnswer.optionIndex === idx}
            <div class="option-row-wrap" class:selected>
              <button
                bind:this={rowEls[idx]}
                type="button"
                class="option-row"
                class:selected
                role="radio"
                aria-checked={selected}
                tabindex={idx === focusableRow ? 0 : -1}
                disabled={disabled || submitting}
                onclick={() => selectPreset(idx, true)}
                ondblclick={() => {
                  selectPreset(idx);
                  void handleContinue();
                }}
              >
                <span class="option-num" class:selected aria-hidden="true">{idx + 1}</span>
                <span class="option-label">{opt.label}</span>
              </button>
              {#if onSideChat}
                <button
                  type="button"
                  class="option-sidechat-btn"
                  disabled={disabled || submitting}
                  onclick={() => openOptionSideChat(opt.label)}
                  aria-label={`Refine option ${idx + 1} in side chat`}
                  title="Refine in side chat"
                >
                  <MessagesSquare size={13} aria-hidden="true" />
                </button>
              {/if}
            </div>
          {/each}

          <div class="option-other-row" class:selected={isOtherSelected}>
            <button
              type="button"
              class="option-num-btn"
              class:selected={isOtherSelected}
              onclick={selectOther}
              role="radio"
              aria-checked={isOtherSelected}
              aria-label="Other"
              tabindex="-1"
            >
              {currentQuestion.options.length + 1}
            </button>

            <textarea
              bind:this={otherInputEl}
              rows="1"
              class="other-input"
              value={currentOtherText}
              placeholder="Other (write your answer)"
              aria-label="Other (write your answer)"
              disabled={disabled || submitting}
              onfocus={() => {
                if (!isOtherSelected) selectOther();
              }}
              oninput={handleOtherInput}
            ></textarea>
          </div>
        </div>
      {:else}
        <div class="open-answer-row" class:has-value={currentOtherText.trim().length > 0}>
          <textarea
            bind:this={otherInputEl}
            rows="2"
            class="other-input"
            value={currentOtherText}
            placeholder="Write your answer..."
            aria-label={`Answer for: ${currentQuestion.question}`}
            disabled={disabled || submitting}
            onfocus={() => {
              if (!isOtherSelected) selectOther();
            }}
            oninput={handleOtherInput}
          ></textarea>
        </div>
      {/if}
      <div class="options-footer">
        <p class="options-legend">
          {#if hasOptions}
            <kbd>1</kbd>–<kbd>{shortcutMax}</kbd> pick · <kbd>↑</kbd><kbd>↓</kbd> move ·
            <kbd>⏎</kbd> {isLastQuestion ? 'send' : 'continue'} · <kbd>Esc</kbd> collapse
          {:else}
            <kbd>⏎</kbd> {isLastQuestion ? 'send' : 'continue'} · <kbd>Shift</kbd>+<kbd>⏎</kbd> newline · <kbd>Esc</kbd> collapse
          {/if}
        </p>
        <div class="option-actions">
          {#if onSideChat}
            <button
              type="button"
              class="sidechat-action-btn"
              disabled={disabled || submitting}
              onclick={() => openOptionSideChat(currentAnswer?.text?.trim() || null)}
              aria-label="Refine answer in side chat"
              title="Open a side chat to refine this answer"
            >
              <MessagesSquare size={12} aria-hidden="true" />
              <span>Side chat</span>
            </button>
          {/if}
          <button
            type="button"
            class="skip-btn"
            disabled={disabled || submitting}
            onclick={() => void handleSkip()}
          >
            Skip
          </button>
          <button
            type="button"
            class="continue-btn"
            disabled={!canContinue}
            onclick={() => void handleContinue()}
          >
            <span>{isLastQuestion ? 'Send' : 'Continue'}</span>
            <CornerDownLeft size={12} aria-hidden="true" />
          </button>
        </div>
      </div>
    {/if}
  </section>
{/if}

<style>
  .options-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
  }

  .options-legend {
    margin: 0;
    font-size: 11px;
    color: var(--text-muted);
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 3px;
  }

  .options-legend kbd {
    font-family: inherit;
    font-size: 10.5px;
    padding: 0 4px;
    border-radius: 4px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .options-card {
    margin-bottom: 8px;
    padding: 12px 14px 10px;
    border-radius: 14px;
    background: var(--bg-surface);
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.22);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .options-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .options-title-wrap {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
    flex: 1;
  }

  .options-icon-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    margin-top: 2px;
    flex-shrink: 0;
  }

  .options-icon-dot {
    position: absolute;
    top: -1px;
    right: -1px;
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent-color);
  }

  .options-question {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.4;
    color: var(--text-strong);
    word-break: break-word;
  }

  .options-header-controls {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
  }

  .options-pager {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    margin-right: 4px;
  }

  .pager-count {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    padding: 0 3px;
  }

  .hdr-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .hdr-icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .hdr-icon-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .question-description {
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
    padding-left: 23px;
    word-break: break-word;
  }

  .question-description :global(p) {
    margin: 0 0 6px;
  }

  .question-description :global(p:last-child) {
    margin-bottom: 0;
  }

  .question-description :global(strong) {
    color: var(--text-primary);
    font-weight: 600;
  }

  .question-description :global(code) {
    font-size: 11.5px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .open-answer-row {
    display: flex;
    align-items: flex-start;
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--bg-surface-hover);
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .open-answer-row:focus-within,
  .open-answer-row.has-value {
    background: var(--accent-soft);
  }

  .options-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .option-row-wrap {
    display: flex;
    align-items: flex-start;
    gap: 4px;
    border-radius: 9px;
    border: 1px solid transparent;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), border-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .option-row-wrap:hover {
    background: var(--bg-surface-hover);
  }

  .option-row-wrap.selected {
    background: var(--accent-soft);
  }

  .option-row {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 7px 8px;
    border-radius: 9px;
    text-align: left;
    color: var(--text-primary);
    border: none;
    background: transparent;
    cursor: pointer;
  }

  .option-row:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .option-sidechat-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    margin: 4px 4px 0 0;
    border-radius: 6px;
    color: var(--text-muted);
    opacity: 0;
    flex-shrink: 0;
    cursor: pointer;
    transition: opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .option-row-wrap:hover .option-sidechat-btn,
  .option-row-wrap:focus-within .option-sidechat-btn,
  .option-row-wrap.selected .option-sidechat-btn {
    opacity: 1;
  }

  .option-sidechat-btn:hover:not(:disabled),
  .option-sidechat-btn:focus-visible {
    background: var(--bg-surface);
    color: var(--accent-text);
  }

  .option-sidechat-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .option-num,
  .option-num-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: 5px;
    background: var(--bg-surface-hover);
    border: none;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
    margin-top: 1px;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .option-num.selected,
  .option-num-btn.selected {
    background: var(--accent-color);
    color: #ffffff;
  }

  .option-num-btn {
    cursor: pointer;
    margin-top: 1px;
  }

  .option-label {
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-primary);
    word-break: break-word;
  }

  .option-other-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 7px 8px;
    border-radius: 9px;
    border: 1px solid transparent;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), border-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .option-other-row.selected {
    background: var(--accent-soft);
  }

  .other-input {
    flex: 1;
    min-width: 0;
    width: 100%;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 13px;
    line-height: 1.45;
    padding: 0;
    margin: 0;
    resize: none;
    overflow-x: hidden;
    overflow-y: auto;
    max-height: 160px;
    word-break: break-word;
  }

  .other-input::placeholder {
    color: var(--text-muted);
  }

  .option-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .sidechat-action-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .sidechat-action-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--accent-text);
  }

  .sidechat-action-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .skip-btn {
    padding: 5px 10px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .skip-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .skip-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .continue-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 14px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .continue-btn:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .continue-btn:disabled {
    opacity: 0.42;
    cursor: default;
  }
</style>
