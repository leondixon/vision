<script lang="ts">
  import { Bot, Check, ChevronDown } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { AgentStatusView } from '../types';

  interface Props {
    value?: string;
    onChange?: (agentId: string) => void;
    compact?: boolean;
    placement?: 'up' | 'down';
  }

  let {
    value = undefined,
    onChange = undefined,
    compact = false,
    placement = 'up'
  }: Props = $props();

  let open = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let menuEl = $state<HTMLDivElement | null>(null);

  const FALLBACK_AGENTS: AgentStatusView[] = [
    {
      id: 'agy',
      name: 'Antigravity CLI',
      description: 'Local Antigravity coding agent over ACP',
      transport: 'acp',
      command: 'agy',
      args: ['acp'],
      env: {},
      default_model: 'neon',
      enabled: true,
      builtin: true,
      available: true,
      resolved_command: null
    },
    {
      id: 'claude',
      name: 'Claude Code (ACP)',
      description: 'Claude Code over ACP',
      transport: 'acp',
      command: 'npx',
      args: ['-y', '@agentclientprotocol/claude-agent-acp'],
      env: {},
      default_model: 'sonnet',
      enabled: true,
      builtin: true,
      available: false,
      resolved_command: null
    },
    {
      id: 'claude-cli',
      name: 'Claude Code (CLI)',
      description: 'Direct Claude Code CLI',
      transport: 'claude_cli',
      command: 'claude',
      args: [],
      env: {},
      default_model: 'sonnet',
      enabled: true,
      builtin: true,
      available: false,
      resolved_command: null
    },
    {
      id: 'mock',
      name: 'Mock ACP Agent',
      description: 'Built-in ACP mock agent',
      transport: 'acp',
      command: 'clankers-mock-acp',
      args: [],
      env: {},
      default_model: 'mock-default',
      enabled: true,
      builtin: true,
      available: true,
      resolved_command: null
    }
  ];

  const availableAgents = $derived.by(() => {
    const list = store.agents.length > 0 ? store.agents : FALLBACK_AGENTS;
    return list.filter((a) => a.enabled);
  });

  const selectedId = $derived((value ?? store.activeAgentId ?? 'agy').trim() || 'agy');
  const selectedAgent = $derived(
    availableAgents.find((a) => a.id === selectedId) ??
      store.agents.find((a) => a.id === selectedId) ??
      null
  );
  const activeLabel = $derived(selectedAgent?.name || selectedId);

  function pick(id: string) {
    if (onChange) {
      onChange(id);
    } else {
      void store.setAgent(id);
    }
    open = false;
    triggerEl?.focus();
  }

  function handleWindowClick() {
    if (open) open = false;
  }

  function focusItem(delta: number) {
    if (!menuEl) return;
    const items = Array.from(menuEl.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]'));
    if (items.length === 0) return;
    const currentIdx = items.indexOf(document.activeElement as HTMLButtonElement);
    const nextIdx =
      currentIdx === -1
        ? delta > 0
          ? 0
          : items.length - 1
        : (currentIdx + delta + items.length) % items.length;
    items[nextIdx]?.focus();
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      open = false;
      triggerEl?.focus();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      focusItem(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      focusItem(-1);
    } else if (e.key === 'Home') {
      e.preventDefault();
      const first = menuEl?.querySelector<HTMLButtonElement>('[role="menuitemradio"]');
      first?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      const items = menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]');
      items?.[items.length - 1]?.focus();
    }
  }
</script>

<svelte:window onclick={handleWindowClick} />

<div class="apm-anchor">
  <button
    bind:this={triggerEl}
    type="button"
    class="apm-trigger"
    class:compact
    class:open
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label={`Agent: ${activeLabel}`}
    title={`Agent: ${activeLabel} (${selectedAgent?.available ? 'available' : 'unavailable'})`}
    onclick={(e) => {
      e.stopPropagation();
      open = !open;
      if (open) {
        requestAnimationFrame(() => {
          const activeBtn =
            menuEl?.querySelector<HTMLButtonElement>('[aria-checked="true"]') ??
            menuEl?.querySelector<HTMLButtonElement>('[role="menuitemradio"]');
          (activeBtn ?? menuEl)?.focus();
        });
      }
    }}
  >
    <span
      class="apm-dot"
      class:online={selectedAgent?.available ?? false}
      aria-hidden="true"
    ></span>
    <Bot size={12} class="apm-ico" />
    <span class="apm-label">{activeLabel}</span>
    <ChevronDown size={11} class="apm-caret" />
  </button>

  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={menuEl}
      class="apm-menu"
      class:down={placement === 'down'}
      role="menu"
      aria-label="Select agent"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleMenuKeydown}
    >
      <div class="apm-section-title">Agents</div>
      {#each availableAgents as agent (agent.id)}
        {@const isSelected = selectedId === agent.id}
        <button
          type="button"
          class="apm-item"
          class:active={isSelected}
          role="menuitemradio"
          aria-checked={isSelected}
          onclick={() => pick(agent.id)}
        >
          <span class="apm-item-left">
            <span
              class="apm-dot"
              class:online={agent.available}
              title={agent.available ? 'Available' : 'Binary not found'}
              aria-hidden="true"
            ></span>
            <span class="apm-item-main">
              <span class="apm-item-head">
                <span class="apm-item-label">{agent.name}</span>
                <span class="apm-tag">{agent.transport}</span>
              </span>
              {#if agent.description}
                <span class="apm-item-sub">{agent.description}</span>
              {/if}
            </span>
          </span>
          {#if isSelected}
            <Check size={13} class="apm-check" />
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .apm-anchor {
    position: relative;
    display: inline-flex;
  }

  .apm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease;
    max-width: 190px;
  }

  .apm-trigger.compact {
    height: 25px;
    padding: 0 8px;
    font-size: 11.5px;
  }

  .apm-trigger:hover,
  .apm-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .apm-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .apm-dot.online {
    background: #22c55e;
  }

  .apm-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .apm-trigger :global(.apm-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .apm-trigger :global(.apm-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .apm-menu {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 0;
    min-width: 260px;
    max-width: 320px;
    max-height: 340px;
    overflow-y: auto;
    padding: 6px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    z-index: 220;
    outline: none;
  }

  .apm-menu.down {
    bottom: auto;
    top: calc(100% + 6px);
    left: auto;
    right: 0;
  }

  .apm-section-title {
    padding: 4px 8px 4px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .apm-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background 0.1s ease;
  }

  .apm-item:hover,
  .apm-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
  }

  .apm-item.active {
    background: var(--accent-soft);
  }

  .apm-item-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .apm-item-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 2px;
  }

  .apm-item-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .apm-item-label {
    font-size: 12.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .apm-tag {
    font-size: 10px;
    font-family: var(--font-mono);
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .apm-item-sub {
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .apm-item :global(.apm-check) {
    color: var(--accent-color);
    flex-shrink: 0;
  }
</style>
