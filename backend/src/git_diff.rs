use crate::models::{GitDiffFile, GitDiffResponse, ProjectGitBranch, ProjectGitBranchesResponse};
use ring::digest::{Context, SHA256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

const MAX_DIFF_BYTES: usize = 200_000;
const MAX_CLASSIFIER_DIFF_BYTES: usize = 4_000_000;
const MAX_UNTRACKED_FILE_BYTES: u64 = 128_000;
const GIT_DIFF_TIMEOUT_SECS: u64 = 20;

async fn run_git_with_timeout(dir: &Path, args: &[&str], timeout_secs: u64) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(timeout_secs), cmd.output())
        .await
        .map_err(|_| "git command timed out".to_string())?
        .map_err(|e| format!("failed to run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("git exited with status {}", out.status)
        } else {
            stderr
        })
    }
}

async fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    run_git_with_timeout(dir, args, 6).await
}

async fn run_git_diff_cmd(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut full_args: Vec<&str> = vec![
        "-c",
        "core.quotePath=false",
        "-c",
        "diff.mnemonicPrefix=false",
        "-c",
        "diff.noprefix=false",
        "-c",
        "color.diff=false",
        "-c",
        "color.ui=false",
    ];
    full_args.extend_from_slice(args);
    run_git_with_timeout(dir, &full_args, GIT_DIFF_TIMEOUT_SECS).await
}

pub fn validate_branch_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Branch name cannot be empty".to_string());
    }
    if trimmed.starts_with('-')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.ends_with(".lock")
        || trimmed.contains("..")
        || trimmed.contains("@{")
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(format!("Invalid git branch name: {trimmed}"));
    }
    Ok(trimmed)
}

pub fn slugify_worktree_segment(raw: &str, fallback: &str, max_len: usize) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

pub async fn current_git_branch(dir: &Path) -> Option<String> {
    if !dir.is_dir() {
        return None;
    }
    run_git(dir, &["branch", "--show-current"])
        .await
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub async fn list_git_branches(dir: &Path) -> ProjectGitBranchesResponse {
    if !dir.is_dir() {
        return ProjectGitBranchesResponse {
            is_git_repo: false,
            repo_root: None,
            current_branch: None,
            branches: vec![],
            error: Some(format!("Directory not found: {}", dir.display())),
        };
    }

    let repo_root = match run_git(dir, &["rev-parse", "--show-toplevel"]).await {
        Ok(s) => s.trim().to_string(),
        Err(e) => {
            return ProjectGitBranchesResponse {
                is_git_repo: false,
                repo_root: None,
                current_branch: None,
                branches: vec![],
                error: Some(e),
            };
        }
    };

    let current_branch = current_git_branch(dir).await;
    let canonical_root = std::fs::canonicalize(&repo_root).ok();

    let raw_refs = run_git(
        dir,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)\t%(HEAD)\t%(worktreepath)",
            "refs/heads",
        ],
    )
    .await
    .unwrap_or_default();

    let mut branches: Vec<ProjectGitBranch> = Vec::new();
    for line in raw_refs.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let name = parts.next().unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let head_marker = parts.next().unwrap_or("").trim();
        let wt_path = parts.next().unwrap_or("").trim();
        let is_current = head_marker == "*"
            || current_branch.as_deref().is_some_and(|cur| cur == name);
        let is_worktree = if wt_path.is_empty() {
            false
        } else {
            let canonical_wt = std::fs::canonicalize(wt_path).ok();
            match (&canonical_root, &canonical_wt) {
                (Some(r), Some(w)) => r != w,
                _ => wt_path != repo_root,
            }
        };
        branches.push(ProjectGitBranch {
            name: name.to_string(),
            is_current,
            is_worktree,
        });
    }

    if branches.is_empty() {
        if let Some(ref cur) = current_branch {
            branches.push(ProjectGitBranch {
                name: cur.clone(),
                is_current: true,
                is_worktree: false,
            });
        }
    } else {
        // Keep current branch first, preserving -committerdate order for the rest.
        branches.sort_by_key(|b| !b.is_current);
    }

    ProjectGitBranchesResponse {
        is_git_repo: true,
        repo_root: Some(repo_root),
        current_branch,
        branches,
        error: None,
    }
}

pub async fn checkout_git_branch(dir: &Path, branch: &str) -> Result<String, String> {
    let valid = validate_branch_name(branch)?;
    if !dir.is_dir() {
        return Err(format!("Directory not found: {}", dir.display()));
    }
    let _ = run_git(dir, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|_| "Selected folder is not a git repository".to_string())?;

    if current_git_branch(dir).await.as_deref() == Some(valid) {
        return Ok(valid.to_string());
    }

    let ref_name = format!("refs/heads/{valid}");
    run_git(dir, &["show-ref", "--verify", "--quiet", &ref_name])
        .await
        .map_err(|_| format!("Local branch '{valid}' does not exist"))?;

    run_git_with_timeout(dir, &["checkout", valid], 15).await?;
    Ok(valid.to_string())
}

#[derive(Debug, Clone)]
pub struct CreatedWorktree {
    pub branch: String,
    pub path: PathBuf,
}

pub async fn create_git_worktree(
    repo_dir: &Path,
    worktrees_root: &Path,
    repo_name: &str,
    base_branch: Option<&str>,
    hint: Option<&str>,
) -> Result<CreatedWorktree, String> {
    if !repo_dir.is_dir() {
        return Err(format!("Directory not found: {}", repo_dir.display()));
    }
    let _ = run_git(repo_dir, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|_| "Cannot create a worktree: selected folder is not a git repository".to_string())?;

    let base_ref = match base_branch.map(str::trim).filter(|s| !s.is_empty()) {
        Some(b) => {
            let valid = validate_branch_name(b)?;
            let commit_spec = format!("{valid}^{{commit}}");
            run_git(repo_dir, &["rev-parse", "--verify", "--quiet", &commit_spec])
                .await
                .map_err(|_| format!("Base branch '{valid}' has no commits or does not exist"))?;
            valid.to_string()
        }
        None => {
            run_git(repo_dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
                .await
                .map_err(|_| "Cannot create a worktree: repository has no commits yet".to_string())?;
            "HEAD".to_string()
        }
    };

    let repo_slug = slugify_worktree_segment(repo_name, "repo", 32);
    let hint_slug = slugify_worktree_segment(hint.unwrap_or(""), "chat", 36);
    let short_id: String = Uuid::new_v4().simple().to_string().chars().take(6).collect();
    let new_branch = format!("clankers/{hint_slug}-{short_id}");

    let parent_dir = worktrees_root.join(&repo_slug);
    tokio::fs::create_dir_all(&parent_dir)
        .await
        .map_err(|e| format!("Failed to create worktrees directory: {e}"))?;
    let wt_path = parent_dir.join(format!("{hint_slug}-{short_id}"));
    let wt_path_str = wt_path.to_string_lossy().to_string();

    run_git_with_timeout(
        repo_dir,
        &["worktree", "add", "-b", &new_branch, &wt_path_str, &base_ref],
        20,
    )
    .await?;

    Ok(CreatedWorktree {
        branch: new_branch,
        path: wt_path,
    })
}

pub async fn capture_git_diff(workspace_dir: &Path) -> GitDiffResponse {
    if !workspace_dir.is_dir() {
        return GitDiffResponse {
            available: false,
            repo_root: None,
            branch: None,
            files: vec![],
            raw_diff: String::new(),
            truncated: false,
            summary: "Workspace directory does not exist".to_string(),
            error: Some(format!("Directory not found: {}", workspace_dir.display())),
        };
    }

    let repo_root = match run_git(workspace_dir, &["rev-parse", "--show-toplevel"]).await {
        Ok(s) => s.trim().to_string(),
        Err(e) => {
            return GitDiffResponse {
                available: false,
                repo_root: None,
                branch: None,
                files: vec![],
                raw_diff: String::new(),
                truncated: false,
                summary: "Not a git repository".to_string(),
                error: Some(e),
            };
        }
    };

    let branch = run_git(workspace_dir, &["branch", "--show-current"])
        .await
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let status_out = run_git(workspace_dir, &["-c", "core.quotePath=false", "status", "--porcelain"])
        .await
        .unwrap_or_default();

    // Try `git diff HEAD` first; fall back to `git diff` if repo has no commits yet.
    // Force canonical a/b prefixes, no external diff, no ANSI color, and unquoted UTF-8 paths.
    let raw_diff_full = match run_git_diff_cmd(
        workspace_dir,
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "HEAD",
        ],
    )
    .await
    {
        Ok(d) => d,
        Err(_) => run_git_diff_cmd(
            workspace_dir,
            &[
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--src-prefix=a/",
                "--dst-prefix=b/",
            ],
        )
        .await
        .unwrap_or_default(),
    };
    let numstat_out = match run_git(
        workspace_dir,
        &["-c", "core.quotePath=false", "diff", "HEAD", "--numstat"],
    )
    .await
    {
        Ok(d) => d,
        Err(_) => run_git(
            workspace_dir,
            &["-c", "core.quotePath=false", "diff", "--numstat"],
        )
        .await
        .unwrap_or_default(),
    };

    let mut stats: HashMap<String, (usize, usize)> = HashMap::new();
    for line in numstat_out.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 {
            let add = parts[0].parse::<usize>().unwrap_or(0);
            let del = parts[1].parse::<usize>().unwrap_or(0);
            stats.insert(parts[2].to_string(), (add, del));
        }
    }

    let mut files: Vec<GitDiffFile> = Vec::new();
    for line in status_out.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = line[..2].trim().to_string();
        let file_path = line[3..].trim().trim_matches('"').to_string();
        let (additions, deletions) = stats.get(&file_path).copied().unwrap_or((0, 0));
        files.push(GitDiffFile {
            path: file_path,
            status: if code.is_empty() { "M".to_string() } else { code },
            additions,
            deletions,
            truncated: false,
        });
    }

    let (raw_diff, truncated) =
        truncate_git_diff_with_files(raw_diff_full, &mut files, MAX_DIFF_BYTES);

    let total_add: usize = files.iter().map(|f| f.additions).sum();
    let total_del: usize = files.iter().map(|f| f.deletions).sum();
    let summary = if files.is_empty() {
        "Working tree clean".to_string()
    } else {
        format!(
            "{} file{} changed (+{} / -{})",
            files.len(),
            if files.len() == 1 { "" } else { "s" },
            total_add,
            total_del
        )
    };

    GitDiffResponse {
        available: true,
        repo_root: Some(repo_root),
        branch,
        files,
        raw_diff,
        truncated,
        summary,
        error: None,
    }
}

fn parse_diff_section_path(section: &str) -> Option<String> {
    let mut first_line: Option<&str> = None;
    let mut from_minus: Option<&str> = None;

    for line in section.lines() {
        if first_line.is_none() {
            first_line = Some(line);
            continue;
        }
        if line.starts_with("@@ ") {
            break;
        }
        if let Some(p) = line.strip_prefix("+++ b/") {
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
        if let Some(p) = line.strip_prefix("rename to ") {
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
        if let Some(p) = line.strip_prefix("--- a/") {
            if !p.is_empty() {
                from_minus = Some(p);
            }
        }
    }

    if let Some(p) = from_minus {
        return Some(p.to_string());
    }

    let header = first_line?;
    let rest = header.strip_prefix("diff --git a/")?;
    let mut search_from = 0;
    let mut last_rhs: Option<&str> = None;
    while let Some(rel_idx) = rest[search_from..].find(" b/") {
        let idx = search_from + rel_idx;
        let lhs = &rest[..idx];
        let rhs = &rest[idx + 3..];
        if lhs == rhs && !rhs.is_empty() {
            return Some(rhs.to_string());
        }
        last_rhs = Some(rhs);
        search_from = idx + 3;
    }
    last_rhs.filter(|s| !s.is_empty()).map(str::to_string)
}

fn find_truncated_diff_paths(raw_diff_full: &str, kept_end: usize) -> HashSet<String> {
    let mut starts: Vec<usize> = Vec::new();
    let mut offset = 0;
    for line in raw_diff_full.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            starts.push(offset);
        }
        offset += line.len();
    }

    let mut truncated_paths = HashSet::new();
    for (i, &start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(raw_diff_full.len());
        if end > kept_end {
            if let Some(path) = parse_diff_section_path(&raw_diff_full[start..end]) {
                truncated_paths.insert(path);
            }
        }
    }
    truncated_paths
}

fn normalize_status_path_for_diff(status_path: &str) -> &str {
    status_path
        .rsplit_once(" -> ")
        .map(|(_, new_p)| new_p.trim_matches('"'))
        .unwrap_or(status_path)
}

fn truncate_git_diff_with_files(
    raw_diff_full: String,
    files: &mut [GitDiffFile],
    max_bytes: usize,
) -> (String, bool) {
    if raw_diff_full.len() <= max_bytes {
        return (raw_diff_full, false);
    }
    let mut end = max_bytes;
    while end > 0 && !raw_diff_full.is_char_boundary(end) {
        end -= 1;
    }
    let truncated_paths = find_truncated_diff_paths(&raw_diff_full, end);
    for f in files.iter_mut() {
        let lookup = normalize_status_path_for_diff(&f.path);
        if truncated_paths.contains(lookup) || truncated_paths.contains(&f.path) {
            f.truncated = true;
        }
    }
    (
        format!(
            "{}\n\n... [diff truncated at {} bytes] ...",
            &raw_diff_full[..end],
            max_bytes
        ),
        true,
    )
}

// ============================================================================
// Scoped Git Diff (for Change Guide: auto | branch | uncommitted)
// ============================================================================

#[derive(Debug, Clone)]
pub struct ScopedDiffFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub is_rename_only: bool,
    pub is_whitespace_only: bool,
    pub is_binary: bool,
}

#[derive(Debug, Clone)]
pub struct ScopedGitDiff {
    pub available: bool,
    pub error: Option<String>,
    pub scope: String,           // "branch" | "uncommitted"
    pub requested_scope: String, // "auto" | "branch" | "uncommitted"
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub commit_subjects: Vec<String>,
    pub files: Vec<ScopedDiffFile>,
    /// Truncated diff for UI / HTTP payload (capped at `MAX_DIFF_BYTES`).
    pub raw_diff: String,
    /// Full diff retained for hunk-level Stage 1 classification before truncation.
    pub full_diff: String,
    pub truncated: bool,
    pub diff_fingerprint: String,
}

fn is_indentation_sensitive_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    if matches!(base, "makefile" | "gnumakefile" | "justfile") {
        return true;
    }
    [
        ".py", ".pyi", ".yaml", ".yml", ".pug", ".jade", ".haml", ".coffee", ".sass", ".nim",
        ".hs", ".lhs", ".mk",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

pub fn normalize_guide_scope(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim).unwrap_or("auto").to_ascii_lowercase().as_str() {
        "branch" => "branch",
        "uncommitted" => "uncommitted",
        _ => "auto",
    }
}

#[derive(Debug, Clone, Default)]
struct NumstatEntry {
    additions: usize,
    deletions: usize,
    is_binary: bool,
}

/// Parses `git diff -M --numstat -z` output into a map keyed by destination path.
fn parse_numstat_z(raw: &str) -> HashMap<String, NumstatEntry> {
    let mut map = HashMap::new();
    let tokens: Vec<&str> = raw.split('\0').collect();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.is_empty() {
            i += 1;
            continue;
        }
        let mut parts = tok.splitn(3, '\t');
        let add_s = parts.next().unwrap_or("");
        let del_s = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");

        let is_binary = add_s == "-" && del_s == "-";
        let additions = add_s.parse::<usize>().unwrap_or(0);
        let deletions = del_s.parse::<usize>().unwrap_or(0);

        if rest.is_empty() {
            // Rename format under `-z`: "<add>\t<del>\t\0<old_path>\0<new_path>\0"
            if i + 2 < tokens.len() {
                let new_path = tokens[i + 2].to_string();
                if !new_path.is_empty() {
                    map.insert(
                        new_path,
                        NumstatEntry {
                            additions,
                            deletions,
                            is_binary,
                        },
                    );
                }
                i += 3;
                continue;
            }
        } else {
            map.insert(
                rest.to_string(),
                NumstatEntry {
                    additions,
                    deletions,
                    is_binary,
                },
            );
        }
        i += 1;
    }
    map
}

#[derive(Debug, Clone)]
struct NameStatusEntry {
    path: String,
    old_path: Option<String>,
    status: String,
    is_rename_only: bool,
}

/// Parses `git diff -M --name-status -z` output.
fn parse_name_status_z(raw: &str) -> Vec<NameStatusEntry> {
    let mut out = Vec::new();
    let tokens: Vec<&str> = raw.split('\0').collect();
    let mut i = 0;
    while i < tokens.len() {
        let status_tok = tokens[i].trim();
        if status_tok.is_empty() {
            i += 1;
            continue;
        }
        let first = status_tok.chars().next().unwrap_or('M');
        if first == 'R' || first == 'C' {
            if i + 2 < tokens.len() {
                let old_path = tokens[i + 1].to_string();
                let new_path = tokens[i + 2].to_string();
                let is_rename_only = status_tok == "R100";
                out.push(NameStatusEntry {
                    path: new_path,
                    old_path: Some(old_path),
                    status: first.to_string(),
                    is_rename_only,
                });
                i += 3;
                continue;
            }
            break;
        } else if i + 1 < tokens.len() {
            let path = tokens[i + 1].to_string();
            if !path.is_empty() {
                out.push(NameStatusEntry {
                    path,
                    old_path: None,
                    status: first.to_string(),
                    is_rename_only: false,
                });
            }
            i += 2;
        } else {
            break;
        }
    }
    out
}

fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut ctx = Context::new(&SHA256);
    for p in parts {
        ctx.update(p);
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for b in digest.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn compute_diff_fingerprint(
    scope: &str,
    branch: Option<&str>,
    base_ref: Option<&str>,
    files: &[ScopedDiffFile],
    raw_diff: &str,
) -> String {
    let mut sorted: Vec<&ScopedDiffFile> = files.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut meta = String::new();
    meta.push_str("scope=");
    meta.push_str(scope);
    meta.push('\n');
    meta.push_str("branch=");
    meta.push_str(branch.unwrap_or(""));
    meta.push('\n');
    meta.push_str("base_ref=");
    meta.push_str(base_ref.unwrap_or(""));
    meta.push('\n');
    for f in sorted {
        meta.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            f.path, f.status, f.additions, f.deletions, f.is_rename_only, f.is_whitespace_only
        ));
    }
    sha256_hex(&[meta.as_bytes(), b"\n---\n", raw_diff.as_bytes()])
}

fn truncate_diff_utf8(raw_diff_full: String) -> (String, bool) {
    if raw_diff_full.len() <= MAX_DIFF_BYTES {
        return (raw_diff_full, false);
    }
    let mut end = MAX_DIFF_BYTES;
    while end > 0 && !raw_diff_full.is_char_boundary(end) {
        end -= 1;
    }
    (
        format!(
            "{}\n\n... [diff truncated at {} bytes] ...",
            &raw_diff_full[..end],
            MAX_DIFF_BYTES
        ),
        true,
    )
}

async fn detect_base_ref_and_merge_base(
    repo_dir: &Path,
) -> Option<(String, String, usize)> {
    const CANDIDATES: [&str; 4] = ["origin/main", "main", "origin/master", "master"];
    for cand in CANDIDATES {
        let verify_spec = format!("{cand}^{{commit}}");
        if run_git(repo_dir, &["rev-parse", "--verify", "--quiet", &verify_spec])
            .await
            .is_err()
        {
            continue;
        }
        let Ok(mb) = run_git(repo_dir, &["merge-base", cand, "HEAD"]).await else {
            continue;
        };
        let mb = mb.trim().to_string();
        if mb.is_empty() {
            continue;
        }
        let range = format!("{mb}..HEAD");
        let commits_ahead = run_git(repo_dir, &["rev-list", "--count", &range])
            .await
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        return Some((cand.to_string(), mb, commits_ahead));
    }
    None
}

async fn synthesize_untracked_file(
    repo_dir: &Path,
    rel_path: &str,
    remaining_budget: usize,
) -> Option<(ScopedDiffFile, String, bool)> {
    let full_path = repo_dir.join(rel_path);
    // Use symlink_metadata so untracked symlinks (e.g. pointing to ~/.ssh/id_rsa) are NEVER followed or read.
    let meta = tokio::fs::symlink_metadata(&full_path).await.ok()?;
    if meta.file_type().is_symlink() {
        let target = tokio::fs::read_link(&full_path)
            .await
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "<unreadable symlink target>".to_string());
        let hunk = format!(
            "diff --git a/{rel_path} b/{rel_path}\nnew file mode 120000\n--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,1 @@\n+{target}\n"
        );
        let file = ScopedDiffFile {
            path: rel_path.to_string(),
            old_path: None,
            status: "??".to_string(),
            additions: 1,
            deletions: 0,
            is_rename_only: false,
            is_whitespace_only: false,
            is_binary: false,
        };
        return Some((file, hunk, false));
    }
    if !meta.is_file() {
        return None;
    }

    if meta.len() > MAX_UNTRACKED_FILE_BYTES {
        let header = format!(
            "diff --git a/{rel_path} b/{rel_path}\nnew file mode 100644\n--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,0 @@\n+... [untracked file exceeds {} bytes; omitted] ...\n",
            MAX_UNTRACKED_FILE_BYTES
        );
        let file = ScopedDiffFile {
            path: rel_path.to_string(),
            old_path: None,
            status: "??".to_string(),
            additions: 0,
            deletions: 0,
            is_rename_only: false,
            is_whitespace_only: false,
            is_binary: false,
        };
        return Some((file, header, true));
    }

    let bytes = tokio::fs::read(&full_path).await.ok()?;
    let check_len = bytes.len().min(8192);
    let is_binary = bytes[..check_len].contains(&0u8);
    if is_binary {
        let hunk = format!(
            "diff --git a/{rel_path} b/{rel_path}\nnew file mode 100644\nBinary files /dev/null and b/{rel_path} differ\n"
        );
        let file = ScopedDiffFile {
            path: rel_path.to_string(),
            old_path: None,
            status: "??".to_string(),
            additions: 0,
            deletions: 0,
            is_rename_only: false,
            is_whitespace_only: false,
            is_binary: true,
        };
        return Some((file, hunk, false));
    }

    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let additions = lines.len();

    let file = ScopedDiffFile {
        path: rel_path.to_string(),
        old_path: None,
        status: "??".to_string(),
        additions,
        deletions: 0,
        is_rename_only: false,
        is_whitespace_only: false,
        is_binary: false,
    };

    if remaining_budget == 0 {
        return Some((file, String::new(), true));
    }

    let mut hunk = String::new();
    hunk.push_str(&format!("diff --git a/{rel_path} b/{rel_path}\n"));
    hunk.push_str("new file mode 100644\n");
    hunk.push_str("--- /dev/null\n");
    hunk.push_str(&format!("+++ b/{rel_path}\n"));
    if additions == 0 {
        hunk.push_str("@@ -0,0 +0,0 @@\n");
        return Some((file, hunk, false));
    }
    hunk.push_str(&format!("@@ -0,0 +1,{additions} @@\n"));

    let mut hit_budget = false;
    for line in lines {
        if hunk.len() + line.len() + 2 > remaining_budget {
            hit_budget = true;
            break;
        }
        hunk.push('+');
        hunk.push_str(line);
        hunk.push('\n');
    }

    Some((file, hunk, hit_budget))
}

pub async fn capture_scoped_git_diff(workspace_dir: &Path, requested_scope_raw: &str) -> ScopedGitDiff {
    let requested_scope = normalize_guide_scope(Some(requested_scope_raw)).to_string();

    if !workspace_dir.is_dir() {
        return ScopedGitDiff {
            available: false,
            error: Some(format!("Directory not found: {}", workspace_dir.display())),
            scope: "uncommitted".to_string(),
            requested_scope,
            branch: None,
            base_ref: None,
            commit_subjects: vec![],
            files: vec![],
            raw_diff: String::new(),
            full_diff: String::new(),
            truncated: false,
            diff_fingerprint: String::new(),
        };
    }

    let repo_root = match run_git(workspace_dir, &["rev-parse", "--show-toplevel"]).await {
        Ok(s) => s.trim().to_string(),
        Err(e) => {
            return ScopedGitDiff {
                available: false,
                error: Some(e),
                scope: "uncommitted".to_string(),
                requested_scope,
                branch: None,
                base_ref: None,
                commit_subjects: vec![],
                files: vec![],
                raw_diff: String::new(),
                full_diff: String::new(),
                truncated: false,
                diff_fingerprint: String::new(),
            };
        }
    };

    let repo_dir = PathBuf::from(&repo_root);
    let branch = current_git_branch(&repo_dir).await;
    let has_head = run_git(&repo_dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
        .await
        .is_ok();

    let is_base_branch = matches!(branch.as_deref(), Some("main" | "master"));
    let detected_base = if has_head {
        detect_base_ref_and_merge_base(&repo_dir).await
    } else {
        None
    };

    let (resolved_scope, base_ref, diff_base_commit, commit_subjects) = match requested_scope.as_str() {
        "branch" => {
            if let Some((cand, mb, commits_ahead)) = detected_base {
                let subjects = if commits_ahead > 0 {
                    let range = format!("{mb}..HEAD");
                    run_git(&repo_dir, &["log", "--format=%s", &range])
                        .await
                        .unwrap_or_default()
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                } else {
                    vec![]
                };
                ("branch".to_string(), Some(cand), Some(mb), subjects)
            } else {
                (
                    "branch".to_string(),
                    None,
                    if has_head { Some("HEAD".to_string()) } else { None },
                    vec![],
                )
            }
        }
        "uncommitted" => (
            "uncommitted".to_string(),
            None,
            if has_head { Some("HEAD".to_string()) } else { None },
            vec![],
        ),
        _ => {
            // "auto": if on a non-base branch with commits ahead of base, use branch; else uncommitted.
            if !is_base_branch && branch.is_some() {
                if let Some((cand, mb, commits_ahead)) = detected_base {
                    if commits_ahead > 0 {
                        let range = format!("{mb}..HEAD");
                        let subjects = run_git(&repo_dir, &["log", "--format=%s", &range])
                            .await
                            .unwrap_or_default()
                            .lines()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect();
                        ("branch".to_string(), Some(cand), Some(mb), subjects)
                    } else {
                        (
                            "uncommitted".to_string(),
                            None,
                            if has_head { Some("HEAD".to_string()) } else { None },
                            vec![],
                        )
                    }
                } else {
                    (
                        "uncommitted".to_string(),
                        None,
                        if has_head { Some("HEAD".to_string()) } else { None },
                        vec![],
                    )
                }
            } else {
                (
                    "uncommitted".to_string(),
                    None,
                    if has_head { Some("HEAD".to_string()) } else { None },
                    vec![],
                )
            }
        }
    };

    let make_err_diff = |msg: String| ScopedGitDiff {
        available: false,
        error: Some(msg),
        scope: resolved_scope.clone(),
        requested_scope: requested_scope.clone(),
        branch: branch.clone(),
        base_ref: base_ref.clone(),
        commit_subjects: commit_subjects.clone(),
        files: vec![],
        raw_diff: String::new(),
        full_diff: String::new(),
        truncated: false,
        diff_fingerprint: String::new(),
    };

    let (mut raw_diff_full, name_status_entries, normal_numstat, ws_numstat) =
        if let Some(ref base_commit) = diff_base_commit {
            let raw_diff_full = match run_git_diff_cmd(
                &repo_dir,
                &[
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "-M",
                    base_commit,
                ],
            )
            .await
            {
                Ok(d) => d,
                Err(e) => return make_err_diff(format!("git diff failed: {e}")),
            };

            let ns_out = match run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--name-status", "-z", base_commit],
            )
            .await
            {
                Ok(d) => d,
                Err(e) => return make_err_diff(format!("git diff --name-status failed: {e}")),
            };
            let name_status_entries = parse_name_status_z(&ns_out);

            let numstat_out = match run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--numstat", "-z", base_commit],
            )
            .await
            {
                Ok(d) => d,
                Err(e) => return make_err_diff(format!("git diff --numstat failed: {e}")),
            };
            let normal_numstat = parse_numstat_z(&numstat_out);

            let ws_out = run_git_diff_cmd(
                &repo_dir,
                &[
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "-w",
                    "-M",
                    "--numstat",
                    "-z",
                    base_commit,
                ],
            )
            .await
            .unwrap_or_default();
            let ws_numstat = parse_numstat_z(&ws_out);
            (raw_diff_full, name_status_entries, normal_numstat, ws_numstat)
        } else {
            // Fresh repository with no commits yet: inspect staged + unstaged diffs.
            let cached_diff = match run_git_diff_cmd(
                &repo_dir,
                &[
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "-M",
                    "--cached",
                ],
            )
            .await
            {
                Ok(d) => d,
                Err(e) => return make_err_diff(format!("git diff --cached failed: {e}")),
            };
            let wt_diff = match run_git_diff_cmd(
                &repo_dir,
                &[
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "--src-prefix=a/",
                    "--dst-prefix=b/",
                    "-M",
                ],
            )
            .await
            {
                Ok(d) => d,
                Err(e) => return make_err_diff(format!("git diff failed: {e}")),
            };
            let mut raw_diff_full = String::new();
            raw_diff_full.push_str(&cached_diff);
            if !raw_diff_full.is_empty() && !raw_diff_full.ends_with('\n') && !wt_diff.is_empty() {
                raw_diff_full.push('\n');
            }
            raw_diff_full.push_str(&wt_diff);

            let ns_cached = run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--cached", "--name-status", "-z"],
            )
            .await
            .unwrap_or_default();
            let ns_wt = run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--name-status", "-z"],
            )
            .await
            .unwrap_or_default();
            let mut seen = HashSet::new();
            let mut name_status_entries = Vec::new();
            for e in parse_name_status_z(&ns_cached)
                .into_iter()
                .chain(parse_name_status_z(&ns_wt))
            {
                if seen.insert(e.path.clone()) {
                    name_status_entries.push(e);
                }
            }

            let num_cached = run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--cached", "--numstat", "-z"],
            )
            .await
            .unwrap_or_default();
            let num_wt = run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-M", "--numstat", "-z"],
            )
            .await
            .unwrap_or_default();
            let mut normal_numstat = parse_numstat_z(&num_cached);
            for (k, v) in parse_numstat_z(&num_wt) {
                let entry = normal_numstat.entry(k).or_default();
                entry.additions += v.additions;
                entry.deletions += v.deletions;
                entry.is_binary |= v.is_binary;
            }

            let ws_cached = run_git_diff_cmd(
                &repo_dir,
                &[
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "-w",
                    "-M",
                    "--cached",
                    "--numstat",
                    "-z",
                ],
            )
            .await
            .unwrap_or_default();
            let ws_wt = run_git_diff_cmd(
                &repo_dir,
                &["diff", "--no-color", "--no-ext-diff", "-w", "-M", "--numstat", "-z"],
            )
            .await
            .unwrap_or_default();
            let mut ws_numstat = parse_numstat_z(&ws_cached);
            for (k, v) in parse_numstat_z(&ws_wt) {
                let entry = ws_numstat.entry(k).or_default();
                entry.additions += v.additions;
                entry.deletions += v.deletions;
                entry.is_binary |= v.is_binary;
            }
            (raw_diff_full, name_status_entries, normal_numstat, ws_numstat)
        };

    let mut files: Vec<ScopedDiffFile> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    for entry in name_status_entries {
        if !seen_paths.insert(entry.path.clone()) {
            continue;
        }
        let normal = normal_numstat.get(&entry.path).cloned().unwrap_or_default();
        let ws = ws_numstat.get(&entry.path).cloned().unwrap_or_default();
        // Never mark indentation-sensitive languages (.py, .yaml, Makefile, etc.) as whitespace-only
        // via `-w`, because indentation changes alter control flow / semantics.
        let is_whitespace_only = !normal.is_binary
            && !entry.is_rename_only
            && !is_indentation_sensitive_path(&entry.path)
            && (normal.additions > 0 || normal.deletions > 0)
            && ws.additions == 0
            && ws.deletions == 0;
        let is_rename_only = entry.is_rename_only && normal.additions == 0 && normal.deletions == 0;

        files.push(ScopedDiffFile {
            path: entry.path,
            old_path: entry.old_path,
            status: entry.status,
            additions: normal.additions,
            deletions: normal.deletions,
            is_rename_only,
            is_whitespace_only,
            is_binary: normal.is_binary,
        });
    }

    // Synthesize untracked files as unified diff hunks (using full classifier budget so lockfiles
    // don't starve untracked files from Stage 1 hunk inspection; wire `raw_diff` is still capped at MAX_DIFF_BYTES).
    let untracked_out = match run_git_diff_cmd(
        &repo_dir,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )
    .await
    {
        Ok(out) => out,
        Err(e) => return make_err_diff(format!("git ls-files failed: {e}")),
    };
    let mut extra_truncated = false;
    for rel_path in untracked_out.split('\0').filter(|s| !s.is_empty()) {
        if !seen_paths.insert(rel_path.to_string()) {
            continue;
        }
        let remaining = MAX_CLASSIFIER_DIFF_BYTES.saturating_sub(raw_diff_full.len());
        if let Some((file, hunk, hit_cap)) =
            synthesize_untracked_file(&repo_dir, rel_path, remaining).await
        {
            if hit_cap {
                extra_truncated = true;
            }
            if !hunk.is_empty() {
                if !raw_diff_full.is_empty() && !raw_diff_full.ends_with('\n') {
                    raw_diff_full.push('\n');
                }
                raw_diff_full.push_str(&hunk);
            }
            files.push(file);
        }
    }

    let diff_fingerprint = compute_diff_fingerprint(
        &resolved_scope,
        branch.as_deref(),
        base_ref.as_deref(),
        &files,
        &raw_diff_full,
    );
    let (raw_diff, size_truncated) = truncate_diff_utf8(raw_diff_full.clone());
    let truncated = size_truncated || extra_truncated;

    ScopedGitDiff {
        available: true,
        error: None,
        scope: resolved_scope,
        requested_scope,
        branch,
        base_ref,
        commit_subjects,
        files,
        raw_diff,
        full_diff: raw_diff_full,
        truncated,
        diff_fingerprint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[tokio::test]
    async fn test_capture_git_diff_on_temp_repo() {
        let dir = std::env::temp_dir().join(format!("clankers-git-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let _ = run_git(&dir, &["init"]).await.unwrap();
        let _ = run_git(&dir, &["config", "user.email", "test@clankers.local"]).await;
        let _ = run_git(&dir, &["config", "user.name", "Clankers Test"]).await;

        fs::write(dir.join("hello.txt"), "line 1\nline 2\n").unwrap();
        let _ = run_git(&dir, &["add", "."]).await.unwrap();
        let _ = run_git(&dir, &["commit", "-m", "init"]).await.unwrap();

        fs::write(dir.join("hello.txt"), "line 1\nline 2 updated\nline 3\n").unwrap();
        fs::write(dir.join("new.txt"), "untracked\n").unwrap();

        let diff = capture_git_diff(&dir).await;
        assert!(diff.available);
        assert_eq!(diff.files.len(), 2);
        assert!(diff.raw_diff.contains("+line 2 updated"));
        assert!(diff.raw_diff.contains("+line 3"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_validate_branch_name_and_slugify() {
        assert_eq!(validate_branch_name("main").unwrap(), "main");
        assert_eq!(
            validate_branch_name("clankers/fix-thing-123").unwrap(),
            "clankers/fix-thing-123"
        );
        assert!(validate_branch_name("").is_err());
        assert!(validate_branch_name("-flag").is_err());
        assert!(validate_branch_name("a..b").is_err());
        assert!(validate_branch_name("bad name").is_err());
        assert!(validate_branch_name("foo.lock").is_err());

        assert_eq!(
            slugify_worktree_segment("Add Branch Selector!", "chat", 36),
            "add-branch-selector"
        );
        assert_eq!(slugify_worktree_segment("!!!", "chat", 36), "chat");
    }

    #[tokio::test]
    async fn test_list_branches_checkout_and_create_worktree() {
        let base = std::env::temp_dir().join(format!("clankers-wt-test-{}", Uuid::new_v4()));
        let repo_dir = base.join("repo");
        let wt_root = base.join("worktrees");
        fs::create_dir_all(&repo_dir).unwrap();
        fs::create_dir_all(&wt_root).unwrap();

        run_git(&repo_dir, &["init", "-b", "main"]).await.unwrap();
        run_git(&repo_dir, &["config", "user.email", "test@clankers.local"])
            .await
            .unwrap();
        run_git(&repo_dir, &["config", "user.name", "Clankers Test"])
            .await
            .unwrap();

        fs::write(repo_dir.join("file.txt"), "main content\n").unwrap();
        run_git(&repo_dir, &["add", "."]).await.unwrap();
        run_git(&repo_dir, &["commit", "-m", "initial on main"])
            .await
            .unwrap();

        run_git(&repo_dir, &["checkout", "-b", "feature/demo"])
            .await
            .unwrap();
        fs::write(repo_dir.join("feature.txt"), "feature content\n").unwrap();
        run_git(&repo_dir, &["add", "."]).await.unwrap();
        run_git(&repo_dir, &["commit", "-m", "feature commit"])
            .await
            .unwrap();

        run_git(&repo_dir, &["checkout", "main"]).await.unwrap();

        let listed = list_git_branches(&repo_dir).await;
        assert!(listed.is_git_repo);
        assert_eq!(listed.current_branch.as_deref(), Some("main"));
        assert_eq!(listed.branches[0].name, "main");
        assert!(listed.branches[0].is_current);
        assert!(listed.branches.iter().any(|b| b.name == "feature/demo"));

        // Creating a worktree from feature/demo keeps main checkout untouched on main
        let wt = create_git_worktree(
            &repo_dir,
            &wt_root,
            "Clankers",
            Some("feature/demo"),
            Some("Add branch picker"),
        )
        .await
        .unwrap();
        assert!(wt.path.is_dir());
        assert!(wt.branch.starts_with("clankers/add-branch-picker-"));
        assert!(wt.path.join("feature.txt").is_file());
        assert_eq!(current_git_branch(&repo_dir).await.as_deref(), Some("main"));
        assert!(!repo_dir.join("feature.txt").exists());

        // Checkout switches branch in main repo
        let checked = checkout_git_branch(&repo_dir, "feature/demo").await.unwrap();
        assert_eq!(checked, "feature/demo");
        assert_eq!(
            current_git_branch(&repo_dir).await.as_deref(),
            Some("feature/demo")
        );

        // Non-git directory returns is_git_repo = false
        let non_git = base.join("plain");
        fs::create_dir_all(&non_git).unwrap();
        let non_git_res = list_git_branches(&non_git).await;
        assert!(!non_git_res.is_git_repo);

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn test_capture_scoped_git_diff_branch_uncommitted_rename_whitespace_untracked() {
        let dir = std::env::temp_dir().join(format!("clankers-scoped-diff-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        run_git(&dir, &["init", "-b", "main"]).await.unwrap();
        run_git(&dir, &["config", "user.email", "test@clankers.local"])
            .await
            .unwrap();
        run_git(&dir, &["config", "user.name", "Clankers Test"])
            .await
            .unwrap();

        fs::write(dir.join("app.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        fs::write(dir.join("old_name.txt"), "unchanged rename content\n").unwrap();
        fs::write(dir.join("fmt.rs"), "fn a() {\n  let x = 1;\n}\n").unwrap();
        run_git(&dir, &["add", "."]).await.unwrap();
        run_git(&dir, &["commit", "-m", "initial commit"])
            .await
            .unwrap();

        // On main with no uncommitted changes: auto -> uncommitted, clean
        let clean = capture_scoped_git_diff(&dir, "auto").await;
        assert!(clean.available);
        assert_eq!(clean.scope, "uncommitted");
        assert!(clean.files.is_empty());

        // Create feature branch with a committed change + pure rename + whitespace-only edit
        run_git(&dir, &["checkout", "-b", "feat/change-guide"])
            .await
            .unwrap();
        fs::write(
            dir.join("app.rs"),
            "fn main() {\n    println!(\"hello guide\");\n}\n",
        )
        .unwrap();
        run_git(&dir, &["mv", "old_name.txt", "new_name.txt"])
            .await
            .unwrap();
        fs::write(dir.join("fmt.rs"), "fn a() {\n    let x = 1;\n}\n").unwrap();
        run_git(&dir, &["add", "."]).await.unwrap();
        run_git(&dir, &["commit", "-m", "Add guide logic and rename file"])
            .await
            .unwrap();

        // Also add an uncommitted untracked file
        fs::write(dir.join("untracked.rs"), "pub fn extra() -> i32 { 42 }\n").unwrap();

        // Auto on feature branch with commits ahead -> resolves to branch
        let auto_diff = capture_scoped_git_diff(&dir, "auto").await;
        assert!(auto_diff.available);
        assert_eq!(auto_diff.scope, "branch");
        assert_eq!(auto_diff.requested_scope, "auto");
        assert_eq!(auto_diff.branch.as_deref(), Some("feat/change-guide"));
        assert_eq!(auto_diff.base_ref.as_deref(), Some("main"));
        assert_eq!(
            auto_diff.commit_subjects,
            vec!["Add guide logic and rename file".to_string()]
        );
        assert_eq!(auto_diff.diff_fingerprint.len(), 64);

        let app_f = auto_diff.files.iter().find(|f| f.path == "app.rs").unwrap();
        assert!(!app_f.is_rename_only);
        assert!(!app_f.is_whitespace_only);

        let ren_f = auto_diff
            .files
            .iter()
            .find(|f| f.path == "new_name.txt")
            .unwrap();
        assert!(ren_f.is_rename_only);
        assert_eq!(ren_f.status, "R");
        assert_eq!(ren_f.old_path.as_deref(), Some("old_name.txt"));

        let fmt_f = auto_diff.files.iter().find(|f| f.path == "fmt.rs").unwrap();
        assert!(fmt_f.is_whitespace_only);

        let unt_f = auto_diff
            .files
            .iter()
            .find(|f| f.path == "untracked.rs")
            .unwrap();
        assert_eq!(unt_f.status, "??");
        assert_eq!(unt_f.additions, 1);
        assert!(auto_diff.raw_diff.contains("+++ b/untracked.rs"));
        assert!(auto_diff.raw_diff.contains("+pub fn extra() -> i32 { 42 }"));

        // Fingerprint stability
        let auto_diff_2 = capture_scoped_git_diff(&dir, "auto").await;
        assert_eq!(auto_diff.diff_fingerprint, auto_diff_2.diff_fingerprint);

        // Even with diff.mnemonicPrefix=true and diff.noprefix=true in git config, raw_diff uses canonical a/ b/
        run_git(&dir, &["config", "diff.mnemonicPrefix", "true"])
            .await
            .unwrap();
        let mnemonic_diff = capture_scoped_git_diff(&dir, "auto").await;
        assert!(mnemonic_diff.raw_diff.contains("diff --git a/app.rs b/app.rs"));
        assert!(mnemonic_diff.raw_diff.contains("+++ b/app.rs"));
        assert!(!mnemonic_diff.raw_diff.contains("diff --git c/app.rs w/app.rs"));

        // Explicit uncommitted scope only shows untracked.rs
        let unc_diff = capture_scoped_git_diff(&dir, "uncommitted").await;
        assert_eq!(unc_diff.scope, "uncommitted");
        assert_eq!(unc_diff.files.len(), 1);
        assert_eq!(unc_diff.files[0].path, "untracked.rs");
        assert_ne!(auto_diff.diff_fingerprint, unc_diff.diff_fingerprint);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_scoped_diff_python_indent_symlink_non_ascii_and_full_diff() {
        let dir = std::env::temp_dir().join(format!("clankers-scoped-sec-{}", Uuid::new_v4()));
        let outside = std::env::temp_dir().join(format!("clankers-secret-{}.txt", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(&outside, "SUPER_SECRET_PRIVATE_KEY_MATERIAL\n").unwrap();

        run_git(&dir, &["init", "-b", "main"]).await.unwrap();
        run_git(&dir, &["config", "user.email", "test@clankers.local"])
            .await
            .unwrap();
        run_git(&dir, &["config", "user.name", "Clankers Test"])
            .await
            .unwrap();
        // Enable hostile git config options to verify our diff pinning overrides all of them
        run_git(&dir, &["config", "diff.mnemonicPrefix", "true"])
            .await
            .unwrap();
        run_git(&dir, &["config", "core.quotePath", "true"])
            .await
            .unwrap();
        run_git(&dir, &["config", "color.ui", "always"])
            .await
            .unwrap();

        fs::write(
            dir.join("guard.py"),
            "def check(ok):\n    if not ok:\n        return False\n    return True\n",
        )
        .unwrap();
        fs::write(dir.join("café.rs"), "pub fn hi() -> i32 { 1 }\n").unwrap();
        run_git(&dir, &["add", "."]).await.unwrap();
        run_git(&dir, &["commit", "-m", "init"]).await.unwrap();

        // Indentation-only edit in Python that moves `return False` out of `if` block!
        fs::write(
            dir.join("guard.py"),
            "def check(ok):\n    if not ok:\n        pass\n    return False\n",
        )
        .unwrap();
        // Better: pure dedent of `return False` (identical non-whitespace tokens under -w)
        fs::write(
            dir.join("guard.py"),
            "def check(ok):\n    if not ok:\n    return False\n    return True\n",
        )
        .unwrap();
        // Edit non-ASCII filename
        fs::write(dir.join("café.rs"), "pub fn hi() -> i32 { 2 }\n").unwrap();

        // Untracked symlink pointing outside the repo
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, dir.join("leak_link")).unwrap();

        let scoped = capture_scoped_git_diff(&dir, "uncommitted").await;
        assert!(scoped.available);

        // 1. Python indentation change MUST NOT be marked whitespace-only!
        let py = scoped.files.iter().find(|f| f.path == "guard.py").unwrap();
        assert!(!py.is_whitespace_only);

        // 2. Non-ASCII filename MUST match unquoted UTF-8 in raw_diff & full_diff (no octal escapes!)
        assert!(scoped.files.iter().any(|f| f.path == "café.rs"));
        assert!(scoped.full_diff.contains("+++ b/café.rs"));
        assert!(!scoped.full_diff.contains("\\303\\251"));
        // No ANSI color escape sequences
        assert!(!scoped.raw_diff.contains("\x1b["));

        // 3. Untracked symlink MUST NOT leak target file contents!
        #[cfg(unix)]
        {
            assert!(scoped.files.iter().any(|f| f.path == "leak_link"));
            assert!(!scoped.full_diff.contains("SUPER_SECRET_PRIVATE_KEY_MATERIAL"));
            assert!(!scoped.raw_diff.contains("SUPER_SECRET_PRIVATE_KEY_MATERIAL"));
            assert!(scoped.full_diff.contains("new file mode 120000"));
        }

        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_truncate_git_diff_marks_only_affected_files_and_preserves_json_compat() {
        let sec1 = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-old\n+new\n";
        let sec2 = "diff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +1 @@\n-x\n+yyyyyyyyyyyyyyyyyyyy\n";
        let sec3 = "diff --git a/c.rs b/c.rs\n--- a/c.rs\n+++ b/c.rs\n@@ -1 +1 @@\n-foo\n+bar\n";
        let full = format!("{sec1}{sec2}{sec3}");

        let mut files = vec![
            GitDiffFile {
                path: "a.rs".into(),
                status: "M".into(),
                additions: 1,
                deletions: 1,
                truncated: false,
            },
            GitDiffFile {
                path: "b.rs".into(),
                status: "M".into(),
                additions: 1,
                deletions: 1,
                truncated: false,
            },
            GitDiffFile {
                path: "c.rs".into(),
                status: "M".into(),
                additions: 1,
                deletions: 1,
                truncated: false,
            },
        ];

        // Cap right in the middle of sec2: sec1 fits completely, sec2 is cut off, sec3 is omitted.
        let cap = sec1.len() + 20;
        let (out, truncated) = truncate_git_diff_with_files(full, &mut files, cap);
        assert!(truncated);
        assert!(out.contains("[diff truncated at"));
        assert!(!files[0].truncated, "a.rs fit completely before cap");
        assert!(files[1].truncated, "b.rs was cut mid-patch");
        assert!(files[2].truncated, "c.rs was completely omitted");

        // JSON serialization omits `truncated` when false (backward compatible) and includes true when truncated.
        let j0 = serde_json::to_value(&files[0]).unwrap();
        let j1 = serde_json::to_value(&files[1]).unwrap();
        let j2 = serde_json::to_value(&files[2]).unwrap();
        assert!(j0.get("truncated").is_none());
        assert_eq!(j1["truncated"], true);
        assert_eq!(j2["truncated"], true);

        // Deserializing legacy JSON without `truncated` defaults to false.
        let legacy: GitDiffFile = serde_json::from_value(serde_json::json!({
            "path": "legacy.rs",
            "status": "M",
            "additions": 3,
            "deletions": 1
        }))
        .unwrap();
        assert!(!legacy.truncated);
    }

    #[tokio::test]
    async fn test_capture_git_diff_marks_truncated_files_beyond_200kb() {
        let dir = std::env::temp_dir().join(format!("clankers-git-trunc-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        run_git(&dir, &["init", "-b", "main"]).await.unwrap();
        run_git(&dir, &["config", "user.email", "test@clankers.local"])
            .await
            .unwrap();
        run_git(&dir, &["config", "user.name", "Clankers Test"])
            .await
            .unwrap();

        fs::write(dir.join("01_small.txt"), "small v1\n").unwrap();
        fs::write(dir.join("02_huge.txt"), "huge v1\n").unwrap();
        fs::write(dir.join("03_after.txt"), "after v1\n").unwrap();
        run_git(&dir, &["add", "."]).await.unwrap();
        run_git(&dir, &["commit", "-m", "init"]).await.unwrap();

        fs::write(dir.join("01_small.txt"), "small v2\n").unwrap();
        let huge_payload = "0123456789abcdef".repeat(16_000); // ~256 KB
        fs::write(dir.join("02_huge.txt"), format!("{huge_payload}\n")).unwrap();
        fs::write(dir.join("03_after.txt"), "after v2\n").unwrap();

        let diff = capture_git_diff(&dir).await;
        assert!(diff.available);
        assert!(diff.truncated);

        let f_small = diff.files.iter().find(|f| f.path == "01_small.txt").unwrap();
        let f_huge = diff.files.iter().find(|f| f.path == "02_huge.txt").unwrap();
        let f_after = diff.files.iter().find(|f| f.path == "03_after.txt").unwrap();

        assert!(!f_small.truncated, "01_small.txt should not be truncated");
        assert!(f_huge.truncated, "02_huge.txt should be marked truncated");
        assert!(f_after.truncated, "03_after.txt should be marked truncated");

        let _ = fs::remove_dir_all(&dir);
    }
}
