<script lang="ts">
  import { Check } from 'lucide-svelte';
  import { parseFormattedQuestionAnswers } from '../../questionOptions';
  import { tokenizeSlashSkills } from '../../slashSkills';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { store } from '../../stores/app.svelte';

  interface Props {
    content: string;
  }

  let { content }: Props = $props();

  const parsedQaAnswers = $derived(parseFormattedQuestionAnswers(content));
  const segments = $derived(parsedQaAnswers ? [] : tokenizeSlashSkills(content, store.skills));
</script>

{#if parsedQaAnswers}
  <div
    class="user-bubble qa-bubble selectable"
    class:single={parsedQaAnswers.length === 1}
    role="list"
    aria-label="Submitted answers"
  >
    {#each parsedQaAnswers as item (item.index)}
      <div class="qa-item" role="listitem">
        <div class="qa-question">
          {#if parsedQaAnswers.length > 1}
            <span class="qa-num" aria-hidden="true">{item.index}</span>
          {/if}
          <span class="qa-question-text">{item.question}</span>
        </div>
        <div class="qa-answer">
          <Check size={13} class="qa-check" aria-hidden="true" />
          <span class="qa-answer-text">{item.answer}</span>
        </div>
      </div>
    {/each}
  </div>
{:else}
  <div class="user-bubble selectable">{#each segments as seg}{#if seg.skill && seg.skill.name.toLowerCase() === 'clank'}<span
        class="skill-token clank-skill-pill"
        title={seg.skill.description || `Skill: /${seg.skill.name}`}
      ><RobotAvatar avatar="roger" accent="#e5a928" size={16} rounded="rounded" /><span>{seg.text}</span></span>{:else if seg.skill}<span
        class="skill-token"
        title={seg.skill.description || `Skill: /${seg.skill.name}`}
      >{seg.text}</span>{:else}{seg.text}{/if}{/each}</div>
{/if}

<style>
  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    padding: 7px 12px;
    border-radius: 12px;
    font-size: 14px;
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
    max-width: 100%;
  }

  .user-bubble.qa-bubble {
    white-space: normal;
    padding: 10px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .qa-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .qa-item + .qa-item {
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .qa-question {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .qa-num {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    margin-top: 1px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .qa-question-text {
    word-break: break-word;
    overflow-wrap: anywhere;
  }

  .qa-answer {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding-left: 24px;
    font-size: 13.5px;
    font-weight: 500;
    line-height: 1.45;
    color: var(--text-strong);
  }

  .user-bubble.qa-bubble.single .qa-answer {
    padding-left: 0;
  }

  .qa-answer :global(.qa-check) {
    color: var(--accent-text);
    flex-shrink: 0;
    margin-top: 3px;
  }

  .qa-answer-text {
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
  }

  .skill-token {
    color: var(--skill-blue);
    font-weight: 500;
  }

  .clank-skill-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 8px 1px 4px;
    margin: 0 2px;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--skill-blue) 28%, var(--border-subtle));
    background: color-mix(in srgb, var(--bg-elevated) 85%, transparent);
    vertical-align: -2px;
    line-height: 1.35;
  }
</style>
