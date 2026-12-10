<script lang="ts">
  import {
    Sparkles,
    BookOpen,
    MessageSquare,
    FileCode2,
    ListChecks,
    Flame,
    Ticket
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { Skill } from '../types';

  export interface BuiltinSlashCommand {
    id: 'grill' | 'plan' | 'swarm' | 'review' | 'ask-linear';
    slash: string;
    label: string;
    description: string;
  }

  interface Props {
    open: boolean;
    query: string;
    hasLinkedLinearTicket?: boolean;
    selectedSkillIds?: string[];
    onSelectSkill: (skill: Skill) => void;
    onSelectCommand: (cmd: BuiltinSlashCommand) => void;
    onClose: () => void;
  }

  let {
    open,
    query,
    hasLinkedLinearTicket = false,
    selectedSkillIds = [],
    onSelectSkill,
    onSelectCommand,
    onClose
  }: Props = $props();

  let activeIdx = $state(0);

  const BUILTIN_COMMANDS: BuiltinSlashCommand[] = [
    {
      id: 'grill',
      slash: '/grill',
      label: 'Grill & Spec First',
      description: 'Grill on edge cases & open decisions before implementing'
    },
    {
      id: 'plan',
      slash: '/plan',
      label: 'Plan Read-Only',
      description: 'Investigate read-only and draft a step-by-step plan'
    },
    {
      id: 'swarm',
      slash: '/swarm',
      label: 'Autonomous Swarm',
      description: 'Decompose into parallel tasks and build autonomously'
    },
    {
      id: 'review',
      slash: '/review',
      label: 'PR Guide & Review',
      description: 'Open PR Guide & walkthrough current diff'
    },
    {
      id: 'ask-linear',
      slash: '/ask-linear',
      label: 'Ask Team on Linear',
      description: 'Post a question to teammates on the linked Linear ticket'
    }
  ];

  type SlashEntry =
    | { key: string; kind: 'skill'; skill: Skill; title: string; subtitle: string; attached: boolean }
    | { key: string; kind: 'command'; command: BuiltinSlashCommand; title: string; subtitle: string };

  const entries = $derived.by((): SlashEntry[] => {
    const q = query.trim().toLowerCase();
    const out: SlashEntry[] = [];

    // 1. Workspace Skills (enabled)
    const enabledSkills = store.allSkills.filter((s) => s.enabled !== false);
    for (const s of enabledSkills) {
      const slug = s.name.trim();
      const hay = `${slug} ${s.description || ''} ${s.instructions || ''}`.toLowerCase();
      if (q && !hay.includes(q)) continue;
      out.push({
        key: `skill:${s.id}`,
        kind: 'skill',
        skill: s,
        title: `/${slug}`,
        subtitle: s.description?.trim() || s.instructions.slice(0, 90),
        attached: selectedSkillIds.includes(s.id)
      });
    }

    // 2. Built-in Harness Commands
    for (const cmd of BUILTIN_COMMANDS) {
      if (cmd.id === 'ask-linear' && !hasLinkedLinearTicket && !q) {
        // Still allow discovering /ask-linear if user types it, or show at bottom
      }
      const hay = `${cmd.slash} ${cmd.id} ${cmd.label} ${cmd.description}`.toLowerCase();
      if (q && !hay.includes(q)) continue;
      out.push({
        key: `cmd:${cmd.id}`,
        kind: 'command',
        command: cmd,
        title: cmd.slash,
        subtitle:
          cmd.id === 'ask-linear' && !hasLinkedLinearTicket
            ? `${cmd.description} (link a Linear ticket first)`
            : cmd.description
      });
    }

    return out;
  });

  const skillEntries = $derived(entries.filter((e) => e.kind === 'skill'));
  const cmdEntries = $derived(entries.filter((e) => e.kind === 'command'));

  $effect(() => {
    const len = entries.length;
    if (activeIdx >= len) activeIdx = Math.max(0, len - 1);
  });

  $effect(() => {
    if (open) activeIdx = 0;
  });

  function chooseEntry(entry: SlashEntry) {
    if (entry.kind === 'skill') {
      onSelectSkill(entry.skill);
    } else {
      onSelectCommand(entry.command);
    }
  }

  export function handleKeydown(e: KeyboardEvent): boolean {
    if (!open) return false;
    if (e.key === 'Escape') {
      e.preventDefault();
      onClose();
      return true;
    }
    if (entries.length === 0) return false;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeIdx = (activeIdx + 1) % entries.length;
      return true;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIdx = (activeIdx - 1 + entries.length) % entries.length;
      return true;
    }
    if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      const target = entries[activeIdx];
      if (target) chooseEntry(target);
      return true;
    }
    return false;
  }
</script>

{#if open}
  <div
    class="slash-popover"
    role="listbox"
    tabindex="-1"
    aria-label="Slash skills and commands"
    aria-activedescendant={entries[activeIdx] ? `slash-opt-${entries[activeIdx].key}` : undefined}
  >
    {#if entries.length === 0}
      <div class="slash-empty">No matching skills or commands for <code>/{query}</code></div>
    {:else}
      {#if skillEntries.length > 0}
        <div class="slash-sec-hdr">Workspace Skills</div>
        {#each skillEntries as entry (entry.key)}
          {@const flatIdx = entries.indexOf(entry)}
          <button
            id={`slash-opt-${entry.key}`}
            type="button"
            role="option"
            aria-selected={flatIdx === activeIdx}
            class="slash-opt"
            class:active={flatIdx === activeIdx}
            onmouseenter={() => (activeIdx = flatIdx)}
            onmousedown={(e) => {
              e.preventDefault();
              chooseEntry(entry);
            }}
          >
            <span class="slash-ico is-skill"><BookOpen size={12.5} /></span>
            <span class="slash-main">
              <span class="slash-title">{entry.title}</span>
              {#if entry.subtitle}
                <span class="slash-sub">{entry.subtitle}</span>
              {/if}
            </span>
            {#if entry.kind === 'skill' && entry.attached}
              <span class="slash-badge">Active</span>
            {:else if entry.kind === 'skill' && entry.skill.bot_name}
              <span class="slash-bot-tag">{entry.skill.bot_name}</span>
            {/if}
          </button>
        {/each}
      {/if}

      {#if cmdEntries.length > 0}
        <div class="slash-sec-hdr">Harness Commands</div>
        {#each cmdEntries as entry (entry.key)}
          {@const flatIdx = entries.indexOf(entry)}
          <button
            id={`slash-opt-${entry.key}`}
            type="button"
            role="option"
            aria-selected={flatIdx === activeIdx}
            class="slash-opt"
            class:active={flatIdx === activeIdx}
            onmouseenter={() => (activeIdx = flatIdx)}
            onmousedown={(e) => {
              e.preventDefault();
              chooseEntry(entry);
            }}
          >
            <span class="slash-ico is-cmd">
              {#if entry.kind === 'command' && entry.command.id === 'grill'}
                <Flame size={12.5} />
              {:else if entry.kind === 'command' && entry.command.id === 'plan'}
                <ListChecks size={12.5} />
              {:else if entry.kind === 'command' && entry.command.id === 'swarm'}
                <Sparkles size={12.5} />
              {:else if entry.kind === 'command' && entry.command.id === 'review'}
                <FileCode2 size={12.5} />
              {:else if entry.kind === 'command' && entry.command.id === 'ask-linear'}
                <Ticket size={12.5} />
              {:else}
                <MessageSquare size={12.5} />
              {/if}
            </span>
            <span class="slash-main">
              <span class="slash-title">{entry.title}</span>
              <span class="slash-sub">{entry.subtitle}</span>
            </span>
          </button>
        {/each}
      {/if}
    {/if}

    <div class="slash-ftr">
      <span>↑↓ navigate</span>
      <span>↵ select</span>
      <span>Esc close</span>
    </div>
  </div>
{/if}

<style>
  .slash-popover {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 0;
    width: min(420px, 100%);
    max-height: 320px;
    overflow-y: auto;
    border-radius: 10px;
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-medium);
    box-shadow: 0 16px 44px rgba(0, 0, 0, 0.48);
    padding: 5px;
    z-index: 430;
  }

  .slash-sec-hdr {
    padding: 5px 8px 3px;
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .slash-opt {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 8px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .slash-opt.active,
  .slash-opt:hover {
    background: var(--bg-surface-hover);
  }

  .slash-ico {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .slash-ico.is-skill {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .slash-ico.is-cmd {
    background: rgba(94, 106, 210, 0.16);
    color: #a5aeff;
  }

  :global(:root[data-theme='light']) .slash-ico.is-skill {
    color: #047857;
  }

  :global(:root[data-theme='light']) .slash-ico.is-cmd {
    color: #4650b5;
  }

  .slash-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .slash-title {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .slash-sub {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .slash-badge {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
    flex-shrink: 0;
  }

  .slash-bot-tag {
    font-size: 10px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .slash-empty {
    padding: 14px 10px;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .slash-ftr {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 8px 2px;
    margin-top: 4px;
    border-top: 1px solid var(--border-subtle);
    font-size: 10.5px;
    color: var(--text-muted);
  }
</style>
