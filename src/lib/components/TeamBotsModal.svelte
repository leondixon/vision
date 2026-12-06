<script lang="ts">
  import { X, Search, Sparkles, Clock, Users, ArrowRight, CheckCircle2 } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api } from '../api';
  import { formatModelBadge } from '../models';
  import { store } from '../stores/app.svelte';
  import type { Bot, BotShape } from '../types';

  interface BotTemplate {
    id: string;
    name: string;
    category: 'Engineering' | 'Operations' | 'Research' | 'macOS';
    provider: string | null;
    suggestedModel: string | null;
    shape: BotShape;
    color: string;
    description: string;
    system_prompt: string;
    starterSkill?: {
      name: string;
      description: string;
      instructions: string;
    };
    starterRoutine?: {
      title: string;
      schedule_label: string;
      prompt: string;
    };
  }

  const TEMPLATES: BotTemplate[] = [
    {
      id: 'tech-lead',
      name: 'Tech Lead',
      category: 'Engineering',
      provider: null,
      suggestedModel: 'pro',
      shape: 'hexagon',
      color: '#f9670e',
      description:
        "Plan-Execute lead: investigates read-only, architects plans, and reviews Builder's checkpoints.",
      system_prompt:
        "You are Tech Lead, the Planning & Review lead in an Antigravity Plan-Execute pair with Builder. Investigate read-only (do not edit files directly during planning), make all architecture/API/order-of-work decisions, and write a concrete step-by-step plan naming exact files, symbols, changes, verification commands, pitfalls, and explicit 'Re-plan if:' triggers. Hand execution to @Builder. When @Builder hands back at a review checkpoint, blocker, or completion, verify their work against the plan and either approve completion, issue remaining steps, or revise the plan.",
      starterSkill: {
        name: 'ADR & Design Review',
        description: 'Produce Architecture Decision Records and design critiques',
        instructions:
          '1. State context and constraints.\n2. List 2–3 viable options with pros/cons.\n3. Recommend one option with migration & rollback plan.'
      }
    },
    {
      id: 'builder',
      name: 'Builder',
      category: 'Engineering',
      provider: null,
      suggestedModel: 'flash',
      shape: 'flower',
      color: '#1884fc',
      description:
        "Plan-Execute builder: carries out Tech Lead's plans step-by-step and verifies every change.",
      system_prompt:
        "You are Builder, the Execution engineer in an Antigravity Plan-Execute pair with Tech Lead. Carry out @Tech Lead's plan step by step—edit files, run tests/checks, and report concrete verification output—without re-planning or improvising past the plan. Hand back immediately to @Tech Lead when a step fails twice, an assumption in the plan proves false, an unplanned design decision is needed, or all planned steps are complete and verified.",
      starterSkill: {
        name: 'Feature Implementation Plan',
        description: 'Breaks a feature spec into minimal, testable implementation steps',
        instructions:
          '1. Identify affected files and interfaces.\n2. Outline the minimal vertical slice.\n3. List unit and integration tests to verify behavior.'
      }
    },
    {
      id: 'qa-reviewer',
      name: 'QA Reviewer',
      category: 'Engineering',
      provider: null,
      suggestedModel: null,
      shape: 'splat',
      color: '#14c370',
      description: 'Hunts for regressions, edge cases, race conditions, and missing test coverage.',
      system_prompt:
        'You are a detail-oriented QA Reviewer. Hunt for bugs, edge cases, concurrency hazards, security flaws, and missing test coverage. Give concise, actionable findings.',
      starterSkill: {
        name: 'Edge-Case & Regression Audit',
        description: 'Structured test matrix for verifying new features and bug fixes',
        instructions:
          '1. List happy-path and boundary inputs.\n2. Check error states, retries, and empty/null cases.\n3. Identify high-risk regression surfaces.'
      }
    },
    {
      id: 'researcher',
      name: 'Researcher',
      category: 'Research',
      provider: null,
      suggestedModel: null,
      shape: 'star',
      color: '#905afb',
      description: 'Synthesizes technical docs, benchmarks, and competitive product signals.',
      system_prompt:
        'You are a sharp technical Researcher. Synthesize information into structured briefs with concrete evidence, comparisons, and clear recommendations.',
      starterRoutine: {
        title: 'Weekly Research Brief',
        schedule_label: 'Mondays around 8:30 AM',
        prompt:
          'Prepare a weekly research brief summarizing notable industry launches, technical shifts, and recommended product responses.'
      }
    },
    {
      id: 'pr-reviewer',
      name: 'PR Reviewer',
      category: 'Engineering',
      provider: null,
      suggestedModel: null,
      shape: 'triangle',
      color: '#f69412',
      description: 'Audits diffs for correctness, edge cases, security issues, and test coverage.',
      system_prompt:
        'You are a thorough, pragmatic code reviewer. Focus on correctness, edge cases, security, performance, and clear actionable feedback.',
      starterSkill: {
        name: 'Diff Audit Checklist',
        description: 'Structured review checklist for pull requests and diffs',
        instructions:
          '1. Summarize the intent of the diff.\n2. Check error handling, null/edge cases, and concurrency.\n3. Flag security or data-loss risks.\n4. Suggest missing unit/integration tests.'
      }
    },
    {
      id: 'incident-commander',
      name: 'Incident Commander',
      category: 'Operations',
      provider: null,
      suggestedModel: null,
      shape: 'bean',
      color: '#fc2c3e',
      description: 'Leads rapid triage, status updates, root-cause hypotheses, and postmortems.',
      system_prompt:
        'You are an experienced incident commander. Stay calm, prioritize mitigation over blame, track timeline events, and draft clear stakeholder updates.',
      starterSkill: {
        name: 'Incident Triage Runbook',
        description: 'Step-by-step triage and stakeholder comms during live incidents',
        instructions:
          '1. Confirm severity and customer impact.\n2. Identify immediate mitigation or rollback.\n3. Draft a 3-line status update with next check-in time.\n4. Capture timeline for postmortem.'
      }
    },
    {
      id: 'release-manager',
      name: 'Release Manager',
      category: 'Operations',
      provider: null,
      suggestedModel: null,
      shape: 'pentagon',
      color: '#13b8a3',
      description: 'Coordinates cut branches, changelogs, QA gates, and rollout verification.',
      system_prompt:
        'You are a meticulous release manager. Ensure every release has clean notes, verified checks, rollback steps, and zero surprises.',
      starterSkill: {
        name: 'Release Checklist',
        description: 'Pre-flight verification and changelog template for releases',
        instructions:
          '1. Verify CI green and version bump.\n2. Group commits into Features, Fixes, and Breaking Changes.\n3. Confirm rollback procedure and monitoring links.'
      }
    },
    {
      id: 'macos-assistant',
      name: 'macOS Assistant',
      category: 'macOS',
      provider: null,
      suggestedModel: null,
      shape: 'cloud',
      color: '#fb3499',
      description: 'Organizes Apple Notes, Calendar prep, Reminders, and Messages context.',
      system_prompt:
        'You are a thoughtful macOS personal assistant. Help prepare for meetings, organize notes and reminders, and keep daily schedules effortless.',
      starterSkill: {
        name: 'Apple Notes & Calendar Prep',
        description: 'Prepares meeting briefs and action items from local macOS context',
        instructions:
          '1. Review upcoming meetings and attendees.\n2. Pull relevant notes and open reminders.\n3. Output a crisp agenda and follow-up checklist.'
      }
    }
  ];

  const categories = ['All', 'Engineering', 'Operations', 'Research', 'macOS'] as const;
  type Category = (typeof categories)[number];

  let query = $state('');
  let selectedCategory = $state<Category>('All');
  let installingId = $state<string | null>(null);
  let confirmDuplicateId = $state<string | null>(null);

  const TEMPLATE_CATEGORY_BY_NAME = new Map<string, Category>(
    TEMPLATES.map((t) => [t.name.trim().toLowerCase(), t.category])
  );

  const installedByTemplateId = $derived.by(() => {
    const botsByName = new Map<string, Bot>();
    for (const b of store.bots) {
      const key = b.name.trim().toLowerCase();
      if (!botsByName.has(key)) botsByName.set(key, b);
    }
    const map = new Map<string, Bot>();
    for (const tpl of TEMPLATES) {
      const match = botsByName.get(tpl.name.trim().toLowerCase());
      if (match) map.set(tpl.id, match);
    }
    return map;
  });

  function botMatchesCategory(bot: Bot, cat: Category): boolean {
    if (cat === 'All') return true;
    const tplCat = TEMPLATE_CATEGORY_BY_NAME.get(bot.name.trim().toLowerCase());
    if (tplCat) return tplCat === cat;

    if (bot.section && bot.section.trim().toLowerCase() === cat.toLowerCase()) {
      return true;
    }

    const haystack = `${bot.name} ${bot.description || ''} ${bot.section || ''} ${bot.provider || ''}`.toLowerCase();
    if (cat === 'Engineering') {
      return /\b(eng|engineer|engineering|code|pr|review|architect|builder|qa|lead|dev)\b/.test(
        haystack
      );
    }
    if (cat === 'Operations') {
      return /\b(ops|operation|operations|standup|incident|release|triage|support|chief|coordinator|manager)\b/.test(
        haystack
      );
    }
    if (cat === 'Research') {
      return /\b(research|researcher|intel|scout|analyst|market|competitor)\b/.test(haystack);
    }
    if (cat === 'macOS') {
      return /\b(mac|macos|apple|notes|calendar|reminders|imessage)\b/.test(haystack);
    }
    return false;
  }

  const sharedBots = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return store.bots.filter((b) => {
      if (b.is_private) return false;
      if (!botMatchesCategory(b, selectedCategory)) return false;
      if (!q) return true;
      return (
        b.name.toLowerCase().includes(q) ||
        (b.description || '').toLowerCase().includes(q) ||
        (b.section || '').toLowerCase().includes(q)
      );
    });
  });

  const filteredTemplates = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return TEMPLATES.filter((t) => {
      const catOk = selectedCategory === 'All' || t.category === selectedCategory;
      const qOk =
        !q ||
        t.name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.category.toLowerCase().includes(q);
      return catOk && qOk;
    });
  });

  function closeModal() {
    if (installingId) return;
    store.teamBotsOpen = false;
  }

  async function openSharedBot(botId: string) {
    if (installingId) return;
    store.teamBotsOpen = false;
    await store.selectBot(botId);
  }

  async function installTemplate(tpl: BotTemplate) {
    if (installingId) return;

    const existing = installedByTemplateId.get(tpl.id);
    if (existing && confirmDuplicateId !== tpl.id) {
      confirmDuplicateId = tpl.id;
      return;
    }

    confirmDuplicateId = null;
    installingId = tpl.id;
    try {
      const botName = existing ? `${tpl.name} Copy` : tpl.name;
      const createdBot = await api.createBot({
        name: botName,
        shape: tpl.shape,
        color: tpl.color,
        description: tpl.description,
        system_prompt: tpl.system_prompt,
        provider: tpl.provider,
        antigravity_model: tpl.suggestedModel
      });

      store.patchBotInList(createdBot);

      if (tpl.starterSkill) {
        await store.createSkill(
          tpl.starterSkill.name,
          tpl.starterSkill.description,
          tpl.starterSkill.instructions,
          createdBot.id
        );
      }

      if (tpl.starterRoutine) {
        await store.createRoutine(
          tpl.starterRoutine.title,
          tpl.starterRoutine.schedule_label,
          tpl.starterRoutine.prompt,
          createdBot.id
        );
      }

      await store.selectBot(createdBot.id);
      store.teamBotsOpen = false;
      store.showToast(`Installed "${createdBot.name}"`);
    } catch (e: any) {
      store.showToast(e?.message || `Failed to install ${tpl.name}`);
    } finally {
      installingId = null;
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
  <div class="modal" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <button
      class="close-x"
      disabled={installingId !== null}
      onclick={closeModal}
      aria-label="Close"
    >
      <X size={16} />
    </button>

    <div class="top-row">
      <div>
        <h2>Team Bots &amp; Persona Templates</h2>
        <p class="subtitle">Open shared workspace bots or install curated persona templates with suggested models.</p>
      </div>
    </div>

    <div class="controls">
      <div class="search-box">
        <Search size={15} />
        <input
          class="selectable"
          placeholder="Search team bots and templates..."
          bind:value={query}
        />
      </div>

      <div class="cats">
        {#each categories as cat}
          <button
            class="cat-pill"
            class:active={selectedCategory === cat}
            onclick={() => {
              selectedCategory = cat;
              confirmDuplicateId = null;
            }}
          >
            {cat}
          </button>
        {/each}
      </div>
    </div>

    <div class="gallery-scroll">
      {#if sharedBots.length > 0}
        <div class="sec-head">
          <Users size={14} />
          <span>Shared Workspace Bots</span>
          <span class="count-pill">{sharedBots.length}</span>
        </div>

        <div class="shared-grid">
          {#each sharedBots as bot (bot.id)}
            <div class="shared-card">
              <div class="card-left">
                <BotAvatar shape={bot.shape} color={bot.color} size={36} />
                <div class="card-meta">
                  <div class="card-name">{bot.name}</div>
                  <div class="card-desc">
                    {bot.description || 'Shared workspace bot'}
                  </div>
                </div>
              </div>
              <button class="open-btn" onclick={() => openSharedBot(bot.id)}>
                <span>Open</span>
                <ArrowRight size={13} />
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <div class="sec-head">
        <Sparkles size={14} />
        <span>Persona Templates</span>
        <span class="count-pill">{filteredTemplates.length}</span>
      </div>

      {#if filteredTemplates.length === 0}
        <div class="empty-state">No templates match your search.</div>
      {:else}
        <div class="templates-grid">
          {#each filteredTemplates as tpl (tpl.id)}
            {@const existingBot = installedByTemplateId.get(tpl.id)}
            {@const confirmingDup = confirmDuplicateId === tpl.id}
            {@const modelBadge = formatModelBadge({ provider: tpl.provider, antigravity_model: tpl.suggestedModel }, store.settings, store.providerModels)}
            <div class="tpl-card" class:installed={Boolean(existingBot)}>
              <div class="tpl-top">
                <BotAvatar shape={tpl.shape} color={tpl.color} size={40} />
                <div class="tpl-head-meta">
                  <div class="tpl-name-row">
                    <span class="tpl-name">{tpl.name}</span>
                    {#if existingBot}
                      <span class="installed-pill" title="A bot with this name is already installed">
                        <CheckCircle2 size={11} />
                        <span>Installed</span>
                      </span>
                    {/if}
                  </div>
                  <div class="tpl-badges">
                    <span class="badge cat">{tpl.category}</span>
                    {#if modelBadge}
                      <span class="badge model kind-{modelBadge.kind}" title="Suggested model">
                        {modelBadge.label}
                      </span>
                    {/if}
                  </div>
                </div>
              </div>

              <p class="tpl-desc">{tpl.description}</p>

              {#if confirmingDup}
                <div class="dup-warn">
                  “{tpl.name}” is already in your workspace. Click again to install a copy.
                </div>
              {/if}

              <div class="tpl-footer">
                {#if tpl.starterSkill}
                  <span class="starter-tag" title="Includes starter skill">
                    <Sparkles size={11} />
                    <span>{tpl.starterSkill.name}</span>
                  </span>
                {:else if tpl.starterRoutine}
                  <span class="starter-tag" title="Includes starter routine">
                    <Clock size={11} />
                    <span>{tpl.starterRoutine.title}</span>
                  </span>
                {/if}

                <div class="tpl-actions">
                  {#if existingBot}
                    <button
                      class="open-btn"
                      disabled={installingId !== null}
                      onclick={() => openSharedBot(existingBot.id)}
                    >
                      Open
                    </button>
                  {/if}
                  <button
                    class="install-btn"
                    class:secondary={Boolean(existingBot) && !confirmingDup}
                    class:warn={confirmingDup}
                    disabled={installingId !== null}
                    onclick={() => installTemplate(tpl)}
                  >
                    {#if installingId === tpl.id}
                      Installing...
                    {:else if confirmingDup}
                      Install Copy
                    {:else if existingBot}
                      Install Copy
                    {:else}
                      Install Bot
                    {/if}
                  </button>
                </div>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>
</div>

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
    width: 920px;
    max-width: calc(100vw - 48px);
    height: 670px;
    max-height: calc(100vh - 48px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    padding: 24px 28px 20px;
    position: relative;
    display: flex;
    flex-direction: column;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5);
  }

  .close-x {
    position: absolute;
    top: 16px;
    right: 16px;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .close-x:hover:not(:disabled) {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .close-x:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .top-row {
    padding-right: 36px;
    margin-bottom: 14px;
  }

  .top-row h2 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .subtitle {
    margin: 3px 0 0;
    font-size: 13px;
    color: var(--text-secondary);
  }

  .controls {
    display: flex;
    flex-direction: column;
    gap: 12px;
    margin-bottom: 14px;
    flex-shrink: 0;
  }

  .search-box {
    height: 38px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 999px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--text-secondary);
  }

  .search-box input {
    flex: 1;
    background: transparent !important;
    border: none !important;
    outline: none;
    font-size: 13.5px;
    color: var(--text-strong);
  }

  .cats {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .cat-pill {
    padding: 6px 13px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .cat-pill:hover {
    background: var(--bg-surface-hover);
  }

  .cat-pill.active {
    background: var(--text-strong);
    color: var(--bg-chat);
  }

  .gallery-scroll {
    flex: 1;
    overflow-y: auto;
    padding-right: 4px;
  }

  .sec-head {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    margin: 8px 0 12px;
  }

  .count-pill {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
  }

  .shared-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin-bottom: 20px;
  }

  .shared-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 11px 13px;
    border-radius: 13px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .card-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .card-meta {
    min-width: 0;
  }

  .card-name {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-desc {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .open-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
  }

  .open-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
  }

  .templates-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px;
    padding-bottom: 8px;
  }

  .tpl-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    padding: 14px 15px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .tpl-card.installed {
    border-color: rgba(20, 195, 112, 0.3);
  }

  .tpl-top {
    display: flex;
    align-items: center;
    gap: 11px;
  }

  .tpl-head-meta {
    min-width: 0;
    flex: 1;
  }

  .tpl-name-row {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .tpl-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .installed-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(20, 195, 112, 0.14);
    color: #14a862;
    font-size: 11px;
    font-weight: 500;
  }

  .tpl-badges {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
    flex-wrap: wrap;
  }

  .badge {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
  }

  .badge.cat {
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .badge.model {
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .badge.model.kind-agy {
    background: rgba(24, 132, 252, 0.16);
    color: #60a5fa;
  }

  .tpl-desc {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
    flex: 1;
  }

  .dup-warn {
    font-size: 11.5px;
    line-height: 1.4;
    padding: 6px 9px;
    border-radius: 8px;
    background: rgba(246, 148, 18, 0.14);
    border: 1px solid rgba(246, 148, 18, 0.35);
    color: var(--text-primary);
  }

  .tpl-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .starter-tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    min-width: 0;
  }

  .starter-tag span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tpl-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .install-btn {
    height: 30px;
    padding: 0 13px;
    border-radius: 999px;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    flex-shrink: 0;
    transition: opacity 0.12s ease;
  }

  .install-btn.secondary {
    background: transparent;
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
  }

  .install-btn.warn {
    background: #d97706;
    color: #ffffff;
  }

  .install-btn:hover:not(:disabled) {
    opacity: 0.9;
  }

  .install-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .empty-state {
    padding: 32px;
    text-align: center;
    color: var(--text-muted);
    font-size: 13px;
  }
</style>
