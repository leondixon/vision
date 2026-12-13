use crate::models::{GitDiffFile, GitDiffResponse};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const MAX_DIFF_BYTES: usize = 200_000;

async fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(6), cmd.output())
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
}
