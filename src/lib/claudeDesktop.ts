import {
  extractLinearPreviewFromContextItem,
  type LinearIssuePreviewData
} from './linearMentions';
import type { AttachedContextItem, ClaudeDesktopHandoff, Project } from './types';

const MAX_DEEP_LINK_PROMPT_CHARS = 12000;

const ARTIFACT_URL_RE = /https?:\/\/claude\.ai\/artifact[s]?\/[^\s)>\]"']+/i;
const ARTIFACT_LABEL_RE = /(?:^|[\s_-])(artifact|artifacts|claude[-_\s]?design|prototype|ui[-_\s]?design)(?:$|[\s_-])/i;
const DESIGN_TEXT_RE = /\b(claude\s+artifact|claude\s+design|ui\s+prototype|design\s+artifact|interactive\s+prototype|mockup\s+artifact)\b/i;

export interface ArtifactDetectionResult {
  required: boolean;
  reason: string;
  artifactUrl: string | null;
}

export function extractClaudeArtifactUrl(text: string | null | undefined): string | null {
  if (!text) return null;
  const match = text.match(ARTIFACT_URL_RE);
  return match ? match[0] : null;
}

export function detectLinearIssueArtifactRequirement(
  issue: Pick<LinearIssuePreviewData, 'title' | 'description' | 'labels'>,
  opts?: { projectUsesClaudeArtifacts?: boolean }
): ArtifactDetectionResult {
  const combined = `${issue.title || ''}\n${issue.description || ''}`;
  const artifactUrl = extractClaudeArtifactUrl(combined);
  if (artifactUrl) {
    return {
      required: true,
      reason: 'Ticket links to a Claude Artifact',
      artifactUrl
    };
  }

  const matchedLabel = (issue.labels || []).find((l) => ARTIFACT_LABEL_RE.test(l));
  if (matchedLabel) {
    return {
      required: true,
      reason: `Ticket has "${matchedLabel}" label`,
      artifactUrl: null
    };
  }

  if (DESIGN_TEXT_RE.test(combined)) {
    return {
      required: true,
      reason: 'Ticket mentions a Claude Artifact / UI prototype',
      artifactUrl: null
    };
  }

  if (opts?.projectUsesClaudeArtifacts && /\b(design|ui|ux|layout|screen|prototype|mockup|wireframe|component)\b/i.test(combined)) {
    return {
      required: true,
      reason: 'Repo uses Claude Artifacts for designs',
      artifactUrl: null
    };
  }

  return { required: false, reason: '', artifactUrl: null };
}

export function detectContextArtifactRequirement(
  items: AttachedContextItem[],
  opts?: { projectUsesClaudeArtifacts?: boolean }
): {
  item: AttachedContextItem;
  preview: LinearIssuePreviewData;
  detection: ArtifactDetectionResult;
} | null {
  for (const item of items) {
    if (item.kind !== 'linear') continue;
    const preview = extractLinearPreviewFromContextItem(item);
    const detection = detectLinearIssueArtifactRequirement(preview, opts);
    if (detection.required) {
      return { item, preview, detection };
    }
  }
  return null;
}

/**
 * Converts a claude.ai web URL (chat, project, or artifact) into a claude:// desktop deep link,
 * or returns a claude:// URL unchanged.
 */
export function toClaudeDesktopUrl(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!trimmed) return null;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol === 'claude:') return parsed.href;
    if (
      (parsed.protocol === 'https:' || parsed.protocol === 'http:') &&
      (parsed.hostname === 'claude.ai' || parsed.hostname === 'www.claude.ai')
    ) {
      return `claude://claude.ai${parsed.pathname}${parsed.search}${parsed.hash}`;
    }
    return null;
  } catch {
    return null;
  }
}

export function buildClaudeDesktopNewChatUrl(prompt: string): string {
  const capped = prompt.trim().slice(0, MAX_DEEP_LINK_PROMPT_CHARS);
  if (!capped) return 'claude://claude.ai/new';
  return `claude://claude.ai/new?q=${encodeURIComponent(capped)}`;
}

export function resolveClaudeDesktopHandoffUrl(handoff: ClaudeDesktopHandoff): string {
  if (handoff.claude_chat_url) {
    const linked = toClaudeDesktopUrl(handoff.claude_chat_url);
    if (linked) return linked;
  }
  if (handoff.artifact_url) {
    const artifact = toClaudeDesktopUrl(handoff.artifact_url);
    if (artifact) return artifact;
  }
  return buildClaudeDesktopNewChatUrl(handoff.prompt);
}

export function buildTicketClaudeDesktopPrompt(
  issue: Pick<LinearIssuePreviewData, 'code' | 'title' | 'description' | 'url' | 'labels'>,
  opts?: { project?: Project | null; extraInstructions?: string }
): string {
  const lines: string[] = [];
  lines.push(`Work on Linear ticket ${issue.code}: ${issue.title}`);
  if (issue.url) lines.push(`Linear URL: ${issue.url}`);
  if (opts?.project) {
    lines.push(`Repository: ${opts.project.name} (${opts.project.path})`);
  }
  if (issue.labels?.length) {
    lines.push(`Labels: ${issue.labels.join(', ')}`);
  }
  if (issue.description?.trim()) {
    lines.push('', 'Ticket description:', issue.description.trim());
  }
  if (opts?.extraInstructions?.trim()) {
    lines.push('', 'Additional instructions:', opts.extraInstructions.trim());
  }
  return lines.join('\n').trim();
}
