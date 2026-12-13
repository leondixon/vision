import { describe, expect, it } from 'bun:test';
import {
  buildWorktreeHint,
  filterBranches,
  resolveInitialBranch
} from '../src/lib/gitBranches';
import type { ProjectGitBranchesResponse } from '../src/lib/types';

describe('gitBranches helpers', () => {
  const sampleInfo: ProjectGitBranchesResponse = {
    is_git_repo: true,
    repo_root: '/tmp/clankers',
    current_branch: 'main',
    branches: [
      { name: 'main', is_current: true, is_worktree: false },
      { name: 'feature/branch-picker', is_current: false, is_worktree: false },
      { name: 'clankers/old-session-123456', is_current: false, is_worktree: true }
    ],
    error: null
  };

  it('prefers saved default branch when it still exists in the repo', () => {
    expect(resolveInitialBranch(sampleInfo, 'feature/branch-picker')).toBe('feature/branch-picker');
  });

  it('falls back to current_branch when saved default branch no longer exists', () => {
    expect(resolveInitialBranch(sampleInfo, 'deleted-branch')).toBe('main');
  });

  it('falls back to first branch when HEAD is detached and no saved branch matches', () => {
    const detached: ProjectGitBranchesResponse = {
      ...sampleInfo,
      current_branch: null
    };
    expect(resolveInitialBranch(detached, null)).toBe('main');
  });

  it('returns saved default before live branches finish loading and null for non-git repos', () => {
    expect(resolveInitialBranch(null, 'main')).toBe('main');
    expect(resolveInitialBranch(undefined, null)).toBeNull();
    expect(
      resolveInitialBranch(
        { is_git_repo: false, repo_root: null, current_branch: null, branches: [], error: 'nope' },
        'main'
      )
    ).toBeNull();
  });

  it('filters branches case-insensitively', () => {
    expect(filterBranches(sampleInfo.branches, '').length).toBe(3);
    expect(filterBranches(sampleInfo.branches, 'PICKER').map((b) => b.name)).toEqual([
      'feature/branch-picker'
    ]);
    expect(filterBranches(sampleInfo.branches, 'missing')).toEqual([]);
  });

  it('builds a concise worktree hint from the first non-empty line', () => {
    expect(buildWorktreeHint('\n  Add branch selector  \nsecond line')).toBe(
      'Add branch selector'
    );
    expect(buildWorktreeHint('   \n   ')).toBeNull();
    expect(buildWorktreeHint('a'.repeat(120))?.length).toBe(80);
  });
});
