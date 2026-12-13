import type { ProjectGitBranch, ProjectGitBranchesResponse } from './types';

/**
 * Resolves the initial branch to select for a new chat in a repo.
 * Prefers the repo's saved default branch if it still exists in the live branch list,
 * otherwise falls back to the repo's current HEAD branch, then the first available branch.
 */
export function resolveInitialBranch(
  info: ProjectGitBranchesResponse | null | undefined,
  savedDefaultBranch: string | null | undefined
): string | null {
  const saved = savedDefaultBranch?.trim() || null;
  if (!info) {
    return saved;
  }
  if (!info.is_git_repo) {
    return null;
  }
  if (saved && info.branches.some((b) => b.name === saved)) {
    return saved;
  }
  const current = info.current_branch?.trim() || null;
  if (current) {
    return current;
  }
  return info.branches[0]?.name ?? null;
}

/** Case-insensitive substring filter for git branches. */
export function filterBranches(
  branches: ProjectGitBranch[],
  query: string
): ProjectGitBranch[] {
  const q = query.trim().toLowerCase();
  if (!q) return branches;
  return branches.filter((b) => b.name.toLowerCase().includes(q));
}

/** Extracts a concise first-line hint from the initial prompt for naming a worktree branch. */
export function buildWorktreeHint(content: string): string | null {
  const firstLine = content
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find((line) => line.length > 0);
  if (!firstLine) return null;
  return firstLine.slice(0, 80);
}
