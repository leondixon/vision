<script lang="ts">
  import {
    ChevronRight,
    FilePen,
    FileText,
    Globe,
    Lightbulb,
    Search,
    SquareTerminal,
    Wrench
  } from 'lucide-svelte';
  import GitDiffView from './GitDiffView.svelte';
  import { isUnifiedDiff } from '../diff';
  import { faviconUrl, fileBasename, filterVisibleToolCalls, toolStep, type ToolStep } from '../toolSteps';
  import type { ToolCallRecord } from '../types';

  interface Props {
    toolCalls: ToolCallRecord[];
    /** Verbose transcript mode: rows start expanded (raw I/O stays behind its own disclosure). */
    defaultOpen?: boolean;
  }

  let { toolCalls, defaultOpen = false }: Props = $props();

  // Only rows the reader set against `defaultOpen` are tracked; a mode change clears them.
  let toggled = $state<Record<string, boolean>>({});
  $effect(() => {
    void defaultOpen;
    toggled = {};
  });
  let brokenFavicons = $state<Record<string, boolean>>({});

  const steps = $derived(filterVisibleToolCalls(toolCalls).map(toolStep));

  function isOpen(id: string): boolean {
    return toggled[id] ?? defaultOpen;
  }

  // `toggle` also fires for programmatic `open` changes, so record only real deviations from the default.
  function handleToggle(id: string, nextOpen: boolean) {
    if (nextOpen === defaultOpen) {
      delete toggled[id];
      return;
    }
    toggled[id] = nextOpen;
  }

  function hasBody(step: ToolStep): boolean {
    const { tc } = step;
    return tc.input != null || tc.output != null || !!tc.diff || step.results.length > 0 || !!step.url;
  }

  function formatJson(val: unknown): string {
    if (typeof val === 'string') return val;
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }

  function statusLabel(step: ToolStep): string | null {
    if (step.failed) return 'failed';
    if (step.pending) return 'running';
    const s = step.tc.status?.toLowerCase() ?? '';
    return s === 'cancelled' ? 'cancelled' : null;
  }

  function stepTitle(step: ToolStep): string {
    switch (step.kind) {
      case 'web_search':
        return 'Searched the web';
      case 'web_fetch':
        return step.failed ? "Couldn't read" : 'Read';
      case 'read':
        return step.detail ? `Read ${fileBasename(step.detail)}` : step.tc.title || 'Read file';
      case 'edit':
        return step.detail ? `Edited ${fileBasename(step.detail)}` : step.tc.title || 'Edited file';
      default:
        return step.tc.title || step.tc.id;
    }
  }

  function stepSubtitle(step: ToolStep): string | null {
    if (step.kind === 'web_search') return step.detail;
    if (step.kind === 'web_fetch') return step.url;
    if (step.kind === 'execute') return step.detail && step.detail !== step.tc.title ? step.detail : null;
    return null;
  }
</script>

{#snippet stepIcon(step: ToolStep)}
  {#if step.kind === 'web_search'}
    <Search size={12} aria-hidden="true" />
  {:else if step.kind === 'web_fetch'}
    <Globe size={12} aria-hidden="true" />
  {:else if step.kind === 'read'}
    <FileText size={12} aria-hidden="true" />
  {:else if step.kind === 'edit'}
    <FilePen size={12} aria-hidden="true" />
  {:else if step.kind === 'execute'}
    <SquareTerminal size={12} aria-hidden="true" />
  {:else if step.kind === 'think'}
    <Lightbulb size={12} aria-hidden="true" />
  {:else}
    <Wrench size={12} aria-hidden="true" />
  {/if}
{/snippet}

{#snippet stepSummary(step: ToolStep)}
  {@const subtitle = stepSubtitle(step)}
  {@const status = statusLabel(step)}
  <span class="step-icon">{@render stepIcon(step)}</span>
  <span class="step-title">{stepTitle(step)}</span>
  {#if step.kind === 'web_fetch' && step.domain}
    <span class="step-domain">{step.domain}</span>
  {/if}
  {#if subtitle}
    <span class="step-subtitle" title={subtitle}>{subtitle}</span>
  {/if}
  {#if step.kind === 'web_fetch'}
    <span class="step-ext" aria-hidden="true">↗</span>
  {/if}
  {#if step.kind === 'web_search' && step.results.length > 0}
    <span class="step-count">{step.results.length} {step.results.length === 1 ? 'result' : 'results'}</span>
  {/if}
  {#if status}
    <span class={`step-status ${step.failed ? 'err' : 'pending'}`}>{status}</span>
  {/if}
{/snippet}

<ul class="tool-steps" aria-label="Tool steps">
  {#each steps as step (step.tc.id)}
    {@const open = isOpen(step.tc.id)}
    <li class={`tool-step kind-${step.kind}`} class:failed={step.failed}>
      {#if hasBody(step)}
        <details {open} ontoggle={(e) => handleToggle(step.tc.id, e.currentTarget.open)}>
          <summary>
            <ChevronRight size={11} class="step-chevron" aria-hidden="true" />
            {@render stepSummary(step)}
          </summary>
          {#if open}
            <div class="step-body selectable">
              {#if step.kind === 'web_search'}
                {#if step.results.length > 0}
                  <ul class="results-card" aria-label={`Results for ${step.detail ?? 'web search'}`}>
                    {#each step.results as result (result.url)}
                      {@const icon = faviconUrl(result.url)}
                      <li>
                        <a
                          class="result-link"
                          href={result.url}
                          target="_blank"
                          rel="noopener noreferrer"
                          title={result.url}
                        >
                          <span class="result-favicon" aria-hidden="true">
                            {#if icon && !brokenFavicons[result.domain]}
                              <img
                                src={icon}
                                alt=""
                                width="14"
                                height="14"
                                loading="lazy"
                                referrerpolicy="no-referrer"
                                onerror={() => (brokenFavicons[result.domain] = true)}
                              />
                            {:else}
                              <Globe size={12} />
                            {/if}
                          </span>
                          <span class="result-title">{result.title}</span>
                          <span class="result-domain">{result.domain}</span>
                        </a>
                      </li>
                    {/each}
                  </ul>
                {:else if !step.pending}
                  <p class="step-empty">No results parsed from this search.</p>
                {/if}
              {:else if step.kind === 'web_fetch' && step.url}
                <a class="step-open-link" href={step.url} target="_blank" rel="noopener noreferrer">
                  Open {step.domain ?? 'page'} <span aria-hidden="true">↗</span>
                </a>
              {/if}

              {#if step.tc.diff}
                {#if isUnifiedDiff(step.tc.diff)}
                  <GitDiffView rawDiff={step.tc.diff} compact maxHeight="260px" />
                {:else}
                  <pre>{step.tc.diff}</pre>
                {/if}
              {/if}

              {#if step.tc.input != null || step.tc.output != null}
                <details class="step-raw">
                  <summary>Raw input / output</summary>
                  {#if step.tc.input != null}
                    <pre aria-label="Raw input">{formatJson(step.tc.input)}</pre>
                  {/if}
                  {#if step.tc.output != null}
                    <pre aria-label="Raw output">{formatJson(step.tc.output)}</pre>
                  {/if}
                </details>
              {/if}
            </div>
          {/if}
        </details>
      {:else}
        <div class="step-row">
          <span class="step-chevron-spacer" aria-hidden="true"></span>
          {@render stepSummary(step)}
        </div>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .tool-steps {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    max-width: 100%;
    font-size: 12.5px;
  }

  .tool-step {
    min-width: 0;
    max-width: 100%;
  }

  .tool-step summary,
  .step-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    min-height: 24px;
    padding: 2px 6px 2px 2px;
    border-radius: 6px;
    color: var(--text-secondary);
    list-style: none;
  }

  .tool-step summary {
    cursor: pointer;
  }

  .tool-step summary::-webkit-details-marker {
    display: none;
  }

  .tool-step summary:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .tool-step summary:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .tool-step summary :global(.step-chevron) {
    flex-shrink: 0;
    opacity: 0.6;
    transition: transform var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .tool-step > details[open] > summary :global(.step-chevron) {
    transform: rotate(90deg);
  }

  .step-chevron-spacer {
    width: 11px;
    flex-shrink: 0;
  }

  .step-icon {
    display: inline-flex;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .step-title {
    flex-shrink: 0;
    color: var(--text-primary);
    font-weight: 500;
    white-space: nowrap;
  }

  .step-domain {
    flex-shrink: 0;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .step-subtitle {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .kind-execute .step-subtitle {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .step-ext {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .step-count {
    flex-shrink: 0;
    margin-left: auto;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .step-status {
    flex-shrink: 0;
    margin-left: auto;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    line-height: 18px;
  }

  .step-count + .step-status {
    margin-left: 0;
  }

  .step-status.err {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    color: var(--danger);
  }

  .step-status.pending {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .tool-step.failed :is(.step-title, .step-domain, .step-icon, .step-subtitle, .step-ext) {
    color: var(--danger);
  }

  .step-body {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
    margin: 2px 0 6px 19px;
  }

  .results-card {
    margin: 0;
    padding: 4px;
    list-style: none;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md, 8px);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
  }

  .result-link {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 4px 6px;
    border-radius: 6px;
    color: var(--text-primary);
    text-decoration: none;
  }

  .result-link:hover {
    background: var(--bg-surface-hover);
  }

  .result-link:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .result-favicon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .result-favicon img {
    width: 14px;
    height: 14px;
    border-radius: 3px;
  }

  .result-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .result-domain {
    flex-shrink: 0;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .step-open-link {
    align-self: flex-start;
    color: var(--accent-text);
    font-size: 12px;
    text-decoration: none;
  }

  .step-open-link:hover {
    text-decoration: underline;
  }

  .step-open-link:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
    border-radius: 4px;
  }

  .step-empty {
    margin: 0;
    color: var(--text-muted);
    font-size: 12px;
  }

  .step-raw > summary {
    display: inline-flex;
    min-height: 0;
    padding: 1px 4px;
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .step-raw[open] > summary {
    margin-bottom: 4px;
  }

  .step-body pre {
    margin: 0 0 4px;
    padding: 7px 8px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    max-width: 100%;
    overflow-x: auto;
    max-height: 180px;
  }

  @media (prefers-reduced-motion: reduce) {
    .tool-step summary :global(.step-chevron) {
      transition: none;
    }
  }
</style>
