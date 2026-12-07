use crate::artifacts;
use crate::db::Database;
use axum::http::StatusCode;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const MAX_HUNK_SCAN_BYTES: usize = 256 * 1024;
const MAX_DIFF_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_FILES_TO_SCAN: usize = 60;
const MAX_FEATURE_GROUPS: usize = 6;
const MAX_KEY_FILES_GLOBAL: usize = 12;
const MAX_COMMITS_TO_SCAN: usize = 40;
const MAX_FILE_COMMITS: usize = 20;
const MAX_PER_COMMIT_DIFF_BYTES: usize = 64 * 1024;
const EMPTY_TREE_HASH: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideRoot {
    pub label: String,
    pub path: String,
    pub source: String,
    pub is_git_repo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideThreadContext {
    pub thread_id: String,
    pub slug: String,
    pub title: String,
    pub goal: Option<String>,
    pub stage: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideFileItem {
    pub path: String,
    pub status: String,
    pub role: String,
    pub group_id: String,
    pub group_title: String,
    pub importance: String,
    pub focus_tier: String,
    pub score: u32,
    pub additions: u64,
    pub deletions: u64,
    pub is_test: bool,
    pub is_generated: bool,
    pub key_hunk_count: usize,
    pub total_hunk_count: usize,
    pub commit_count: usize,
    pub key_commit_count: usize,
    pub key_changes: Vec<String>,
    pub reason: String,
    pub signals: Vec<String>,
    pub symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideFeatureGroup {
    pub id: String,
    pub title: String,
    pub description: String,
    pub summary: String,
    pub explanation: String,
    pub kind: String,
    pub file_count: usize,
    pub key_file_count: usize,
    pub high_impact_count: usize,
    pub additions: u64,
    pub deletions: u64,
    pub files: Vec<PrGuideFileItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideSummary {
    pub total_files: usize,
    pub key_files: usize,
    pub important_files: usize,
    pub total_additions: u64,
    pub total_deletions: u64,
    pub implementation_additions: u64,
    pub implementation_deletions: u64,
    pub review_minutes: u32,
    pub focused_review_minutes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideCommitItem {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub committed_at: String,
    pub category: String,
    pub importance: String,
    pub file_count: usize,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideResponse {
    pub roots: Vec<PrGuideRoot>,
    pub active_root: Option<String>,
    pub repo_name: String,
    pub is_git_repo: bool,
    pub branch: String,
    pub base_ref: Option<String>,
    pub requested_mode: String,
    pub effective_mode: String,
    pub dirty_count: usize,
    pub thread_context: Option<PrGuideThreadContext>,
    pub overview: String,
    pub summary: PrGuideSummary,
    pub must_review: Vec<PrGuideFileItem>,
    pub groups: Vec<PrGuideFeatureGroup>,
    pub commits: Vec<PrGuideCommitItem>,
    pub generated_at: String,
    #[serde(default)]
    pub guide_doc: Option<crate::guide_store::GuideDocState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideHunkItem {
    pub index: usize,
    pub header: String,
    pub context: String,
    pub old_start: u32,
    pub new_start: u32,
    pub line_count: usize,
    pub additions: usize,
    pub deletions: usize,
    pub importance: String,
    pub score: u32,
    pub category: String,
    pub reason: String,
    pub diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideFileCommit {
    pub sha: String,
    pub short_sha: String,
    pub subject: String,
    pub committed_at: String,
    pub category: String,
    pub importance: String,
    pub additions: u64,
    pub deletions: u64,
    pub diff: String,
    pub hunks: Vec<PrGuideHunkItem>,
    pub key_hunk_count: usize,
    pub total_hunk_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrGuideDiffResponse {
    pub path: String,
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    pub diff: String,
    pub truncated: bool,
    pub hunks: Vec<PrGuideHunkItem>,
    pub key_hunk_count: usize,
    pub total_hunk_count: usize,
    pub commits: Vec<PrGuideFileCommit>,
    pub key_commit_count: usize,
    pub total_commit_count: usize,
}

#[derive(Debug, Clone)]
struct RawChangedFile {
    path: String,
    status: String,
    additions: u64,
    deletions: u64,
}

#[derive(Debug, Clone)]
struct SpecFeatureSection {
    id: String,
    title: String,
    body_summary: String,
    tokens: HashMap<String, u32>,
}

#[derive(Debug, Clone)]
struct AnalyzedFile {
    item: PrGuideFileItem,
    stem_tokens: Vec<String>,
    stem_bigrams: Vec<String>,
    dir_tokens: Vec<String>,
    weights: HashMap<String, u32>,
    is_shared_wiring: bool,
}

fn run_git(repo_path: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("-C")
        .arg(repo_path)
        .arg("-c")
        .arg("core.quotepath=false")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run git: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("git exited with status {}", output.status)
        } else {
            stderr
        })
    }
}

fn run_git_string(repo_path: &Path, args: &[&str]) -> Result<String, String> {
    let bytes = run_git(repo_path, args)?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

fn git_toplevel(dir: &Path) -> Option<PathBuf> {
    if !dir.exists() {
        return None;
    }
    let out = run_git_string(dir, &["rev-parse", "--show-toplevel"]).ok()?;
    if out.is_empty() {
        return None;
    }
    let p = PathBuf::from(&out);
    Some(fs::canonicalize(&p).unwrap_or(p))
}

pub fn is_git_repo_dir(dir: &Path) -> bool {
    git_toplevel(dir).is_some()
}

pub fn current_git_workspace_root() -> Option<PathBuf> {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| git_toplevel(&cwd))
}

fn dir_display_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

pub fn resolve_pr_guide_roots(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
) -> Vec<PrGuideRoot> {
    let mut allowed = artifacts::resolve_allowed_workspace_roots(db, scope_type, scope_id);
    if scope_type == "thread" {
        // Put thread.acp_working_dir (e.g. isolated git worktree) first before thread.projects
        // so Guide diffs the thread's isolated worktree branch by default.
        allowed.sort_by_key(|r| if r.source == "acp_working_dir" { 0 } else { 1 });
    }
    let mut roots: Vec<PrGuideRoot> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    for r in allowed {
        let raw_path = PathBuf::from(&r.path);
        if let Some(toplevel) = git_toplevel(&raw_path) {
            if seen.insert(toplevel.clone()) {
                let label = if r.label.trim().is_empty()
                    || r.label == "Default Workspace"
                    || r.label == "Thread Workspace"
                    || r.label == "Parent Workspace"
                {
                    dir_display_name(&toplevel)
                } else {
                    r.label
                };
                roots.push(PrGuideRoot {
                    label,
                    path: toplevel.to_string_lossy().to_string(),
                    source: r.source,
                    is_git_repo: true,
                });
            }
        } else {
            let canon = fs::canonicalize(&raw_path).unwrap_or(raw_path);
            if seen.insert(canon.clone()) {
                roots.push(PrGuideRoot {
                    label: r.label,
                    path: canon.to_string_lossy().to_string(),
                    source: r.source,
                    is_git_repo: false,
                });
            }
        }
    }

    if !roots.iter().any(|r| r.is_git_repo) {
        if let Some(toplevel) = current_git_workspace_root() {
            if seen.insert(toplevel.clone()) {
                roots.insert(
                    0,
                    PrGuideRoot {
                        label: dir_display_name(&toplevel),
                        path: toplevel.to_string_lossy().to_string(),
                        source: "current_workspace".to_string(),
                        is_git_repo: true,
                    },
                );
            }
        }
    }

    roots
}

fn normalize_requested_mode(mode: Option<&str>) -> Result<String, (StatusCode, String)> {
    let m = mode.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("auto");
    match m {
        "auto" | "working_tree" | "branch" => Ok(m.to_string()),
        other => Err((
            StatusCode::BAD_REQUEST,
            format!("Invalid mode '{other}'. Expected one of: auto, working_tree, branch."),
        )),
    }
}

fn select_allowed_root<'a>(
    roots: &'a [PrGuideRoot],
    requested_root: Option<&str>,
) -> Result<Option<&'a PrGuideRoot>, (StatusCode, String)> {
    let Some(req) = requested_root.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(roots
            .iter()
            .find(|r| r.is_git_repo)
            .or_else(|| roots.first()));
    };

    let req_path = PathBuf::from(req);
    let req_canon = fs::canonicalize(&req_path).map_err(|_| {
        (
            StatusCode::FORBIDDEN,
            "Requested root is not an accessible allowed workspace root.".to_string(),
        )
    })?;
    let req_toplevel = git_toplevel(&req_canon);

    for root in roots {
        let root_path = PathBuf::from(&root.path);
        let root_canon = fs::canonicalize(&root_path).unwrap_or(root_path);
        if req_canon == root_canon {
            return Ok(Some(root));
        }
        if root.is_git_repo {
            if let Some(ref tl) = req_toplevel {
                if *tl == root_canon && req_canon.starts_with(&root_canon) {
                    return Ok(Some(root));
                }
            }
        }
    }

    Err((
        StatusCode::FORBIDDEN,
        "Requested root is not in the allowed workspace roots.".to_string(),
    ))
}

pub fn validate_repo_relative_path(raw: &str) -> Result<String, (StatusCode, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Query parameter 'path' cannot be empty.".to_string(),
        ));
    }
    if trimmed.contains('\0') {
        return Err((
            StatusCode::BAD_REQUEST,
            "Invalid path: null bytes are not allowed.".to_string(),
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err((
            StatusCode::BAD_REQUEST,
            "Path must be repository-relative (no leading slash).".to_string(),
        ));
    }
    let normalized = trimmed.replace('\\', "/");
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Invalid path: directory traversal is not allowed.".to_string(),
                ));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    if normalized
        .split('/')
        .any(|seg| seg == ".." || seg == ".git")
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Invalid path: forbidden path segment.".to_string(),
        ));
    }
    Ok(normalized)
}

fn ensure_path_inside_repo(repo_path: &Path, rel_path: &str) -> Result<(), (StatusCode, String)> {
    let repo_canon = fs::canonicalize(repo_path).unwrap_or_else(|_| repo_path.to_path_buf());
    let candidate = repo_path.join(rel_path);
    if candidate.exists() {
        let cand_canon = fs::canonicalize(&candidate).map_err(|e| {
            (
                StatusCode::FORBIDDEN,
                format!("Unable to resolve file path: {e}"),
            )
        })?;
        if !cand_canon.starts_with(&repo_canon) {
            return Err((
                StatusCode::FORBIDDEN,
                "Path resolves outside the repository root.".to_string(),
            ));
        }
    }
    Ok(())
}

fn detect_git_state(repo_path: &Path) -> (bool, String, Option<String>, usize) {
    let has_head = run_git(repo_path, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();

    let branch = if has_head {
        match run_git_string(repo_path, &["rev-parse", "--abbrev-ref", "HEAD"]) {
            Ok(b) if !b.is_empty() && b != "HEAD" => b,
            _ => run_git_string(repo_path, &["rev-parse", "--short", "HEAD"])
                .unwrap_or_else(|_| "HEAD".to_string()),
        }
    } else {
        run_git_string(repo_path, &["symbolic-ref", "--short", "HEAD"])
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "main".to_string())
    };

    let base_ref = if has_head {
        let candidates = ["origin/main", "main", "origin/master", "master", "HEAD~1"];
        let mut fallback_same_branch: Option<String> = None;
        let mut chosen: Option<String> = None;
        for cand in candidates {
            let verify_arg = format!("{cand}^{{commit}}");
            if run_git(repo_path, &["rev-parse", "--verify", "--quiet", &verify_arg]).is_ok() {
                if cand == branch {
                    if fallback_same_branch.is_none() {
                        fallback_same_branch = Some(cand.to_string());
                    }
                    continue;
                }
                chosen = Some(cand.to_string());
                break;
            }
        }
        chosen.or(fallback_same_branch)
    } else {
        None
    };

    let dirty_count = run_git(repo_path, &["status", "--porcelain=v1", "-uall"])
        .map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count()
        })
        .unwrap_or(0);

    (has_head, branch, base_ref, dirty_count)
}

fn parse_numstat_z(bytes: &[u8]) -> HashMap<String, (u64, u64)> {
    let mut out = HashMap::new();
    let parts: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut i = 0;
    while i < parts.len() {
        let part = parts[i];
        if part.is_empty() {
            i += 1;
            continue;
        }
        let s = String::from_utf8_lossy(part);
        let mut cols = s.splitn(3, '\t');
        let add_s = cols.next().unwrap_or("0");
        let del_s = cols.next().unwrap_or("0");
        let path_s = cols.next().unwrap_or("");
        let additions = add_s.parse::<u64>().unwrap_or(0);
        let deletions = del_s.parse::<u64>().unwrap_or(0);
        if path_s.is_empty() {
            if i + 2 < parts.len() {
                let new_path = String::from_utf8_lossy(parts[i + 2]).to_string();
                if !new_path.is_empty() {
                    out.insert(new_path, (additions, deletions));
                }
                i += 3;
                continue;
            }
        } else {
            out.insert(path_s.to_string(), (additions, deletions));
        }
        i += 1;
    }
    out
}

fn parse_name_status_z(bytes: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let parts: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut i = 0;
    while i < parts.len() {
        let code_bytes = parts[i];
        if code_bytes.is_empty() {
            i += 1;
            continue;
        }
        let code = String::from_utf8_lossy(code_bytes);
        let first = code.chars().next().unwrap_or('M');
        if first == 'R' || first == 'C' {
            if i + 2 < parts.len() {
                let new_path = String::from_utf8_lossy(parts[i + 2]).to_string();
                let status = if first == 'R' { "renamed" } else { "added" };
                if !new_path.is_empty() {
                    out.push((new_path, status.to_string()));
                }
                i += 3;
                continue;
            }
        } else if i + 1 < parts.len() {
            let path = String::from_utf8_lossy(parts[i + 1]).to_string();
            let status = match first {
                'A' => "added",
                'D' => "deleted",
                'R' => "renamed",
                _ => "modified",
            };
            if !path.is_empty() {
                out.push((path, status.to_string()));
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

fn read_bounded_text(path: &Path, max_bytes: usize) -> Option<(String, bool)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes + 1];
    let mut total = 0usize;
    while total < buf.len() {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => return None,
        }
    }
    let truncated = total > max_bytes;
    let slice = &buf[..total.min(max_bytes)];
    let check_len = slice.len().min(8192);
    if slice[..check_len].contains(&0u8) {
        return None;
    }
    Some((String::from_utf8_lossy(slice).to_string(), truncated))
}

fn list_untracked_files(repo_path: &Path) -> Vec<String> {
    let Ok(bytes) = run_git(repo_path, &["ls-files", "--others", "--exclude-standard", "-z"])
    else {
        return Vec::new();
    };
    bytes
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).to_string())
        .collect()
}

fn resolve_diff_base_target(
    repo_path: &Path,
    effective_mode: &str,
    has_head: bool,
    base_ref: Option<&str>,
) -> Option<String> {
    if !has_head {
        return None;
    }
    if effective_mode == "branch" {
        if let Some(base) = base_ref {
            if let Ok(mb) = run_git_string(repo_path, &["merge-base", base, "HEAD"]) {
                if !mb.is_empty() {
                    return Some(mb);
                }
            }
            return Some(base.to_string());
        }
        return Some(EMPTY_TREE_HASH.to_string());
    }
    Some("HEAD".to_string())
}

fn collect_changed_files(
    repo_path: &Path,
    diff_target: Option<&str>,
) -> Vec<RawChangedFile> {
    let mut by_path: HashMap<String, RawChangedFile> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    if let Some(target) = diff_target {
        let numstat = run_git(repo_path, &["diff", "--numstat", "-z", "-M", target])
            .map(|b| parse_numstat_z(&b))
            .unwrap_or_default();
        let statuses = run_git(repo_path, &["diff", "--name-status", "-z", "-M", target])
            .map(|b| parse_name_status_z(&b))
            .unwrap_or_default();

        for (path, status) in statuses {
            let (additions, deletions) = numstat.get(&path).copied().unwrap_or((0, 0));
            if !by_path.contains_key(&path) {
                order.push(path.clone());
            }
            by_path.insert(
                path.clone(),
                RawChangedFile {
                    path,
                    status,
                    additions,
                    deletions,
                },
            );
        }
        for (path, (additions, deletions)) in numstat {
            if !by_path.contains_key(&path) {
                order.push(path.clone());
                by_path.insert(
                    path.clone(),
                    RawChangedFile {
                        path,
                        status: "modified".to_string(),
                        additions,
                        deletions,
                    },
                );
            }
        }
    } else {
        let numstat = run_git(repo_path, &["diff", "--numstat", "-z", "-M", "--cached"])
            .map(|b| parse_numstat_z(&b))
            .unwrap_or_default();
        let statuses = run_git(repo_path, &["diff", "--name-status", "-z", "-M", "--cached"])
            .map(|b| parse_name_status_z(&b))
            .unwrap_or_default();
        for (path, status) in statuses {
            let (additions, deletions) = numstat.get(&path).copied().unwrap_or((0, 0));
            if !by_path.contains_key(&path) {
                order.push(path.clone());
            }
            by_path.insert(
                path.clone(),
                RawChangedFile {
                    path,
                    status,
                    additions,
                    deletions,
                },
            );
        }
    }

    for rel_path in list_untracked_files(repo_path) {
        if by_path.contains_key(&rel_path) {
            continue;
        }
        let full_path = repo_path.join(&rel_path);
        let Some((text, _)) = read_bounded_text(&full_path, MAX_HUNK_SCAN_BYTES) else {
            continue;
        };
        let additions = text.lines().count() as u64;
        order.push(rel_path.clone());
        by_path.insert(
            rel_path.clone(),
            RawChangedFile {
                path: rel_path,
                status: "untracked".to_string(),
                additions,
                deletions: 0,
            },
        );
    }

    order
        .into_iter()
        .filter_map(|p| by_path.remove(&p))
        .collect()
}

fn read_untracked_diff_for_scan(repo_path: &Path, rel_path: &str) -> String {
    read_bounded_text(&repo_path.join(rel_path), MAX_HUNK_SCAN_BYTES)
        .map(|(text, _)| {
            let mut out = String::with_capacity(text.len().min(MAX_HUNK_SCAN_BYTES));
            for line in text.lines() {
                if out.len() + line.len() + 2 > MAX_HUNK_SCAN_BYTES {
                    break;
                }
                out.push('+');
                out.push_str(line);
                out.push('\n');
            }
            out
        })
        .unwrap_or_default()
}

fn extract_section_path(section: &str) -> Option<String> {
    let mut from_minus: Option<&str> = None;
    let mut from_rename: Option<&str> = None;
    for line in section.lines().take(12) {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            return Some(rest.trim_end_matches('\t').to_string());
        }
        if let Some(rest) = line.strip_prefix("--- a/") {
            from_minus = Some(rest.trim_end_matches('\t'));
        } else if let Some(rest) = line.strip_prefix("rename to ") {
            from_rename = Some(rest.trim());
        }
    }
    if let Some(p) = from_rename.or(from_minus) {
        return Some(p.to_string());
    }
    let first = section.lines().next()?;
    first.rsplit_once(" b/").map(|(_, b)| b.to_string())
}

fn fetch_tracked_diffs_batch(
    repo_path: &Path,
    diff_target: Option<&str>,
    paths: &[&str],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if paths.is_empty() {
        return out;
    }
    let mut args: Vec<&str> = vec!["diff", "-M", "--unified=1", "--no-color"];
    if let Some(target) = diff_target {
        args.push(target);
    } else {
        args.push("--cached");
    }
    args.push("--");
    args.extend_from_slice(paths);

    let Ok(bytes) = run_git(repo_path, &args) else {
        return out;
    };
    let full = String::from_utf8_lossy(&bytes);
    let mut start = 0usize;
    let mut found_any = full.starts_with("diff --git ");
    let mut record = |section: &str| {
        if let Some(path) = extract_section_path(section) {
            let mut limit = section.len().min(MAX_HUNK_SCAN_BYTES);
            while limit > 0 && !section.is_char_boundary(limit) {
                limit -= 1;
            }
            out.insert(path, section[..limit].to_string());
        }
    };
    for (idx, _) in full.match_indices("\ndiff --git ") {
        if found_any {
            record(&full[start..idx]);
        }
        start = idx + 1;
        found_any = true;
    }
    if found_any && start < full.len() {
        record(&full[start..]);
    }
    out
}

// ============================================================================
// Symbol Extraction & Technical Role Classification
// ============================================================================

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn extract_ident_after(line: &str, keyword: &str) -> Option<String> {
    let idx = line.find(keyword)?;
    if idx > 0 {
        let prev = line[..idx].chars().next_back()?;
        if is_ident_char(prev) {
            return None;
        }
    }
    let rest = line[idx + keyword.len()..].trim_start();
    let ident: String = rest.chars().take_while(|&c| is_ident_char(c)).collect();
    if ident.len() < 2
        || ident.chars().next().is_some_and(|c| c.is_ascii_digit())
        || matches!(
            ident.as_str(),
            "if" | "for" | "while" | "match" | "return" | "let" | "const" | "var" | "new" | "from"
        )
    {
        return None;
    }
    Some(ident)
}

fn extract_sql_table_name(line: &str, prefix: &str) -> Option<String> {
    let upper = line.to_ascii_uppercase();
    let idx = upper.find(prefix)?;
    let mut rest = line[idx + prefix.len()..].trim_start();
    let rest_upper = rest.to_ascii_uppercase();
    if rest_upper.starts_with("IF NOT EXISTS") {
        rest = rest[13..].trim_start();
    }
    let cleaned = rest.trim_start_matches(|c| c == '"' || c == '`' || c == '[');
    let ident: String = cleaned.chars().take_while(|&c| is_ident_char(c)).collect();
    if ident.len() >= 2 {
        Some(ident)
    } else {
        None
    }
}

pub fn extract_symbols_from_diff(diff_text: &str) -> Vec<String> {
    let mut symbols: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let push_sym = |sym: String, symbols: &mut Vec<String>, seen: &mut HashSet<String>| {
        if symbols.len() < 3 && seen.insert(sym.clone()) {
            symbols.push(sym);
        }
    };

    for raw_line in diff_text.lines() {
        if symbols.len() >= 3 {
            break;
        }
        let candidate = if let Some(rest) = raw_line.strip_prefix('+') {
            if rest.starts_with("++") {
                continue;
            }
            rest.trim()
        } else if raw_line.starts_with("@@") {
            match raw_line.split("@@").nth(2) {
                Some(ctx) => ctx.trim(),
                None => continue,
            }
        } else {
            continue;
        };

        if candidate.is_empty()
            || candidate.starts_with("//")
            || candidate.starts_with('#')
            || candidate.starts_with('*')
        {
            continue;
        }

        if let Some(tbl) = extract_sql_table_name(candidate, "CREATE TABLE ")
            .or_else(|| extract_sql_table_name(candidate, "ALTER TABLE "))
        {
            push_sym(tbl, &mut symbols, &mut seen);
            continue;
        }

        for kw in [
            "pub async fn ",
            "pub fn ",
            "async fn ",
            "fn ",
            "pub struct ",
            "struct ",
            "pub enum ",
            "enum ",
            "pub trait ",
            "trait ",
            "export async function ",
            "export function ",
            "async function ",
            "function ",
            "export interface ",
            "interface ",
            "export type ",
            "export class ",
            "class ",
        ] {
            if let Some(sym) = extract_ident_after(candidate, kw) {
                push_sym(sym, &mut symbols, &mut seen);
                break;
            }
        }
    }

    symbols
}

fn is_test_path(lower: &str) -> bool {
    let file_name = lower.rsplit('/').next().unwrap_or(lower);
    lower.contains("/__tests__/")
        || lower.contains("/tests/")
        || lower.starts_with("tests/")
        || lower.contains("/fixtures/")
        || lower.contains("/__fixtures__/")
        || file_name.contains(".test.")
        || file_name.contains(".spec.")
        || file_name.contains("_test.")
        || file_name.starts_with("test_")
}

fn is_generated_path(lower: &str) -> bool {
    let file_name = lower.rsplit('/').next().unwrap_or(lower);
    lower.ends_with(".lock")
        || lower.ends_with(".lockb")
        || matches!(
            file_name,
            "package-lock.json"
                | "cargo.lock"
                | "bun.lock"
                | "bun.lockb"
                | "yarn.lock"
                | "pnpm-lock.yaml"
        )
        || file_name.ends_with(".min.js")
        || file_name.ends_with(".min.css")
        || file_name.contains(".generated.")
        || file_name.contains(".pb.")
}

fn is_docs_path(lower: &str) -> bool {
    lower.ends_with(".md")
        || lower.ends_with(".mdx")
        || lower.ends_with(".txt")
        || lower.ends_with(".rst")
        || lower.starts_with("docs/")
        || lower.contains("/docs/")
}

fn is_pure_config_path(lower: &str) -> bool {
    let file_name = lower.rsplit('/').next().unwrap_or(lower);
    file_name == ".gitignore"
        || file_name == ".gitattributes"
        || file_name == ".editorconfig"
        || file_name == ".npmrc"
        || file_name == ".prettierrc"
        || file_name.starts_with(".env")
        || matches!(
            file_name,
            "cargo.toml"
                | "cargo.lock"
                | "package.json"
                | "package-lock.json"
                | "bun.lock"
                | "bun.lockb"
                | "yarn.lock"
                | "pnpm-lock.yaml"
                | "tsconfig.json"
                | "vite.config.ts"
                | "vite.config.js"
                | "svelte.config.js"
                | "svelte.config.ts"
        )
        || (lower.ends_with(".toml") && !lower.contains("test"))
        || (lower.ends_with(".yaml") || lower.ends_with(".yml"))
            && !lower.contains("openapi")
            && !lower.contains("swagger")
}

pub fn classify_file_role(path: &str, diff_text: &str) -> &'static str {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);

    if is_test_path(&lower) {
        return "test";
    }
    if is_docs_path(&lower) {
        return "docs";
    }
    if is_pure_config_path(&lower) {
        return "config";
    }

    if matches!(
        file_name,
        "routes.rs" | "models.rs" | "api.ts" | "types.ts" | "schema.json" | "openapi.yaml" | "openapi.json"
    ) || lower.ends_with(".proto")
        || lower.ends_with(".graphql")
        || lower.contains("/contracts/")
        || lower.contains("/routes/")
        || lower.contains("/handlers/")
        || lower.contains("openapi")
        || lower.contains("swagger")
    {
        return "api";
    }

    if file_name == "db.rs"
        || lower.ends_with(".sql")
        || lower.contains("/migrations/")
        || lower.contains("migration")
        || lower.contains("prisma/schema")
        || lower.contains("/database/")
    {
        return "database";
    }

    if lower.contains("auth")
        || lower.contains("security")
        || lower.contains("crypto")
        || lower.contains("vault")
        || lower.contains("permission")
        || lower.contains("cors")
        || matches!(file_name, "main.cjs" | "preload.cjs")
    {
        return "security";
    }

    if matches!(file_name, "integrations.rs" | "llm.rs" | "macos.rs")
        || lower.contains("integration")
        || lower.contains("oauth")
        || lower.contains("webhook")
        || lower.contains("provider")
        || lower.contains("mcp")
        || lower.contains("slack")
    {
        return "integration";
    }

    if matches!(
        file_name,
        "pr_guide.rs"
            | "orchestrator.rs"
            | "runs.rs"
            | "scheduler.rs"
            | "computer.rs"
            | "artifacts.rs"
            | "diff.ts"
            | "navigation.svelte.ts"
            | "markdown.ts"
            | "app.svelte.ts"
    ) {
        return "logic";
    }

    if lower.ends_with(".svelte")
        || lower.ends_with(".css")
        || lower.ends_with(".scss")
        || lower.ends_with(".html")
        || lower.ends_with(".tsx")
        || lower.ends_with(".jsx")
        || lower.ends_with(".vue")
        || lower.ends_with(".svg")
        || lower.contains("/components/")
        || lower.contains("/views/")
        || lower.contains("/styles/")
    {
        return "ui";
    }

    if !diff_text.is_empty() {
        let upper = diff_text.to_ascii_uppercase();
        if upper.contains("CREATE TABLE")
            || upper.contains("ALTER TABLE")
            || upper.contains("DROP TABLE")
            || diff_text.contains("rusqlite")
        {
            return "database";
        }
        if diff_text.contains("check_auth_token")
            || diff_text.contains("CorsLayer")
            || diff_text.contains("encrypt_secret")
            || diff_text.contains("decrypt_secret")
            || diff_text.contains("StatusCode::UNAUTHORIZED")
            || diff_text.contains("StatusCode::FORBIDDEN")
        {
            return "security";
        }
        if diff_text.contains(".route(")
            || diff_text.contains("export interface ")
            || diff_text.contains("export type ")
        {
            return "api";
        }
        if diff_text.contains("jsonrpc")
            || diff_text.contains("webhook")
            || diff_text.contains("OAuth")
        {
            return "integration";
        }
    }

    if lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".js")
        || lower.ends_with(".mjs")
        || lower.ends_with(".cjs")
        || lower.ends_with(".py")
        || lower.ends_with(".go")
    {
        "logic"
    } else {
        "config"
    }
}

fn importance_for_score(score: u32) -> &'static str {
    if score >= 115 {
        "critical"
    } else if score >= 90 {
        "high"
    } else if score >= 65 {
        "medium"
    } else {
        "low"
    }
}

fn build_file_reason(
    status: &str,
    role: &str,
    signals: &[String],
    symbols: &[String],
    additions: u64,
    deletions: u64,
) -> String {
    let verb = match status {
        "added" | "untracked" => "Adds",
        "deleted" => "Removes",
        "renamed" => "Renames & updates",
        _ => "Updates",
    };

    let subject = match role {
        "api" => "API routes & data contracts",
        "database" => {
            if signals.iter().any(|s| s == "Schema/migration change") {
                "database schema & persistence"
            } else {
                "database queries & persistence"
            }
        }
        "security" => "auth, validation & security guards",
        "integration" => "external integrations & adapters",
        "logic" => {
            if signals.iter().any(|s| s == "Concurrency/state handling") {
                "core state & async logic"
            } else {
                "core application logic"
            }
        }
        "ui" => "UI components & layout",
        "test" => "automated tests",
        "config" => "configuration & manifest settings",
        _ => "documentation & notes",
    };

    if !symbols.is_empty() {
        format!("{verb} {subject} ({})", symbols.join(", "))
    } else {
        format!("{verb} {subject} (+{additions}/-{deletions})")
    }
}

pub fn score_and_classify_file(
    path: &str,
    status: &str,
    additions: u64,
    deletions: u64,
    diff_text: &str,
) -> PrGuideFileItem {
    let role = classify_file_role(path, diff_text);
    let symbols = extract_symbols_from_diff(diff_text);
    let mut signals: Vec<String> = Vec::new();
    let mut score: u32 = match role {
        "api" | "database" | "security" => 95,
        "integration" => 85,
        "logic" => 80,
        "config" => 65,
        "ui" => 60,
        _ => 40,
    };

    match status {
        "added" | "untracked" => score += 8,
        "deleted" => score += 10,
        "renamed" => score += 5,
        _ => {}
    }

    let churn = additions + deletions;
    if churn >= 250 {
        score += 22;
    } else if churn >= 100 {
        score += 16;
    } else if churn >= 40 {
        score += 10;
    } else if churn >= 15 {
        score += 5;
    }

    if !diff_text.is_empty() {
        let upper = diff_text.to_ascii_uppercase();
        if role == "database"
            && (upper.contains("CREATE TABLE")
                || upper.contains("ALTER TABLE")
                || upper.contains("DROP TABLE")
                || upper.contains("CREATE INDEX"))
        {
            score += 20;
            signals.push("Schema/migration change".to_string());
        }
        if role == "api"
            && (diff_text.contains(".route(")
                || diff_text.contains("export interface ")
                || diff_text.contains("export type ")
                || diff_text.contains("pub struct ")
                || diff_text.contains("pub fn "))
        {
            score += 15;
            signals.push("API/schema change".to_string());
        }
        if diff_text.contains("check_auth_token")
            || diff_text.contains("StatusCode::FORBIDDEN")
            || diff_text.contains("StatusCode::UNAUTHORIZED")
            || diff_text.contains("CorsLayer")
            || diff_text.contains("encrypt_secret")
            || diff_text.contains("decrypt_secret")
            || diff_text.contains("kill_on_drop")
            || diff_text.contains("traversal")
        {
            score += 15;
            signals.push("Auth/security logic".to_string());
        }
        if diff_text.contains("spawn_blocking")
            || diff_text.contains("tokio::spawn")
            || diff_text.contains("RwLock")
            || diff_text.contains("Mutex")
            || diff_text.contains("JoinSet")
            || diff_text.contains(".transaction()")
        {
            score += 10;
            signals.push("Concurrency/state handling".to_string());
        }
        if diff_text.contains("StatusCode::BAD_REQUEST")
            || diff_text.contains("StatusCode::CONFLICT")
            || diff_text.contains("StatusCode::NOT_FOUND")
        {
            score += 6;
            signals.push("Validation/error handling".to_string());
        }
    }

    if matches!(status, "added" | "untracked")
        && additions >= 50
        && !matches!(role, "test" | "docs")
    {
        score += 8;
        signals.push("New module".to_string());
    }

    let hunks = parse_and_score_hunks(path, role, diff_text);
    let total_hunk_count = hunks.len();
    let key_hunks: Vec<&PrGuideHunkItem> =
        hunks.iter().filter(|h| h.importance == "key").collect();
    let key_hunk_count = key_hunks.len();

    let mut ranked_key_hunks = key_hunks;
    ranked_key_hunks.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
    let mut key_changes: Vec<String> = Vec::new();
    for h in ranked_key_hunks {
        if !key_changes.iter().any(|existing| existing == &h.reason) {
            key_changes.push(h.reason.clone());
            if key_changes.len() >= 3 {
                break;
            }
        }
    }

    if !diff_text.is_empty() && total_hunk_count > 0 {
        if key_hunk_count == 0 && !matches!(role, "test" | "docs") {
            score = score.saturating_sub(28);
        } else {
            let high_sec_or_schema = hunks
                .iter()
                .filter(|h| {
                    h.importance == "key" && matches!(h.category.as_str(), "security" | "schema" | "api")
                })
                .count();
            if high_sec_or_schema > 0 {
                score += (high_sec_or_schema.min(3) as u32) * 4;
            }
        }
    }

    let score = score.min(150);
    let importance = importance_for_score(score).to_string();
    let reason = build_file_reason(status, role, &signals, &symbols, additions, deletions);

    let lower_path = path.replace('\\', "/").to_ascii_lowercase();
    let is_test = is_test_path(&lower_path);
    let is_generated = is_generated_path(&lower_path);
    let focus_tier = if !is_test
        && !is_generated
        && !matches!(role, "docs" | "config")
        && !lower_path.ends_with(".css")
        && !lower_path.ends_with(".scss")
        && score >= 70
        && (diff_text.is_empty() || key_hunk_count > 0)
    {
        "key"
    } else {
        "supporting"
    }
    .to_string();

    PrGuideFileItem {
        path: path.to_string(),
        status: status.to_string(),
        role: role.to_string(),
        group_id: String::new(),
        group_title: String::new(),
        importance,
        focus_tier,
        score,
        additions,
        deletions,
        is_test,
        is_generated,
        key_hunk_count,
        total_hunk_count,
        commit_count: 0,
        key_commit_count: 0,
        key_changes,
        reason,
        signals,
        symbols,
    }
}

// ============================================================================
// Granular Hunk Splitting & Scoring
// ============================================================================

#[derive(Debug, Clone)]
struct RawParsedHunk {
    header: String,
    context: String,
    old_start: u32,
    new_start: u32,
    lines: Vec<String>,
}

fn parse_hunk_header_coords(line: &str) -> Option<(u32, u32, String, String)> {
    if !line.starts_with("@@") {
        return None;
    }
    let second_at = line[2..].find("@@")? + 2;
    let header_core = &line[2..second_at].trim();
    let context = line[second_at + 2..].trim().to_string();

    let mut old_start: Option<u32> = None;
    let mut new_start: Option<u32> = None;
    for part in header_core.split_whitespace() {
        if let Some(rest) = part.strip_prefix('-') {
            let num = rest.split(',').next().unwrap_or("");
            old_start = num.parse::<u32>().ok();
        } else if let Some(rest) = part.strip_prefix('+') {
            let num = rest.split(',').next().unwrap_or("");
            new_start = num.parse::<u32>().ok();
        }
    }
    let header = line[..=second_at + 1].trim().to_string();
    Some((old_start?, new_start?, header, context))
}

fn is_diff_preamble_line(line: &str) -> bool {
    line.starts_with("diff --git ")
        || line.starts_with("index ")
        || line.starts_with("--- ")
        || line.starts_with("+++ ")
        || line.starts_with("new file mode ")
        || line.starts_with("deleted file mode ")
        || line.starts_with("old mode ")
        || line.starts_with("new mode ")
        || line.starts_with("similarity index ")
        || line.starts_with("rename from ")
        || line.starts_with("rename to ")
        || line.starts_with("copy from ")
        || line.starts_with("copy to ")
}

fn parse_raw_unified_hunks(diff_text: &str) -> Vec<RawParsedHunk> {
    let mut out: Vec<RawParsedHunk> = Vec::new();
    let mut current: Option<RawParsedHunk> = None;

    for raw_line in diff_text.lines() {
        if raw_line.starts_with("\\ No newline at end of file") {
            continue;
        }
        if let Some((old_start, new_start, header, context)) = parse_hunk_header_coords(raw_line) {
            if let Some(prev) = current.take() {
                if !prev.lines.is_empty() {
                    out.push(prev);
                }
            }
            current = Some(RawParsedHunk {
                header,
                context,
                old_start,
                new_start,
                lines: Vec::new(),
            });
            continue;
        }

        if current.is_none() {
            if is_diff_preamble_line(raw_line) {
                continue;
            }
            if raw_line.starts_with('+') || raw_line.starts_with('-') || raw_line.starts_with(' ') {
                current = Some(RawParsedHunk {
                    header: "@@ -0,0 +1,1 @@".to_string(),
                    context: String::new(),
                    old_start: 0,
                    new_start: 1,
                    lines: Vec::new(),
                });
            } else {
                continue;
            }
        }

        if let Some(ref mut cur) = current {
            if raw_line.starts_with('+') || raw_line.starts_with('-') || raw_line.starts_with(' ')
            {
                cur.lines.push(raw_line.to_string());
            } else {
                cur.lines.push(format!(" {raw_line}"));
            }
        }
    }

    if let Some(prev) = current {
        if !prev.lines.is_empty() {
            out.push(prev);
        }
    }
    out
}

fn is_import_or_use_line(trimmed: &str) -> bool {
    trimmed.is_empty()
        || trimmed.starts_with("import ")
        || trimmed.starts_with("use ")
        || trimmed.starts_with("mod ")
        || trimmed.starts_with("from ")
        || trimmed.starts_with("export {")
        || trimmed.starts_with("export type {")
        || trimmed == "}"
        || trimmed == "};"
        || trimmed.starts_with("} from ")
        || trimmed.ends_with("::")
}

fn is_top_level_code_boundary(trimmed: &str, indent: usize, is_svelte: bool, is_rust: bool) -> bool {
    if is_svelte {
        return trimmed.starts_with("<script")
            || trimmed.starts_with("</script>")
            || trimmed.starts_with("<style")
            || trimmed.starts_with("{#snippet ")
            || (indent <= 2
                && (trimmed.starts_with("function ")
                    || trimmed.starts_with("async function ")
                    || trimmed.starts_with("export function ")
                    || trimmed.starts_with("export async function ")
                    || trimmed.starts_with("$effect(")
                    || (trimmed.starts_with("const ") && trimmed.contains("$derived"))));
    }
    if is_rust {
        return trimmed == "#[cfg(test)]"
            || trimmed.starts_with("mod tests")
            || (indent <= 4
                && (trimmed.starts_with("pub async fn ")
                    || trimmed.starts_with("pub fn ")
                    || trimmed.starts_with("async fn ")
                    || trimmed.starts_with("fn ")
                    || trimmed.starts_with("pub struct ")
                    || trimmed.starts_with("pub enum ")
                    || trimmed.starts_with("impl ")));
    }
    indent <= 2
        && (trimmed.starts_with("export async function ")
            || trimmed.starts_with("export function ")
            || trimmed.starts_with("export class ")
            || trimmed.starts_with("export interface ")
            || trimmed.starts_with("export type ")
            || trimmed.starts_with("async function ")
            || trimmed.starts_with("function ")
            || trimmed.starts_with("def ")
            || trimmed.starts_with("async def ")
            || trimmed.starts_with("class ")
            || trimmed.starts_with("func ")
            || trimmed.starts_with("describe(")
            || trimmed.starts_with("it(")
            || trimmed.starts_with("test("))
}

fn split_large_addition_hunk(path: &str, raw: RawParsedHunk) -> Vec<RawParsedHunk> {
    let lower = path.to_ascii_lowercase();
    let is_svelte = lower.ends_with(".svelte");
    let is_rust = lower.ends_with(".rs");
    let all_adds = raw.lines.iter().all(|l| l.starts_with('+'));
    if !all_adds || raw.lines.len() <= 20 {
        return vec![raw];
    }

    let mut chunks: Vec<(usize, String, Vec<String>)> = Vec::new();
    let mut cur_start_idx: usize = 0;
    let mut cur_ctx = raw.context.clone();
    let mut cur_lines: Vec<String> = Vec::new();
    let mut in_style = false;
    let mut in_test_section = false;
    let mut in_imports = true;

    for (idx, line) in raw.lines.iter().enumerate() {
        let code = line.strip_prefix('+').unwrap_or(line);
        let trimmed = code.trim();
        let indent = code.len().saturating_sub(code.trim_start().len());

        let entering_style = is_svelte && trimmed.starts_with("<style");
        let entering_test = !in_test_section
            && (trimmed == "#[cfg(test)]"
                || (is_rust && trimmed.starts_with("mod tests"))
                || trimmed.starts_with("describe("));

        let leaving_imports = in_imports
            && idx > 0
            && !is_import_or_use_line(trimmed)
            && !trimmed.starts_with("//")
            && !trimmed.starts_with("<script");
        if leaving_imports {
            in_imports = false;
        }

        let is_boundary = if entering_style || entering_test || leaving_imports {
            true
        } else if in_style {
            cur_lines.len() >= 90
        } else if cur_lines.len() >= 25
            && is_top_level_code_boundary(trimmed, indent, is_svelte, is_rust)
        {
            true
        } else {
            cur_lines.len() >= 85 && (trimmed.is_empty() || cur_lines.len() >= 100)
        };

        if is_boundary && !cur_lines.is_empty() {
            let chunk_label = if cur_ctx.is_empty() {
                let first_sig = cur_lines
                    .iter()
                    .find_map(|l| {
                        let s = l.strip_prefix('+').unwrap_or(l).trim();
                        (!s.is_empty() && !s.starts_with("//")).then_some(s)
                    })
                    .unwrap_or("");
                first_sig.chars().take(72).collect::<String>()
            } else {
                cur_ctx.clone()
            };
            chunks.push((cur_start_idx, chunk_label, std::mem::take(&mut cur_lines)));
            cur_start_idx = idx;
            cur_ctx = trimmed.chars().take(72).collect();
        }

        if entering_style {
            in_style = true;
            cur_ctx = "<style>".to_string();
        } else if entering_test {
            in_test_section = true;
            cur_ctx = "tests".to_string();
        } else if is_svelte && trimmed.starts_with("</script>") {
            cur_ctx = "template".to_string();
        }

        cur_lines.push(line.clone());
    }

    if !cur_lines.is_empty() {
        let chunk_label = if cur_ctx.is_empty() {
            cur_lines
                .first()
                .map(|l| l.strip_prefix('+').unwrap_or(l).trim())
                .unwrap_or("")
                .chars()
                .take(72)
                .collect()
        } else {
            cur_ctx
        };
        chunks.push((cur_start_idx, chunk_label, cur_lines));
    }

    chunks
        .into_iter()
        .map(|(start_offset, context, lines)| {
            let new_start = raw.new_start + start_offset as u32;
            let len = lines.len();
            let header = format!("@@ -0,0 +{new_start},{len} @@");
            RawParsedHunk {
                header,
                context,
                old_start: 0,
                new_start,
                lines,
            }
        })
        .collect()
}

fn hunk_reason_with_symbol(base: &str, diff_body: &str, context: &str) -> String {
    let syms = extract_symbols_from_diff(diff_body);
    if let Some(sym) = syms.first() {
        return format!("{base}: {sym}");
    }
    for kw in [
        "pub async fn ",
        "pub fn ",
        "async fn ",
        "fn ",
        "export async function ",
        "export function ",
        "async function ",
        "function ",
        "export interface ",
        "export type ",
        "pub struct ",
    ] {
        if let Some(sym) = extract_ident_after(context, kw) {
            return format!("{base}: {sym}");
        }
    }
    base.to_string()
}

fn score_single_hunk(path: &str, role: &str, raw: &RawParsedHunk, in_test_region: bool) -> (String, u32, String, usize, usize) {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let mut additions = 0usize;
    let mut deletions = 0usize;
    let mut changed_texts: Vec<&str> = Vec::with_capacity(raw.lines.len());

    for l in &raw.lines {
        if let Some(rest) = l.strip_prefix('+') {
            additions += 1;
            changed_texts.push(rest);
        } else if let Some(rest) = l.strip_prefix('-') {
            deletions += 1;
            changed_texts.push(rest);
        }
    }

    let joined_changed = changed_texts.join("\n");
    let ctx_lower = raw.context.to_ascii_lowercase();

    if role == "docs" || is_docs_path(&lower) {
        return (
            "boilerplate".to_string(),
            20,
            "Documentation update".to_string(),
            additions,
            deletions,
        );
    }

    let non_empty_changed: Vec<&str> = changed_texts
        .iter()
        .copied()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let has_test_attr_or_block = non_empty_changed.iter().any(|s| {
        *s == "#[cfg(test)]"
            || *s == "#[test]"
            || *s == "#[tokio::test]"
            || s.starts_with("mod tests")
            || s.starts_with("fn test_")
            || s.starts_with("async fn test_")
            || s.starts_with("describe(")
            || s.starts_with("def test_")
            || s.starts_with("func Test")
    });

    if role == "test"
        || is_test_path(&lower)
        || in_test_region
        || raw.context == "tests"
        || ctx_lower.starts_with("mod tests")
        || ctx_lower.starts_with("#[cfg(test)]")
        || ctx_lower.starts_with("fn test_")
        || ctx_lower.starts_with("async fn test_")
        || has_test_attr_or_block
    {
        return (
            "test".to_string(),
            20,
            "Unit / integration tests".to_string(),
            additions,
            deletions,
        );
    }

    let is_css_file = lower.ends_with(".css") || lower.ends_with(".scss");

    if non_empty_changed.is_empty() {
        return (
            "boilerplate".to_string(),
            8,
            "Whitespace formatting".to_string(),
            additions,
            deletions,
        );
    }

    let all_comments = non_empty_changed.iter().all(|s| {
        s.starts_with("//")
            || s.starts_with("/*")
            || s.starts_with('*')
            || s.starts_with("*/")
            || s.starts_with("<!--")
            || s.starts_with("-->")
            || (lower.ends_with(".py") && s.starts_with('#'))
    });
    if all_comments {
        return (
            "boilerplate".to_string(),
            10,
            "Comments & annotations".to_string(),
            additions,
            deletions,
        );
    }

    let import_lines = non_empty_changed
        .iter()
        .filter(|s| is_import_or_use_line(s))
        .count();
    let has_behavior_kw = joined_changed.contains("fn ")
        || joined_changed.contains("function ")
        || joined_changed.contains(".route(")
        || joined_changed.contains("CREATE TABLE")
        || joined_changed.contains("ALTER TABLE")
        || joined_changed.contains("export interface ")
        || joined_changed.contains("export type ");
    if !has_behavior_kw && import_lines * 4 >= non_empty_changed.len() * 3 {
        return (
            "imports".to_string(),
            12,
            "Imports & module wiring".to_string(),
            additions,
            deletions,
        );
    }

    let is_style_tag_hunk = lower.ends_with(".svelte")
        && raw.lines.iter().any(|l| {
            let trimmed = l
                .strip_prefix('+')
                .or_else(|| l.strip_prefix('-'))
                .unwrap_or(l)
                .trim_start();
            trimmed.starts_with("<style") || trimmed.starts_with("</style>")
        });
    let looks_like_css = is_css_file
        || raw.context == "<style>"
        || is_style_tag_hunk
        || ((role == "ui" || lower.ends_with(".svelte")) && {
            let css_lines = non_empty_changed
                .iter()
                .filter(|s| {
                    !s.contains("::")
                        && (s.starts_with('.')
                            || s.starts_with(":global(")
                            || s.starts_with("@media")
                            || s.starts_with("var(--")
                            || (**s == "}")
                            || (s.ends_with('{') && (s.contains('.') || s.contains(':')))
                            || (s.ends_with(';')
                                && s.contains(':')
                                && !s.contains("fn ")
                                && !s.contains("const ")
                                && !s.contains("let ")))
                })
                .count();
            css_lines * 4 >= non_empty_changed.len() * 3
                && !joined_changed.contains("<script")
                && !joined_changed.contains("function ")
        });
    if looks_like_css {
        return (
            "style".to_string(),
            16,
            "Styling & layout CSS".to_string(),
            additions,
            deletions,
        );
    }

    // High-signal functional classification
    let diff_header_and_body = if raw.context.is_empty() {
        format!("{}\n{}", raw.header, raw.lines.join("\n"))
    } else {
        format!("{} {}\n{}", raw.header, raw.context, raw.lines.join("\n"))
    };

    let (category, mut score, base_reason) = if joined_changed.contains("check_auth_token")
        || joined_changed.contains("StatusCode::FORBIDDEN")
        || joined_changed.contains("StatusCode::UNAUTHORIZED")
        || joined_changed.contains("CorsLayer")
        || joined_changed.contains("encrypt_secret")
        || joined_changed.contains("decrypt_secret")
        || joined_changed.contains("resolve_contained_path")
        || joined_changed.contains("ensure_path_inside_repo")
        || joined_changed.contains("validate_repo_relative_path")
        || joined_changed.contains("canonicalize")
        || joined_changed.contains("is_safe_auto_command")
    {
        ("security", 88u32, "Security & validation")
    } else if {
        let up = joined_changed.to_ascii_uppercase();
        up.contains("CREATE TABLE")
            || up.contains("ALTER TABLE")
            || up.contains("DROP TABLE")
            || up.contains("CREATE INDEX")
            || joined_changed.contains("rusqlite")
            || joined_changed.contains(".transaction(")
            || joined_changed.contains(".prepare(")
            || joined_changed.contains("query_row(")
    } {
        ("schema", 84u32, "Schema & persistence")
    } else if joined_changed.contains(".route(")
        || joined_changed.contains("Json(")
        || joined_changed.contains("StatusCode::")
        || joined_changed.contains("export interface ")
        || joined_changed.contains("export type ")
        || joined_changed.contains("jsonFetch")
        || joined_changed.contains("streamSse")
        || (role == "api"
            && (joined_changed.contains("pub struct ") || joined_changed.contains("async fn ")))
    {
        ("api", 78u32, "API & contracts")
    } else if joined_changed.contains("$effect(")
        || joined_changed.contains("$derived")
        || joined_changed.contains("spawn_blocking")
        || joined_changed.contains("tokio::spawn")
        || joined_changed.contains("AbortController")
        || joined_changed.contains("RwLock")
        || joined_changed.contains("Mutex")
        || joined_changed.contains("localStorage")
        || joined_changed.contains("IntersectionObserver")
        || joined_changed.contains("sendThreadMessage")
        || joined_changed.contains("applyThreadStreamEvent")
        || joined_changed.contains("workflow")
    {
        ("state", 72u32, "State & async flow")
    } else if joined_changed.contains("pub async fn ")
        || joined_changed.contains("pub fn ")
        || joined_changed.contains("async fn ")
        || joined_changed.contains("fn ")
        || joined_changed.contains("export async function ")
        || joined_changed.contains("export function ")
        || joined_changed.contains("async function ")
        || joined_changed.contains("function ")
        || joined_changed.contains("match ")
        || joined_changed.contains("Err(")
        || joined_changed.contains("catch ")
        || joined_changed.contains("throw ")
        || deletions >= 4
    {
        ("logic", 62u32, "Core logic")
    } else if joined_changed.contains("{#if")
        || joined_changed.contains("{#each")
        || joined_changed.contains("onclick")
        || joined_changed.contains("onsubmit")
        || joined_changed.contains("onchange")
        || joined_changed.contains("<button")
        || joined_changed.contains("<form")
        || joined_changed.contains("<select")
    {
        ("ui", 52u32, "Interactive UI")
    } else {
        ("boilerplate", 30u32, "Supporting definitions")
    };

    let churn = additions + deletions;
    if churn >= 12 {
        score += 6;
    } else if churn >= 5 {
        score += 3;
    }
    if !raw.context.trim().is_empty() {
        score += 4;
    }
    let reason = hunk_reason_with_symbol(base_reason, &diff_header_and_body, &raw.context);
    (category.to_string(), score, reason, additions, deletions)
}

pub fn parse_and_score_hunks(path: &str, role: &str, diff_text: &str) -> Vec<PrGuideHunkItem> {
    if diff_text.trim().is_empty() {
        return Vec::new();
    }

    let raw_hunks = parse_raw_unified_hunks(diff_text);
    let mut expanded: Vec<RawParsedHunk> = Vec::new();
    for rh in raw_hunks {
        if rh.old_start == 0 && rh.lines.len() > 20 {
            expanded.extend(split_large_addition_hunk(path, rh));
        } else {
            expanded.push(rh);
        }
    }

    let mut items: Vec<PrGuideHunkItem> = Vec::with_capacity(expanded.len());
    let mut in_rust_test_mod = false;

    for (index, rh) in expanded.into_iter().enumerate() {
        if rh.context == "tests"
            || rh.lines.iter().any(|l| {
                let t = l
                    .strip_prefix('+')
                    .or_else(|| l.strip_prefix('-'))
                    .unwrap_or(l)
                    .trim();
                t == "#[cfg(test)]" || t.starts_with("mod tests")
            })
        {
            in_rust_test_mod = true;
        }
        let (category, score, reason, additions, deletions) =
            score_single_hunk(path, role, &rh, in_rust_test_mod);

        let full_header = if rh.context.is_empty() {
            rh.header.clone()
        } else {
            format!("{} {}", rh.header, rh.context)
        };
        let mut diff_buf = String::with_capacity(full_header.len() + rh.lines.len() * 32);
        diff_buf.push_str(&full_header);
        diff_buf.push('\n');
        for l in &rh.lines {
            diff_buf.push_str(l);
            diff_buf.push('\n');
        }

        items.push(PrGuideHunkItem {
            index,
            header: rh.header,
            context: rh.context,
            old_start: rh.old_start,
            new_start: rh.new_start,
            line_count: rh.lines.len(),
            additions,
            deletions,
            importance: "supporting".to_string(),
            score,
            category,
            reason,
            diff: diff_buf,
        });
    }

    let max_key = if matches!(role, "api" | "database" | "security") {
        5usize
    } else {
        4usize
    };

    let mut candidate_indices: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            !matches!(
                h.category.as_str(),
                "imports" | "style" | "test" | "boilerplate"
            ) && h.score >= 48
        })
        .map(|(i, _)| i)
        .collect();

    candidate_indices.sort_by(|&a, &b| {
        items[b]
            .score
            .cmp(&items[a].score)
            .then_with(|| items[a].index.cmp(&items[b].index))
    });

    for &idx in candidate_indices.iter().take(max_key) {
        items[idx].importance = "key".to_string();
    }

    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let is_code_file = !matches!(role, "test" | "docs" | "config")
        && !lower.ends_with(".css")
        && !lower.ends_with(".scss");
    if is_code_file && !items.iter().any(|h| h.importance == "key") && !items.is_empty() {
        let best_non_noise = items
            .iter()
            .enumerate()
            .filter(|(_, h)| !matches!(h.category.as_str(), "imports" | "style" | "test"))
            .max_by_key(|(_, h)| h.score)
            .map(|(i, _)| i);
        if let Some(idx) = best_non_noise {
            items[idx].importance = "key".to_string();
        }
    }

    items
}

// ============================================================================
// Repo-Agnostic Domain Tokenization & Vertical Functionality Clustering
// ============================================================================

fn split_identifier_parts(input: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = input.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                parts.push(current.to_ascii_lowercase());
                current.clear();
            }
            continue;
        }
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();
        let split_camel = !current.is_empty()
            && c.is_ascii_uppercase()
            && (prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
                || next.is_some_and(|n| n.is_ascii_lowercase()));
        if split_camel {
            parts.push(current.to_ascii_lowercase());
            current.clear();
        }
        current.push(c);
    }
    if !current.is_empty() {
        parts.push(current.to_ascii_lowercase());
    }
    parts
}

fn normalize_singular(word: &str) -> String {
    if word.len() <= 3 {
        return word.to_string();
    }
    if word.ends_with("ies") && word.len() >= 5 {
        return format!("{}y", &word[..word.len() - 3]);
    }
    if word == "statuses" {
        return "status".to_string();
    }
    if word.ends_with("ches")
        || word.ends_with("shes")
        || word.ends_with("xes")
        || word.ends_with("zes")
    {
        return word[..word.len() - 2].to_string();
    }
    if word.ends_with('s')
        && !word.ends_with("ss")
        && !word.ends_with("us")
        && !word.ends_with("is")
        && !word.ends_with("os")
    {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

fn is_allowed_short_domain_token(token: &str) -> bool {
    matches!(token, "pr" | "qa" | "ai" | "ml" | "os" | "ws" | "kv" | "s3" | "ci" | "cd")
}

fn is_structural_stopword(token: &str) -> bool {
    matches!(
        token,
        "src"
            | "lib"
            | "app"
            | "backend"
            | "frontend"
            | "server"
            | "client"
            | "web"
            | "desktop"
            | "mobile"
            | "component"
            | "view"
            | "page"
            | "route"
            | "api"
            | "model"
            | "type"
            | "schema"
            | "service"
            | "controller"
            | "handler"
            | "store"
            | "util"
            | "helper"
            | "common"
            | "shared"
            | "core"
            | "internal"
            | "pkg"
            | "cmd"
            | "mod"
            | "index"
            | "main"
            | "test"
            | "spec"
            | "panel"
            | "card"
            | "modal"
            | "drawer"
            | "pane"
            | "dialog"
            | "popover"
            | "form"
            | "input"
            | "button"
            | "btn"
            | "list"
            | "item"
            | "row"
            | "bar"
            | "header"
            | "footer"
            | "layout"
            | "style"
            | "css"
            | "scss"
            | "html"
            | "svelte"
            | "electron"
            | "preload"
            | "script"
            | "config"
            | "env"
            | "db"
            | "ui"
            | "data"
            | "state"
            | "manager"
            | "provider"
            | "adapter"
            | "impl"
            | "base"
            | "default"
            | "global"
            | "local"
            | "root"
            | "entry"
            | "info"
            | "detail"
            | "summary"
            | "overview"
            | "focus"
            | "active"
            | "all"
            | "new"
            | "edit"
            | "create"
            | "update"
            | "delete"
            | "remove"
            | "add"
            | "get"
            | "set"
            | "load"
            | "save"
            | "fetch"
            | "build"
            | "make"
            | "run"
            | "start"
            | "stop"
            | "open"
            | "close"
            | "exit"
            | "toggle"
            | "select"
            | "handle"
            | "render"
            | "parse"
            | "format"
            | "check"
            | "verify"
            | "validate"
            | "resolve"
            | "extract"
            | "strip"
            | "clean"
            | "init"
            | "setup"
            | "apply"
            | "submit"
            | "send"
            | "post"
            | "patch"
            | "put"
            | "req"
            | "res"
            | "resp"
            | "response"
            | "request"
            | "query"
            | "param"
            | "arg"
            | "opt"
            | "option"
            | "result"
            | "error"
            | "err"
            | "msg"
            | "message"
            | "text"
            | "line"
            | "file"
            | "dir"
            | "path"
            | "name"
            | "title"
            | "label"
            | "kind"
            | "status"
            | "mode"
            | "scope"
            | "count"
            | "size"
            | "max"
            | "min"
            | "from"
            | "into"
            | "with"
            | "for"
            | "and"
            | "the"
            | "not"
            | "has"
            | "can"
            | "should"
            | "are"
            | "was"
            | "were"
            | "this"
            | "that"
            | "when"
            | "only"
            | "more"
            | "also"
            | "other"
            | "each"
            | "next"
            | "prev"
            | "first"
            | "last"
            | "top"
            | "end"
            | "raw"
            | "str"
            | "num"
            | "vec"
            | "map"
            | "pub"
            | "async"
            | "struct"
            | "enum"
            | "trait"
            | "class"
            | "interface"
            | "const"
            | "let"
            | "var"
            | "export"
            | "import"
            | "return"
            | "true"
            | "false"
            | "null"
            | "none"
            | "some"
            | "void"
            | "any"
            | "auto"
            | "need"
            | "needed"
            | "key"
            | "group"
            | "section"
            | "chapter"
            | "feature"
            | "change"
            | "work"
            | "task"
            | "use"
            | "using"
            | "allow"
            | "allowed"
            | "support"
            | "show"
            | "hide"
            | "keep"
            | "ensure"
    )
}

fn tokenize_domain_text(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in split_identifier_parts(input) {
        let norm = normalize_singular(&raw);
        if norm.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if norm.len() < 3 && !is_allowed_short_domain_token(&norm) {
            continue;
        }
        if is_structural_stopword(&norm) {
            continue;
        }
        out.push(norm);
    }
    out
}

fn extract_bigrams(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for win in tokens.windows(2) {
        if win[0] != win[1] {
            out.push(format!("{} {}", win[0], win[1]));
        }
    }
    out
}

fn is_shared_wiring_file(path: &str) -> bool {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    lower.starts_with("scripts/")
        || lower.contains("/scripts/")
        || matches!(
            file_name,
            "routes.rs"
                | "api.ts"
                | "types.ts"
                | "models.rs"
                | "main.rs"
                | "lib.rs"
                | "mod.rs"
                | "app.svelte"
                | "app.svelte.ts"
                | "navigation.svelte.ts"
                | "app.css"
                | "db.rs"
                | "index.ts"
                | "index.js"
        )
}

fn slugify_group_id(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "feature".to_string()
    } else {
        trimmed
    }
}

fn format_domain_title(key: &str) -> String {
    let words: Vec<String> = key
        .split_whitespace()
        .map(|w| match w {
            "pr" => "PR".to_string(),
            "qa" => "QA".to_string(),
            "ai" => "AI".to_string(),
            "ml" => "ML".to_string(),
            "os" => "OS".to_string(),
            "mcp" => "MCP".to_string(),
            "llm" => "LLM".to_string(),
            "acp" => "ACP".to_string(),
            "sse" => "SSE".to_string(),
            "ws" => "WS".to_string(),
            "oauth" => "OAuth".to_string(),
            "macos" => "macOS".to_string(),
            "graphql" => "GraphQL".to_string(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        "Core Updates".to_string()
    } else {
        words.join(" ")
    }
}

fn is_boilerplate_spec_heading(heading: &str) -> bool {
    let lower = heading.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "overview"
            | "summary"
            | "goal"
            | "goals"
            | "background"
            | "context"
            | "motivation"
            | "testing"
            | "tests"
            | "test plan"
            | "verification"
            | "non-goals"
            | "non goals"
            | "out of scope"
            | "rollback"
            | "acceptance criteria"
            | "open questions"
            | "open decisions"
            | "notes"
            | "references"
            | "implementation"
            | "implementation plan"
            | "architecture"
            | "files"
            | "changes"
            | "timeline"
            | "risks"
            | "milestones"
            | "appendix"
    )
}

fn clean_spec_heading(raw: &str) -> String {
    let mut s = raw.trim().trim_start_matches('#').trim();
    s = s.trim_matches('*').trim_matches('`').trim();
    // Strip leading numbering like "1. ", "01. ", "1) ", "Step 1: "
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("step ") {
        if let Some(colon) = s.find(':') {
            s = s[colon + 1..].trim();
        }
    } else {
        let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 && digits_len < s.len() {
            let rest = &s[digits_len..];
            if let Some(after) = rest
                .strip_prefix(". ")
                .or_else(|| rest.strip_prefix(") "))
                .or_else(|| rest.strip_prefix(": "))
                .or_else(|| rest.strip_prefix(" - "))
            {
                s = after.trim();
            }
        }
    }
    s.trim_matches('*').trim_matches('`').trim().to_string()
}

fn extract_prose_summary(raw_body: &str, max_chars: usize) -> String {
    let mut cleaned_parts: Vec<String> = Vec::new();
    for line in raw_body.lines() {
        let mut s = line.trim();
        if s.is_empty() || s.starts_with('|') || s.starts_with("---") {
            continue;
        }
        // Strip leading markdown bullets / checkboxes / numbering
        for prefix in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "• ", "> "] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.trim();
                break;
            }
        }
        let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 && digits_len < s.len() {
            if let Some(rest) = s[digits_len..].strip_prefix(". ") {
                s = rest.trim();
            }
        }
        let plain: String = s
            .replace("**", "")
            .replace("__", "")
            .replace('`', "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if plain.is_empty() {
            continue;
        }
        let with_punct = if plain.ends_with('.') || plain.ends_with('!') || plain.ends_with('?') {
            plain
        } else {
            format!("{plain}.")
        };
        cleaned_parts.push(with_punct);
        if cleaned_parts.len() >= 2 {
            break;
        }
    }
    let joined = cleaned_parts.join(" ");
    if joined.chars().count() <= max_chars {
        return joined;
    }
    let cut: String = joined.chars().take(max_chars.saturating_sub(1)).collect();
    let trimmed = cut
        .rsplit_once(' ')
        .map(|(head, _)| head)
        .unwrap_or(&cut)
        .trim_end_matches(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == ':');
    format!("{trimmed}…")
}

fn extract_spec_feature_sections(spec_markdown: &str) -> Vec<SpecFeatureSection> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current_title: Option<String> = None;
    let mut current_body = String::new();
    let mut in_fence = false;

    for line in spec_markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.starts_with("## ") || trimmed.starts_with("### ") {
            if let Some(title) = current_title.take() {
                sections.push((title, std::mem::take(&mut current_body)));
            }
            let cleaned = clean_spec_heading(trimmed);
            if !cleaned.is_empty() && !is_boilerplate_spec_heading(&cleaned) {
                current_title = Some(cleaned);
            }
        } else if current_title.is_some() {
            current_body.push_str(trimmed);
            current_body.push('\n');
        }
    }
    if let Some(title) = current_title {
        sections.push((title, current_body));
    }

    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for (title, body) in sections {
        let mut tokens: HashMap<String, u32> = HashMap::new();
        let head_toks = tokenize_domain_text(&title);
        for bg in extract_bigrams(&head_toks) {
            *tokens.entry(bg).or_insert(0) += 6;
        }
        for t in head_toks {
            *tokens.entry(t).or_insert(0) += 4;
        }
        let body_toks = tokenize_domain_text(&body);
        for bg in extract_bigrams(&body_toks) {
            *tokens.entry(bg).or_insert(0) += 2;
        }
        for t in body_toks {
            *tokens.entry(t).or_insert(0) += 1;
        }
        if tokens.is_empty() {
            continue;
        }
        let id = format!("spec-{}", slugify_group_id(&title));
        let body_summary = extract_prose_summary(&body, 240);
        if seen_ids.insert(id.clone()) {
            out.push(SpecFeatureSection {
                id,
                title,
                body_summary,
                tokens,
            });
        }
    }
    out
}

fn load_thread_feature_context(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
) -> (Option<PrGuideThreadContext>, Vec<SpecFeatureSection>) {
    if scope_type != "thread" {
        return (None, Vec::new());
    }
    let Some(tid) = scope_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, Vec::new());
    };
    let Ok(Some(thread)) = db.get_thread(tid) else {
        return (None, Vec::new());
    };

    let goal = thread
        .workflow
        .as_ref()
        .map(|w| w.goal.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let t = thread.topic.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        });
    let stage = thread
        .workflow
        .as_ref()
        .map(|w| w.stage.trim().to_string())
        .filter(|s| !s.is_empty());

    let spec_sections = thread
        .workflow
        .as_ref()
        .map(|w| extract_spec_feature_sections(&w.spec_markdown))
        .unwrap_or_default();

    let ctx = PrGuideThreadContext {
        thread_id: thread.id,
        slug: thread.slug,
        title: thread.title,
        goal,
        stage,
    };

    (Some(ctx), spec_sections)
}

fn analyze_file_tokens(item: PrGuideFileItem, diff_text: &str) -> AnalyzedFile {
    let norm_path = item.path.replace('\\', "/");
    let parts: Vec<&str> = norm_path.split('/').collect();
    let file_name = parts.last().copied().unwrap_or(&norm_path);
    let stem = file_name
        .split('.')
        .next()
        .unwrap_or(file_name);

    let stem_tokens = tokenize_domain_text(stem);
    let stem_bigrams = extract_bigrams(&stem_tokens);

    let mut dir_tokens: Vec<String> = Vec::new();
    for seg in &parts[..parts.len().saturating_sub(1)] {
        for tok in tokenize_domain_text(seg) {
            if !dir_tokens.contains(&tok) {
                dir_tokens.push(tok);
            }
        }
    }

    let mut weights: HashMap<String, u32> = HashMap::new();
    for bg in &stem_bigrams {
        *weights.entry(bg.clone()).or_insert(0) += 9;
    }
    for tok in &stem_tokens {
        *weights.entry(tok.clone()).or_insert(0) += 6;
    }
    for tok in &dir_tokens {
        *weights.entry(tok.clone()).or_insert(0) += 3;
    }

    for sym in &item.symbols {
        let stoks = tokenize_domain_text(sym);
        for bg in extract_bigrams(&stoks) {
            *weights.entry(bg).or_insert(0) += 5;
        }
        for t in stoks {
            *weights.entry(t).or_insert(0) += 3;
        }
    }

    // Lightly sample added diff lines (bounded) to catch cross-file functional references
    if !diff_text.is_empty() {
        let mut added_hits: HashMap<String, u32> = HashMap::new();
        let mut lines_checked = 0usize;
        for line in diff_text.lines() {
            if lines_checked >= 120 {
                break;
            }
            let Some(rest) = line.strip_prefix('+') else {
                continue;
            };
            if rest.starts_with("++") {
                continue;
            }
            lines_checked += 1;
            let toks = tokenize_domain_text(rest);
            for bg in extract_bigrams(&toks) {
                let entry = added_hits.entry(bg).or_insert(0);
                *entry = (*entry + 1).min(4);
            }
            for t in toks {
                let entry = added_hits.entry(t).or_insert(0);
                *entry = (*entry + 1).min(3);
            }
        }
        for (tok, count) in added_hits {
            *weights.entry(tok).or_insert(0) += count;
        }
    }

    let shared_wiring = is_shared_wiring_file(&item.path);

    AnalyzedFile {
        item,
        stem_tokens,
        stem_bigrams,
        dir_tokens,
        weights,
        is_shared_wiring: shared_wiring,
    }
}

fn overlap_score(a: &HashMap<String, u32>, b: &HashMap<String, u32>) -> u32 {
    let mut score = 0u32;
    for (k, &wa) in a {
        if let Some(&wb) = b.get(k) {
            let mult = if k.contains(' ') { 2 } else { 1 };
            score += wa.min(wb) * mult;
        }
    }
    score
}

fn format_human_list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        _ => {
            let head = items[..items.len() - 1].join(", ");
            format!("{head}, and {}", items[items.len() - 1])
        }
    }
}

fn format_file_with_symbols(file: &PrGuideFileItem, max_symbols: usize) -> String {
    let base = file.path.rsplit('/').next().unwrap_or(&file.path);
    if max_symbols > 0 && !file.symbols.is_empty() {
        let syms: Vec<&str> = file
            .symbols
            .iter()
            .take(max_symbols)
            .map(String::as_str)
            .collect();
        format!("{base} ({})", syms.join(", "))
    } else {
        base.to_string()
    }
}

fn role_display_name(role: &str) -> &'static str {
    match role {
        "api" => "API",
        "database" => "database",
        "security" => "security",
        "integration" => "integration",
        "logic" => "logic",
        "ui" => "UI",
        "test" => "test",
        "config" => "config",
        _ => "documentation",
    }
}

fn build_group_description(title: &str, kind: &str, files: &[PrGuideFileItem]) -> String {
    if kind == "docs" {
        return "Documentation, notes, and repository configuration".to_string();
    }
    if kind == "infrastructure" {
        return "Shared routing, types, and cross-cutting wiring".to_string();
    }
    let mut roles: Vec<String> = Vec::new();
    for preferred in ["api", "database", "security", "integration", "logic", "ui", "test", "config"] {
        if files.iter().any(|f| f.role == preferred) {
            roles.push(role_display_name(preferred).to_string());
        }
    }
    if roles.is_empty() {
        format!("Changes related to {title}")
    } else {
        format!("{} changes for {title}", format_human_list(&roles))
    }
}

fn build_group_summary(title: &str, files: &[PrGuideFileItem]) -> String {
    let count = files.len();
    if count == 0 {
        return format!("No files changed for {title}.");
    }
    let verb = if files
        .iter()
        .all(|f| matches!(f.status.as_str(), "added" | "untracked"))
    {
        "Adds"
    } else if files.iter().all(|f| f.status == "deleted") {
        "Removes"
    } else {
        "Updates"
    };
    let count_phrase = if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    };
    let top = format_file_with_symbols(&files[0], 2);
    format!("{verb} {title} across {count_phrase} — starts with {top}.")
}

fn build_group_explanation(
    title: &str,
    kind: &str,
    files: &[PrGuideFileItem],
    spec_explanation: Option<&str>,
) -> String {
    if let Some(prose) = spec_explanation.map(str::trim).filter(|s| !s.is_empty()) {
        return prose.to_string();
    }

    let count = files.len();
    let count_phrase = if count == 1 {
        "1 file".to_string()
    } else {
        format!("{count} files")
    };

    if kind == "docs" {
        return format!(
            "Updates documentation and repository configuration across {count_phrase} supporting the changes in this review. Review alongside the implementation chapters to confirm setup and guidance remain accurate."
        );
    }

    let mut roles: Vec<String> = Vec::new();
    for preferred in ["api", "database", "security", "integration", "logic", "ui", "test", "config"] {
        if files.iter().any(|f| f.role == preferred) {
            roles.push(role_display_name(preferred).to_string());
        }
    }
    let layers_phrase = if roles.is_empty() {
        "the codebase".to_string()
    } else {
        format!("{} layers", format_human_list(&roles))
    };

    if kind == "infrastructure" {
        let primary = format_file_with_symbols(&files[0], 2);
        let second_sentence = if count >= 2 {
            let secondary = files[1]
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&files[1].path);
            format!(
                "Key touched entrypoints include {primary} and {secondary}, keeping routing, types, and runtime setup aligned."
            )
        } else {
            format!(
                "Core wiring changes live in {primary}, keeping shared entrypoints and configuration aligned."
            )
        };
        return format!(
            "Connects capabilities across shared wiring and platform infrastructure spanning {count_phrase}. {second_sentence}"
        );
    }

    let verb = if files
        .iter()
        .all(|f| matches!(f.status.as_str(), "added" | "untracked"))
    {
        "Introduces"
    } else if files.iter().all(|f| f.status == "deleted") {
        "Removes"
    } else {
        "Updates"
    };

    let first_sentence = format!(
        "{verb} {title} functionality across {layers_phrase}, spanning {count_phrase}."
    );
    let primary = format_file_with_symbols(&files[0], 2);
    let second_sentence = if count >= 2 {
        let secondary = files[1]
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&files[1].path);
        format!("Primary behavior is handled in {primary}, paired with {secondary}.")
    } else {
        format!("Core changes live in {primary}.")
    };
    format!("{first_sentence} {second_sentence}")
}

struct MutableGroup {
    id: String,
    title: String,
    kind: String,
    spec_explanation: Option<String>,
    profile: HashMap<String, u32>,
    files: Vec<AnalyzedFile>,
}

impl MutableGroup {
    fn add_file(&mut self, af: AnalyzedFile) {
        for (k, &w) in &af.weights {
            let entry = self.profile.entry(k.clone()).or_insert(0);
            *entry = (*entry + w).min(30);
        }
        self.files.push(af);
    }
}

fn cluster_files_vertically(
    analyzed: Vec<AnalyzedFile>,
    spec_sections: &[SpecFeatureSection],
) -> Vec<PrGuideFeatureGroup> {
    let mut docs_files: Vec<AnalyzedFile> = Vec::new();
    let mut wiring_files: Vec<AnalyzedFile> = Vec::new();
    let mut feature_files: Vec<AnalyzedFile> = Vec::new();

    for af in analyzed {
        if af.item.role == "docs" || af.item.role == "config" {
            docs_files.push(af);
        } else if af.is_shared_wiring {
            wiring_files.push(af);
        } else {
            feature_files.push(af);
        }
    }

    let mut groups: Vec<MutableGroup> = Vec::new();
    let mut unassigned: Vec<AnalyzedFile> = Vec::new();

    // 1. Spec-driven matching when >= 2 distinct feature sections exist
    if spec_sections.len() >= 2 {
        let mut by_spec: HashMap<usize, Vec<AnalyzedFile>> = HashMap::new();
        for af in feature_files {
            let mut best: Option<(usize, u32)> = None;
            for (idx, sec) in spec_sections.iter().enumerate() {
                let sc = overlap_score(&af.weights, &sec.tokens);
                if sc >= 6 {
                    if best.is_none_or(|(_, bsc)| sc > bsc) {
                        best = Some((idx, sc));
                    }
                }
            }
            if let Some((idx, _)) = best {
                by_spec.entry(idx).or_default().push(af);
            } else {
                unassigned.push(af);
            }
        }
        for (idx, sec) in spec_sections.iter().enumerate() {
            if let Some(matched) = by_spec.remove(&idx) {
                let mut g = MutableGroup {
                    id: sec.id.clone(),
                    title: sec.title.clone(),
                    kind: "feature".to_string(),
                    spec_explanation: (!sec.body_summary.is_empty())
                        .then(|| sec.body_summary.clone()),
                    profile: sec.tokens.clone(),
                    files: Vec::new(),
                };
                for af in matched {
                    g.add_file(af);
                }
                groups.push(g);
            }
        }
    } else {
        unassigned = feature_files;
    }

    // 2. Dynamic vertical domain clustering for remaining files
    if !unassigned.is_empty() {
        let mut stem_doc_freq: HashMap<String, usize> = HashMap::new();
        let mut all_doc_freq: HashMap<String, usize> = HashMap::new();
        for af in &unassigned {
            let mut stem_keys: HashSet<String> = HashSet::new();
            for bg in &af.stem_bigrams {
                stem_keys.insert(bg.clone());
            }
            for tok in &af.stem_tokens {
                stem_keys.insert(tok.clone());
            }
            for k in stem_keys {
                *stem_doc_freq.entry(k).or_insert(0) += 1;
            }
            for k in af.weights.keys() {
                *all_doc_freq.entry(k.clone()).or_insert(0) += 1;
            }
        }

        // First attach any file whose primary stem matches an existing spec group
        let mut still_unassigned: Vec<AnalyzedFile> = Vec::new();
        for af in unassigned {
            let mut matched_spec: Option<(usize, u32)> = None;
            for (gidx, g) in groups.iter().enumerate() {
                let sc = overlap_score(&af.weights, &g.profile);
                if sc >= 8 && matched_spec.is_none_or(|(_, best)| sc > best) {
                    matched_spec = Some((gidx, sc));
                }
            }
            if let Some((gidx, _)) = matched_spec {
                groups[gidx].add_file(af);
            } else {
                still_unassigned.push(af);
            }
        }

        // Choose best cluster key per remaining file (preferring shared stem bigrams -> shared stem unigrams -> own primary stem)
        let mut dyn_map: HashMap<String, Vec<AnalyzedFile>> = HashMap::new();
        let mut dyn_order: Vec<String> = Vec::new();

        for af in still_unassigned {
            let chosen_key = {
                // 1) Shared stem bigram (present in >= 2 files)
                let shared_bg = af
                    .stem_bigrams
                    .iter()
                    .filter(|bg| stem_doc_freq.get(*bg).copied().unwrap_or(0) >= 2)
                    .max_by_key(|bg| {
                        (
                            stem_doc_freq.get(*bg).copied().unwrap_or(0),
                            af.weights.get(*bg).copied().unwrap_or(0),
                        )
                    })
                    .cloned();

                // 2) Shared stem unigram (present in >= 2 files)
                let shared_uni = af
                    .stem_tokens
                    .iter()
                    .filter(|t| stem_doc_freq.get(*t).copied().unwrap_or(0) >= 2)
                    .max_by_key(|t| {
                        (
                            stem_doc_freq.get(*t).copied().unwrap_or(0),
                            af.weights.get(*t).copied().unwrap_or(0),
                        )
                    })
                    .cloned();

                // 3) Own primary stem bigram (e.g. "pr guide") if present in >= 2 files via diff/symbols
                let ref_bg = af
                    .stem_bigrams
                    .iter()
                    .filter(|bg| all_doc_freq.get(*bg).copied().unwrap_or(0) >= 2)
                    .max_by_key(|bg| all_doc_freq.get(*bg).copied().unwrap_or(0))
                    .cloned();

                // 4) Own primary stem bigram or unigram or directory token
                shared_bg
                    .or(ref_bg)
                    .or(shared_uni)
                    .or_else(|| af.stem_bigrams.first().cloned())
                    .or_else(|| af.stem_tokens.first().cloned())
                    .or_else(|| af.dir_tokens.last().cloned())
                    .or_else(|| {
                        af.weights
                            .iter()
                            .max_by_key(|(k, &w)| (w, k.contains(' ')))
                            .map(|(k, _)| k.clone())
                    })
                    .unwrap_or_else(|| "general".to_string())
            };

            if !dyn_map.contains_key(&chosen_key) {
                dyn_order.push(chosen_key.clone());
            }
            dyn_map.entry(chosen_key).or_default().push(af);
        }

        for key in dyn_order {
            if let Some(files) = dyn_map.remove(&key) {
                let title = format_domain_title(&key);
                let id = format!("feat-{}", slugify_group_id(&title));
                let mut g = MutableGroup {
                    id,
                    title,
                    kind: "feature".to_string(),
                    spec_explanation: None,
                    profile: HashMap::new(),
                    files: Vec::new(),
                };
                for af in files {
                    g.add_file(af);
                }
                groups.push(g);
            }
        }
    }

    // 3. Merge 1-file orphans into an existing multi-file feature group when they share a secondary domain token/reference
    //    (keeping chapters balanced so no single group absorbs >60% of feature files).
    let total_feature_count: usize = groups.iter().map(|g| g.files.len()).sum();
    let max_balanced_group = ((total_feature_count * 3) / 5).max(4);
    let mut i = 0;
    while i < groups.len() {
        if groups[i].kind == "feature" && groups[i].files.len() == 1 {
            let mut best_target: Option<(usize, u32)> = None;
            for j in 0..groups.len() {
                if i == j || groups[j].kind != "feature" {
                    continue;
                }
                if groups[j].files.len() < 2 || groups[j].files.len() >= max_balanced_group {
                    continue;
                }
                let sc = overlap_score(&groups[i].files[0].weights, &groups[j].profile);
                if sc >= 4 && best_target.is_none_or(|(_, best)| sc > best) {
                    best_target = Some((j, sc));
                }
            }
            if let Some((target_idx, _)) = best_target {
                let orphan = groups.remove(i);
                let adjusted_target = if target_idx > i {
                    target_idx - 1
                } else {
                    target_idx
                };
                for af in orphan.files {
                    groups[adjusted_target].add_file(af);
                }
                continue;
            }
        }
        i += 1;
    }

    // 4. Assign shared wiring/entrypoint files to their dominant feature group, or Shared Wiring & Platform
    let mut infra_files: Vec<AnalyzedFile> = Vec::new();
    for af in wiring_files {
        let mut scores: Vec<(usize, u32)> = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.kind == "feature")
            .map(|(idx, g)| (idx, overlap_score(&af.weights, &g.profile)))
            .filter(|(_, sc)| *sc >= 4)
            .collect();
        scores.sort_by(|a, b| b.1.cmp(&a.1));

        let spans_many = scores.len() >= 3 && scores[0].1 < scores[2].1.saturating_mul(2);
        if !spans_many {
            if let Some((best_idx, _)) = scores.first().copied() {
                groups[best_idx].add_file(af);
                continue;
            }
        }
        infra_files.push(af);
    }

    // 5. Keep feature groups digestible (<= MAX_FEATURE_GROUPS) by folding smallest tail groups
    groups.sort_by(|a, b| {
        let a_hi = a
            .files
            .iter()
            .filter(|f| matches!(f.item.importance.as_str(), "critical" | "high"))
            .count();
        let b_hi = b
            .files
            .iter()
            .filter(|f| matches!(f.item.importance.as_str(), "critical" | "high"))
            .count();
        let a_max = a.files.iter().map(|f| f.item.score).max().unwrap_or(0);
        let b_max = b.files.iter().map(|f| f.item.score).max().unwrap_or(0);
        let a_churn: u64 = a
            .files
            .iter()
            .map(|f| f.item.additions + f.item.deletions)
            .sum();
        let b_churn: u64 = b
            .files
            .iter()
            .map(|f| f.item.additions + f.item.deletions)
            .sum();
        b_hi.cmp(&a_hi)
            .then_with(|| b.files.len().cmp(&a.files.len()))
            .then_with(|| b_max.cmp(&a_max))
            .then_with(|| b_churn.cmp(&a_churn))
            .then_with(|| a.title.cmp(&b.title))
    });

    while groups.len() > MAX_FEATURE_GROUPS {
        let tail = groups.pop().unwrap();
        let mut best_target: Option<(usize, u32)> = None;
        for (idx, g) in groups.iter().enumerate() {
            if g.files.len() >= max_balanced_group {
                continue;
            }
            let sc = overlap_score(&tail.profile, &g.profile);
            if sc >= 3 && best_target.is_none_or(|(_, best)| sc > best) {
                best_target = Some((idx, sc));
            }
        }
        if let Some((target_idx, _)) = best_target {
            for af in tail.files {
                groups[target_idx].add_file(af);
            }
        } else {
            infra_files.extend(tail.files);
        }
    }

    if !infra_files.is_empty() {
        let mut infra_group = MutableGroup {
            id: "shared-wiring-platform".to_string(),
            title: "Shared Wiring & Platform".to_string(),
            kind: "infrastructure".to_string(),
            spec_explanation: None,
            profile: HashMap::new(),
            files: Vec::new(),
        };
        for af in infra_files {
            infra_group.add_file(af);
        }
        groups.push(infra_group);
    }

    if !docs_files.is_empty() {
        let mut docs_group = MutableGroup {
            id: "documentation-config".to_string(),
            title: "Documentation & Config".to_string(),
            kind: "docs".to_string(),
            spec_explanation: None,
            profile: HashMap::new(),
            files: Vec::new(),
        };
        for af in docs_files {
            docs_group.add_file(af);
        }
        groups.push(docs_group);
    }

    // 6. Finalize group fields and sort files inside each group by score desc
    let mut final_groups: Vec<PrGuideFeatureGroup> = Vec::with_capacity(groups.len());
    for g in groups {
        if g.files.is_empty() {
            continue;
        }
        let mut files: Vec<PrGuideFileItem> = g
            .files
            .into_iter()
            .map(|mut af| {
                af.item.group_id = g.id.clone();
                af.item.group_title = g.title.clone();
                af.item
            })
            .collect();
        files.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
                .then_with(|| a.path.cmp(&b.path))
        });

        let file_count = files.len();
        let key_file_count = files.iter().filter(|f| f.focus_tier == "key").count();
        let high_impact_count = files
            .iter()
            .filter(|f| f.importance == "critical" || f.importance == "high")
            .count();
        let additions: u64 = files.iter().map(|f| f.additions).sum();
        let deletions: u64 = files.iter().map(|f| f.deletions).sum();
        let description = build_group_description(&g.title, &g.kind, &files);
        let summary = build_group_summary(&g.title, &files);
        let explanation = build_group_explanation(
            &g.title,
            &g.kind,
            &files,
            g.spec_explanation.as_deref(),
        );

        final_groups.push(PrGuideFeatureGroup {
            id: g.id,
            title: g.title,
            description,
            summary,
            explanation,
            kind: g.kind,
            file_count,
            key_file_count,
            high_impact_count,
            additions,
            deletions,
            files,
        });
    }

    assign_chapter_focus_tiers(&mut final_groups);

    let kind_rank = |k: &str| match k {
        "feature" => 0u8,
        "infrastructure" => 1u8,
        _ => 2u8,
    };
    final_groups.sort_by(|a, b| {
        let a_max = a.files.iter().map(|f| f.score).max().unwrap_or(0);
        let b_max = b.files.iter().map(|f| f.score).max().unwrap_or(0);
        kind_rank(&a.kind)
            .cmp(&kind_rank(&b.kind))
            .then_with(|| b.key_file_count.cmp(&a.key_file_count))
            .then_with(|| b.high_impact_count.cmp(&a.high_impact_count))
            .then_with(|| b_max.cmp(&a_max))
            .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
            .then_with(|| a.title.cmp(&b.title))
    });

    final_groups
}

fn is_file_focus_eligible(f: &PrGuideFileItem) -> bool {
    let lower = f.path.replace('\\', "/").to_ascii_lowercase();
    !f.is_test
        && !f.is_generated
        && !matches!(f.role.as_str(), "docs" | "config")
        && !lower.ends_with(".css")
        && !lower.ends_with(".scss")
        && f.score >= 60
        && (f.total_hunk_count == 0 || f.key_hunk_count > 0)
        && (f.commit_count == 0 || f.key_commit_count > 0 || matches!(f.role.as_str(), "security" | "database"))
}

fn assign_chapter_focus_tiers(groups: &mut [PrGuideFeatureGroup]) {
    let total_files: usize = groups.iter().map(|g| g.files.len()).sum();
    if total_files == 0 {
        return;
    }
    let non_docs_groups = groups.iter().filter(|g| g.kind != "docs").count();
    let per_chapter_cap = if non_docs_groups >= 4 && total_files > 15 {
        3usize
    } else {
        4usize
    };

    // Pass 1: select up to `per_chapter_cap` diverse high-signal files per non-docs chapter
    for g in groups.iter_mut() {
        for f in g.files.iter_mut() {
            f.focus_tier = "supporting".to_string();
        }
        if g.kind == "docs" {
            continue;
        }
        let mut eligible: Vec<usize> = g
            .files
            .iter()
            .enumerate()
            .filter(|(_, f)| is_file_focus_eligible(f))
            .map(|(i, _)| i)
            .collect();
        eligible.sort_by(|&a, &b| {
            g.files[b]
                .score
                .cmp(&g.files[a].score)
                .then_with(|| {
                    (g.files[b].additions + g.files[b].deletions)
                        .cmp(&(g.files[a].additions + g.files[a].deletions))
                })
                .then_with(|| g.files[a].path.cmp(&g.files[b].path))
        });

        let mut picked: Vec<usize> = Vec::new();
        let mut picked_roles: HashMap<&str, usize> = HashMap::new();
        while picked.len() < per_chapter_cap {
            let next_best = eligible
                .iter()
                .copied()
                .filter(|idx| !picked.contains(idx))
                .max_by(|&a, &b| {
                    let role_count_a = picked_roles
                        .get(g.files[a].role.as_str())
                        .copied()
                        .unwrap_or(0) as u32;
                    let role_count_b = picked_roles
                        .get(g.files[b].role.as_str())
                        .copied()
                        .unwrap_or(0) as u32;
                    let eff_a = g.files[a]
                        .score
                        .saturating_sub(role_count_a.saturating_mul(14));
                    let eff_b = g.files[b]
                        .score
                        .saturating_sub(role_count_b.saturating_mul(14));
                    eff_a
                        .cmp(&eff_b)
                        .then_with(|| g.files[a].score.cmp(&g.files[b].score))
                        .then_with(|| {
                            (g.files[a].additions + g.files[a].deletions)
                                .cmp(&(g.files[b].additions + g.files[b].deletions))
                        })
                        .then_with(|| g.files[b].path.cmp(&g.files[a].path))
                });
            let Some(idx) = next_best else {
                break;
            };
            *picked_roles
                .entry(g.files[idx].role.as_str())
                .or_insert(0) += 1;
            picked.push(idx);
        }
        for idx in picked {
            g.files[idx].focus_tier = "key".to_string();
        }
    }

    // Pass 2: enforce global key-file budget while keeping >= 1 key file per eligible chapter
    let total_key: usize = groups
        .iter()
        .flat_map(|g| g.files.iter())
        .filter(|f| f.focus_tier == "key")
        .count();

    if total_key > MAX_KEY_FILES_GLOBAL {
        let mut keep: HashSet<(usize, usize)> = HashSet::new();
        // Guarantee top 1 key file per chapter that has one
        for (gi, g) in groups.iter().enumerate() {
            if let Some((fi, _)) = g
                .files
                .iter()
                .enumerate()
                .filter(|(_, f)| f.focus_tier == "key")
                .max_by_key(|(_, f)| f.score)
            {
                keep.insert((gi, fi));
            }
        }
        let mut remaining: Vec<(usize, usize, u32)> = Vec::new();
        for (gi, g) in groups.iter().enumerate() {
            for (fi, f) in g.files.iter().enumerate() {
                if f.focus_tier == "key" && !keep.contains(&(gi, fi)) {
                    remaining.push((gi, fi, f.score));
                }
            }
        }
        remaining.sort_by(|a, b| b.2.cmp(&a.2));
        for (gi, fi, _) in remaining {
            if keep.len() >= MAX_KEY_FILES_GLOBAL {
                break;
            }
            keep.insert((gi, fi));
        }
        for (gi, g) in groups.iter_mut().enumerate() {
            for (fi, f) in g.files.iter_mut().enumerate() {
                if f.focus_tier == "key" && !keep.contains(&(gi, fi)) {
                    f.focus_tier = "supporting".to_string();
                }
            }
        }
    }

    // Fallback: if PR has 0 key files (e.g., pure docs/tests/CSS PR), promote top 1 file so guide isn't empty
    let any_key = groups
        .iter()
        .flat_map(|g| g.files.iter())
        .any(|f| f.focus_tier == "key");
    if !any_key {
        let mut best: Option<(usize, usize, u32)> = None;
        for (gi, g) in groups.iter().enumerate() {
            for (fi, f) in g.files.iter().enumerate() {
                if best.is_none_or(|(_, _, s)| f.score > s) {
                    best = Some((gi, fi, f.score));
                }
            }
        }
        if let Some((gi, fi, _)) = best {
            groups[gi].files[fi].focus_tier = "key".to_string();
        }
    }

    // Pass 3: keep key files first inside each chapter, update key_file_count
    for g in groups.iter_mut() {
        g.files.sort_by(|a, b| {
            let ak = (a.focus_tier == "key") as u8;
            let bk = (b.focus_tier == "key") as u8;
            bk.cmp(&ak)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
                .then_with(|| a.path.cmp(&b.path))
        });
        g.key_file_count = g.files.iter().filter(|f| f.focus_tier == "key").count();
    }
}

fn build_pr_overview(
    thread_context: Option<&PrGuideThreadContext>,
    total_files: usize,
    important_files: usize,
    groups: &[PrGuideFeatureGroup],
) -> String {
    if total_files == 0 {
        return "No changes to review.".to_string();
    }

    let feature_titles: Vec<String> = groups
        .iter()
        .filter(|g| g.kind == "feature")
        .take(4)
        .map(|g| g.title.clone())
        .collect();
    let labels = if !feature_titles.is_empty() {
        feature_titles
    } else {
        groups.iter().take(4).map(|g| g.title.clone()).collect()
    };
    let list = format_human_list(&labels);

    let body = if important_files > 0 {
        let noun = if important_files == 1 {
            "high-impact file"
        } else {
            "high-impact files"
        };
        format!("{important_files} {noun} across {list}.")
    } else {
        let noun = if total_files == 1 { "file" } else { "files" };
        format!("{total_files} {noun} changed across {list}.")
    };

    if let Some(ctx) = thread_context {
        let lead = ctx
            .goal
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(ctx.title.as_str())
            .trim();
        if !lead.is_empty() {
            let short_lead: String = if lead.chars().count() > 96 {
                let cut: String = lead.chars().take(95).collect();
                format!("{}…", cut.trim_end())
            } else {
                lead.to_string()
            };
            return format!("{short_lead} — {body}");
        }
    }

    body
}

fn is_priority_role(role: &str) -> bool {
    matches!(role, "api" | "database" | "security" | "integration" | "logic")
}

fn normalize_numstat_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let (Some(open), Some(close)) = (trimmed.find('{'), trimmed.find('}')) {
        if open < close {
            let inside = &trimmed[open + 1..close];
            if let Some((_, new_part)) = inside.split_once("=>") {
                let prefix = &trimmed[..open];
                let suffix = &trimmed[close + 1..];
                let joined = format!("{prefix}{}{suffix}", new_part.trim());
                return joined.replace("//", "/").trim_start_matches('/').to_string();
            }
        }
    }
    if let Some((_, new_part)) = trimmed.split_once("=>") {
        return new_part.trim().to_string();
    }
    trimmed.to_string()
}

fn conventional_commit_prefix(subject: &str) -> Option<String> {
    let trimmed = subject.trim();
    let colon_idx = trimmed.find(':')?;
    if colon_idx == 0 || colon_idx > 32 {
        return None;
    }
    let head = trimmed[..colon_idx].trim();
    let base = head
        .split('(')
        .next()
        .unwrap_or(head)
        .trim()
        .trim_end_matches('!')
        .to_ascii_lowercase();
    if base.is_empty() || base.chars().any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        return None;
    }
    Some(base)
}

fn classify_commit(subject: &str, touched_paths: &[String]) -> (&'static str, &'static str) {
    if let Some(prefix) = conventional_commit_prefix(subject) {
        match prefix.as_str() {
            "feat" | "feature" => return ("feature", "key"),
            "fix" | "bugfix" | "hotfix" => return ("fix", "key"),
            "sec" | "security" => return ("security", "key"),
            "perf" => return ("perf", "key"),
            "api" | "schema" | "migration" => return ("api", "key"),
            "style" | "css" | "ui-polish" => return ("style", "supporting"),
            "format" | "fmt" | "lint" => return ("format", "supporting"),
            "refactor" | "rename" | "cleanup" | "clean" | "move" => return ("refactor", "supporting"),
            "test" | "tests" => return ("test", "supporting"),
            "docs" | "doc" => return ("docs", "supporting"),
            "chore" | "build" | "ci" | "deps" | "typo" | "wiring" => return ("chore", "supporting"),
            _ => {}
        }
    }

    if !touched_paths.is_empty() {
        let all_tests = touched_paths
            .iter()
            .all(|p| is_test_path(&p.replace('\\', "/").to_ascii_lowercase()));
        if all_tests {
            return ("test", "supporting");
        }
        let all_docs = touched_paths
            .iter()
            .all(|p| is_docs_path(&p.replace('\\', "/").to_ascii_lowercase()));
        if all_docs {
            return ("docs", "supporting");
        }
        let all_generated = touched_paths
            .iter()
            .all(|p| is_generated_path(&p.replace('\\', "/").to_ascii_lowercase()));
        if all_generated {
            return ("chore", "supporting");
        }
    }

    let lower = subject.to_ascii_lowercase();
    if lower.contains("format")
        || lower.contains("prettier")
        || lower.contains("eslint")
        || lower.contains("rustfmt")
        || lower.contains("whitespace")
    {
        return ("format", "supporting");
    }
    if lower.contains("styling")
        || lower.contains("padding")
        || lower.contains("margin")
        || lower.contains("border-radius")
    {
        return ("style", "supporting");
    }
    if lower.contains("rename")
        || lower.contains("refactor")
        || lower.contains("cleanup")
        || lower.contains("unused import")
    {
        return ("refactor", "supporting");
    }
    if lower.contains("unit test") || lower.contains("add test") {
        return ("test", "supporting");
    }
    if lower.contains("readme") || lower.contains("documentation") {
        return ("docs", "supporting");
    }
    if lower.contains("typo") || lower.contains("chore") {
        return ("chore", "supporting");
    }

    ("logic", "key")
}

fn classify_file_commit(
    subject: &str,
    path: &str,
    _role: &str,
    hunks: &[PrGuideHunkItem],
) -> (&'static str, &'static str) {
    let (mut category, mut importance) = classify_commit(subject, &[path.to_string()]);

    if let Some(sec_or_schema) = hunks
        .iter()
        .find(|h| matches!(h.category.as_str(), "security" | "schema"))
    {
        let cat = if sec_or_schema.category == "security" {
            "security"
        } else {
            "schema"
        };
        return (cat, "key");
    }

    let has_explicit_key_prefix = conventional_commit_prefix(subject).is_some_and(|p| {
        matches!(
            p.as_str(),
            "feat" | "feature" | "fix" | "bugfix" | "hotfix" | "sec" | "security" | "perf" | "api" | "schema" | "migration"
        )
    });

    if importance == "key"
        && !has_explicit_key_prefix
        && !hunks.is_empty()
        && hunks.iter().all(|h| h.importance != "key")
    {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for h in hunks {
            *counts.entry(h.category.as_str()).or_insert(0) += 1;
        }
        let dominant = counts
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|(cat, _)| cat)
            .unwrap_or("boilerplate");
        category = match dominant {
            "imports" => "imports",
            "style" => "style",
            "test" => "test",
            "docs" => "docs",
            _ => "chore",
        };
        importance = "supporting";
    }

    (category, importance)
}

fn collect_branch_commits(
    repo_path: &Path,
    effective_mode: &str,
    has_head: bool,
    base_ref: Option<&str>,
) -> (Vec<PrGuideCommitItem>, HashMap<String, (usize, usize)>) {
    if effective_mode != "branch" || !has_head {
        return (Vec::new(), HashMap::new());
    }
    let Some(base_target) = resolve_diff_base_target(repo_path, effective_mode, has_head, base_ref)
    else {
        return (Vec::new(), HashMap::new());
    };
    let range = if base_target == EMPTY_TREE_HASH {
        "HEAD".to_string()
    } else {
        format!("{base_target}..HEAD")
    };
    let Ok(bytes) = run_git(
        repo_path,
        &[
            "log",
            "--no-merges",
            "--reverse",
            "--max-count=40",
            "--numstat",
            "--format====COMMIT===%H%x1f%h%x1f%s%x1f%aI",
            &range,
        ],
    ) else {
        return (Vec::new(), HashMap::new());
    };

    struct PendingCommit {
        sha: String,
        short_sha: String,
        subject: String,
        committed_at: String,
        touched_paths: Vec<String>,
        additions: u64,
        deletions: u64,
    }

    let mut parsed_commits: Vec<PendingCommit> = Vec::new();
    let mut current: Option<PendingCommit> = None;

    let raw_text = String::from_utf8_lossy(&bytes);
    for line in raw_text.lines() {
        if let Some(rest) = line.strip_prefix("===COMMIT===") {
            if let Some(prev) = current.take() {
                parsed_commits.push(prev);
                if parsed_commits.len() >= MAX_COMMITS_TO_SCAN {
                    break;
                }
            }
            let mut parts = rest.splitn(4, '\x1f');
            let sha = parts.next().unwrap_or("").trim().to_string();
            let short_sha = parts.next().unwrap_or("").trim().to_string();
            let subject = parts.next().unwrap_or("").trim().to_string();
            let committed_at = parts.next().unwrap_or("").trim().to_string();
            if !sha.is_empty() {
                current = Some(PendingCommit {
                    sha,
                    short_sha,
                    subject,
                    committed_at,
                    touched_paths: Vec::new(),
                    additions: 0,
                    deletions: 0,
                });
            }
        } else if let Some(ref mut cur) = current {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut cols = trimmed.splitn(3, '\t');
            let add_s = cols.next().unwrap_or("0");
            let del_s = cols.next().unwrap_or("0");
            let Some(raw_path) = cols.next() else {
                continue;
            };
            let norm_path = normalize_numstat_path(raw_path);
            if norm_path.is_empty() {
                continue;
            }
            cur.additions += add_s.parse::<u64>().unwrap_or(0);
            cur.deletions += del_s.parse::<u64>().unwrap_or(0);
            if !cur.touched_paths.contains(&norm_path) {
                cur.touched_paths.push(norm_path);
            }
        }
    }
    if let Some(last) = current {
        if parsed_commits.len() < MAX_COMMITS_TO_SCAN {
            parsed_commits.push(last);
        }
    }

    let mut out_commits: Vec<PrGuideCommitItem> = Vec::with_capacity(parsed_commits.len());
    let mut file_counts: HashMap<String, (usize, usize)> = HashMap::new();

    for c in parsed_commits {
        let (category, importance) = classify_commit(&c.subject, &c.touched_paths);
        let is_key = importance == "key";
        for p in &c.touched_paths {
            let entry = file_counts.entry(p.clone()).or_insert((0, 0));
            entry.0 += 1;
            if is_key {
                entry.1 += 1;
            }
        }
        out_commits.push(PrGuideCommitItem {
            sha: c.sha,
            short_sha: c.short_sha,
            subject: c.subject,
            committed_at: c.committed_at,
            category: category.to_string(),
            importance: importance.to_string(),
            file_count: c.touched_paths.len(),
            additions: c.additions,
            deletions: c.deletions,
        });
    }

    (out_commits, file_counts)
}

fn count_diff_add_del(diff_text: &str) -> (u64, u64) {
    let mut additions = 0u64;
    let mut deletions = 0u64;
    for line in diff_text.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            additions += 1;
        } else if line.starts_with('-') {
            deletions += 1;
        }
    }
    (additions, deletions)
}

fn collect_file_commits(
    repo_path: &Path,
    effective_mode: &str,
    has_head: bool,
    base_ref: Option<&str>,
    dirty_count: usize,
    clean_path: &str,
    role: &str,
) -> Vec<PrGuideFileCommit> {
    if effective_mode != "branch" || !has_head {
        return Vec::new();
    }
    let Some(base_target) = resolve_diff_base_target(repo_path, effective_mode, has_head, base_ref)
    else {
        return Vec::new();
    };
    let range = if base_target == EMPTY_TREE_HASH {
        "HEAD".to_string()
    } else {
        format!("{base_target}..HEAD")
    };

    let Ok(log_bytes) = run_git(
        repo_path,
        &[
            "log",
            "--no-merges",
            "--reverse",
            "--max-count=20",
            "--format=%H%x1f%h%x1f%s%x1f%aI",
            &range,
            "--",
            clean_path,
        ],
    ) else {
        return Vec::new();
    };

    let mut commits: Vec<PrGuideFileCommit> = Vec::new();
    let log_str = String::from_utf8_lossy(&log_bytes);

    for line in log_str.lines() {
        if commits.len() >= MAX_FILE_COMMITS {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(4, '\x1f');
        let sha = parts.next().unwrap_or("").trim().to_string();
        let short_sha = parts.next().unwrap_or("").trim().to_string();
        let subject = parts.next().unwrap_or("").trim().to_string();
        let committed_at = parts.next().unwrap_or("").trim().to_string();
        if sha.is_empty() {
            continue;
        }

        let Ok(show_bytes) = run_git(
            repo_path,
            &["show", "--format=", "-M", "--root", &sha, "--", clean_path],
        ) else {
            continue;
        };
        let raw_show = String::from_utf8_lossy(&show_bytes);
        let (commit_diff, _) = truncate_utf8(&raw_show, MAX_PER_COMMIT_DIFF_BYTES);
        if commit_diff.trim().is_empty() {
            continue;
        }

        let (additions, deletions) = count_diff_add_del(&commit_diff);
        let hunks = parse_and_score_hunks(clean_path, role, &commit_diff);
        let key_hunk_count = hunks.iter().filter(|h| h.importance == "key").count();
        let total_hunk_count = hunks.len();
        let (category, importance) = classify_file_commit(&subject, clean_path, role, &hunks);

        commits.push(PrGuideFileCommit {
            sha,
            short_sha,
            subject,
            committed_at,
            category: category.to_string(),
            importance: importance.to_string(),
            additions,
            deletions,
            diff: commit_diff,
            hunks,
            key_hunk_count,
            total_hunk_count,
        });
    }

    if dirty_count > 0 && !commits.is_empty() {
        if let Ok(wip_bytes) = run_git(repo_path, &["diff", "-M", "HEAD", "--", clean_path]) {
            let raw_wip = String::from_utf8_lossy(&wip_bytes);
            let (wip_diff, _) = truncate_utf8(&raw_wip, MAX_PER_COMMIT_DIFF_BYTES);
            if !wip_diff.trim().is_empty() {
                let (additions, deletions) = count_diff_add_del(&wip_diff);
                let hunks = parse_and_score_hunks(clean_path, role, &wip_diff);
                let key_hunk_count = hunks.iter().filter(|h| h.importance == "key").count();
                let total_hunk_count = hunks.len();
                let (category, importance) =
                    classify_file_commit("Uncommitted working tree changes", clean_path, role, &hunks);
                commits.push(PrGuideFileCommit {
                    sha: "working_tree".to_string(),
                    short_sha: "WIP".to_string(),
                    subject: "Uncommitted working tree changes".to_string(),
                    committed_at: Utc::now().to_rfc3339(),
                    category: category.to_string(),
                    importance: importance.to_string(),
                    additions,
                    deletions,
                    diff: wip_diff,
                    hunks,
                    key_hunk_count,
                    total_hunk_count,
                });
            }
        }
    }

    commits
}

fn empty_pr_guide_response(
    roots: Vec<PrGuideRoot>,
    active_root: Option<String>,
    repo_name: String,
    requested_mode: &str,
    thread_context: Option<PrGuideThreadContext>,
    generated_at: String,
) -> PrGuideResponse {
    PrGuideResponse {
        roots,
        active_root,
        repo_name,
        is_git_repo: false,
        branch: String::new(),
        base_ref: None,
        requested_mode: requested_mode.to_string(),
        effective_mode: if requested_mode == "branch" {
            "branch".to_string()
        } else {
            "working_tree".to_string()
        },
        dirty_count: 0,
        thread_context,
        overview: "Attach a git repository to generate a Guide.".to_string(),
        summary: PrGuideSummary {
            total_files: 0,
            key_files: 0,
            important_files: 0,
            total_additions: 0,
            total_deletions: 0,
            implementation_additions: 0,
            implementation_deletions: 0,
            review_minutes: 0,
            focused_review_minutes: 0,
        },
        must_review: Vec::new(),
        groups: Vec::new(),
        commits: Vec::new(),
        generated_at,
        guide_doc: None,
    }
}

fn build_pr_guide_for_repo(
    roots: Vec<PrGuideRoot>,
    selected_root: Option<&PrGuideRoot>,
    requested_mode: &str,
    thread_context: Option<PrGuideThreadContext>,
    spec_sections: &[SpecFeatureSection],
) -> PrGuideResponse {
    let generated_at = Utc::now().to_rfc3339();
    let Some(root) = selected_root else {
        return empty_pr_guide_response(
            roots,
            None,
            String::new(),
            requested_mode,
            thread_context,
            generated_at,
        );
    };

    let active_root = Some(root.path.clone());
    let repo_path = PathBuf::from(&root.path);
    let repo_name = if !root.label.trim().is_empty() {
        root.label.clone()
    } else {
        dir_display_name(&repo_path)
    };

    if !root.is_git_repo {
        return empty_pr_guide_response(
            roots,
            active_root,
            repo_name,
            requested_mode,
            thread_context,
            generated_at,
        );
    }

    let (has_head, branch, base_ref, dirty_count) = detect_git_state(&repo_path);
    let effective_mode = match requested_mode {
        "working_tree" => "working_tree",
        "branch" => "branch",
        _ => {
            if dirty_count > 0 {
                "working_tree"
            } else {
                "branch"
            }
        }
    };

    let (commits, file_commit_counts) =
        collect_branch_commits(&repo_path, effective_mode, has_head, base_ref.as_deref());
    let diff_target = resolve_diff_base_target(&repo_path, effective_mode, has_head, base_ref.as_deref());
    let raw_files = collect_changed_files(&repo_path, diff_target.as_deref());

    let mut scan_indices: Vec<usize> = (0..raw_files.len()).collect();
    scan_indices.sort_by(|&a, &b| {
        let fa = &raw_files[a];
        let fb = &raw_files[b];
        let pa = is_test_path(&fa.path.to_ascii_lowercase())
            || is_docs_path(&fa.path.to_ascii_lowercase());
        let pb = is_test_path(&fb.path.to_ascii_lowercase())
            || is_docs_path(&fb.path.to_ascii_lowercase());
        pa.cmp(&pb)
            .then_with(|| (fb.additions + fb.deletions).cmp(&(fa.additions + fa.deletions)))
            .then_with(|| fa.path.cmp(&fb.path))
    });
    let scan_set: HashSet<usize> = scan_indices.into_iter().take(MAX_FILES_TO_SCAN).collect();

    let tracked_scan_paths: Vec<&str> = raw_files
        .iter()
        .enumerate()
        .filter(|(idx, rf)| scan_set.contains(idx) && rf.status != "untracked")
        .map(|(_, rf)| rf.path.as_str())
        .collect();
    let mut batched_diffs =
        fetch_tracked_diffs_batch(&repo_path, diff_target.as_deref(), &tracked_scan_paths);

    let mut analyzed: Vec<AnalyzedFile> = Vec::with_capacity(raw_files.len());
    for (idx, rf) in raw_files.iter().enumerate() {
        let diff_text = if scan_set.contains(&idx) {
            if rf.status == "untracked" {
                read_untracked_diff_for_scan(&repo_path, &rf.path)
            } else {
                batched_diffs.remove(&rf.path).unwrap_or_default()
            }
        } else {
            String::new()
        };
        let mut item = score_and_classify_file(
            &rf.path,
            &rf.status,
            rf.additions,
            rf.deletions,
            &diff_text,
        );
        if let Some(&(commit_count, key_commit_count)) = file_commit_counts.get(&rf.path) {
            item.commit_count = commit_count;
            item.key_commit_count = key_commit_count;
        }
        analyzed.push(analyze_file_tokens(item, &diff_text));
    }

    let groups = cluster_files_vertically(analyzed, spec_sections);

    let all_items: Vec<PrGuideFileItem> = groups
        .iter()
        .flat_map(|g| g.files.iter().cloned())
        .collect();

    let mut must_candidates: Vec<PrGuideFileItem> = all_items
        .iter()
        .filter(|item| !matches!(item.role.as_str(), "docs" | "test") && item.score >= 65)
        .cloned()
        .collect();
    if must_candidates.is_empty() {
        must_candidates = all_items
            .iter()
            .filter(|item| item.role != "docs")
            .cloned()
            .collect();
    }
    must_candidates.sort_by(|a, b| {
        is_priority_role(&b.role)
            .cmp(&is_priority_role(&a.role))
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
            .then_with(|| a.path.cmp(&b.path))
    });
    must_candidates.truncate(5);

    let total_files = all_items.len();
    let key_files = all_items
        .iter()
        .filter(|i| i.focus_tier == "key")
        .count();
    let important_files = all_items
        .iter()
        .filter(|i| i.importance == "critical" || i.importance == "high")
        .count();
    let total_additions: u64 = all_items.iter().map(|i| i.additions).sum();
    let total_deletions: u64 = all_items.iter().map(|i| i.deletions).sum();
    let implementation_additions: u64 = all_items
        .iter()
        .filter(|i| !i.is_test && !i.is_generated && i.role != "docs")
        .map(|i| i.additions)
        .sum();
    let implementation_deletions: u64 = all_items
        .iter()
        .filter(|i| !i.is_test && !i.is_generated && i.role != "docs")
        .map(|i| i.deletions)
        .sum();
    let review_minutes = if total_files == 0 {
        0
    } else {
        let est = ((total_additions + total_deletions) as f64 / 55.0)
            + (important_files as f64 * 1.5);
        est.ceil().clamp(1.0, 90.0) as u32
    };
    let focused_review_minutes = if total_files == 0 {
        0
    } else {
        let key_churn: u64 = all_items
            .iter()
            .filter(|i| i.focus_tier == "key")
            .map(|i| {
                let ratio = if i.total_hunk_count > 0 && i.key_hunk_count > 0 {
                    (i.key_hunk_count as f64 / i.total_hunk_count as f64).clamp(0.18, 1.0)
                } else {
                    1.0
                };
                ((i.additions + i.deletions) as f64 * ratio) as u64
            })
            .sum();
        let est = (key_churn as f64 / 45.0) + (key_files as f64 * 1.1);
        est.ceil().clamp(1.0, 45.0) as u32
    };
    let overview = build_pr_overview(
        thread_context.as_ref(),
        total_files,
        important_files,
        &groups,
    );

    PrGuideResponse {
        roots,
        active_root,
        repo_name,
        is_git_repo: true,
        branch,
        base_ref,
        requested_mode: requested_mode.to_string(),
        effective_mode: effective_mode.to_string(),
        dirty_count,
        thread_context,
        overview,
        summary: PrGuideSummary {
            total_files,
            key_files,
            important_files,
            total_additions,
            total_deletions,
            implementation_additions,
            implementation_deletions,
            review_minutes,
            focused_review_minutes,
        },
        must_review: must_candidates,
        groups,
        commits,
        generated_at,
        guide_doc: None,
    }
}

pub fn resolve_guide_repo_name(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
    requested_root: Option<&str>,
) -> Result<Option<String>, (StatusCode, String)> {
    let roots = resolve_pr_guide_roots(db, scope_type, scope_id);
    let Some(root) = select_allowed_root(&roots, requested_root)? else {
        return Ok(None);
    };
    if !root.is_git_repo {
        return Ok(None);
    }
    let repo_path = PathBuf::from(&root.path);
    let repo_name = if !root.label.trim().is_empty() {
        root.label.clone()
    } else {
        dir_display_name(&repo_path)
    };
    Ok(Some(repo_name))
}

pub fn build_pr_guide(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
    requested_root: Option<&str>,
    requested_mode: Option<&str>,
) -> Result<PrGuideResponse, (StatusCode, String)> {
    let mode = normalize_requested_mode(requested_mode)?;
    let roots = resolve_pr_guide_roots(db, scope_type, scope_id);
    let selected = select_allowed_root(&roots, requested_root)?.cloned();
    let (thread_context, spec_sections) = load_thread_feature_context(db, scope_type, scope_id);
    let mut resp = build_pr_guide_for_repo(
        roots,
        selected.as_ref(),
        &mode,
        thread_context,
        &spec_sections,
    );
    if resp.is_git_repo && resp.active_root.is_some() {
        resp.guide_doc = crate::guide_store::sync_guide_doc(&resp, scope_type, scope_id).ok();
    }
    Ok(resp)
}

fn truncate_utf8(raw: &str, max_bytes: usize) -> (String, bool) {
    if raw.len() <= max_bytes {
        return (raw.to_string(), false);
    }
    let mut cut = max_bytes;
    while cut > 0 && !raw.is_char_boundary(cut) {
        cut -= 1;
    }
    (raw[..cut].to_string(), true)
}

pub fn get_file_diff_for_repo(
    repo_path: &Path,
    requested_mode: &str,
    rel_path: &str,
) -> Result<PrGuideDiffResponse, (StatusCode, String)> {
    let clean_path = validate_repo_relative_path(rel_path)?;
    ensure_path_inside_repo(repo_path, &clean_path)?;

    let (has_head, _branch, base_ref, dirty_count) = detect_git_state(repo_path);
    let effective_mode = match requested_mode {
        "working_tree" => "working_tree",
        "branch" => "branch",
        _ => {
            if dirty_count > 0 {
                "working_tree"
            } else {
                "branch"
            }
        }
    };

    let untracked = list_untracked_files(repo_path);
    if untracked.iter().any(|p| p == &clean_path) {
        let full_path = repo_path.join(&clean_path);
        let Some((text, read_truncated)) = read_bounded_text(&full_path, MAX_DIFF_RESPONSE_BYTES)
        else {
            return Ok(PrGuideDiffResponse {
                path: clean_path,
                status: "untracked".to_string(),
                additions: 0,
                deletions: 0,
                diff: "Binary file or unreadable untracked file.".to_string(),
                truncated: false,
                hunks: Vec::new(),
                key_hunk_count: 0,
                total_hunk_count: 0,
                commits: Vec::new(),
                key_commit_count: 0,
                total_commit_count: 0,
            });
        };
        let lines: Vec<&str> = text.lines().collect();
        let line_count = lines.len() as u64;
        let mut unified = format!(
            "diff --git a/{p} b/{p}\nnew file mode 100644\n--- /dev/null\n+++ b/{p}\n@@ -0,0 +1,{n} @@\n",
            p = clean_path,
            n = line_count
        );
        for line in lines {
            unified.push('+');
            unified.push_str(line);
            unified.push('\n');
        }
        let (diff, text_truncated) = truncate_utf8(&unified, MAX_DIFF_RESPONSE_BYTES);
        let role = classify_file_role(&clean_path, &diff);
        let hunks = parse_and_score_hunks(&clean_path, role, &diff);
        let key_hunk_count = hunks.iter().filter(|h| h.importance == "key").count();
        let total_hunk_count = hunks.len();
        return Ok(PrGuideDiffResponse {
            path: clean_path,
            status: "untracked".to_string(),
            additions: line_count,
            deletions: 0,
            diff,
            truncated: read_truncated || text_truncated,
            hunks,
            key_hunk_count,
            total_hunk_count,
            commits: Vec::new(),
            key_commit_count: 0,
            total_commit_count: 0,
        });
    }

    let (raw_diff_bytes, numstat, statuses) =
        if let Some(target) =
            resolve_diff_base_target(repo_path, effective_mode, has_head, base_ref.as_deref())
        {
            let diff_bytes =
                run_git(repo_path, &["diff", "-M", &target, "--", &clean_path]).unwrap_or_default();
            let ns = run_git(
                repo_path,
                &["diff", "--numstat", "-z", "-M", &target, "--", &clean_path],
            )
            .map(|b| parse_numstat_z(&b))
            .unwrap_or_default();
            let st = run_git(
                repo_path,
                &[
                    "diff",
                    "--name-status",
                    "-z",
                    "-M",
                    &target,
                    "--",
                    &clean_path,
                ],
            )
            .map(|b| parse_name_status_z(&b))
            .unwrap_or_default();
            (diff_bytes, ns, st)
        } else {
            let diff_bytes = run_git(repo_path, &["diff", "-M", "--cached", "--", &clean_path])
                .unwrap_or_default();
            let ns = run_git(
                repo_path,
                &["diff", "--numstat", "-z", "-M", "--cached", "--", &clean_path],
            )
            .map(|b| parse_numstat_z(&b))
            .unwrap_or_default();
            let st = run_git(
                repo_path,
                &[
                    "diff",
                    "--name-status",
                    "-z",
                    "-M",
                    "--cached",
                    "--",
                    &clean_path,
                ],
            )
            .map(|b| parse_name_status_z(&b))
            .unwrap_or_default();
            (diff_bytes, ns, st)
        };

    let (additions, deletions) = numstat.get(&clean_path).copied().unwrap_or((0, 0));
    let status = statuses
        .into_iter()
        .find(|(p, _)| p == &clean_path)
        .map(|(_, s)| s)
        .unwrap_or_else(|| "modified".to_string());

    let raw_str = String::from_utf8_lossy(&raw_diff_bytes);
    let (diff, truncated) = truncate_utf8(&raw_str, MAX_DIFF_RESPONSE_BYTES);
    let role = classify_file_role(&clean_path, &diff);
    let hunks = parse_and_score_hunks(&clean_path, role, &diff);
    let key_hunk_count = hunks.iter().filter(|h| h.importance == "key").count();
    let total_hunk_count = hunks.len();
    let commits = collect_file_commits(
        repo_path,
        effective_mode,
        has_head,
        base_ref.as_deref(),
        dirty_count,
        &clean_path,
        role,
    );
    let key_commit_count = commits.iter().filter(|c| c.importance == "key").count();
    let total_commit_count = commits.len();

    Ok(PrGuideDiffResponse {
        path: clean_path,
        status,
        additions,
        deletions,
        diff,
        truncated,
        hunks,
        key_hunk_count,
        total_hunk_count,
        commits,
        key_commit_count,
        total_commit_count,
    })
}

pub fn get_file_diff(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
    requested_root: Option<&str>,
    requested_mode: Option<&str>,
    rel_path: &str,
) -> Result<PrGuideDiffResponse, (StatusCode, String)> {
    let mode = normalize_requested_mode(requested_mode)?;
    let roots = resolve_pr_guide_roots(db, scope_type, scope_id);
    let selected = select_allowed_root(&roots, requested_root)?.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "No git workspace root is available.".to_string(),
        )
    })?;
    if !selected.is_git_repo {
        return Err((
            StatusCode::BAD_REQUEST,
            "Selected workspace root is not a git repository.".to_string(),
        ));
    }
    get_file_diff_for_repo(Path::new(&selected.path), &mode, rel_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectReq, CreateThreadReq, ThreadWorkflow};
    use uuid::Uuid;

    fn run_test_git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("git command should run");
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn test_role_classification_and_symbol_extraction() {
        let route_diff = r#"@@ -10,2 +10,8 @@ pub fn build_router(state: AppState) -> Router {
+pub async fn get_pr_guide(State(state): State<AppState>) -> Response {
+    // .route("/api/workspace/pr-guide", get(get_pr_guide))
+}
+pub struct PrGuideQuery {}"#;
        let item = score_and_classify_file("backend/src/routes.rs", "modified", 60, 5, route_diff);
        assert_eq!(item.role, "api");
        assert!(item.score >= 115);
        assert_eq!(item.importance, "critical");
        assert!(item.symbols.contains(&"get_pr_guide".to_string()));
        assert!(item.symbols.contains(&"PrGuideQuery".to_string()));

        let db_diff = "+CREATE TABLE IF NOT EXISTS audit_events (id TEXT PRIMARY KEY);";
        let db_item = score_and_classify_file("backend/src/db.rs", "modified", 45, 2, db_diff);
        assert_eq!(db_item.role, "database");
        assert!(db_item.symbols.contains(&"audit_events".to_string()));
        assert!(db_item
            .signals
            .iter()
            .any(|s| s == "Schema/migration change"));

        let sec_diff = "+if !check_auth_token(token) { return StatusCode::FORBIDDEN; }";
        let sec_item = score_and_classify_file("backend/src/auth.rs", "modified", 20, 4, sec_diff);
        assert_eq!(sec_item.role, "security");
        assert!(sec_item.signals.iter().any(|s| s == "Auth/security logic"));

        assert_eq!(classify_file_role("backend/src/integrations.rs", ""), "integration");
        assert_eq!(classify_file_role("backend/src/runs.rs", ""), "logic");
        assert_eq!(classify_file_role("src/lib/components/PrGuideView.svelte", ""), "ui");
        assert_eq!(classify_file_role("docs/PR_GUIDE.md", ""), "docs");
        assert_eq!(classify_file_role("src/lib/api.test.ts", ""), "test");
        assert_eq!(classify_file_role(".gitignore", ""), "config");

        // Known logic/utility stems stay `logic` even when diff contains SQL/route/type strings
        let prg = score_and_classify_file(
            "backend/src/pr_guide.rs",
            "untracked",
            120,
            0,
            "+if upper.contains(\"CREATE TABLE\") || diff.contains(\".route(\") {}",
        );
        assert_eq!(prg.role, "logic");
        assert!(!prg.is_test);
        assert!(!prg.is_generated);

        let orch = score_and_classify_file(
            "backend/src/orchestrator.rs",
            "modified",
            40,
            5,
            "+// CREATE TABLE roles (id TEXT PRIMARY KEY);",
        );
        assert_eq!(orch.role, "logic");

        let diff_ts = score_and_classify_file(
            "src/lib/diff.ts",
            "untracked",
            95,
            0,
            "+export type DiffLineKind = 'add' | 'del' | 'ctx';\n+export function parseUnifiedDiff() {}",
        );
        assert_eq!(diff_ts.role, "logic");

        let test_file = score_and_classify_file("src/lib/api.test.ts", "modified", 30, 5, "");
        assert!(test_file.is_test);
        assert!(!test_file.is_generated);

        let lock_file = score_and_classify_file("Cargo.lock", "modified", 500, 200, "");
        assert!(!lock_file.is_test);
        assert!(lock_file.is_generated);
    }

    #[test]
    fn test_validate_repo_relative_path_rejects_traversal() {
        assert!(validate_repo_relative_path("backend/src/routes.rs").is_ok());
        assert!(validate_repo_relative_path("../secrets.txt").is_err());
        assert!(validate_repo_relative_path("src/../../etc/passwd").is_err());
        assert!(validate_repo_relative_path("/etc/passwd").is_err());
        assert!(validate_repo_relative_path("foo\0bar").is_err());
        assert!(validate_repo_relative_path(".git/config").is_err());
        assert!(validate_repo_relative_path("   ").is_err());
    }

    #[test]
    fn test_vertical_functionality_clustering_pairs_backend_and_ui() {
        let tmp =
            std::env::temp_dir().join(format!("clankers-pr-guide-vert-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        run_test_git(&tmp, &["init", "-b", "main"]);
        run_test_git(&tmp, &["config", "user.email", "test@clankers.dev"]);
        run_test_git(&tmp, &["config", "user.name", "Clankers Test"]);

        fs::create_dir_all(tmp.join("backend/src")).unwrap();
        fs::create_dir_all(tmp.join("src/components")).unwrap();
        fs::write(tmp.join("README.md"), "# App\n").unwrap();
        run_test_git(&tmp, &["add", "."]);
        run_test_git(&tmp, &["commit", "-m", "init"]);

        // Two distinct vertical features: Billing (backend + UI) and Auth (backend + UI)
        fs::write(
            tmp.join("backend/src/billing.rs"),
            "pub fn create_billing_invoice(amount: u64) -> u64 { amount }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("src/components/BillingView.svelte"),
            "<script>export function renderBillingInvoice() {}</script><div>Billing</div>\n",
        )
        .unwrap();
        fs::write(
            tmp.join("backend/src/auth.rs"),
            "pub fn verify_auth_session(token: &str) -> bool { !token.is_empty() }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("src/components/AuthForm.svelte"),
            "<script>export function submitAuthLogin() {}</script><form>Auth</form>\n",
        )
        .unwrap();
        fs::write(tmp.join("NOTES.md"), "# Release Notes\n").unwrap();

        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "Vertical Repo".into(),
                description: String::new(),
                path: Some(tmp.to_string_lossy().to_string()),
                color: "#4d9bff".into(),
            })
            .unwrap();

        let guide = build_pr_guide(&db, "global", None, Some(&proj.path), Some("auto")).unwrap();
        assert!(guide.is_git_repo);
        assert_eq!(guide.summary.total_files, 5);

        let billing_group = guide
            .groups
            .iter()
            .find(|g| g.title == "Billing")
            .expect("expected vertical Billing group");
        let billing_paths: Vec<&str> = billing_group.files.iter().map(|f| f.path.as_str()).collect();
        assert!(billing_paths.contains(&"backend/src/billing.rs"));
        assert!(billing_paths.contains(&"src/components/BillingView.svelte"));
        assert_eq!(billing_group.kind, "feature");

        let auth_group = guide
            .groups
            .iter()
            .find(|g| g.title == "Auth")
            .expect("expected vertical Auth group");
        let auth_paths: Vec<&str> = auth_group.files.iter().map(|f| f.path.as_str()).collect();
        assert!(auth_paths.contains(&"backend/src/auth.rs"));
        assert!(auth_paths.contains(&"src/components/AuthForm.svelte"));
        assert_eq!(auth_group.kind, "feature");

        let docs_group = guide
            .groups
            .iter()
            .find(|g| g.kind == "docs")
            .expect("expected trailing docs group");
        assert_eq!(docs_group.files[0].path, "NOTES.md");

        // Ensure NO horizontal layer titles exist & explanations are natural prose
        for g in &guide.groups {
            assert!(!matches!(
                g.title.as_str(),
                "Contracts & APIs" | "Database & Migrations" | "UI & Components"
            ));
            assert!(!g.summary.trim().is_empty());
            assert!(!g.explanation.trim().is_empty());
            assert!(!g.explanation.contains("— starts with"));
        }
        // NOTES.md (docs) is excluded from implementation_additions
        assert!(guide.summary.total_additions > guide.summary.implementation_additions);
        assert_eq!(guide.summary.implementation_additions, 4);

        // Diff for untracked file still works
        let diff = get_file_diff(
            &db,
            "global",
            None,
            Some(&proj.path),
            Some("auto"),
            "backend/src/billing.rs",
        )
        .unwrap();
        assert_eq!(diff.status, "untracked");
        assert!(diff.diff.contains("create_billing_invoice"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_spec_driven_thread_clustering_and_thread_context() {
        let tmp =
            std::env::temp_dir().join(format!("clankers-pr-guide-spec-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        run_test_git(&tmp, &["init", "-b", "main"]);
        run_test_git(&tmp, &["config", "user.email", "test@clankers.dev"]);
        run_test_git(&tmp, &["config", "user.name", "Clankers Test"]);

        fs::create_dir_all(tmp.join("backend/src")).unwrap();
        fs::create_dir_all(tmp.join("src/components")).unwrap();
        fs::write(tmp.join("README.md"), "# Demo\n").unwrap();
        run_test_git(&tmp, &["add", "."]);
        run_test_git(&tmp, &["commit", "-m", "initial"]);

        fs::write(
            tmp.join("backend/src/webhooks.rs"),
            "pub fn dispatch_webhook_event() {}\n",
        )
        .unwrap();
        fs::write(
            tmp.join("src/components/WebhookSettings.svelte"),
            "<div>Webhook Settings</div>\n",
        )
        .unwrap();
        fs::write(
            tmp.join("backend/src/audit_export.rs"),
            "pub fn generate_csv_export() {}\n",
        )
        .unwrap();

        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "Spec Repo".into(),
                description: String::new(),
                path: Some(tmp.to_string_lossy().to_string()),
                color: "#4d9bff".into(),
            })
            .unwrap();
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Webhooks & Audit Export".into(),
                slug: Some("webhooks-export".into()),
                topic: Some("Deliver outbound webhooks and CSV audit export".into()),
                participant_ids: vec!["bot-tech-lead".into()],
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

        let wf = ThreadWorkflow {
            stage: "done".into(),
            goal: "Ship outbound webhooks and audit CSV export".into(),
            difficulty: "moderate".into(),
            risk: "low".into(),
            needs_grill: false,
            team_applied: true,
            spec_markdown: "## Overview\nContext only.\n\n## Outbound Webhooks\nDispatch webhook events and configure webhook settings.\n\n## Audit CSV Export\nGenerate CSV export files for audit logs.\n\n## Verification\nRun cargo test.\n".into(),
            updated_at: Utc::now().to_rfc3339(),
            ..Default::default()
        };
        db.update_thread_workflow(&thread.id, Some(&wf)).unwrap();

        let guide = build_pr_guide(&db, "thread", Some(&thread.id), None, Some("auto")).unwrap();
        let ctx = guide
            .thread_context
            .as_ref()
            .expect("thread_context should be populated for thread scope");
        assert_eq!(ctx.thread_id, thread.id);
        assert_eq!(ctx.slug, "webhooks-export");
        assert_eq!(
            ctx.goal.as_deref(),
            Some("Ship outbound webhooks and audit CSV export")
        );
        assert_eq!(ctx.stage.as_deref(), Some("done"));
        assert!(guide
            .overview
            .contains("Ship outbound webhooks and audit CSV export"));

        let webhook_grp = guide
            .groups
            .iter()
            .find(|g| g.title == "Outbound Webhooks")
            .expect("spec heading Outbound Webhooks should form a group");
        assert_eq!(webhook_grp.file_count, 2);
        assert!(webhook_grp
            .explanation
            .contains("Dispatch webhook events and configure webhook settings"));

        let export_grp = guide
            .groups
            .iter()
            .find(|g| g.title == "Audit CSV Export")
            .expect("spec heading Audit CSV Export should form a group");
        assert_eq!(export_grp.files[0].path, "backend/src/audit_export.rs");
        assert!(export_grp
            .explanation
            .contains("Generate CSV export files for audit logs"));

        // Unknown root still rejected with 403 Forbidden
        let bad_root = build_pr_guide(&db, "thread", Some(&thread.id), Some("/tmp"), Some("auto"));
        assert_eq!(bad_root.unwrap_err().0, StatusCode::FORBIDDEN);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_real_repo_and_empty_or_branch_states_have_no_layer_titles() {
        // Non-git overview
        let non_git = build_pr_guide_for_repo(vec![], None, "auto", None, &[]);
        assert_eq!(
            non_git.overview,
            "Attach a git repository to generate a Guide."
        );

        // Real repo check (when running inside clankers git workspace)
        let db = Database::open_in_memory().unwrap();
        if let Ok(guide) = build_pr_guide(&db, "global", None, None, Some("auto")) {
            if guide.is_git_repo {
                for g in &guide.groups {
                    assert!(!matches!(
                        g.title.as_str(),
                        "Contracts & APIs"
                            | "Database & Migrations"
                            | "Auth, Security & Config"
                            | "Integrations"
                            | "Core Logic"
                            | "UI & Components"
                            | "Tests & Docs"
                    ));
                    assert!(!g.summary.trim().is_empty());
                    assert!(!g.explanation.trim().is_empty());
                    assert!(!g.explanation.contains("— starts with"));
                    assert_ne!(g.title, "Dev");
                }
            }
        }
    }

    #[test]
    fn test_hunk_scoring_filters_imports_styles_and_tests_and_surfaces_key_hunks() {
        let modified_rust_diff = r#"diff --git a/backend/src/routes.rs b/backend/src/routes.rs
--- a/backend/src/routes.rs
+++ b/backend/src/routes.rs
@@ -1,4 +1,6 @@
+use crate::auth;
+use crate::billing;
@@ -42,3 +44,10 @@ pub fn build_router(state: AppState) -> Router {
+pub async fn authorize_billing_route(token: &str) -> StatusCode {
+    if !check_auth_token(token) {
+        return StatusCode::FORBIDDEN;
+    }
+    StatusCode::OK
+}
@@ -180,2 +189,7 @@ mod tests {
+#[test]
+fn test_billing_stub() {
+    assert_eq!(1, 1);
+}"#;

        let mod_hunks = parse_and_score_hunks("backend/src/routes.rs", "api", modified_rust_diff);
        assert_eq!(mod_hunks.len(), 3);
        assert_eq!(mod_hunks[0].category, "imports");
        assert_eq!(mod_hunks[0].importance, "supporting");
        assert_eq!(mod_hunks[1].category, "security");
        assert_eq!(mod_hunks[1].importance, "key");
        assert_eq!(mod_hunks[2].category, "test");
        assert_eq!(mod_hunks[2].importance, "supporting");

        // Large newly added Svelte file: leading imports, core interactive logic, then <style> block
        let mut svelte_lines = vec![
            "<script lang=\"ts\">".to_string(),
            "  import { api } from '../api';".to_string(),
            "  import { store } from '../stores/app.svelte';".to_string(),
        ];
        for i in 0..10 {
            svelte_lines.push(format!("  import Icon{i} from 'lucide-svelte';"));
        }
        svelte_lines.push("  export function submitReviewAction() {".to_string());
        for i in 0..24 {
            svelte_lines.push(format!("    const step{i} = await api.saveStep({i});"));
        }
        svelte_lines.push("    if (store.activeThreadId) { return step0; }".to_string());
        svelte_lines.push("  }".to_string());
        svelte_lines.push("</script>".to_string());
        svelte_lines.push("<button onclick={() => submitReviewAction()}>Save</button>".to_string());
        svelte_lines.push("<style>".to_string());
        for i in 0..25 {
            svelte_lines.push(format!("  .btn-{i} {{ color: var(--text-primary); padding: 4px; }}"));
        }
        svelte_lines.push("</style>".to_string());

        let mut raw_unified = format!(
            "diff --git a/src/Widget.svelte b/src/Widget.svelte\nnew file mode 100644\n--- /dev/null\n+++ b/src/Widget.svelte\n@@ -0,0 +1,{} @@\n",
            svelte_lines.len()
        );
        for l in &svelte_lines {
            raw_unified.push('+');
            raw_unified.push_str(l);
            raw_unified.push('\n');
        }

        let svelte_hunks = parse_and_score_hunks("src/Widget.svelte", "ui", &raw_unified);
        assert!(svelte_hunks.len() >= 3, "expected synthetic hunks, got {}", svelte_hunks.len());
        assert_eq!(svelte_hunks[0].new_start, 1);
        assert!(svelte_hunks.iter().any(|h| h.category == "imports" && h.importance == "supporting"));
        assert!(svelte_hunks.iter().any(|h| h.category == "style" && h.importance == "supporting"));
        assert!(svelte_hunks.iter().any(|h| h.importance == "key"));
        // Verify sequential exact 1-based line ranges across split chunks
        let mut expected_line = 1u32;
        for h in &svelte_hunks {
            assert_eq!(h.new_start, expected_line);
            expected_line += h.line_count as u32;
        }
        assert_eq!(expected_line as usize - 1, svelte_lines.len());
    }

    #[test]
    fn test_chapter_file_scoping_caps_key_files_and_marks_supporting() {
        let tmp =
            std::env::temp_dir().join(format!("clankers-pr-guide-scope-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();

        run_test_git(&tmp, &["init", "-b", "main"]);
        run_test_git(&tmp, &["config", "user.email", "test@clankers.dev"]);
        run_test_git(&tmp, &["config", "user.name", "Clankers Test"]);

        fs::create_dir_all(tmp.join("backend/src")).unwrap();
        fs::create_dir_all(tmp.join("src/components")).unwrap();
        fs::create_dir_all(tmp.join("src/styles")).unwrap();
        fs::create_dir_all(tmp.join("tests")).unwrap();
        fs::write(tmp.join("README.md"), "# Demo\n").unwrap();
        run_test_git(&tmp, &["add", "."]);
        run_test_git(&tmp, &["commit", "-m", "initial"]);

        // 10+ files in the same "payments" feature area
        fs::write(
            tmp.join("backend/src/payments_api.rs"),
            "pub async fn create_payment_route() -> StatusCode { StatusCode::OK }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("backend/src/payments_security.rs"),
            "pub fn check_payment_auth(token: &str) -> bool { check_auth_token(token) }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("backend/src/payments_db.rs"),
            "pub fn migrate_payments() { let _ = \"CREATE TABLE payments (id TEXT)\"; }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("backend/src/payments_engine.rs"),
            "pub fn compute_payment_fee(amount: u64) -> u64 { if amount > 100 { amount / 10 } else { 1 } }\n",
        )
        .unwrap();
        for i in 1..=5 {
            fs::write(
                tmp.join(format!("src/components/PaymentsBadge{i}.svelte")),
                format!("<div>Badge {i}</div>\n"),
            )
            .unwrap();
        }
        fs::write(
            tmp.join("src/styles/payments.css"),
            ".pay-badge { color: red; }\n",
        )
        .unwrap();
        fs::write(
            tmp.join("tests/payments_test.rs"),
            "#[test] fn test_payments() { assert_eq!(1, 1); }\n",
        )
        .unwrap();
        fs::write(tmp.join("PAYMENTS.md"), "# Payments Docs\n").unwrap();

        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "Scoped Repo".into(),
                description: String::new(),
                path: Some(tmp.to_string_lossy().to_string()),
                color: "#4d9bff".into(),
            })
            .unwrap();

        let guide = build_pr_guide(&db, "global", None, Some(&proj.path), Some("auto")).unwrap();
        assert_eq!(guide.summary.total_files, 12);
        assert!(guide.summary.key_files <= 4, "expected scoped key_files <= 4, got {}", guide.summary.key_files);
        assert!(guide.summary.key_files < guide.summary.total_files);

        let all_files: Vec<&PrGuideFileItem> =
            guide.groups.iter().flat_map(|g| g.files.iter()).collect();
        let css_item = all_files.iter().find(|f| f.path == "src/styles/payments.css").unwrap();
        assert_eq!(css_item.focus_tier, "supporting");
        let test_item = all_files.iter().find(|f| f.path == "tests/payments_test.rs").unwrap();
        assert_eq!(test_item.focus_tier, "supporting");
        let docs_item = all_files.iter().find(|f| f.path == "PAYMENTS.md").unwrap();
        assert_eq!(docs_item.focus_tier, "supporting");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_atomic_commits_scope_file_diffs_to_key_commits() {
        let tmp = std::env::temp_dir().join(format!(
            "clankers-pr-guide-atomic-commits-{}",
            Uuid::new_v4()
        ));
        fs::create_dir_all(&tmp).unwrap();

        run_test_git(&tmp, &["init", "-b", "main"]);
        run_test_git(&tmp, &["config", "user.email", "test@clankers.dev"]);
        run_test_git(&tmp, &["config", "user.name", "Clankers Test"]);

        fs::create_dir_all(tmp.join("src")).unwrap();
        fs::write(
            tmp.join("src/core.ts"),
            "export function oldHelper(n: number) {\n  return n + 1;\n}\n",
        )
        .unwrap();
        fs::write(tmp.join("src/theme.ts"), "export const pad = 4;\n").unwrap();
        fs::write(tmp.join("src/core.test.ts"), "export const ok = true;\n").unwrap();
        run_test_git(&tmp, &["add", "."]);
        run_test_git(&tmp, &["commit", "-m", "initial"]);

        run_test_git(&tmp, &["checkout", "-b", "feat/rate-limiter"]);

        // 1. Refactor commit touching src/core.ts
        fs::write(
            tmp.join("src/core.ts"),
            "export function renamedHelper(n: number) {\n  return n + 1;\n}\n",
        )
        .unwrap();
        run_test_git(&tmp, &["add", "src/core.ts"]);
        run_test_git(&tmp, &["commit", "-m", "refactor: rename helper"]);

        // 2. Feature commit touching src/core.ts
        fs::write(
            tmp.join("src/core.ts"),
            "export function renamedHelper(n: number) {\n  return n + 1;\n}\n\nexport function checkRateLimit(count: number, max: number) {\n  if (count >= max) return false;\n  return true;\n}\n",
        )
        .unwrap();
        run_test_git(&tmp, &["add", "src/core.ts"]);
        run_test_git(&tmp, &["commit", "-m", "feat: add rate limiter"]);

        // 3. Style commit touching src/core.ts and src/theme.ts
        fs::write(
            tmp.join("src/core.ts"),
            "export function renamedHelper(n: number) {\n  return n + 1;\n}\n\nexport function checkRateLimit(count: number, max: number) {\n  if (count >= max) return false;\n  return true;\n}\n\nexport const panelRadius = 18;\n",
        )
        .unwrap();
        fs::write(tmp.join("src/theme.ts"), "export const pad = 8;\n").unwrap();
        run_test_git(&tmp, &["add", "src/core.ts", "src/theme.ts"]);
        run_test_git(&tmp, &["commit", "-m", "style: adjust formatting"]);

        // 4. Test commit touching src/core.test.ts
        fs::write(
            tmp.join("src/core.test.ts"),
            "import { checkRateLimit } from './core';\nexport const ok = checkRateLimit(1, 5);\n",
        )
        .unwrap();
        run_test_git(&tmp, &["add", "src/core.test.ts"]);
        run_test_git(&tmp, &["commit", "-m", "test: add rate limiter tests"]);

        let db = Database::open_in_memory().unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "Atomic Repo".into(),
                description: String::new(),
                path: Some(tmp.to_string_lossy().to_string()),
                color: "#4d9bff".into(),
            })
            .unwrap();

        let guide = build_pr_guide(&db, "global", None, Some(&proj.path), Some("branch")).unwrap();
        assert_eq!(guide.commits.len(), 4);
        let key_commits: Vec<&PrGuideCommitItem> = guide
            .commits
            .iter()
            .filter(|c| c.importance == "key")
            .collect();
        assert_eq!(key_commits.len(), 1);
        assert_eq!(key_commits[0].subject, "feat: add rate limiter");

        let all_files: Vec<&PrGuideFileItem> =
            guide.groups.iter().flat_map(|g| g.files.iter()).collect();
        let core_item = all_files.iter().find(|f| f.path == "src/core.ts").unwrap();
        assert_eq!(core_item.commit_count, 3);
        assert_eq!(core_item.key_commit_count, 1);
        assert_eq!(core_item.focus_tier, "key");

        let theme_item = all_files.iter().find(|f| f.path == "src/theme.ts").unwrap();
        assert_eq!(theme_item.commit_count, 1);
        assert_eq!(theme_item.key_commit_count, 0);
        assert_eq!(theme_item.focus_tier, "supporting");

        let core_diff = get_file_diff_for_repo(&tmp, "branch", "src/core.ts").unwrap();
        assert_eq!(core_diff.commits.len(), 3);
        assert_eq!(core_diff.total_commit_count, 3);
        assert_eq!(core_diff.key_commit_count, 1);
        let key_file_commits: Vec<&PrGuideFileCommit> = core_diff
            .commits
            .iter()
            .filter(|c| c.importance == "key")
            .collect();
        assert_eq!(key_file_commits.len(), 1);
        assert_eq!(key_file_commits[0].subject, "feat: add rate limiter");
        assert!(key_file_commits[0].diff.contains("+export function checkRateLimit"));
        assert!(!key_file_commits[0].diff.contains("+export function renamedHelper"));
        assert!(!key_file_commits[0].diff.contains("-export function oldHelper"));
        assert!(!key_file_commits[0].diff.contains("panelRadius"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
