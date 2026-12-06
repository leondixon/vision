use crate::pr_guide::{PrGuideCommitItem, PrGuideFeatureGroup, PrGuideFileItem, PrGuideResponse};
use chrono::Utc;
use ring::digest;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GuideUpdateFile {
    pub path: String,
    pub status: String,
    pub additions: u64,
    pub deletions: u64,
    pub summary: String,
    pub importance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuideUpdateEntry {
    pub id: String,
    pub revision: u32,
    pub title: String,
    pub is_initial: bool,
    pub summary: String,
    pub created_at: String,
    pub head_sha: Option<String>,
    pub commits: Vec<PrGuideCommitItem>,
    pub files: Vec<GuideUpdateFile>,
    pub reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuideDocState {
    pub doc_id: String,
    pub doc_path: String,
    pub display_path: String,
    pub repo_name: String,
    pub branch: String,
    pub created_at: String,
    pub updated_at: String,
    pub update_count: usize,
    pub unreviewed_update_count: usize,
    pub newly_appended: bool,
    pub last_head_sha: Option<String>,
    pub covered_commit_count: usize,
    pub reviewed_paths: Vec<String>,
    pub reviewed_update_ids: Vec<String>,
    pub updates: Vec<GuideUpdateEntry>,
    pub markdown: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct FileSnapshot {
    status: String,
    additions: u64,
    deletions: u64,
    #[serde(default)]
    key_changes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredGuideDoc {
    version: u32,
    doc_id: String,
    repo_name: String,
    branch: String,
    #[serde(default)]
    title: String,
    created_at: String,
    updated_at: String,
    last_head_sha: Option<String>,
    #[serde(default)]
    last_fingerprint: String,
    #[serde(default)]
    covered_commit_shas: Vec<String>,
    #[serde(default)]
    last_file_snapshots: BTreeMap<String, FileSnapshot>,
    #[serde(default)]
    reviewed_paths: Vec<String>,
    #[serde(default)]
    reviewed_update_ids: Vec<String>,
    #[serde(default)]
    updates: Vec<GuideUpdateEntry>,
}

pub fn guides_root_dir() -> Result<PathBuf, String> {
    if let Ok(raw) = std::env::var("CLANKERS_GUIDES_DIR") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    #[cfg(test)]
    {
        return Ok(std::env::temp_dir().join("clankers-test-guides"));
    }
    #[cfg(not(test))]
    {
        dirs::home_dir()
            .map(|h| h.join(".clankers").join("guides"))
            .ok_or_else(|| {
                "Unable to resolve user home directory for ~/.clankers/guides".to_string()
            })
    }
}

pub fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(64));
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() || lower == '_' {
            out.push(lower);
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') || out.ends_with('_') {
        out.pop();
    }
    while out.starts_with('-') || out.starts_with('_') {
        out.remove(0);
    }
    if out.len() > 64 {
        out.truncate(64);
        while out.ends_with('-') || out.ends_with('_') {
            out.pop();
        }
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

fn format_display_path(md_path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = md_path.strip_prefix(&home) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            return format!("~/{rel_str}");
        }
    }
    md_path.to_string_lossy().to_string()
}

fn resolve_doc_paths(
    base_dir: &Path,
    repo_name: &str,
    scope_type: &str,
    scope_id: Option<&str>,
    thread_slug: Option<&str>,
) -> (String, String, PathBuf, PathBuf) {
    let repo_slug = sanitize_slug(repo_name, "repo");
    let raw_scope = if scope_type.trim().eq_ignore_ascii_case("thread") {
        thread_slug
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| scope_id.map(str::trim).filter(|s| !s.is_empty()))
            .unwrap_or("thread")
    } else {
        "workspace"
    };
    let doc_slug = sanitize_slug(raw_scope, "workspace");
    let repo_dir = base_dir.join(&repo_slug);
    let md_path = repo_dir.join(format!("{doc_slug}.md"));
    let json_path = repo_dir.join(format!("{doc_slug}.json"));
    (repo_slug, doc_slug, md_path, json_path)
}

fn write_file_atomic(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create guide directory {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("guide"),
        uuid::Uuid::new_v4()
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, contents)
        .map_err(|e| format!("Failed to write guide temp file {}: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to persist guide file {}: {e}", path.display())
    })
}

fn git_head_sha(active_root: &str) -> Option<String> {
    let root = Path::new(active_root);
    if !root.exists() {
        return None;
    }
    let out = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if sha.is_empty() {
        None
    } else {
        Some(sha)
    }
}

fn git_commit_touched_files(active_root: &str, sha: &str) -> Vec<(String, String)> {
    let root = Path::new(active_root);
    if !root.exists() || sha.trim().is_empty() {
        return Vec::new();
    }
    let Ok(out) = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("core.quotepath=false")
        .args([
            "diff-tree",
            "--no-commit-id",
            "--name-status",
            "-r",
            "--root",
            sha,
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut result = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let code = parts[0].trim();
        let first = code.chars().next().unwrap_or('M');
        let (status, path) = if (first == 'R' || first == 'C') && parts.len() >= 3 {
            let st = if first == 'R' { "renamed" } else { "added" };
            (st, parts[2].trim())
        } else {
            let st = match first {
                'A' => "added",
                'D' => "deleted",
                'R' => "renamed",
                _ => "modified",
            };
            (st, parts[1].trim())
        };
        if !path.is_empty() {
            result.push((path.to_string(), status.to_string()));
        }
    }
    result
}

fn collect_unique_guide_files(guide: &PrGuideResponse) -> Vec<&PrGuideFileItem> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<&PrGuideFileItem> = Vec::new();
    for f in &guide.must_review {
        if seen.insert(f.path.as_str()) {
            out.push(f);
        }
    }
    for g in &guide.groups {
        for f in &g.files {
            if seen.insert(f.path.as_str()) {
                out.push(f);
            }
        }
    }
    out
}

fn to_guide_update_file(item: &PrGuideFileItem) -> GuideUpdateFile {
    let summary = if !item.key_changes.is_empty() {
        item.key_changes.join("; ")
    } else if !item.reason.trim().is_empty() {
        item.reason.trim().to_string()
    } else {
        format!("{} (+{} / -{})", item.status, item.additions, item.deletions)
    };
    GuideUpdateFile {
        path: item.path.clone(),
        status: item.status.clone(),
        additions: item.additions,
        deletions: item.deletions,
        summary,
        importance: item.importance.clone(),
    }
}

fn to_file_snapshot(item: &PrGuideFileItem) -> FileSnapshot {
    FileSnapshot {
        status: item.status.clone(),
        additions: item.additions,
        deletions: item.deletions,
        key_changes: item.key_changes.clone(),
    }
}

fn compute_change_fingerprint(
    head_sha: Option<&str>,
    files: &[&PrGuideFileItem],
    commits: &[PrGuideCommitItem],
) -> String {
    let mut buf = String::new();
    buf.push_str("head:");
    buf.push_str(head_sha.unwrap_or("none"));
    buf.push('\n');

    let mut sorted_files: Vec<&PrGuideFileItem> = files.to_vec();
    sorted_files.sort_by(|a, b| a.path.cmp(&b.path));
    for f in sorted_files {
        buf.push_str(&format!(
            "f:{}|{}|{}|{}|{}\n",
            f.path,
            f.status,
            f.additions,
            f.deletions,
            f.key_changes.join("\x1f")
        ));
    }

    let mut commit_shas: Vec<&str> = commits.iter().map(|c| c.sha.as_str()).collect();
    commit_shas.sort_unstable();
    commit_shas.dedup();
    for sha in commit_shas {
        buf.push_str("c:");
        buf.push_str(sha);
        buf.push('\n');
    }

    let hash = digest::digest(&digest::SHA256, buf.as_bytes());
    let mut hex = String::with_capacity(hash.as_ref().len() * 2);
    for b in hash.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

fn short_date(rfc3339: &str) -> &str {
    rfc3339.split('T').next().unwrap_or(rfc3339)
}

fn resolve_guide_title(guide: &PrGuideResponse) -> String {
    if let Some(ref ctx) = guide.thread_context {
        let t = ctx.title.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        let s = ctx.slug.trim();
        if !s.is_empty() {
            return s.to_string();
        }
    }
    if !guide.repo_name.trim().is_empty() {
        return guide.repo_name.trim().to_string();
    }
    "Workspace".to_string()
}

fn build_delta_summary(commits: &[PrGuideCommitItem], files: &[GuideUpdateFile]) -> String {
    let total_add: u64 = files.iter().map(|f| f.additions).sum();
    let total_del: u64 = files.iter().map(|f| f.deletions).sum();
    let file_noun = if files.len() == 1 { "file" } else { "files" };

    if !commits.is_empty() && !files.is_empty() {
        if commits.len() == 1 {
            format!(
                "{} — {} {} updated (+{} / -{}).",
                commits[0].subject.trim(),
                files.len(),
                file_noun,
                total_add,
                total_del
            )
        } else {
            let lead = commits[0].subject.trim();
            format!(
                "{} new commits (latest: {}) touching {} {} (+{} / -{}).",
                commits.len(),
                lead,
                files.len(),
                file_noun,
                total_add,
                total_del
            )
        }
    } else if !files.is_empty() {
        let names: Vec<&str> = files
            .iter()
            .take(3)
            .map(|f| f.path.rsplit('/').next().unwrap_or(f.path.as_str()))
            .collect();
        let suffix = if files.len() > 3 {
            format!(", +{} more", files.len() - 3)
        } else {
            String::new()
        };
        format!(
            "{} {} updated ({}{}) (+{} / -{}).",
            files.len(),
            file_noun,
            names.join(", "),
            suffix,
            total_add,
            total_del
        )
    } else if !commits.is_empty() {
        let subjects: Vec<&str> = commits.iter().take(2).map(|c| c.subject.trim()).collect();
        let commit_noun = if commits.len() == 1 {
            "commit"
        } else {
            "commits"
        };
        format!(
            "{} new {}: {}.",
            commits.len(),
            commit_noun,
            subjects.join("; ")
        )
    } else {
        "Guide updated.".to_string()
    }
}

fn format_header_metadata_line(stored: &StoredGuideDoc) -> String {
    let branch_label = if stored.branch.trim().is_empty() {
        "HEAD"
    } else {
        stored.branch.trim()
    };
    format!(
        "> Repo: `{}` · Branch: `{}` · Updated: {} · Revisions: {}",
        stored.repo_name,
        branch_label,
        short_date(&stored.updated_at),
        stored.updates.len()
    )
}

fn status_badge_line(reviewed: bool) -> &'static str {
    if reviewed {
        "_Status: Reviewed_"
    } else {
        "_Status: Pending review_"
    }
}

fn render_file_checkbox_line(file: &GuideUpdateFile, checked: bool) -> String {
    let mark = if checked { "x" } else { " " };
    let mut line = format!(
        "- [{}] `{}` (+{} / -{}, {})",
        mark, file.path, file.additions, file.deletions, file.importance
    );
    let summary = file.summary.trim();
    if !summary.is_empty() {
        line.push_str(" — ");
        line.push_str(summary);
    }
    line
}

fn render_initial_section_markdown(
    entry: &GuideUpdateEntry,
    groups: Option<&[PrGuideFeatureGroup]>,
    reviewed_paths: &HashSet<String>,
) -> String {
    let mut md = String::new();
    md.push_str("## Initial Guide\n");
    md.push_str(&format!("<!-- guide-update:{} -->\n", entry.id));
    md.push_str(status_badge_line(entry.reviewed));
    md.push_str("\n\n");

    if !entry.summary.trim().is_empty() {
        md.push_str(entry.summary.trim());
        md.push_str("\n\n");
    }

    let file_by_path: HashMap<&str, &GuideUpdateFile> =
        entry.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut rendered_paths: HashSet<&str> = HashSet::new();

    if let Some(chapters) = groups.filter(|g| !g.is_empty()) {
        md.push_str("### Chapters & Key Files\n\n");
        for grp in chapters {
            if grp.files.is_empty() {
                continue;
            }
            if grp.summary.trim().is_empty() {
                md.push_str(&format!("#### {}\n", grp.title.trim()));
            } else {
                md.push_str(&format!(
                    "#### {} — {}\n",
                    grp.title.trim(),
                    grp.summary.trim()
                ));
            }
            for gf in &grp.files {
                if let Some(uf) = file_by_path.get(gf.path.as_str()) {
                    rendered_paths.insert(uf.path.as_str());
                    let checked = entry.reviewed || reviewed_paths.contains(&uf.path);
                    md.push_str(&render_file_checkbox_line(uf, checked));
                    md.push('\n');
                }
            }
            md.push('\n');
        }
        let leftover: Vec<&GuideUpdateFile> = entry
            .files
            .iter()
            .filter(|f| !rendered_paths.contains(f.path.as_str()))
            .collect();
        if !leftover.is_empty() {
            md.push_str("#### Additional Files\n");
            for uf in leftover {
                let checked = entry.reviewed || reviewed_paths.contains(&uf.path);
                md.push_str(&render_file_checkbox_line(uf, checked));
                md.push('\n');
            }
            md.push('\n');
        }
    } else if !entry.files.is_empty() {
        md.push_str("### Key Files\n");
        for uf in &entry.files {
            let checked = entry.reviewed || reviewed_paths.contains(&uf.path);
            md.push_str(&render_file_checkbox_line(uf, checked));
            md.push('\n');
        }
        md.push('\n');
    }

    if !entry.commits.is_empty() {
        md.push_str("### Commits\n");
        for c in &entry.commits {
            md.push_str(&format!(
                "- `{}` {} (+{} / -{})\n",
                c.short_sha,
                c.subject.trim(),
                c.additions,
                c.deletions
            ));
        }
        md.push('\n');
    }

    md.trim_end().to_string()
}

fn render_update_section_markdown(
    entry: &GuideUpdateEntry,
    reviewed_paths: &HashSet<String>,
) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "## {} — {}\n",
        entry.title,
        short_date(&entry.created_at)
    ));
    md.push_str(&format!("<!-- guide-update:{} -->\n", entry.id));
    md.push_str(status_badge_line(entry.reviewed));
    md.push_str("\n\n");

    if !entry.summary.trim().is_empty() {
        md.push_str(entry.summary.trim());
        md.push_str("\n\n");
    }

    if !entry.files.is_empty() {
        md.push_str("### Changed Files\n");
        for uf in &entry.files {
            let checked = entry.reviewed || reviewed_paths.contains(&uf.path);
            md.push_str(&render_file_checkbox_line(uf, checked));
            md.push('\n');
        }
        md.push('\n');
    }

    if !entry.commits.is_empty() {
        md.push_str("### New Commits\n");
        for c in &entry.commits {
            md.push_str(&format!(
                "- `{}` {} (+{} / -{})\n",
                c.short_sha,
                c.subject.trim(),
                c.additions,
                c.deletions
            ));
        }
        md.push('\n');
    }

    md.trim_end().to_string()
}

fn render_full_markdown(
    stored: &StoredGuideDoc,
    initial_groups: Option<&[PrGuideFeatureGroup]>,
) -> String {
    let reviewed_set: HashSet<String> = stored.reviewed_paths.iter().cloned().collect();
    let title = if stored.title.trim().is_empty() {
        stored.repo_name.as_str()
    } else {
        stored.title.as_str()
    };

    let mut md = String::new();
    md.push_str(&format!("# Guide — {title}\n\n"));
    md.push_str(&format_header_metadata_line(stored));
    md.push_str("\n\n");

    for (idx, entry) in stored.updates.iter().enumerate() {
        if idx > 0 {
            md.push_str("\n\n---\n\n");
        }
        if entry.is_initial {
            md.push_str(&render_initial_section_markdown(
                entry,
                initial_groups,
                &reviewed_set,
            ));
        } else {
            md.push_str(&render_update_section_markdown(entry, &reviewed_set));
        }
    }
    md.push('\n');
    md
}

fn extract_checkbox_path(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("- [ ] `")
        .or_else(|| line.strip_prefix("- [x] `"))
        .or_else(|| line.strip_prefix("- [X] `"))?;
    let end = rest.find('`')?;
    Some(&rest[..end])
}

fn sync_markdown_metadata_and_badges(existing_md: &str, stored: &StoredGuideDoc) -> String {
    let reviewed_set: HashSet<&str> = stored.reviewed_paths.iter().map(String::as_str).collect();
    let update_reviewed: HashMap<&str, bool> = stored
        .updates
        .iter()
        .map(|u| (u.id.as_str(), u.reviewed))
        .collect();

    let header_line = format_header_metadata_line(stored);
    let mut updated_header = false;
    let mut current_update_id: Option<String> = None;
    let mut out_lines: Vec<String> = Vec::new();

    for line in existing_md.lines() {
        if !updated_header && line.starts_with("> Repo:") {
            out_lines.push(header_line.clone());
            updated_header = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("<!-- guide-update:") {
            if let Some(id) = rest.strip_suffix(" -->") {
                current_update_id = Some(id.trim().to_string());
            }
            out_lines.push(line.to_string());
            continue;
        }
        if (line == "_Status: Pending review_" || line == "_Status: Reviewed_")
            && current_update_id.is_some()
        {
            let is_rev = current_update_id
                .as_deref()
                .and_then(|id| update_reviewed.get(id).copied())
                .unwrap_or(false);
            out_lines.push(status_badge_line(is_rev).to_string());
            continue;
        }
        if let Some(path) = extract_checkbox_path(line) {
            let section_reviewed = current_update_id
                .as_deref()
                .and_then(|id| update_reviewed.get(id).copied())
                .unwrap_or(false);
            let checked = section_reviewed || reviewed_set.contains(path);
            let desired_prefix = if checked { "- [x] `" } else { "- [ ] `" };
            let tail = &line[7..];
            out_lines.push(format!("{desired_prefix}{tail}"));
            continue;
        }
        out_lines.push(line.to_string());
    }

    let mut result = out_lines.join("\n");
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn to_guide_doc_state(
    stored: &StoredGuideDoc,
    md_path: &Path,
    markdown: String,
    newly_appended: bool,
) -> GuideDocState {
    let update_count = stored.updates.len();
    let unreviewed_update_count = stored.updates.iter().filter(|u| !u.reviewed).count();
    let reviewed_update_ids: Vec<String> = stored
        .updates
        .iter()
        .filter(|u| u.reviewed)
        .map(|u| u.id.clone())
        .collect();
    GuideDocState {
        doc_id: stored.doc_id.clone(),
        doc_path: md_path.to_string_lossy().to_string(),
        display_path: format_display_path(md_path),
        repo_name: stored.repo_name.clone(),
        branch: stored.branch.clone(),
        created_at: stored.created_at.clone(),
        updated_at: stored.updated_at.clone(),
        update_count,
        unreviewed_update_count,
        newly_appended,
        last_head_sha: stored.last_head_sha.clone(),
        covered_commit_count: stored.covered_commit_shas.len(),
        reviewed_paths: stored.reviewed_paths.clone(),
        reviewed_update_ids,
        updates: stored.updates.clone(),
        markdown,
    }
}

fn sync_guide_doc_in_dir(
    base_dir: &Path,
    guide: &PrGuideResponse,
    scope_type: &str,
    scope_id: Option<&str>,
) -> Result<GuideDocState, String> {
    if !guide.is_git_repo || guide.active_root.is_none() {
        return Err("Guide persistence requires an active git repository.".to_string());
    }
    let active_root = guide.active_root.as_deref().unwrap_or_default();
    let repo_name = if !guide.repo_name.trim().is_empty() {
        guide.repo_name.trim().to_string()
    } else {
        Path::new(active_root)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("repo")
            .to_string()
    };
    let thread_slug = guide
        .thread_context
        .as_ref()
        .map(|ctx| ctx.slug.as_str());

    let (repo_slug, doc_slug, md_path, json_path) =
        resolve_doc_paths(base_dir, &repo_name, scope_type, scope_id, thread_slug);
    let doc_id = format!("{repo_slug}/{doc_slug}");

    let current_files = collect_unique_guide_files(guide);
    let current_head_sha = git_head_sha(active_root)
        .or_else(|| guide.commits.first().map(|c| c.sha.clone()));
    let current_fingerprint =
        compute_change_fingerprint(current_head_sha.as_deref(), &current_files, &guide.commits);

    let mut current_snapshots: BTreeMap<String, FileSnapshot> = BTreeMap::new();
    for f in &current_files {
        current_snapshots.insert(f.path.clone(), to_file_snapshot(f));
    }

    let now = Utc::now().to_rfc3339();
    let title = resolve_guide_title(guide);

    // Case A: No existing .json sidecar doc yet
    let existing_stored: Option<StoredGuideDoc> = if json_path.exists() {
        fs::read_to_string(&json_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<StoredGuideDoc>(&raw).ok())
    } else {
        None
    };

    let Some(mut stored) = existing_stored else {
        let initial_files: Vec<GuideUpdateFile> =
            current_files.iter().map(|f| to_guide_update_file(f)).collect();
        let initial_summary = if !guide.overview.trim().is_empty() {
            guide.overview.trim().to_string()
        } else {
            build_delta_summary(&guide.commits, &initial_files)
        };
        let mut covered_shas: Vec<String> = Vec::new();
        let mut seen_shas: HashSet<String> = HashSet::new();
        for c in &guide.commits {
            if seen_shas.insert(c.sha.clone()) {
                covered_shas.push(c.sha.clone());
            }
        }
        let initial_entry = GuideUpdateEntry {
            id: "rev-1".to_string(),
            revision: 1,
            title: "Initial Guide".to_string(),
            is_initial: true,
            summary: initial_summary,
            created_at: now.clone(),
            head_sha: current_head_sha.clone(),
            commits: guide.commits.clone(),
            files: initial_files,
            reviewed: false,
        };
        let stored = StoredGuideDoc {
            version: 1,
            doc_id,
            repo_name,
            branch: guide.branch.clone(),
            title,
            created_at: now.clone(),
            updated_at: now,
            last_head_sha: current_head_sha,
            last_fingerprint: current_fingerprint,
            covered_commit_shas: covered_shas,
            last_file_snapshots: current_snapshots,
            reviewed_paths: Vec::new(),
            reviewed_update_ids: Vec::new(),
            updates: vec![initial_entry],
        };
        let md = render_full_markdown(&stored, Some(&guide.groups));
        let json_str = serde_json::to_string_pretty(&stored)
            .map_err(|e| format!("Failed to serialize guide state: {e}"))?;
        write_file_atomic(&json_path, &json_str)?;
        write_file_atomic(&md_path, &md)?;
        return Ok(to_guide_doc_state(&stored, &md_path, md, false));
    };

    // Case B: Existing .json doc exists — detect incremental delta
    let covered_set: HashSet<String> = stored.covered_commit_shas.iter().cloned().collect();
    let new_commits: Vec<PrGuideCommitItem> = guide
        .commits
        .iter()
        .filter(|c| !covered_set.contains(&c.sha))
        .cloned()
        .collect();

    let mut commit_touched_paths: HashMap<String, String> = HashMap::new();
    for c in &new_commits {
        for (p, st) in git_commit_touched_files(active_root, &c.sha) {
            commit_touched_paths.entry(p).or_insert(st);
        }
    }

    let mut changed_files: Vec<GuideUpdateFile> = Vec::new();
    let mut changed_path_set: HashSet<String> = HashSet::new();
    for f in &current_files {
        let snap = to_file_snapshot(f);
        let prev_differs = stored.last_file_snapshots.get(&f.path) != Some(&snap);
        let touched_by_commit = commit_touched_paths.contains_key(&f.path);
        if prev_differs || touched_by_commit {
            changed_path_set.insert(f.path.clone());
            changed_files.push(to_guide_update_file(f));
        }
    }
    // Include any file touched by a new commit that isn't present in current_files
    // (e.g. deleted file or file beyond scan cap) so the update entry stays complete.
    let mut extra_commit_paths: Vec<(&String, &String)> = commit_touched_paths
        .iter()
        .filter(|(p, _)| !changed_path_set.contains(*p))
        .collect();
    extra_commit_paths.sort_by(|a, b| a.0.cmp(b.0));
    for (p, st) in extra_commit_paths {
        changed_path_set.insert(p.clone());
        changed_files.push(GuideUpdateFile {
            path: p.clone(),
            status: st.clone(),
            additions: 0,
            deletions: 0,
            summary: format!("{st} in new commit"),
            importance: "normal".to_string(),
        });
    }

    // No-op when nothing changed
    if new_commits.is_empty() && changed_files.is_empty() {
        let md = match fs::read_to_string(&md_path) {
            Ok(existing) if !existing.trim().is_empty() => existing,
            _ => {
                let rendered = render_full_markdown(&stored, Some(&guide.groups));
                let _ = write_file_atomic(&md_path, &rendered);
                rendered
            }
        };
        return Ok(to_guide_doc_state(&stored, &md_path, md, false));
    }

    // Append a new incremental update entry
    let next_rev = stored
        .updates
        .iter()
        .map(|u| u.revision)
        .max()
        .unwrap_or(0)
        + 1;
    let update_id = format!("rev-{next_rev}");
    let update_title = format!("Update #{next_rev}");
    let delta_summary = build_delta_summary(&new_commits, &changed_files);

    let new_entry = GuideUpdateEntry {
        id: update_id,
        revision: next_rev,
        title: update_title,
        is_initial: false,
        summary: delta_summary,
        created_at: now.clone(),
        head_sha: current_head_sha.clone(),
        commits: new_commits.clone(),
        files: changed_files,
        reviewed: false,
    };

    // Preserve ALL previous updates and their reviewed flags untouched;
    // remove ONLY the newly modified changed_files paths from reviewed_paths.
    stored
        .reviewed_paths
        .retain(|p| !changed_path_set.contains(p));

    let mut seen_shas: HashSet<String> = stored.covered_commit_shas.iter().cloned().collect();
    for c in &new_commits {
        if seen_shas.insert(c.sha.clone()) {
            stored.covered_commit_shas.push(c.sha.clone());
        }
    }

    stored.last_head_sha = current_head_sha;
    stored.last_fingerprint = current_fingerprint;
    stored.last_file_snapshots = current_snapshots;
    stored.branch = guide.branch.clone();
    if stored.title.trim().is_empty() {
        stored.title = title;
    }
    stored.updated_at = now;
    stored.updates.push(new_entry.clone());

    let reviewed_set: HashSet<String> = stored.reviewed_paths.iter().cloned().collect();
    let appended_section = render_update_section_markdown(&new_entry, &reviewed_set);
    let md = match fs::read_to_string(&md_path) {
        Ok(existing) if !existing.trim().is_empty() => {
            let synced = sync_markdown_metadata_and_badges(&existing, &stored);
            format!("{}\n\n---\n\n{}\n", synced.trim_end(), appended_section)
        }
        _ => render_full_markdown(&stored, Some(&guide.groups)),
    };

    let json_str = serde_json::to_string_pretty(&stored)
        .map_err(|e| format!("Failed to serialize guide state: {e}"))?;
    write_file_atomic(&json_path, &json_str)?;
    write_file_atomic(&md_path, &md)?;

    Ok(to_guide_doc_state(&stored, &md_path, md, true))
}

pub fn sync_guide_doc(
    guide: &PrGuideResponse,
    scope_type: &str,
    scope_id: Option<&str>,
) -> Result<GuideDocState, String> {
    let base_dir = guides_root_dir()?;
    sync_guide_doc_in_dir(&base_dir, guide, scope_type, scope_id)
}

#[allow(clippy::too_many_arguments)]
fn update_guide_review_state_in_dir(
    base_dir: &Path,
    repo_name: &str,
    scope_type: &str,
    scope_id: Option<&str>,
    thread_slug: Option<&str>,
    path: Option<&str>,
    update_id: Option<&str>,
    reviewed: bool,
) -> Result<Option<GuideDocState>, String> {
    let (_repo_slug, _doc_slug, md_path, json_path) =
        resolve_doc_paths(base_dir, repo_name, scope_type, scope_id, thread_slug);

    if !json_path.exists() {
        return Ok(None);
    }

    let raw = fs::read_to_string(&json_path)
        .map_err(|e| format!("Failed to read guide state {}: {e}", json_path.display()))?;
    let mut stored: StoredGuideDoc = serde_json::from_str(&raw)
        .map_err(|e| format!("Failed to parse guide state {}: {e}", json_path.display()))?;

    if let Some(uid) = update_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(entry) = stored.updates.iter_mut().find(|u| u.id == uid) {
            entry.reviewed = reviewed;
            for f in &entry.files {
                if reviewed {
                    if !stored.reviewed_paths.iter().any(|p| p == &f.path) {
                        stored.reviewed_paths.push(f.path.clone());
                    }
                } else {
                    stored.reviewed_paths.retain(|p| p != &f.path);
                }
            }
        }
    }

    if let Some(target_path) = path.map(str::trim).filter(|s| !s.is_empty()) {
        if reviewed {
            if !stored.reviewed_paths.iter().any(|p| p == target_path) {
                stored.reviewed_paths.push(target_path.to_string());
            }
            let reviewed_set: HashSet<&str> =
                stored.reviewed_paths.iter().map(String::as_str).collect();
            for entry in &mut stored.updates {
                if !entry.reviewed
                    && !entry.files.is_empty()
                    && entry.files.iter().any(|f| f.path == target_path)
                    && entry
                        .files
                        .iter()
                        .all(|f| reviewed_set.contains(f.path.as_str()))
                {
                    entry.reviewed = true;
                }
            }
        } else {
            stored.reviewed_paths.retain(|p| p != target_path);
            // If explicitly unchecking a file, only unmark the most recent update containing it
            // so historical reviewed updates stay intact unless explicitly toggled via update_id.
            if let Some(latest_entry) = stored
                .updates
                .iter_mut()
                .rev()
                .find(|u| u.files.iter().any(|f| f.path == target_path))
            {
                latest_entry.reviewed = false;
            }
        }
    }

    stored.reviewed_update_ids = stored
        .updates
        .iter()
        .filter(|u| u.reviewed)
        .map(|u| u.id.clone())
        .collect();
    stored.updated_at = Utc::now().to_rfc3339();

    let md = match fs::read_to_string(&md_path) {
        Ok(existing) if !existing.trim().is_empty() => {
            sync_markdown_metadata_and_badges(&existing, &stored)
        }
        _ => render_full_markdown(&stored, None),
    };

    let json_str = serde_json::to_string_pretty(&stored)
        .map_err(|e| format!("Failed to serialize guide state: {e}"))?;
    write_file_atomic(&json_path, &json_str)?;
    write_file_atomic(&md_path, &md)?;

    Ok(Some(to_guide_doc_state(&stored, &md_path, md, false)))
}

#[allow(clippy::too_many_arguments)]
pub fn update_guide_review_state(
    repo_name: &str,
    scope_type: &str,
    scope_id: Option<&str>,
    thread_slug: Option<&str>,
    path: Option<&str>,
    update_id: Option<&str>,
    reviewed: bool,
) -> Result<Option<GuideDocState>, String> {
    let base_dir = guides_root_dir()?;
    update_guide_review_state_in_dir(
        &base_dir,
        repo_name,
        scope_type,
        scope_id,
        thread_slug,
        path,
        update_id,
        reviewed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pr_guide::{PrGuideSummary, PrGuideThreadContext};
    use uuid::Uuid;

    fn make_file(path: &str, status: &str, add: u64, del: u64, key_changes: &[&str]) -> PrGuideFileItem {
        PrGuideFileItem {
            path: path.to_string(),
            status: status.to_string(),
            role: "logic".to_string(),
            group_id: "core".to_string(),
            group_title: "Core Logic".to_string(),
            importance: "high".to_string(),
            focus_tier: "key".to_string(),
            score: 80,
            additions: add,
            deletions: del,
            is_test: false,
            is_generated: false,
            key_hunk_count: 1,
            total_hunk_count: 1,
            commit_count: 1,
            key_commit_count: 1,
            key_changes: key_changes.iter().map(|s| s.to_string()).collect(),
            reason: "Core behavior change".to_string(),
            signals: vec![],
            symbols: vec![],
        }
    }

    fn make_commit(sha: &str, subject: &str, add: u64, del: u64) -> PrGuideCommitItem {
        PrGuideCommitItem {
            sha: sha.to_string(),
            short_sha: sha.chars().take(7).collect(),
            subject: subject.to_string(),
            committed_at: "2026-12-06T18:00:00Z".to_string(),
            category: "feature".to_string(),
            importance: "key".to_string(),
            file_count: 1,
            additions: add,
            deletions: del,
        }
    }

    fn make_guide_response(
        repo_name: &str,
        thread_slug: Option<&str>,
        files: Vec<PrGuideFileItem>,
        commits: Vec<PrGuideCommitItem>,
    ) -> PrGuideResponse {
        let total_add: u64 = files.iter().map(|f| f.additions).sum();
        let total_del: u64 = files.iter().map(|f| f.deletions).sum();
        let group = PrGuideFeatureGroup {
            id: "core".to_string(),
            title: "Core Feature".to_string(),
            description: "Primary feature edits".to_string(),
            summary: "Implements core flow".to_string(),
            explanation: String::new(),
            kind: "feature".to_string(),
            file_count: files.len(),
            key_file_count: files.len(),
            high_impact_count: files.len(),
            additions: total_add,
            deletions: total_del,
            files: files.clone(),
        };
        PrGuideResponse {
            roots: vec![],
            active_root: Some("/nonexistent-synthetic-repo".to_string()),
            repo_name: repo_name.to_string(),
            is_git_repo: true,
            branch: "feat/guide".to_string(),
            base_ref: Some("main".to_string()),
            requested_mode: "auto".to_string(),
            effective_mode: "branch".to_string(),
            dirty_count: 0,
            thread_context: thread_slug.map(|slug| PrGuideThreadContext {
                thread_id: "thr-1".to_string(),
                slug: slug.to_string(),
                title: "Living Guides".to_string(),
                goal: Some("Persist guides incrementally".to_string()),
                stage: Some("done".to_string()),
            }),
            overview: "Adds persistent incremental Guide docs.".to_string(),
            summary: PrGuideSummary {
                total_files: files.len(),
                key_files: files.len(),
                important_files: files.len(),
                total_additions: total_add,
                total_deletions: total_del,
                implementation_additions: total_add,
                implementation_deletions: total_del,
                review_minutes: 3,
                focused_review_minutes: 2,
            },
            must_review: files,
            groups: vec![group],
            commits,
            generated_at: "2026-12-06T18:00:00Z".to_string(),
            guide_doc: None,
        }
    }

    #[test]
    fn test_sanitize_slug() {
        assert_eq!(sanitize_slug("My Repo / Foo.Bar!", "repo"), "my-repo-foo-bar");
        assert_eq!(sanitize_slug("  Living_Guide-01  ", "workspace"), "living_guide-01");
        assert_eq!(sanitize_slug("///", "workspace"), "workspace");
    }

    #[test]
    fn test_incremental_guide_persistence_noop_review_and_append() {
        let tmp_dir = std::env::temp_dir().join(format!("clankers-guide-store-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();

        let file_a = make_file("backend/src/auth.rs", "modified", 25, 4, &["Add JWT check"]);
        let file_b = make_file("backend/src/routes.rs", "modified", 12, 2, &["Wire auth route"]);
        let commit_1 = make_commit("aaaa1111bbbb2222", "feat: add jwt auth", 37, 6);

        let guide_v1 = make_guide_response(
            "Clankers App",
            Some("Living Guides!"),
            vec![file_a.clone(), file_b.clone()],
            vec![commit_1.clone()],
        );

        // 1. First sync creates .md and .json under <guides_dir>/<repo>/<slug>.md
        let state_1 = sync_guide_doc_in_dir(&tmp_dir, &guide_v1, "thread", Some("thr-1")).unwrap();
        let expected_md = tmp_dir.join("clankers-app").join("living-guides.md");
        let expected_json = tmp_dir.join("clankers-app").join("living-guides.json");
        assert!(expected_md.exists(), "Expected markdown file at {}", expected_md.display());
        assert!(expected_json.exists(), "Expected sidecar json at {}", expected_json.display());
        assert_eq!(state_1.doc_id, "clankers-app/living-guides");
        assert_eq!(state_1.update_count, 1);
        assert_eq!(state_1.unreviewed_update_count, 1);
        assert!(!state_1.newly_appended);
        assert_eq!(state_1.updates[0].id, "rev-1");
        assert_eq!(state_1.updates[0].title, "Initial Guide");
        assert!(state_1.updates[0].is_initial);
        assert_eq!(state_1.updates[0].files.len(), 2);
        assert!(state_1.markdown.contains("# Guide — Living Guides"));
        assert!(state_1.markdown.contains("## Initial Guide"));

        // 2. Second sync with identical state is a no-op
        let state_noop = sync_guide_doc_in_dir(&tmp_dir, &guide_v1, "thread", Some("thr-1")).unwrap();
        assert!(!state_noop.newly_appended);
        assert_eq!(state_noop.update_count, 1);
        assert_eq!(state_noop.unreviewed_update_count, 1);

        // 3. Mark Update #1 (and its files) reviewed -> persists to disk
        let state_reviewed = update_guide_review_state_in_dir(
            &tmp_dir,
            "Clankers App",
            "thread",
            Some("thr-1"),
            Some("Living Guides!"),
            None,
            Some("rev-1"),
            true,
        )
        .unwrap()
        .expect("Expected existing guide doc");
        assert_eq!(state_reviewed.unreviewed_update_count, 0);
        assert!(state_reviewed.updates[0].reviewed);
        assert!(state_reviewed.reviewed_update_ids.contains(&"rev-1".to_string()));
        assert!(state_reviewed.reviewed_paths.contains(&"backend/src/auth.rs".to_string()));
        assert!(state_reviewed.reviewed_paths.contains(&"backend/src/routes.rs".to_string()));
        assert!(state_reviewed.markdown.contains("_Status: Reviewed_"));

        // Verify another identical sync preserves reviewed state cleanly
        let state_noop_2 =
            sync_guide_doc_in_dir(&tmp_dir, &guide_v1, "thread", Some("thr-1")).unwrap();
        assert!(!state_noop_2.newly_appended);
        assert_eq!(state_noop_2.update_count, 1);
        assert_eq!(state_noop_2.unreviewed_update_count, 0);
        assert!(state_noop_2.updates[0].reviewed);

        // 4. Follow-up sync with a new commit modifying ONLY routes.rs (auth.rs untouched!)
        let file_b_v2 = make_file(
            "backend/src/routes.rs",
            "modified",
            28,
            3,
            &["Wire auth route", "Add refresh endpoint"],
        );
        let commit_2 = make_commit("cccc3333dddd4444", "feat: add refresh endpoint", 16, 1);
        let guide_v2 = make_guide_response(
            "Clankers App",
            Some("Living Guides!"),
            vec![file_a.clone(), file_b_v2],
            vec![commit_2, commit_1],
        );

        let state_2 = sync_guide_doc_in_dir(&tmp_dir, &guide_v2, "thread", Some("thr-1")).unwrap();
        assert!(state_2.newly_appended, "Expected newly_appended == true on Update #2");
        assert_eq!(state_2.update_count, 2);
        assert_eq!(state_2.unreviewed_update_count, 1);
        assert_eq!(state_2.covered_commit_count, 2);

        // Update #1 stays reviewed!
        assert!(state_2.updates[0].reviewed);
        assert!(state_2.reviewed_update_ids.contains(&"rev-1".to_string()));

        // Update #2 is unreviewed and contains ONLY the new commit and ONLY the changed file!
        let u2 = &state_2.updates[1];
        assert_eq!(u2.id, "rev-2");
        assert_eq!(u2.revision, 2);
        assert_eq!(u2.title, "Update #2");
        assert!(!u2.is_initial);
        assert!(!u2.reviewed);
        assert_eq!(u2.commits.len(), 1);
        assert_eq!(u2.commits[0].sha, "cccc3333dddd4444");
        assert_eq!(u2.files.len(), 1);
        assert_eq!(u2.files[0].path, "backend/src/routes.rs");

        // Untouched file (auth.rs) STAYS reviewed; newly changed file (routes.rs) is unreviewed!
        assert!(
            state_2.reviewed_paths.contains(&"backend/src/auth.rs".to_string()),
            "Untouched file auth.rs must remain reviewed"
        );
        assert!(
            !state_2.reviewed_paths.contains(&"backend/src/routes.rs".to_string()),
            "Newly changed file routes.rs must be flagged for review"
        );

        // 5. Markdown file on disk contains BOTH ## Initial Guide and appended ## Update #2
        let disk_md = fs::read_to_string(&expected_md).unwrap();
        assert!(disk_md.contains("## Initial Guide"));
        assert!(disk_md.contains("## Update #2"));
        assert!(disk_md.contains("feat: add refresh endpoint"));
        assert!(disk_md.contains("Revisions: 2"));

        // 6. Marking the single changed file routes.rs reviewed marks Update #2 reviewed too!
        let state_all_done = update_guide_review_state_in_dir(
            &tmp_dir,
            "Clankers App",
            "thread",
            Some("thr-1"),
            Some("Living Guides!"),
            Some("backend/src/routes.rs"),
            None,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(state_all_done.unreviewed_update_count, 0);
        assert!(state_all_done.updates[1].reviewed);
        assert!(state_all_done.reviewed_paths.contains(&"backend/src/routes.rs".to_string()));

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_global_scope_uses_workspace_slug_and_non_git_rejected() {
        let tmp_dir = std::env::temp_dir().join(format!("clankers-guide-global-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();

        let file_a = make_file("src/main.rs", "modified", 5, 1, &["Update entrypoint"]);
        let guide = make_guide_response("my-repo", None, vec![file_a], vec![]);

        let state = sync_guide_doc_in_dir(&tmp_dir, &guide, "global", None).unwrap();
        assert_eq!(state.doc_id, "my-repo/workspace");
        assert!(tmp_dir.join("my-repo").join("workspace.md").exists());

        let mut non_git = guide;
        non_git.is_git_repo = false;
        assert!(sync_guide_doc_in_dir(&tmp_dir, &non_git, "global", None).is_err());

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
