<script lang="ts">
  import {
    Folder,
    Hash,
    Loader2,
    Sparkles,
    Ticket
  } from 'lucide-svelte';
  import LinearStatusIcon from './LinearStatusIcon.svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import type {
    ContextRef,
    MentionSearchResponse,
    Thread
  } from '../types';

  type FilterTab = 'all' | 'projects' | 'tickets' | 'chats' | 'people';

  interface Props {
    open: boolean;
    query: string;
    thread?: Thread | null;
    excludeThreadId?: string | null;
    onSelectRef: (ref: ContextRef) => void;
    onClose: () => void;
  }

  let {
    open,
    query,
    thread = null,
    excludeThreadId = null,
    onSelectRef,
    onClose
  }: Props = $props();

  interface UnifiedOption {
    key: string;
    category: 'project' | 'ticket' | 'chat' | 'person';
    label: string;
    subtitle?: string;
    previewTitle?: string;
    description?: string;
    meta?: string;
    badge?: string;
    color?: string | null;
    shape?: string;
    avatarUrl?: string | null;
    stateType?: string | null;
    stateName?: string | null;
    stateColor?: string | null;
    isAll?: boolean;
    ref?: ContextRef;
    botInsert?: string;
  }

  let activeTab = $state<FilterTab>('all');
  let selectedIndex = $state(0);
  let remoteResult = $state<MentionSearchResponse | null>(null);
  let loadingRemote = $state(false);
  let fetchTimer: ReturnType<typeof setTimeout> | null = null;
  let lastFetchSeq = 0;

  // Reset tab & index when popover opens
  $effect(() => {
    if (open) {
      selectedIndex = 0;
    } else {
      activeTab = 'all';
    }
  });

  // Debounced fetch from GET /api/mentions/search?q=...
  $effect(() => {
    if (!open) return;
    const q = query.trim();
    if (fetchTimer) clearTimeout(fetchTimer);
    const seq = ++lastFetchSeq;
    loadingRemote = true;
    fetchTimer = setTimeout(async () => {
      try {
        const res = await api.searchMentions(q);
        if (seq === lastFetchSeq) {
          remoteResult = res;
        }
      } catch {
        // Silent fallback to local store data
      } finally {
        if (seq === lastFetchSeq) {
          loadingRemote = false;
        }
      }
    }, q ? 110 : 0);

    return () => {
      if (fetchTimer) clearTimeout(fetchTimer);
    };
  });

  function shortenPath(p?: string | null): string {
    if (!p) return '';
    return p.replace(/^\/Users\/[^/]+/, '~');
  }

  function initials(name: string): string {
    const parts = (name || '?').trim().split(/\s+/);
    if (parts.length >= 2) return `${parts[0][0] ?? ''}${parts[1][0] ?? ''}`.toUpperCase();
    return (name || '?').slice(0, 2).toUpperCase();
  }

  const allOptions = $derived.by((): UnifiedOption[] => {
    const q = query.trim().toLowerCase();
    const out: UnifiedOption[] = [];
    const seen = new Set<string>();

    const pushUnique = (opt: UnifiedOption) => {
      if (seen.has(opt.key)) return;
      seen.add(opt.key);
      out.push(opt);
    };

    // 1. Projects (remote + immediate local fallback)
    const remoteProjects = remoteResult?.projects ?? [];
    for (const p of remoteProjects) {
      const metaParts: string[] = [];
      if (p.source === 'linear') {
        if (p.state) metaParts.push(p.state);
        if (typeof p.progress === 'number') metaParts.push(`${Math.round(p.progress * 100)}%`);
        if (p.lead_name) metaParts.push(p.lead_name);
      } else if (p.path) {
        metaParts.push(shortenPath(p.path));
      }
      pushUnique({
        key: `project:${p.id}`,
        category: 'project',
        label: p.name,
        subtitle: p.source === 'linear' ? 'Linear project' : shortenPath(p.path),
        previewTitle: p.name,
        description: p.description?.trim() || (p.path ? shortenPath(p.path) : ''),
        meta: metaParts.join(' · '),
        badge: p.source === 'linear' ? 'Linear' : 'Repo',
        color: p.color || '#5e6ad2',
        ref: {
          kind: 'project',
          id: p.id,
          label: p.name,
          subtitle: p.path || (p.source === 'linear' ? 'Linear project' : null),
          url: p.url ?? null
        }
      });
    }
    for (const p of store.projects) {
      const hay = `${p.name} ${p.description || ''} ${p.path || ''}`.toLowerCase();
      if (q && !hay.includes(q)) continue;
      pushUnique({
        key: `project:${p.id}`,
        category: 'project',
        label: p.name,
        subtitle: shortenPath(p.path),
        previewTitle: p.name,
        description: p.description?.trim() || shortenPath(p.path),
        meta: shortenPath(p.path),
        badge: 'Repo',
        color: p.color || '#5e6ad2',
        ref: {
          kind: 'project',
          id: p.id,
          label: p.name,
          subtitle: p.path || null
        }
      });
    }

    // 2. Linear Tickets (from backend 30s TTL cache + direct identifier lookup)
    const remoteTickets = remoteResult?.tickets ?? [];
    for (const t of remoteTickets) {
      const metaParts: string[] = [];
      if (t.state?.name || t.state_name) metaParts.push(t.state?.name || t.state_name || '');
      if (t.priority_label) metaParts.push(t.priority_label);
      if (t.project_name) metaParts.push(t.project_name);
      pushUnique({
        key: `ticket:${t.id}`,
        category: 'ticket',
        label: t.identifier,
        subtitle: t.title,
        previewTitle: `${t.identifier} · ${t.title}`,
        description: t.description?.trim() || '',
        meta: metaParts.filter(Boolean).join(' · '),
        badge: t.project_name || undefined,
        stateType: t.state?.state_type ?? null,
        stateName: t.state?.name ?? t.state_name ?? null,
        stateColor: t.state?.color ?? t.state_color ?? null,
        ref: {
          kind: 'ticket',
          id: t.id,
          label: t.identifier,
          subtitle: t.title,
          url: t.url ?? null
        }
      });
    }

    // 3. Chats (remote + immediate local store.threads fallback)
    const skipId = excludeThreadId || thread?.id || null;
    const remoteChats = remoteResult?.chats ?? [];
    for (const c of remoteChats) {
      if (skipId && c.id === skipId) continue;
      pushUnique({
        key: `chat:${c.id}`,
        category: 'chat',
        label: c.slug,
        subtitle: c.title,
        previewTitle: `#${c.slug} — ${c.title}`,
        description: c.topic?.trim() || '',
        meta: c.linear_issue_identifier ? `Linked ${c.linear_issue_identifier}` : c.status || '',
        badge: c.linear_issue_identifier || undefined,
        ref: {
          kind: 'chat',
          id: c.id,
          label: c.slug,
          subtitle: c.title
        }
      });
    }
    for (const t of store.threads) {
      if (t.parent_thread_id || t.status === 'archived') continue;
      if (skipId && t.id === skipId) continue;
      const hay = `${t.slug} ${t.title} ${t.topic || ''} ${t.linear_issue_identifier || ''}`.toLowerCase();
      if (q && !hay.includes(q)) continue;
      pushUnique({
        key: `chat:${t.id}`,
        category: 'chat',
        label: t.slug,
        subtitle: t.title,
        previewTitle: `#${t.slug} — ${t.title}`,
        description: t.workflow?.goal || t.topic || '',
        meta: t.linear_issue_identifier ? `Linked ${t.linear_issue_identifier}` : t.workflow?.stage || '',
        badge: t.linear_issue_identifier || undefined,
        ref: {
          kind: 'chat',
          id: t.id,
          label: t.slug,
          subtitle: t.title
        }
      });
    }

    // 4. People (remote + cached linearWorkspace.users fallback)
    const remotePeople = remoteResult?.people ?? [];
    for (const u of remotePeople) {
      const display = u.display_name || u.name;
      pushUnique({
        key: `person:${u.id}`,
        category: 'person',
        label: display,
        subtitle: u.email || (u.name !== display ? u.name : undefined),
        previewTitle: u.name && u.name !== display ? `${display} (${u.name})` : display,
        description: u.email || '',
        meta: 'Linear teammate',
        avatarUrl: u.avatar_url ?? null,
        ref: {
          kind: 'person',
          id: u.id,
          label: display,
          subtitle: u.email || null,
          url: u.url ?? null
        }
      });
    }
    for (const u of store.linearWorkspace?.users ?? []) {
      if (u.active === false) continue;
      const display = u.display_name || u.name;
      const hay = `${display} ${u.name} ${u.email}`.toLowerCase();
      if (q && !hay.includes(q)) continue;
      pushUnique({
        key: `person:${u.id}`,
        category: 'person',
        label: display,
        subtitle: u.email || undefined,
        previewTitle: u.name && u.name !== display ? `${display} (${u.name})` : display,
        description: u.email || '',
        meta: 'Linear teammate',
        avatarUrl: u.avatar_url ?? null,
        ref: {
          kind: 'person',
          id: u.id,
          label: display,
          subtitle: u.email || null,
          url: u.url ?? null
        }
      });
    }

    return out;
  });

  const visibleOptions = $derived.by(() => {
    let list = allOptions;
    if (activeTab === 'projects') list = list.filter((o) => o.category === 'project');
    else if (activeTab === 'tickets') list = list.filter((o) => o.category === 'ticket');
    else if (activeTab === 'chats') list = list.filter((o) => o.category === 'chat');
    else if (activeTab === 'people') list = list.filter((o) => o.category === 'person');
    return list.slice(0, 14);
  });

  const highlightedOption = $derived(visibleOptions[selectedIndex] ?? null);

  $effect(() => {
    if (selectedIndex >= visibleOptions.length) {
      selectedIndex = Math.max(0, visibleOptions.length - 1);
    }
  });

  function pickOption(opt: UnifiedOption) {
    if (opt.ref) {
      onSelectRef(opt.ref);
    }
  }

  export function handleKeydown(e: KeyboardEvent): boolean {
    if (!open) return false;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return true;
    }
    if (visibleOptions.length === 0) return false;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      selectedIndex = (selectedIndex + 1) % visibleOptions.length;
      return true;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      selectedIndex = (selectedIndex - 1 + visibleOptions.length) % visibleOptions.length;
      return true;
    }
    if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      const picked = visibleOptions[selectedIndex];
      if (picked) pickOption(picked);
      return true;
    }
    return false;
  }

  const tabs = $derived.by((): Array<[FilterTab, string]> => [
    ['all', 'All'],
    ['projects', 'Projects'],
    ['tickets', 'Tickets'],
    ['chats', 'Chats'],
    ['people', 'People']
  ]);
</script>

{#if open}
  <div class="uni-mention-pop" role="region" aria-label="Universal @ reference picker">
    <div class="ump-tabs" role="tablist" aria-label="Reference category">
      {#each tabs as [val, label] (val)}
        <button
          type="button"
          role="tab"
          class="ump-tab"
          class:selected={activeTab === val}
          aria-selected={activeTab === val}
          onmousedown={(e) => {
            e.preventDefault();
            activeTab = val;
            selectedIndex = 0;
          }}
        >
          {label}
        </button>
      {/each}

      {#if loadingRemote}
        <span class="ump-loading" aria-hidden="true">
          <Loader2 size={11} class="spin" />
        </span>
      {/if}
    </div>

    <div class="ump-list" role="listbox" aria-label="Matching references">
      {#if visibleOptions.length === 0}
        <div class="ump-empty">
          {#if (activeTab === 'tickets' || activeTab === 'people') && !store.linearConnected}
            <span>Connect Linear to mention tickets &amp; teammates.</span>
            <button
              type="button"
              class="ump-connect-btn"
              onmousedown={(e) => {
                e.preventDefault();
                onClose();
                store.linearConnectModalOpen = true;
              }}
            >
              Connect Linear
            </button>
          {:else}
            <span>No matches{query ? ` for "@${query}"` : ''}</span>
          {/if}
        </div>
      {:else}
        {#each visibleOptions as opt, idx (opt.key)}
          <button
            type="button"
            role="option"
            aria-selected={idx === selectedIndex}
            class="ump-row"
            class:active={idx === selectedIndex}
            onmouseenter={() => (selectedIndex = idx)}
            onmousedown={(e) => {
              e.preventDefault();
              pickOption(opt);
            }}
          >
            <span class="ump-ico">
              {#if opt.category === 'project'}
                <Folder size={13} style="color: {opt.color || '#5e6ad2'}" />
              {:else if opt.category === 'ticket'}
                {#if opt.stateType || opt.stateName}
                  <LinearStatusIcon
                    stateType={opt.stateType}
                    stateName={opt.stateName}
                    color={opt.stateColor}
                    size={13}
                  />
                {:else}
                  <Ticket size={13} />
                {/if}
              {:else if opt.category === 'chat'}
                <Hash size={13} />
              {:else}
                {#if opt.avatarUrl}
                  <img class="ump-av" src={opt.avatarUrl} alt="" />
                {:else}
                  <span class="ump-av fallback">{initials(opt.label)}</span>
                {/if}
              {/if}
            </span>

            <span class="ump-main">
              <span class="ump-label" class:is-mono={opt.category === 'ticket'}>
                {opt.category === 'chat' ? `#${opt.label}` : opt.label}
              </span>
              {#if opt.subtitle}
                <span class="ump-sub">{opt.subtitle}</span>
              {/if}
            </span>

            <span class="ump-kind-tag kind-{opt.category}">
              {opt.badge || opt.category}
            </span>
          </button>
        {/each}
      {/if}
    </div>

    {#if highlightedOption && (highlightedOption.previewTitle || highlightedOption.description)}
      <div class="ump-preview" aria-live="polite">
        <div class="ump-preview-top">
          <span class="ump-preview-title">
            {highlightedOption.previewTitle || highlightedOption.label}
          </span>
          {#if highlightedOption.meta}
            <span class="ump-preview-meta">{highlightedOption.meta}</span>
          {/if}
        </div>
        {#if highlightedOption.description}
          <p class="ump-preview-desc">{highlightedOption.description}</p>
        {/if}
      </div>
    {/if}

    <div class="ump-ftr">
      <span>↑↓ navigate · ↵ attach · Esc close</span>
      {#if !store.linearConnected}
        <button
          type="button"
          class="ump-link"
          onmousedown={(e) => {
            e.preventDefault();
            onClose();
            store.linearConnectModalOpen = true;
          }}
        >
          <Sparkles size={10.5} />
          <span>Connect Linear</span>
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .uni-mention-pop {
    position: absolute;
    left: 0;
    bottom: calc(100% + 8px);
    width: min(440px, 100%);
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-medium);
    border-radius: 9px;
    box-shadow: 0 12px 36px rgba(0, 0, 0, 0.52);
    z-index: 80;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .ump-tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 5px 6px;
    border-bottom: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.015);
  }

  .ump-tab {
    height: 22px;
    padding: 0 7px;
    border-radius: 4px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .ump-tab:hover {
    color: var(--text-primary);
    background: var(--sidebar-row-hover);
  }

  .ump-tab.selected {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .ump-loading {
    margin-left: auto;
    color: var(--text-muted);
    display: inline-flex;
    padding-right: 4px;
  }

  .ump-list {
    max-height: 256px;
    overflow-y: auto;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .ump-empty {
    padding: 18px 12px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .ump-connect-btn {
    height: 24px;
    padding: 0 9px;
    border-radius: 5px;
    border: none;
    background: var(--accent-color, #5e6ad2);
    color: #ffffff;
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .ump-row {
    width: 100%;
    min-height: 30px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .ump-row:hover,
  .ump-row.active {
    background: var(--bg-surface-hover);
  }

  .ump-ico {
    width: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-secondary);
  }

  .ump-av {
    width: 17px;
    height: 17px;
    border-radius: 999px;
    object-fit: cover;
  }

  .ump-av.fallback {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(94, 106, 210, 0.25);
    color: #c2c8ff;
    font-size: 8.5px;
    font-weight: 650;
  }

  .ump-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 7px;
    overflow: hidden;
  }

  .ump-label {
    font-weight: 550;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ump-label.is-mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .ump-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ump-kind-tag {
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    flex-shrink: 0;
    text-transform: capitalize;
  }

  .ump-kind-tag.kind-ticket {
    border-color: rgba(94, 106, 210, 0.3);
    color: #9ba5ff;
    background: rgba(94, 106, 210, 0.1);
  }

  .ump-kind-tag.kind-project {
    border-color: rgba(34, 197, 94, 0.25);
    color: #4ade80;
    background: rgba(34, 197, 94, 0.08);
  }

  .ump-preview {
    padding: 8px 10px;
    border-top: 1px solid var(--border-subtle);
    background: rgba(255, 255, 255, 0.02);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .ump-preview-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }

  .ump-preview-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ump-preview-meta {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ump-preview-desc {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.42;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .ump-ftr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 5px 10px;
    border-top: 1px solid var(--border-subtle);
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .ump-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: none;
    background: transparent;
    color: #8b96f8;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
  }

  .ump-link:hover {
    text-decoration: underline;
  }
</style>
