use crate::db::Database;
use crate::models::{MergeWorktreeResponse, Thread, ThreadWorktreeStatus};
use axum::http::StatusCode;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

static WORKTREE_OP_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn op_lock() -> std::sync::MutexGuard<'static, ()> {
    WORKTREE_OP_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub fn worktrees_root_dir() -> Result<PathBuf, String> {
    if let Ok(raw) = std::env::var("CLANKERS_WORKTREES_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    #[cfg(test)]
    {
        return Ok(std::env::temp_dir().join("clankers-test-worktrees"));
    }
    #[cfg(not(test))]
    {
        dirs::home_dir()
            .map(|h| h.join(".clankers").join("worktrees"))
            .ok_or_else(|| {
                "Unable to resolve user home directory for ~/.clankers/worktrees".to_string()
            })
    }
}

pub fn inactive_status() -> ThreadWorktreeStatus {
    ThreadWorktreeStatus {
        active: false,
        worktree_path: None,
        display_path: None,
        branch: None,
        base_repo: None,
        base_branch: None,
        ahead_count: 0,
        dirty_count: 0,
    }
}

fn format_display_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        let canon_home = fs::canonicalize(&home).unwrap_or_else(|_| home.clone());
        let canon_path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(rel) = canon_path.strip_prefix(&canon_home) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            return format!("~/{rel_str}");
        }
        if let Ok(rel) = path.strip_prefix(&home) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            return format!("~/{rel_str}");
        }
    }
    path.to_string_lossy().to_string()
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(40));
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > 40 {
        out.truncate(40);
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

fn short_thread_id(thread_id: &str) -> String {
    let trimmed = thread_id
        .trim()
        .strip_prefix("thr-")
        .unwrap_or(thread_id.trim());
    let cleaned: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .take(6)
        .collect();
    if cleaned.is_empty() {
        "0000".to_string()
    } else {
        cleaned
    }
}

fn canonicalize_best_effort(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(cp) = fs::canonicalize(parent) {
            return cp.join(name);
        }
    }
    path.to_path_buf()
}

fn is_inside_dir(path: &Path, root: &Path) -> bool {
    let cp = canonicalize_best_effort(path);
    let cr = canonicalize_best_effort(root);
    cp.starts_with(&cr) && cp != cr
}

fn is_inside_worktrees_root(path: &Path) -> bool {
    if let Ok(root) = worktrees_root_dir() {
        if is_inside_dir(path, &root) {
            return true;
        }
    }
    if let Some(home) = dirs::home_dir() {
        let default_root = home.join(".clankers").join("worktrees");
        if is_inside_dir(path, &default_root) {
            return true;
        }
    }
    false
}

fn run_git_readonly(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("-C")
        .arg(dir)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("git exited with status {}", output.status)
        })
    }
}

fn run_git_mutating(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run git: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(match (stdout.is_empty(), stderr.is_empty()) {
            (false, false) => format!("{stdout}\n{stderr}"),
            (true, false) => stderr,
            (false, true) => stdout,
            (true, true) => format!("git exited with status {}", output.status),
        })
    }
}

pub fn resolve_git_toplevel(dir: &Path) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let out = run_git_readonly(dir, &["rev-parse", "--show-toplevel"]).ok()?;
    if out.is_empty() {
        return None;
    }
    let p = PathBuf::from(&out);
    Some(fs::canonicalize(&p).unwrap_or(p))
}

pub fn resolve_default_branch(repo: &Path) -> String {
    if let Ok(branch) = run_git_readonly(repo, &["symbolic-ref", "--short", "HEAD"]) {
        if !branch.is_empty() {
            return branch;
        }
    }
    if let Ok(remote_head) =
        run_git_readonly(repo, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
    {
        if let Some(stripped) = remote_head.strip_prefix("origin/") {
            if !stripped.trim().is_empty() {
                return stripped.trim().to_string();
            }
        }
    }
    for candidate in ["main", "master"] {
        let ref_name = format!("refs/heads/{candidate}");
        if run_git_readonly(repo, &["show-ref", "--verify", "--quiet", &ref_name]).is_ok() {
            return candidate.to_string();
        }
    }
    "main".to_string()
}

fn has_commits(repo: &Path) -> bool {
    run_git_readonly(repo, &["rev-parse", "--verify", "HEAD"]).is_ok()
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    let ref_name = format!("refs/heads/{branch}");
    run_git_readonly(repo, &["show-ref", "--verify", "--quiet", &ref_name]).is_ok()
}

fn count_dirty_files(dir: &Path) -> usize {
    match run_git_readonly(dir, &["status", "--porcelain"]) {
        Ok(out) => out.lines().filter(|l| !l.trim().is_empty()).count(),
        Err(_) => 0,
    }
}

fn count_ahead_commits(wt_dir: &Path, base_branch: &str) -> usize {
    let range = format!("{base_branch}..HEAD");
    match run_git_readonly(wt_dir, &["rev-list", "--count", &range]) {
        Ok(out) => out.trim().parse::<usize>().unwrap_or(0),
        Err(_) => 0,
    }
}

fn resolve_primary_git_repo(thread: &Thread) -> Option<PathBuf> {
    if let Some(ref dir) = thread.acp_working_dir {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            let p = Path::new(trimmed);
            if p.exists() && !is_inside_worktrees_root(p) {
                if let Some(top) = resolve_git_toplevel(p) {
                    if !is_inside_worktrees_root(&top) {
                        return Some(top);
                    }
                }
            }
        }
    }
    if let Some(ref base) = thread.worktree_base_repo {
        let trimmed = base.trim();
        if !trimmed.is_empty() {
            let p = Path::new(trimmed);
            if p.exists() && !is_inside_worktrees_root(p) {
                if let Some(top) = resolve_git_toplevel(p) {
                    if !is_inside_worktrees_root(&top) {
                        return Some(top);
                    }
                }
            }
        }
    }
    for proj in &thread.projects {
        let trimmed = proj.path.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        if p.exists() && !is_inside_worktrees_root(p) {
            if let Some(top) = resolve_git_toplevel(p) {
                if !is_inside_worktrees_root(&top) {
                    return Some(top);
                }
            }
        }
    }
    None
}

fn is_active_worktree_thread(thread: &Thread) -> bool {
    let Some(wt_dir) = thread
        .acp_working_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return false;
    };
    let Some(branch) = thread
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return false;
    };
    let _ = branch;
    let p = Path::new(wt_dir);
    p.is_dir() && is_inside_worktrees_root(p) && resolve_git_toplevel(p).is_some()
}

pub fn get_worktree_status(thread: &Thread) -> ThreadWorktreeStatus {
    let Some(wt_dir) = thread
        .acp_working_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return inactive_status();
    };
    let Some(branch) = thread
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return inactive_status();
    };

    let wt_path = Path::new(wt_dir);
    if !wt_path.is_dir() || resolve_git_toplevel(wt_path).is_none() {
        return inactive_status();
    }

    let base_repo = thread
        .worktree_base_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let base_branch = base_repo
        .as_deref()
        .map(Path::new)
        .filter(|p| p.is_dir())
        .map(resolve_default_branch)
        .unwrap_or_else(|| "main".to_string());

    let ahead_count = count_ahead_commits(wt_path, &base_branch);
    let dirty_count = count_dirty_files(wt_path);

    ThreadWorktreeStatus {
        active: true,
        worktree_path: Some(wt_dir.to_string()),
        display_path: Some(format_display_path(wt_path)),
        branch: Some(branch.to_string()),
        base_repo,
        base_branch: Some(base_branch),
        ahead_count,
        dirty_count,
    }
}

pub fn ensure_thread_worktree(
    db: &Database,
    thread: &Thread,
) -> Result<Option<ThreadWorktreeStatus>, String> {
    ensure_thread_worktree_inner(db, thread, 0)
}

fn ensure_thread_worktree_inner(
    db: &Database,
    thread: &Thread,
    depth: u8,
) -> Result<Option<ThreadWorktreeStatus>, String> {
    if depth > 4 {
        return Ok(None);
    }

    // 1. Side threads and decision sub-chats inherit their parent thread's worktree.
    if let Some(ref parent_id) = thread.parent_thread_id {
        let Some(mut parent) = db.get_thread(parent_id)? else {
            return Ok(None);
        };
        if !is_active_worktree_thread(&parent) {
            let _ = ensure_thread_worktree_inner(db, &parent, depth + 1)?;
            if let Some(refreshed_parent) = db.get_thread(parent_id)? {
                parent = refreshed_parent;
            }
        }
        if is_active_worktree_thread(&parent) {
            let updated = if thread.acp_working_dir != parent.acp_working_dir
                || thread.worktree_branch != parent.worktree_branch
                || thread.worktree_base_repo != parent.worktree_base_repo
            {
                db.set_thread_worktree(
                    &thread.id,
                    parent.acp_working_dir.as_deref(),
                    parent.worktree_branch.as_deref(),
                    parent.worktree_base_repo.as_deref(),
                )?
                .unwrap_or_else(|| thread.clone())
            } else {
                thread.clone()
            };
            return Ok(Some(get_worktree_status(&updated)));
        }
        return Ok(None);
    }

    // 2. Reuse existing active worktree cleanly.
    if is_active_worktree_thread(thread) {
        return Ok(Some(get_worktree_status(thread)));
    }

    // 3. Serialize git worktree creation to avoid races across concurrent requests.
    let _guard = op_lock();

    // Re-read thread under lock in case a concurrent call just created the worktree.
    let fresh_thread = db
        .get_thread(&thread.id)?
        .unwrap_or_else(|| thread.clone());
    if is_active_worktree_thread(&fresh_thread) {
        return Ok(Some(get_worktree_status(&fresh_thread)));
    }

    let Some(base_repo) = resolve_primary_git_repo(&fresh_thread) else {
        return Ok(None);
    };
    if !has_commits(&base_repo) {
        return Ok(None);
    }

    let root = worktrees_root_dir()?;
    let repo_name = base_repo
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("repo");
    let repo_slug = sanitize_slug(repo_name, "repo");
    let raw_thread_slug = if !fresh_thread.slug.trim().is_empty() {
        fresh_thread.slug.as_str()
    } else {
        fresh_thread.title.as_str()
    };
    let thread_slug = sanitize_slug(raw_thread_slug, "thread");
    let short_id = short_thread_id(&fresh_thread.id);
    let leaf = format!("{thread_slug}-{short_id}");
    let wt_path = root.join(&repo_slug).join(&leaf);
    let branch = format!("clankers/{leaf}");

    if let Some(parent_dir) = wt_path.parent() {
        fs::create_dir_all(parent_dir).map_err(|e| {
            format!(
                "Failed to create worktree parent directory {}: {e}",
                parent_dir.display()
            )
        })?;
    }

    if wt_path.is_dir() && resolve_git_toplevel(&wt_path).is_some() {
        let canon_wt = fs::canonicalize(&wt_path).unwrap_or(wt_path);
        let actual_branch = run_git_readonly(&canon_wt, &["symbolic-ref", "--short", "HEAD"])
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or(branch);
        let wt_str = canon_wt.to_string_lossy().to_string();
        let base_str = base_repo.to_string_lossy().to_string();
        let updated = db
            .set_thread_worktree(&fresh_thread.id, Some(&wt_str), Some(&actual_branch), Some(&base_str))?
            .unwrap_or(fresh_thread);
        return Ok(Some(get_worktree_status(&updated)));
    }

    // Best-effort prune stale git worktree administrative entries before adding.
    let _ = run_git_mutating(&base_repo, &["worktree", "prune"]);

    let wt_path_arg = wt_path.to_string_lossy().to_string();
    if branch_exists(&base_repo, &branch) {
        run_git_mutating(&base_repo, &["worktree", "add", &wt_path_arg, &branch])
            .map_err(|e| format!("Failed to attach existing branch '{branch}' to worktree: {e}"))?;
    } else {
        run_git_mutating(
            &base_repo,
            &["worktree", "add", "-b", &branch, &wt_path_arg, "HEAD"],
        )
        .map_err(|e| format!("Failed to create git worktree for branch '{branch}': {e}"))?;
    }

    let canon_wt = fs::canonicalize(&wt_path).unwrap_or(wt_path);
    let wt_str = canon_wt.to_string_lossy().to_string();
    let base_str = base_repo.to_string_lossy().to_string();
    let updated = db
        .set_thread_worktree(&fresh_thread.id, Some(&wt_str), Some(&branch), Some(&base_str))?
        .unwrap_or(fresh_thread);

    Ok(Some(get_worktree_status(&updated)))
}

pub fn merge_thread_worktree(
    db: &Database,
    thread: &Thread,
) -> Result<MergeWorktreeResponse, (StatusCode, String)> {
    let _guard = op_lock();

    let fresh_thread = db
        .get_thread(&thread.id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .unwrap_or_else(|| thread.clone());

    let Some(wt_dir) = fresh_thread
        .acp_working_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err((
            StatusCode::BAD_REQUEST,
            "This thread does not have an active git worktree.".to_string(),
        ));
    };
    let Some(branch) = fresh_thread
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err((
            StatusCode::BAD_REQUEST,
            "This thread does not have an active git worktree branch.".to_string(),
        ));
    };
    let Some(base_repo_str) = fresh_thread
        .worktree_base_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err((
            StatusCode::BAD_REQUEST,
            "This thread is missing its base repository path.".to_string(),
        ));
    };

    let wt_path = Path::new(wt_dir);
    let base_repo = Path::new(base_repo_str);
    if !wt_path.is_dir() || resolve_git_toplevel(wt_path).is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            "Thread worktree directory no longer exists on disk.".to_string(),
        ));
    }
    if !base_repo.is_dir() || resolve_git_toplevel(base_repo).is_none() {
        return Err((
            StatusCode::NOT_FOUND,
            "Base git repository no longer exists on disk.".to_string(),
        ));
    }

    let wt_dirty = count_dirty_files(wt_path);
    if wt_dirty > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Cannot merge: the thread worktree has {wt_dirty} uncommitted change(s). Commit or discard them before merging."
            ),
        ));
    }

    let base_dirty = count_dirty_files(base_repo);
    if base_dirty > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Cannot merge: the base repository has {base_dirty} uncommitted change(s). Commit or stash them in the base checkout first."
            ),
        ));
    }

    let base_branch = run_git_readonly(base_repo, &["symbolic-ref", "--short", "HEAD"]).map_err(
        |_| {
            (
                StatusCode::CONFLICT,
                "Cannot merge: the base repository is in a detached HEAD state. Check out a branch in the base repository first.".to_string(),
            )
        },
    )?;

    if let Err(merge_err) = run_git_mutating(base_repo, &["merge", "--no-edit", branch]) {
        let _ = run_git_mutating(base_repo, &["merge", "--abort"]);
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Merge conflict merging '{branch}' into '{base_branch}': {merge_err}. Merge was aborted cleanly."
            ),
        ));
    }

    let status = get_worktree_status(&fresh_thread);
    Ok(MergeWorktreeResponse {
        ok: true,
        message: format!("Merged '{branch}' into '{base_branch}'."),
        merged_branch: branch.to_string(),
        base_branch,
        status,
    })
}

pub fn remove_thread_worktree(
    db: &Database,
    thread: &Thread,
    force: bool,
) -> Result<String, (StatusCode, String)> {
    let _guard = op_lock();

    let fresh_thread = db
        .get_thread(&thread.id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .unwrap_or_else(|| thread.clone());

    let Some(branch) = fresh_thread
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
    else {
        return Err((
            StatusCode::NOT_FOUND,
            "This thread does not have an active git worktree.".to_string(),
        ));
    };

    let wt_dir = fresh_thread
        .acp_working_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let base_repo_str = fresh_thread
        .worktree_base_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(ref wt) = wt_dir {
        let wt_path = Path::new(wt);
        if wt_path.is_dir() && !force {
            let dirty = count_dirty_files(wt_path);
            if dirty > 0 {
                return Err((
                    StatusCode::CONFLICT,
                    format!(
                        "Cannot remove worktree: {dirty} uncommitted change(s) present. Commit, discard, or pass force=true."
                    ),
                ));
            }
        }

        if let Some(ref base) = base_repo_str {
            let base_path = Path::new(base);
            if base_path.is_dir() {
                if wt_path.exists() {
                    let remove_res = if force {
                        run_git_mutating(base_path, &["worktree", "remove", "--force", wt])
                    } else {
                        run_git_mutating(base_path, &["worktree", "remove", wt])
                    };
                    if let Err(err) = remove_res {
                        return Err((
                            StatusCode::CONFLICT,
                            format!("Failed to remove git worktree: {err}"),
                        ));
                    }
                }
                let _ = run_git_mutating(base_path, &["worktree", "prune"]);
                // Best-effort delete the branch ONLY if already merged (-d).
                let _ = run_git_mutating(base_path, &["branch", "-d", &branch]);
            }
        }
    }

    // Reset acp_working_dir back to base_repo and clear worktree metadata.
    db.set_thread_worktree(&fresh_thread.id, base_repo_str.as_deref(), None, None)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

    // If this was a parent thread, clear inherited worktree fields on any side threads too.
    if fresh_thread.parent_thread_id.is_none() {
        if let Ok(side_threads) = db.list_side_threads(&fresh_thread.id) {
            for side in side_threads {
                if side.acp_working_dir == wt_dir && side.worktree_branch.as_deref() == Some(&branch)
                {
                    let _ = db.set_thread_worktree(
                        &side.id,
                        base_repo_str.as_deref(),
                        None,
                        None,
                    );
                }
            }
        }
    } else if let Some(ref parent_id) = fresh_thread.parent_thread_id {
        if let Ok(Some(parent)) = db.get_thread(parent_id) {
            if parent.acp_working_dir == wt_dir && parent.worktree_branch.as_deref() == Some(&branch)
            {
                let _ = db.set_thread_worktree(
                    &parent.id,
                    base_repo_str.as_deref(),
                    None,
                    None,
                );
            }
        }
    }

    Ok(format!("Removed worktree for branch '{branch}'."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectReq, CreateSideThreadReq, CreateThreadReq};
    use uuid::Uuid;

    static ENV_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    struct ScopedWorktreesEnv {
        _guard: std::sync::MutexGuard<'static, ()>,
        prev: Option<String>,
        root_dir: PathBuf,
    }

    impl ScopedWorktreesEnv {
        fn new(label: &str) -> Self {
            let guard = ENV_TEST_LOCK
                .get_or_init(|| Mutex::new(()))
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let prev = std::env::var("CLANKERS_WORKTREES_DIR").ok();
            let root_dir = std::env::temp_dir()
                .join(format!("clankers-wt-test-{label}-{}", Uuid::new_v4()));
            fs::create_dir_all(&root_dir).unwrap();
            std::env::set_var("CLANKERS_WORKTREES_DIR", &root_dir);
            Self {
                _guard: guard,
                prev,
                root_dir,
            }
        }
    }

    impl Drop for ScopedWorktreesEnv {
        fn drop(&mut self) {
            match &self.prev {
                Some(v) => std::env::set_var("CLANKERS_WORKTREES_DIR", v),
                None => std::env::remove_var("CLANKERS_WORKTREES_DIR"),
            }
            let _ = fs::remove_dir_all(&self.root_dir);
        }
    }

    fn git_ok(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git command should spawn");
        assert!(
            out.status.success(),
            "git {:?} failed in {}:\nstdout: {}\nstderr: {}",
            args,
            dir.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn make_temp_git_repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clankers-wt-repo-{name}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        git_ok(&dir, &["init", "-b", "main"]);
        git_ok(&dir, &["config", "user.email", "test@clankers.local"]);
        git_ok(&dir, &["config", "user.name", "Clankers Test"]);
        fs::write(dir.join("README.md"), "# Test Repo\n").unwrap();
        git_ok(&dir, &["add", "README.md"]);
        git_ok(&dir, &["commit", "-m", "chore: initial commit"]);
        fs::canonicalize(&dir).unwrap_or(dir)
    }

    fn make_test_db(label: &str) -> (Database, PathBuf) {
        let data_dir =
            std::env::temp_dir().join(format!("clankers-wt-db-{label}-{}", Uuid::new_v4()));
        fs::create_dir_all(&data_dir).unwrap();
        let db = Database::open(&data_dir).expect("open test db");
        (db, data_dir)
    }

    #[test]
    fn test_two_threads_same_repo_get_isolated_worktrees_and_guide_root_priority() {
        let env = ScopedWorktreesEnv::new("two-threads");
        let repo = make_temp_git_repo("shared-app");
        let (db, db_dir) = make_test_db("two-threads");

        let proj = db
            .create_project(CreateProjectReq {
                name: "Shared App".into(),
                description: String::new(),
                path: Some(repo.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();

        let thread_a = db
            .create_thread(CreateThreadReq {
                title: "Auth Refactor".into(),
                slug: Some("auth-refactor".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let thread_b = db
            .create_thread(CreateThreadReq {
                title: "Billing Flow".into(),
                slug: Some("billing-flow".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let status_a = ensure_thread_worktree(&db, &thread_a)
            .unwrap()
            .expect("thread A worktree");
        let status_b = ensure_thread_worktree(&db, &thread_b)
            .unwrap()
            .expect("thread B worktree");

        assert!(status_a.active);
        assert!(status_b.active);
        assert_ne!(status_a.worktree_path, status_b.worktree_path);
        assert_ne!(status_a.branch, status_b.branch);
        assert!(status_a.branch.as_deref().unwrap().starts_with("clankers/auth-refactor-"));
        assert!(status_b.branch.as_deref().unwrap().starts_with("clankers/billing-flow-"));
        assert_eq!(status_a.base_branch.as_deref(), Some("main"));
        assert_eq!(status_b.base_branch.as_deref(), Some("main"));

        let wt_a = PathBuf::from(status_a.worktree_path.as_deref().unwrap());
        let wt_b = PathBuf::from(status_b.worktree_path.as_deref().unwrap());
        assert!(wt_a.starts_with(canonicalize_best_effort(&env.root_dir)));
        assert!(wt_b.starts_with(canonicalize_best_effort(&env.root_dir)));

        // Editing a file in Thread A's worktree does not leak into Thread B or base repo.
        fs::write(wt_a.join("only_in_a.txt"), "hello from A\n").unwrap();
        assert!(!wt_b.join("only_in_a.txt").exists());
        assert!(!repo.join("only_in_a.txt").exists());

        // Calling ensure_thread_worktree again reuses the exact same worktree cleanly.
        let refreshed_a = db.get_thread(&thread_a.id).unwrap().unwrap();
        let reused_a = ensure_thread_worktree(&db, &refreshed_a)
            .unwrap()
            .expect("reused worktree");
        assert_eq!(reused_a.worktree_path, status_a.worktree_path);
        assert_eq!(reused_a.branch, status_a.branch);
        assert_eq!(reused_a.dirty_count, 1);

        // Guide resolves thread.acp_working_dir (worktree) FIRST before thread.projects (base repo).
        let guide_roots = crate::pr_guide::resolve_pr_guide_roots(&db, "thread", Some(&thread_a.id));
        assert!(!guide_roots.is_empty());
        assert_eq!(guide_roots[0].path, status_a.worktree_path.unwrap());
        assert_eq!(guide_roots[0].source, "acp_working_dir");

        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn test_side_thread_inherits_parent_worktree() {
        let _env = ScopedWorktreesEnv::new("side-thread");
        let repo = make_temp_git_repo("side-repo");
        let (db, db_dir) = make_test_db("side-thread");

        let proj = db
            .create_project(CreateProjectReq {
                name: "Side Repo".into(),
                description: String::new(),
                path: Some(repo.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();

        let parent = db
            .create_thread(CreateThreadReq {
                title: "Parent Feature".into(),
                slug: Some("parent-feature".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let parent_status = ensure_thread_worktree(&db, &parent)
            .unwrap()
            .expect("parent worktree");

        let (side, created) = db
            .create_or_get_side_thread(
                &parent.id,
                CreateSideThreadReq {
                    title: Some("Side Decision".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(created);

        let side_status = ensure_thread_worktree(&db, &side)
            .unwrap()
            .expect("side inherits worktree");

        assert_eq!(side_status.worktree_path, parent_status.worktree_path);
        assert_eq!(side_status.branch, parent_status.branch);
        assert_eq!(side_status.base_repo, parent_status.base_repo);

        // Verify only ONE clankers/* branch was created in the git repo.
        let branches = git_ok(&repo, &["branch", "--list", "clankers/*"]);
        assert_eq!(branches.lines().count(), 1);

        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn test_ahead_dirty_merge_and_conflict_handling() {
        let _env = ScopedWorktreesEnv::new("merge");
        let repo = make_temp_git_repo("merge-repo");
        let (db, db_dir) = make_test_db("merge");

        let proj = db
            .create_project(CreateProjectReq {
                name: "Merge Repo".into(),
                description: String::new(),
                path: Some(repo.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Add Feature".into(),
                slug: Some("add-feature".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let status = ensure_thread_worktree(&db, &thread)
            .unwrap()
            .expect("worktree created");
        let wt_dir = PathBuf::from(status.worktree_path.as_deref().unwrap());
        assert_eq!(status.ahead_count, 0);
        assert_eq!(status.dirty_count, 0);

        // Write uncommitted file -> dirty_count == 1 and merge refused with 409 Conflict.
        fs::write(wt_dir.join("feature.txt"), "feature v1\n").unwrap();
        let thread = db.get_thread(&thread.id).unwrap().unwrap();
        let dirty_status = get_worktree_status(&thread);
        assert_eq!(dirty_status.dirty_count, 1);
        assert_eq!(dirty_status.ahead_count, 0);

        let dirty_err = merge_thread_worktree(&db, &thread).unwrap_err();
        assert_eq!(dirty_err.0, StatusCode::CONFLICT);
        assert!(dirty_err.1.to_lowercase().contains("uncommitted"));

        // Commit file -> ahead_count == 1, dirty_count == 0.
        git_ok(&wt_dir, &["add", "feature.txt"]);
        git_ok(&wt_dir, &["commit", "-m", "feat: add feature.txt"]);
        let committed_status = get_worktree_status(&thread);
        assert_eq!(committed_status.ahead_count, 1);
        assert_eq!(committed_status.dirty_count, 0);

        // Clean merge -> succeeds, base repo now has feature.txt, ahead_count == 0.
        let merge_resp = merge_thread_worktree(&db, &thread).unwrap();
        assert!(merge_resp.ok);
        assert_eq!(merge_resp.base_branch, "main");
        assert_eq!(merge_resp.status.ahead_count, 0);
        assert_eq!(merge_resp.status.dirty_count, 0);
        assert_eq!(fs::read_to_string(repo.join("feature.txt")).unwrap(), "feature v1\n");

        // Create conflicting edits on both main and worktree branch -> merge fails with 409 and aborts cleanly.
        fs::write(repo.join("feature.txt"), "main divergent line\n").unwrap();
        git_ok(&repo, &["add", "feature.txt"]);
        git_ok(&repo, &["commit", "-m", "chore: update on main"]);

        fs::write(wt_dir.join("feature.txt"), "worktree divergent line\n").unwrap();
        git_ok(&wt_dir, &["add", "feature.txt"]);
        git_ok(&wt_dir, &["commit", "-m", "feat: conflicting change"]);

        let conflict_err = merge_thread_worktree(&db, &thread).unwrap_err();
        assert_eq!(conflict_err.0, StatusCode::CONFLICT);
        assert!(conflict_err.1.to_lowercase().contains("conflict"));
        // Base repo must be left clean after merge --abort.
        assert_eq!(count_dirty_files(&repo), 0);

        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn test_remove_worktree_clean_and_dirty_guard() {
        let _env = ScopedWorktreesEnv::new("remove");
        let repo = make_temp_git_repo("remove-repo");
        let (db, db_dir) = make_test_db("remove");

        let proj = db
            .create_project(CreateProjectReq {
                name: "Remove Repo".into(),
                description: String::new(),
                path: Some(repo.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Cleanup Test".into(),
                slug: Some("cleanup-test".into()),
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let status = ensure_thread_worktree(&db, &thread)
            .unwrap()
            .expect("worktree created");
        let wt_dir = PathBuf::from(status.worktree_path.as_deref().unwrap());
        assert!(wt_dir.exists());

        // Dirty worktree refuses non-forced removal with 409 Conflict.
        fs::write(wt_dir.join("uncommitted.txt"), "draft\n").unwrap();
        let thread = db.get_thread(&thread.id).unwrap().unwrap();
        let dirty_err = remove_thread_worktree(&db, &thread, false).unwrap_err();
        assert_eq!(dirty_err.0, StatusCode::CONFLICT);
        assert!(wt_dir.exists());

        // Clean up the file and remove cleanly.
        fs::remove_file(wt_dir.join("uncommitted.txt")).unwrap();
        let msg = remove_thread_worktree(&db, &thread, false).unwrap();
        assert!(msg.contains("Removed worktree"));
        assert!(!wt_dir.exists());

        let after = db.get_thread(&thread.id).unwrap().unwrap();
        assert_eq!(after.worktree_branch, None);
        assert_eq!(after.worktree_base_repo, None);
        assert_eq!(after.acp_working_dir.as_deref(), Some(repo.to_string_lossy().as_ref()));
        assert!(!get_worktree_status(&after).active);

        let _ = fs::remove_dir_all(&repo);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn test_non_git_and_empty_git_repo_graceful_none() {
        let _env = ScopedWorktreesEnv::new("nongit");
        let (db, db_dir) = make_test_db("nongit");

        // Plain non-git directory
        let plain_dir =
            std::env::temp_dir().join(format!("clankers-wt-plain-{}", Uuid::new_v4()));
        fs::create_dir_all(&plain_dir).unwrap();
        let plain_proj = db
            .create_project(CreateProjectReq {
                name: "Plain Dir".into(),
                description: String::new(),
                path: Some(plain_dir.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let t1 = db
            .create_thread(CreateThreadReq {
                title: "Plain".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![plain_proj.id],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert!(ensure_thread_worktree(&db, &t1).unwrap().is_none());
        assert!(!get_worktree_status(&t1).active);

        // Git repo with 0 commits (HEAD unborn)
        let empty_git =
            std::env::temp_dir().join(format!("clankers-wt-empty-git-{}", Uuid::new_v4()));
        fs::create_dir_all(&empty_git).unwrap();
        git_ok(&empty_git, &["init", "-b", "main"]);
        let empty_proj = db
            .create_project(CreateProjectReq {
                name: "Empty Git".into(),
                description: String::new(),
                path: Some(empty_git.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let t2 = db
            .create_thread(CreateThreadReq {
                title: "Empty Git Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![empty_proj.id],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert!(ensure_thread_worktree(&db, &t2).unwrap().is_none());

        let _ = fs::remove_dir_all(&plain_dir);
        let _ = fs::remove_dir_all(&empty_git);
        let _ = fs::remove_dir_all(&db_dir);
    }
}
