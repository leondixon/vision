use crate::swarm::types::WorkspaceMode;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct PreparedWorkspace {
    pub path: String,
    pub git_branch: Option<String>,
}

pub fn detect_repo_root(cwd: &Path) -> PathBuf {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() {
                return PathBuf::from(s);
            }
        }
    }
    std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf())
}

pub fn prepare_workspace(
    repo_root: &Path,
    swarm_dir: &Path,
    swarm_id: &str,
    member_name: &str,
    mode: WorkspaceMode,
) -> Result<PreparedWorkspace, String> {
    match mode {
        WorkspaceMode::Inherit => Ok(PreparedWorkspace {
            path: repo_root.to_string_lossy().to_string(),
            git_branch: current_branch(repo_root),
        }),
        WorkspaceMode::Share => {
            let wt_root = swarm_dir.join("worktrees");
            std::fs::create_dir_all(&wt_root)
                .map_err(|e| format!("create worktrees dir: {}", e))?;
            let target = wt_root.join(member_name);
            let branch = format!("swarm/{}/{}", swarm_id, member_name);

            if target.exists() {
                let _ = Command::new("git")
                    .args(["worktree", "remove", "--force"])
                    .arg(&target)
                    .current_dir(repo_root)
                    .output();
                let _ = std::fs::remove_dir_all(&target);
            }

            let out = Command::new("git")
                .args(["worktree", "add", "-B", &branch])
                .arg(&target)
                .arg("HEAD")
                .current_dir(repo_root)
                .output()
                .map_err(|e| format!("failed to run git worktree add: {}", e))?;

            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(format!("git worktree add failed: {}", stderr.trim()));
            }

            Ok(PreparedWorkspace {
                path: target.to_string_lossy().to_string(),
                git_branch: Some(branch),
            })
        }
        WorkspaceMode::Branch => {
            let clone_root = swarm_dir.join("clones");
            std::fs::create_dir_all(&clone_root)
                .map_err(|e| format!("create clones dir: {}", e))?;
            let target = clone_root.join(member_name);
            let branch = format!("swarm/{}/{}", swarm_id, member_name);

            if target.exists() {
                let _ = std::fs::remove_dir_all(&target);
            }

            let out = Command::new("git")
                .args(["clone", "--local"])
                .arg(repo_root)
                .arg(&target)
                .output()
                .map_err(|e| format!("failed to run git clone --local: {}", e))?;

            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(format!("git clone --local failed: {}", stderr.trim()));
            }

            let _ = Command::new("git")
                .args(["checkout", "-B", &branch])
                .current_dir(&target)
                .output();

            Ok(PreparedWorkspace {
                path: target.to_string_lossy().to_string(),
                git_branch: Some(branch),
            })
        }
    }
}

pub fn cleanup_workspace(repo_root: &Path, workspace_path: &str, mode: WorkspaceMode) {
    let target = Path::new(workspace_path);
    match mode {
        WorkspaceMode::Inherit => {}
        WorkspaceMode::Share => {
            let _ = Command::new("git")
                .args(["worktree", "remove", "--force"])
                .arg(target)
                .current_dir(repo_root)
                .output();
            if target.exists() {
                let _ = std::fs::remove_dir_all(target);
            }
            let _ = Command::new("git")
                .args(["worktree", "prune"])
                .current_dir(repo_root)
                .output();
        }
        WorkspaceMode::Branch => {
            if target.exists() {
                let _ = std::fs::remove_dir_all(target);
            }
        }
    }
}

fn current_branch(repo_root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}
