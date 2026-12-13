use crate::models::{GitDiffFile, GitDiffResponse, ProjectGitBranch, ProjectGitBranchesResponse};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use uuid::Uuid;

const MAX_DIFF_BYTES: usize = 200_000;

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

    let status_out = run_git(workspace_dir, &["status", "--porcelain"])
        .await
        .unwrap_or_default();

    // Try `git diff HEAD` first; fall back to `git diff` if repo has no commits yet
    let raw_diff_full = match run_git(workspace_dir, &["diff", "HEAD"]).await {
        Ok(d) => d,
        Err(_) => run_git(workspace_dir, &["diff"]).await.unwrap_or_default(),
    };
    let numstat_out = match run_git(workspace_dir, &["diff", "HEAD", "--numstat"]).await {
        Ok(d) => d,
        Err(_) => run_git(workspace_dir, &["diff", "--numstat"])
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
        });
    }

    let truncated = raw_diff_full.len() > MAX_DIFF_BYTES;
    let raw_diff = if truncated {
        let mut end = MAX_DIFF_BYTES;
        while end > 0 && !raw_diff_full.is_char_boundary(end) {
            end -= 1;
        }
        format!(
            "{}\n\n... [diff truncated at {} bytes] ...",
            &raw_diff_full[..end],
            MAX_DIFF_BYTES
        )
    } else {
        raw_diff_full
    };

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
}
