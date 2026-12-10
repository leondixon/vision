use crate::computer;
use crate::db::Database;
use crate::models::{
    Artifact, CreateArtifactReq, WorkspaceFileEntry, WorkspaceFilesResponse, WorkspaceRootInfo,
};
use axum::http::StatusCode;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const MAX_ARTIFACT_FILE_READ_BYTES: usize = 512 * 1024; // 512 KB
pub const MAX_INLINE_ARTIFACT_BYTES: usize = 2 * 1024 * 1024; // 2 MB
pub const MAX_PREVIEW_ASSET_BYTES: usize = 25 * 1024 * 1024; // 25 MB
const MAX_WORKSPACE_ENTRIES: usize = 300;

pub fn compute_preview_url(
    source_type: &str,
    kind: &str,
    preview_token: &str,
) -> Option<String> {
    if preview_token.trim().is_empty() {
        return None;
    }
    match source_type {
        "directory" => Some(format!("/preview/{}/", preview_token)),
        "inline" if matches!(kind, "html" | "svg") => Some(format!("/preview/{}", preview_token)),
        "file" if matches!(kind, "html" | "svg" | "website") => {
            Some(format!("/preview/{}", preview_token))
        }
        _ => None,
    }
}

pub fn validate_scope_type(scope_type: &str) -> Result<&str, String> {
    let s = scope_type.trim();
    match s {
        "thread" | "bot" | "global" => Ok(s),
        _ => Err(format!(
            "Invalid scope_type '{}': must be 'thread', 'bot', or 'global'",
            scope_type
        )),
    }
}

pub fn validate_kind(kind: &str) -> Result<&str, String> {
    let k = kind.trim();
    match k {
        "website" | "markdown" | "html" | "svg" | "code" | "json" | "text" | "file" => Ok(k),
        _ => Err(format!(
            "Invalid artifact kind '{}': must be one of website, markdown, html, svg, code, json, text, file",
            kind
        )),
    }
}

pub fn validate_source_type(source_type: &str) -> Result<&str, String> {
    let s = source_type.trim();
    match s {
        "url" | "inline" | "file" | "directory" | "attachment" => Ok(s),
        _ => Err(format!(
            "Invalid source_type '{}': must be one of url, inline, file, directory, attachment",
            source_type
        )),
    }
}

pub fn validate_http_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL cannot contain whitespace or control characters".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("http://") {
        r
    } else if let Some(r) = lower.strip_prefix("https://") {
        r
    } else {
        return Err("Only http:// and https:// URLs are allowed".to_string());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.starts_with('.') {
        return Err("URL must include a valid host".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn infer_kind_and_language(path: &Path) -> (&'static str, Option<&'static str>) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" | "mdx" => ("markdown", Some("markdown")),
        "html" | "htm" => ("html", Some("html")),
        "svg" => ("svg", Some("xml")),
        "json" | "jsonl" => ("json", Some("json")),
        "rs" => ("code", Some("rust")),
        "ts" | "mts" | "cts" => ("code", Some("typescript")),
        "tsx" => ("code", Some("tsx")),
        "js" | "mjs" | "cjs" => ("code", Some("javascript")),
        "jsx" => ("code", Some("jsx")),
        "svelte" => ("code", Some("svelte")),
        "css" => ("code", Some("css")),
        "scss" | "sass" => ("code", Some("scss")),
        "py" => ("code", Some("python")),
        "go" => ("code", Some("go")),
        "sh" | "bash" | "zsh" => ("code", Some("bash")),
        "toml" => ("code", Some("toml")),
        "yaml" | "yml" => ("code", Some("yaml")),
        "sql" => ("code", Some("sql")),
        "xml" => ("code", Some("xml")),
        "c" | "h" => ("code", Some("c")),
        "cpp" | "cc" | "cxx" | "hpp" => ("code", Some("cpp")),
        "java" => ("code", Some("java")),
        "rb" => ("code", Some("ruby")),
        "php" => ("code", Some("php")),
        "swift" => ("code", Some("swift")),
        "kt" | "kts" => ("code", Some("kotlin")),
        "txt" | "log" | "csv" | "env" => ("text", None),
        _ => ("file", None),
    }
}

pub fn guess_mime_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "txt" | "md" | "markdown" | "csv" | "log" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn push_unique_root(
    roots: &mut Vec<WorkspaceRootInfo>,
    seen: &mut HashSet<PathBuf>,
    label: String,
    raw_path: &str,
    source: &str,
) {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return;
    }
    let p = Path::new(trimmed);
    if !p.is_dir() {
        return;
    }
    let Ok(canon) = fs::canonicalize(p) else {
        return;
    };
    if seen.insert(canon.clone()) {
        roots.push(WorkspaceRootInfo {
            label,
            path: canon.to_string_lossy().to_string(),
            source: source.to_string(),
        });
    }
}

fn maybe_push_current_git_workspace(
    roots: &mut Vec<WorkspaceRootInfo>,
    seen: &mut HashSet<PathBuf>,
) {
    if roots
        .iter()
        .all(|r| !crate::pr_guide::is_git_repo_dir(Path::new(&r.path)))
    {
        if let Some(toplevel) = crate::pr_guide::current_git_workspace_root() {
            let label = toplevel
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Workspace")
                .to_string();
            push_unique_root(
                roots,
                seen,
                label,
                &toplevel.to_string_lossy(),
                "current_workspace",
            );
        }
    }
}

pub fn resolve_allowed_workspace_roots(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
) -> Vec<WorkspaceRootInfo> {
    let mut roots: Vec<WorkspaceRootInfo> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let settings = db.get_settings().unwrap_or_default();

    match scope_type {
        "thread" => {
            let mut has_explicit_projects = false;
            if let Some(tid) = scope_id.map(str::trim).filter(|s| !s.is_empty()) {
                if let Ok(Some(thread)) = db.get_thread(tid) {
                    if !thread.projects.is_empty() {
                        has_explicit_projects = true;
                    }
                    for proj in &thread.projects {
                        push_unique_root(&mut roots, &mut seen, proj.name.clone(), &proj.path, "project");
                    }
                    if let Some(ref dir) = thread.acp_working_dir {
                        push_unique_root(
                            &mut roots,
                            &mut seen,
                            "Thread Workspace".to_string(),
                            dir,
                            "acp_working_dir",
                        );
                    }
                    if let Some(ref parent_id) = thread.parent_thread_id {
                        if let Ok(Some(parent)) = db.get_thread(parent_id) {
                            if !parent.projects.is_empty() {
                                has_explicit_projects = true;
                            }
                            for proj in &parent.projects {
                                push_unique_root(
                                    &mut roots,
                                    &mut seen,
                                    proj.name.clone(),
                                    &proj.path,
                                    "project",
                                );
                            }
                            if let Some(ref dir) = parent.acp_working_dir {
                                push_unique_root(
                                    &mut roots,
                                    &mut seen,
                                    "Parent Workspace".to_string(),
                                    dir,
                                    "acp_working_dir",
                                );
                            }
                        }
                    }
                    if !thread.participants.is_empty() {
                        let part_ids: HashSet<&str> = thread
                            .participants
                            .iter()
                            .map(|p| p.bot_id.as_str())
                            .collect();
                        if let Ok(all_bots) = db.list_bots_with_hidden(true) {
                            for bot in all_bots {
                                if part_ids.contains(bot.id.as_str()) {
                                    if let Some(ref dir) = bot.working_dir {
                                        push_unique_root(
                                            &mut roots,
                                            &mut seen,
                                            bot.name,
                                            dir,
                                            "bot_working_dir",
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if roots.is_empty() && !settings.antigravity_working_dir.trim().is_empty() {
                push_unique_root(
                    &mut roots,
                    &mut seen,
                    "Antigravity Workspace".to_string(),
                    &settings.antigravity_working_dir,
                    "bot_working_dir",
                );
            }
            if !has_explicit_projects {
                maybe_push_current_git_workspace(&mut roots, &mut seen);
            }
        }
        "bot" => {
            if let Some(bid) = scope_id.map(str::trim).filter(|s| !s.is_empty()) {
                if let Ok(Some(bot)) = db.get_bot(bid) {
                    let resolved = computer::resolve_working_dir(None, &bot, &settings);
                    push_unique_root(
                        &mut roots,
                        &mut seen,
                        bot.name.clone(),
                        &resolved.to_string_lossy(),
                        "bot_working_dir",
                    );
                    if let Ok(code_dir) = crate::bot_code::ensure_bot_code_dir(db, &bot) {
                        push_unique_root(
                            &mut roots,
                            &mut seen,
                            format!("{} Code", bot.name),
                            &code_dir.to_string_lossy(),
                            "bot_code_dir",
                        );
                    }
                }
            }
        }
        "global" => {
            if let Ok(projects) = db.list_projects() {
                for proj in projects {
                    push_unique_root(&mut roots, &mut seen, proj.name, &proj.path, "project");
                }
            }
            if !settings.antigravity_working_dir.trim().is_empty() {
                push_unique_root(
                    &mut roots,
                    &mut seen,
                    "Antigravity Workspace".to_string(),
                    &settings.antigravity_working_dir,
                    "bot_working_dir",
                );
            }
            if let Ok(bots) = db.list_bots() {
                for bot in bots {
                    if let Some(ref dir) = bot.working_dir {
                        push_unique_root(
                            &mut roots,
                            &mut seen,
                            bot.name,
                            dir,
                            "bot_working_dir",
                        );
                    }
                }
            }
            maybe_push_current_git_workspace(&mut roots, &mut seen);
        }
        _ => {}
    }

    roots
}

pub fn resolve_contained_path(
    raw_path: &str,
    allowed_roots: &[PathBuf],
) -> Result<PathBuf, (StatusCode, String)> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "File path cannot be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err((StatusCode::BAD_REQUEST, "Invalid file path".into()));
    }
    if allowed_roots.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "No allowed workspace roots configured for this scope".into(),
        ));
    }

    let canon_roots: Vec<PathBuf> = allowed_roots
        .iter()
        .filter_map(|r| fs::canonicalize(r).ok())
        .collect();
    if canon_roots.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "Allowed workspace roots are not accessible".into(),
        ));
    }

    let p = Path::new(trimmed);
    if p.is_absolute() {
        let canon_target = fs::canonicalize(p)
            .map_err(|_| (StatusCode::NOT_FOUND, "File or directory not found".into()))?;
        if canon_roots.iter().any(|root| canon_target.starts_with(root)) {
            return Ok(canon_target);
        }
        return Err((
            StatusCode::FORBIDDEN,
            "Access denied: path is outside allowed workspace roots".into(),
        ));
    }

    // Relative path: try each allowed root in priority order.
    let mut saw_outside = false;
    for root in &canon_roots {
        let candidate = root.join(p);
        if let Ok(canon_target) = fs::canonicalize(&candidate) {
            if canon_target.starts_with(root) {
                return Ok(canon_target);
            } else {
                saw_outside = true;
            }
        }
    }

    if saw_outside
        || p.components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err((
            StatusCode::FORBIDDEN,
            "Access denied: path escapes allowed workspace roots".into(),
        ));
    }

    Err((StatusCode::NOT_FOUND, "File or directory not found".into()))
}

fn dir_has_index_html(dir: &Path) -> bool {
    dir.join("index.html").is_file() || dir.join("index.htm").is_file()
}

fn is_index_html_filename(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("index.html") || n.eq_ignore_ascii_case("index.htm"))
        .unwrap_or(false)
}

pub fn create_validated_artifact(
    db: &Database,
    mut req: CreateArtifactReq,
) -> Result<Artifact, (StatusCode, String)> {
    let scope_type = validate_scope_type(&req.scope_type)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?
        .to_string();
    let mut kind = validate_kind(&req.kind)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?
        .to_string();
    let mut source_type = validate_source_type(&req.source_type)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?
        .to_string();

    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Artifact title cannot be empty".into(),
        ));
    }

    req.scope_type = scope_type.clone();
    req.title = title;

    match source_type.as_str() {
        "url" => {
            let raw_url = req.url.as_deref().unwrap_or("");
            let valid_url = validate_http_url(raw_url)
                .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            req.url = Some(valid_url);
            req.file_path = None;
        }
        "inline" => {
            let Some(ref content) = req.content else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Inline artifacts require content".into(),
                ));
            };
            if content.len() > MAX_INLINE_ARTIFACT_BYTES {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "Inline artifact exceeds maximum size of {} MB",
                        MAX_INLINE_ARTIFACT_BYTES / (1024 * 1024)
                    ),
                ));
            }
            req.url = None;
            req.file_path = None;
        }
        "file" | "directory" => {
            let raw_path = req.file_path.as_deref().unwrap_or("");
            let allowed_root_infos =
                resolve_allowed_workspace_roots(db, &scope_type, req.scope_id.as_deref());
            let allowed_paths: Vec<PathBuf> = allowed_root_infos
                .iter()
                .map(|r| PathBuf::from(&r.path))
                .collect();

            let canon_target = resolve_contained_path(raw_path, &allowed_paths)?;
            let meta = fs::metadata(&canon_target)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

            if meta.is_dir() {
                if source_type == "file" {
                    if kind == "website" || dir_has_index_html(&canon_target) {
                        source_type = "directory".to_string();
                        kind = "website".to_string();
                    } else {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            "Path is a directory; use source_type='directory' for static sites"
                                .into(),
                        ));
                    }
                }
                req.file_path = Some(canon_target.to_string_lossy().to_string());
            } else {
                // Target is a file
                if (source_type == "directory" || kind == "website")
                    && is_index_html_filename(&canon_target)
                {
                    if let Some(parent) = canon_target.parent() {
                        if allowed_paths
                            .iter()
                            .filter_map(|r| fs::canonicalize(r).ok())
                            .any(|root| parent.starts_with(&root))
                        {
                            source_type = "directory".to_string();
                            kind = "website".to_string();
                            req.file_path = Some(parent.to_string_lossy().to_string());
                        } else if source_type == "directory" {
                            return Err((
                                StatusCode::FORBIDDEN,
                                "Parent directory is outside allowed workspace roots".into(),
                            ));
                        } else {
                            source_type = "file".to_string();
                            req.file_path = Some(canon_target.to_string_lossy().to_string());
                        }
                    } else {
                        return Err((StatusCode::BAD_REQUEST, "Path is not a directory".into()));
                    }
                } else if source_type == "directory" {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        "Directory artifact path must be a directory or index.html".into(),
                    ));
                } else {
                    req.file_path = Some(canon_target.to_string_lossy().to_string());
                    if req.language.is_none() {
                        let (_, inferred_lang) = infer_kind_and_language(&canon_target);
                        req.language = inferred_lang.map(str::to_string);
                    }
                }
            }
            req.url = None;
            req.content = None;
        }
        "attachment" => {
            if let Some(ref url) = req.url {
                let u = url.trim();
                if !u.starts_with("/api/attachments/") || u.contains("..") || u.contains('\\') {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        "Attachment URL must be a valid /api/attachments/<filename> path".into(),
                    ));
                }
                req.url = Some(u.to_string());
            } else {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Attachment artifact requires url".into(),
                ));
            }
            req.file_path = None;
        }
        _ => {}
    }

    req.kind = kind;
    req.source_type = source_type;

    db.create_artifact(req)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

fn read_text_file_bounded(path: &Path, max_bytes: usize) -> Result<(String, bool, u64), String> {
    let meta = fs::metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    let file_size = meta.len();
    let file = fs::File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut buf = Vec::new();
    file.take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    let content = String::from_utf8_lossy(&buf).into_owned();
    Ok((content, truncated, file_size))
}

pub fn hydrate_artifact_content(
    db: &Database,
    artifact: &mut Artifact,
) -> Result<(), (StatusCode, String)> {
    match artifact.source_type.as_str() {
        "file" => {
            let Some(ref fp) = artifact.file_path else {
                return Ok(());
            };
            let allowed_roots: Vec<PathBuf> = resolve_allowed_workspace_roots(
                db,
                &artifact.scope_type,
                artifact.scope_id.as_deref(),
            )
            .into_iter()
            .map(|r| PathBuf::from(r.path))
            .collect();
            let canon = resolve_contained_path(fp, &allowed_roots)?;
            let (content, truncated, file_size) =
                read_text_file_bounded(&canon, MAX_ARTIFACT_FILE_READ_BYTES)
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
            artifact.content = Some(content);
            artifact.truncated = truncated;
            artifact.file_size = Some(file_size);
        }
        "directory" => {
            let Some(ref fp) = artifact.file_path else {
                return Ok(());
            };
            let allowed_roots: Vec<PathBuf> = resolve_allowed_workspace_roots(
                db,
                &artifact.scope_type,
                artifact.scope_id.as_deref(),
            )
            .into_iter()
            .map(|r| PathBuf::from(r.path))
            .collect();
            let canon_dir = resolve_contained_path(fp, &allowed_roots)?;
            let entry = if canon_dir.join("index.html").is_file() {
                Some(canon_dir.join("index.html"))
            } else if canon_dir.join("index.htm").is_file() {
                Some(canon_dir.join("index.htm"))
            } else {
                None
            };
            if let Some(index_path) = entry {
                if let Ok(canon_index) = fs::canonicalize(&index_path) {
                    if canon_index.starts_with(&canon_dir) {
                        if let Ok((content, truncated, file_size)) =
                            read_text_file_bounded(&canon_index, MAX_ARTIFACT_FILE_READ_BYTES)
                        {
                            artifact.content = Some(content);
                            artifact.truncated = truncated;
                            artifact.file_size = Some(file_size);
                        }
                    }
                }
            }
        }
        "inline" => {
            artifact.truncated = false;
            artifact.file_size = artifact.content.as_ref().map(|c| c.len() as u64);
        }
        _ => {}
    }
    Ok(())
}

pub fn list_scoped_workspace_files(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
    root_filter: Option<&str>,
    subpath: Option<&str>,
) -> Result<WorkspaceFilesResponse, (StatusCode, String)> {
    let scope_type = validate_scope_type(scope_type).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let roots = resolve_allowed_workspace_roots(db, scope_type, scope_id);
    if roots.is_empty() {
        return Ok(WorkspaceFilesResponse {
            roots,
            active_root: None,
            subpath: String::new(),
            entries: Vec::new(),
        });
    }

    let active_root = if let Some(req_root) = root_filter.map(str::trim).filter(|s| !s.is_empty()) {
        let req_canon = fs::canonicalize(req_root)
            .map_err(|_| (StatusCode::FORBIDDEN, "Requested root is not allowed".into()))?;
        let req_str = req_canon.to_string_lossy().to_string();
        if !roots.iter().any(|r| r.path == req_str) {
            return Err((
                StatusCode::FORBIDDEN,
                "Requested root is outside allowed workspace roots".into(),
            ));
        }
        req_canon
    } else {
        PathBuf::from(&roots[0].path)
    };

    let clean_subpath = subpath.unwrap_or("").trim().trim_matches('/');
    let target_dir = if clean_subpath.is_empty() {
        active_root.clone()
    } else {
        if clean_subpath.contains('\0') || clean_subpath.contains('\\') {
            return Err((StatusCode::BAD_REQUEST, "Invalid subpath".into()));
        }
        let rel = Path::new(clean_subpath);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err((
                StatusCode::FORBIDDEN,
                "Subpath traversal outside workspace root is not allowed".into(),
            ));
        }
        let joined = active_root.join(rel);
        let canon = fs::canonicalize(&joined)
            .map_err(|_| (StatusCode::NOT_FOUND, "Directory not found".into()))?;
        if !canon.starts_with(&active_root) {
            return Err((
                StatusCode::FORBIDDEN,
                "Resolved directory escapes workspace root".into(),
            ));
        }
        if !canon.is_dir() {
            return Err((StatusCode::BAD_REQUEST, "Subpath is not a directory".into()));
        }
        canon
    };

    let skip = [
        ".git",
        "node_modules",
        "target",
        ".DS_Store",
        ".svelte-kit",
    ];

    let read_dir = fs::read_dir(&target_dir)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("read_dir failed: {e}")))?;

    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if skip.contains(&name.as_str()) {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let path = entry.path();
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let rel_path = path
            .strip_prefix(&active_root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.clone());
        let has_index_html = is_dir && dir_has_index_html(&path);

        entries.push(WorkspaceFileEntry {
            name,
            path: path.to_string_lossy().to_string(),
            rel_path,
            is_dir,
            size,
            has_index_html,
        });
    }

    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    entries.truncate(MAX_WORKSPACE_ENTRIES);

    let normalized_sub = target_dir
        .strip_prefix(&active_root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();

    Ok(WorkspaceFilesResponse {
        roots,
        active_root: Some(active_root.to_string_lossy().to_string()),
        subpath: normalized_sub,
        entries,
    })
}

pub fn resolve_preview_asset(
    root_dir: &Path,
    rel_path: &str,
) -> Result<PathBuf, (StatusCode, String)> {
    let canon_root = fs::canonicalize(root_dir)
        .map_err(|_| (StatusCode::NOT_FOUND, "Preview root not found".into()))?;
    if !canon_root.is_dir() {
        return Err((StatusCode::NOT_FOUND, "Preview root is not a directory".into()));
    }

    let trimmed = rel_path.trim().trim_start_matches('/');
    let candidate = if trimmed.is_empty() {
        canon_root.clone()
    } else {
        if trimmed.contains('\0') || trimmed.contains('\\') {
            return Err((StatusCode::FORBIDDEN, "Invalid preview asset path".into()));
        }
        let rel = Path::new(trimmed);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err((
                StatusCode::FORBIDDEN,
                "Path traversal is not allowed in preview".into(),
            ));
        }
        canon_root.join(rel)
    };

    let canon_target = fs::canonicalize(&candidate)
        .map_err(|_| (StatusCode::NOT_FOUND, "Preview asset not found".into()))?;
    if !canon_target.starts_with(&canon_root) {
        return Err((
            StatusCode::FORBIDDEN,
            "Preview asset escapes artifact root".into(),
        ));
    }

    if canon_target.is_dir() {
        let index_candidate = if canon_target.join("index.html").is_file() {
            canon_target.join("index.html")
        } else if canon_target.join("index.htm").is_file() {
            canon_target.join("index.htm")
        } else {
            return Err((StatusCode::NOT_FOUND, "Directory index.html not found".into()));
        };
        let canon_index = fs::canonicalize(&index_candidate)
            .map_err(|_| (StatusCode::NOT_FOUND, "Directory index.html not found".into()))?;
        if !canon_index.starts_with(&canon_root) || !canon_index.is_file() {
            return Err((StatusCode::FORBIDDEN, "Preview index escapes root".into()));
        }
        return Ok(canon_index);
    }

    if !canon_target.is_file() {
        return Err((StatusCode::NOT_FOUND, "Preview asset is not a file".into()));
    }
    Ok(canon_target)
}

// ============================================================================
// Universal Fenced ```artifact Block Parser
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedArtifactBlock {
    pub title: String,
    pub kind: Option<String>,
    pub source_type: Option<String>,
    pub url: Option<String>,
    pub path: Option<String>,
    pub content: Option<String>,
    pub language: Option<String>,
    pub auto_open: bool,
}

pub fn parse_artifact_blocks(text: &str) -> (String, Vec<ParsedArtifactBlock>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut cleaned_lines: Vec<&str> = Vec::with_capacity(lines.len());
    let mut parsed: Vec<ParsedArtifactBlock> = Vec::new();

    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed == "```artifact" || trimmed.starts_with("```artifact ") {
            let mut j = i + 1;
            let mut found_end = None;
            while j < lines.len() {
                if lines[j].trim() == "```" {
                    found_end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end_idx) = found_end {
                let json_body = lines[i + 1..end_idx].join("\n");
                if let Ok(val) = serde_json::from_str::<Value>(json_body.trim()) {
                    if let Some(block) = value_to_artifact_block(&val) {
                        parsed.push(block);
                        i = end_idx + 1;
                        continue;
                    }
                }
            }
        }
        cleaned_lines.push(lines[i]);
        i += 1;
    }

    if parsed.is_empty() {
        return (text.to_string(), parsed);
    }

    // Collapse runs of 3+ consecutive newlines left by stripped blocks
    let raw_cleaned = cleaned_lines.join("\n");
    let mut out = String::with_capacity(raw_cleaned.len());
    let mut newline_run = 0usize;
    for ch in raw_cleaned.chars() {
        if ch == '\n' {
            newline_run += 1;
            if newline_run <= 2 {
                out.push(ch);
            }
        } else {
            newline_run = 0;
            out.push(ch);
        }
    }
    (out.trim().to_string(), parsed)
}

fn value_to_artifact_block(v: &Value) -> Option<ParsedArtifactBlock> {
    let obj = v.as_object()?;
    let url = obj
        .get("url")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let path = obj
        .get("path")
        .or_else(|| obj.get("file_path"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let content = obj
        .get("content")
        .and_then(|x| x.as_str())
        .map(str::to_string);

    if url.is_none() && path.is_none() && content.is_none() {
        return None;
    }

    let kind = obj
        .get("kind")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let source_type = obj
        .get("source_type")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let language = obj
        .get("language")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let auto_open = obj
        .get("auto_open")
        .and_then(|x| x.as_bool())
        .unwrap_or(true);

    let title = obj
        .get("title")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            path.as_deref().and_then(|p| {
                Path::new(p)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
            })
        })
        .or_else(|| url.clone())
        .unwrap_or_else(|| "Artifact".to_string());

    Some(ParsedArtifactBlock {
        title,
        kind,
        source_type,
        url,
        path,
        content,
        language,
        auto_open,
    })
}

pub fn persist_parsed_artifact_blocks(
    db: &Database,
    scope_type: &str,
    scope_id: Option<&str>,
    message_id: Option<&str>,
    created_by_bot_id: Option<&str>,
    blocks: &[ParsedArtifactBlock],
) -> Vec<(Artifact, bool)> {
    let mut created = Vec::new();
    let cached_allowed_paths: Option<Vec<PathBuf>> = if blocks.iter().any(|b| b.path.is_some()) {
        Some(
            resolve_allowed_workspace_roots(db, scope_type, scope_id)
                .into_iter()
                .map(|r| PathBuf::from(r.path))
                .collect(),
        )
    } else {
        None
    };
    for block in blocks {
        let (source_type, kind) =
            infer_block_source_and_kind(cached_allowed_paths.as_deref(), block);
        let req = CreateArtifactReq {
            scope_type: scope_type.to_string(),
            scope_id: scope_id.map(str::to_string),
            message_id: message_id.map(str::to_string),
            created_by_bot_id: created_by_bot_id.map(str::to_string),
            title: block.title.clone(),
            kind,
            source_type,
            url: block.url.clone(),
            file_path: block.path.clone(),
            content: block.content.clone(),
            language: block.language.clone(),
            pinned: false,
        };
        match create_validated_artifact(db, req) {
            Ok(art) => created.push((art, block.auto_open)),
            Err((_status, err)) => {
                eprintln!("[artifacts] skipped invalid ```artifact block '{}': {}", block.title, err);
            }
        }
    }
    created
}

fn infer_block_source_and_kind(
    allowed_paths: Option<&[PathBuf]>,
    block: &ParsedArtifactBlock,
) -> (String, String) {
    if block.url.is_some() {
        let st = block
            .source_type
            .clone()
            .unwrap_or_else(|| "url".to_string());
        let k = block
            .kind
            .clone()
            .unwrap_or_else(|| "website".to_string());
        return (st, k);
    }

    if let Some(ref raw_path) = block.path {
        if let Some(paths) = allowed_paths {
            if let Ok(canon) = resolve_contained_path(raw_path, paths) {
                if canon.is_dir() {
                    let st = block
                        .source_type
                        .clone()
                        .unwrap_or_else(|| "directory".to_string());
                    let k = block
                        .kind
                        .clone()
                        .unwrap_or_else(|| "website".to_string());
                    return (st, k);
                }
                let (inferred_kind, _) = infer_kind_and_language(&canon);
                let k = block
                    .kind
                    .clone()
                    .unwrap_or_else(|| inferred_kind.to_string());
                let st = block
                    .source_type
                    .clone()
                    .unwrap_or_else(|| "file".to_string());
                return (st, k);
            }
        }
        let st = block
            .source_type
            .clone()
            .unwrap_or_else(|| "file".to_string());
        let k = block
            .kind
            .clone()
            .unwrap_or_else(|| "file".to_string());
        return (st, k);
    }

    let st = block
        .source_type
        .clone()
        .unwrap_or_else(|| "inline".to_string());
    let k = block
        .kind
        .clone()
        .unwrap_or_else(|| "markdown".to_string());
    (st, k)
}

pub const ARTIFACT_PROMPT_HINT: &str = "IN-APP VIEWER ARTIFACTS:\n\
To open a website, local static site directory, markdown spec, HTML/SVG preview, or workspace file in the user's in-app Viewer pane, include a fenced ```artifact JSON block:\n\
- Website URL: {\"title\": \"Docs\", \"kind\": \"website\", \"url\": \"https://example.com\"}\n\
- Local static site: {\"title\": \"Demo Site\", \"kind\": \"website\", \"path\": \"relative/dir\"}\n\
- Workspace file: {\"title\": \"Design Spec\", \"path\": \"docs/spec.md\"}\n\
- Inline document: {\"title\": \"Summary\", \"kind\": \"markdown\", \"content\": \"# Title\\n...\"}";

fn find_ascii_ci(haystack: &str, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
}

fn trailing_ascii_ci_prefix_len(s: &str, needle: &[u8]) -> usize {
    let bytes = s.as_bytes();
    let max_check = (needle.len() - 1).min(bytes.len());
    for len in (1..=max_check).rev() {
        let start = bytes.len() - len;
        if s.is_char_boundary(start) && bytes[start..].eq_ignore_ascii_case(&needle[..len]) {
            return len;
        }
    }
    0
}

/// Streaming filter that strips fenced ```artifact ... ``` blocks from live SSE deltas
/// so raw JSON never flashes in chat bubbles. UTF-8 safe and ASCII case-insensitive.
pub struct ArtifactBlockStreamFilter {
    pending: String,
    in_block: bool,
    seen_open_newline: bool,
}

impl ArtifactBlockStreamFilter {
    pub fn new() -> Self {
        Self {
            pending: String::new(),
            in_block: false,
            seen_open_newline: false,
        }
    }

    pub fn push(&mut self, delta: &str) -> String {
        self.pending.push_str(delta);
        let mut emitted = String::new();
        let needle = b"```artifact";

        loop {
            if self.in_block {
                if !self.seen_open_newline {
                    if let Some(nl) = self.pending.find('\n') {
                        self.pending.drain(..=nl);
                        self.seen_open_newline = true;
                    } else {
                        break;
                    }
                }
                if let Some(close) = self.pending.find("```") {
                    self.pending.drain(..close + 3);
                    self.in_block = false;
                    self.seen_open_newline = false;
                    continue;
                } else {
                    if self.pending.len() > 2 {
                        let mut cut = self.pending.len() - 2;
                        while cut > 0 && !self.pending.is_char_boundary(cut) {
                            cut -= 1;
                        }
                        self.pending.drain(..cut);
                    }
                    break;
                }
            } else if let Some(idx) = find_ascii_ci(&self.pending, needle) {
                // Ensure the tag isn't a prefix of a longer identifier (e.g. ```artifacts_list)
                let after_idx = idx + needle.len();
                if after_idx == self.pending.len() {
                    // Wait for the next character to confirm tag boundary
                    if idx > 0 {
                        emitted.push_str(&self.pending[..idx]);
                        self.pending.drain(..idx);
                    }
                    break;
                }
                let next_ch = self.pending[after_idx..].chars().next();
                if matches!(next_ch, Some('\n' | '\r' | ' ' | '\t')) {
                    emitted.push_str(&self.pending[..idx]);
                    self.pending.drain(..after_idx);
                    self.in_block = true;
                    self.seen_open_newline = false;
                    continue;
                } else {
                    emitted.push_str(&self.pending[..after_idx]);
                    self.pending.drain(..after_idx);
                    continue;
                }
            } else {
                let hold = trailing_ascii_ci_prefix_len(&self.pending, needle);
                let emit_len = self.pending.len() - hold;
                if emit_len > 0 {
                    emitted.push_str(&self.pending[..emit_len]);
                    self.pending.drain(..emit_len);
                }
                break;
            }
        }

        emitted
    }

    pub fn finish(&mut self) -> String {
        if self.in_block {
            self.pending.clear();
            String::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

impl Default for ArtifactBlockStreamFilter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectReq, CreateThreadReq};
    use uuid::Uuid;

    #[test]
    fn test_validate_http_url_accepts_http_https_and_rejects_bad_schemes() {
        assert_eq!(
            validate_http_url("https://example.com/docs?a=1#top").unwrap(),
            "https://example.com/docs?a=1#top"
        );
        assert_eq!(
            validate_http_url("http://127.0.0.1:3000").unwrap(),
            "http://127.0.0.1:3000"
        );
        assert!(validate_http_url("javascript:alert(1)").is_err());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("data:text/html,<h1>hi</h1>").is_err());
        assert!(validate_http_url("ftp://example.com").is_err());
        assert!(validate_http_url("https://").is_err());
        assert!(validate_http_url("https://example.com/foo bar").is_err());
    }

    #[test]
    fn test_parse_artifact_blocks_strips_valid_and_preserves_text() {
        let input = r##"Here is the site and spec I created.

```artifact
{
  "title": "Apples Site",
  "kind": "website",
  "path": "apples"
}
```

And a markdown doc:

```artifact
{"title": "Architecture", "kind": "markdown", "content": "# Plan\n- Step 1", "auto_open": false}
```

Invalid block stays:

```artifact
not valid json
```

Done!"##;

        let (cleaned, blocks) = parse_artifact_blocks(input);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].title, "Apples Site");
        assert_eq!(blocks[0].kind.as_deref(), Some("website"));
        assert_eq!(blocks[0].path.as_deref(), Some("apples"));
        assert!(blocks[0].auto_open);

        assert_eq!(blocks[1].title, "Architecture");
        assert_eq!(blocks[1].kind.as_deref(), Some("markdown"));
        assert_eq!(blocks[1].content.as_deref(), Some("# Plan\n- Step 1"));
        assert!(!blocks[1].auto_open);

        assert!(cleaned.contains("Here is the site and spec I created."));
        assert!(cleaned.contains("Done!"));
        assert!(cleaned.contains("not valid json"));
        assert!(!cleaned.contains("Apples Site"));
    }

    #[test]
    fn test_path_containment_and_preview_asset_resolution() {
        let base = std::env::temp_dir().join(format!("clankers-art-test-{}", Uuid::new_v4()));
        let proj = base.join("proj");
        let site = proj.join("apples");
        let outside = base.join("secret");
        fs::create_dir_all(&site).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(site.join("index.html"), "<h1>Apples</h1>").unwrap();
        fs::write(site.join("styles.css"), "body { color: red; }").unwrap();
        fs::write(outside.join("secret.txt"), "top-secret").unwrap();

        let allowed = vec![proj.clone()];

        // Valid relative & absolute paths inside allowed root
        assert!(resolve_contained_path("apples", &allowed).is_ok());
        assert!(resolve_contained_path("apples/index.html", &allowed).is_ok());
        assert!(resolve_contained_path(&site.join("styles.css").to_string_lossy(), &allowed).is_ok());

        // Traversal & outside paths rejected with FORBIDDEN
        let err_rel = resolve_contained_path("../secret/secret.txt", &allowed).unwrap_err();
        assert_eq!(err_rel.0, StatusCode::FORBIDDEN);

        let err_abs =
            resolve_contained_path(&outside.join("secret.txt").to_string_lossy(), &allowed)
                .unwrap_err();
        assert_eq!(err_abs.0, StatusCode::FORBIDDEN);

        // Preview asset resolution
        let idx = resolve_preview_asset(&site, "").unwrap();
        assert!(idx.ends_with("index.html"));
        let css = resolve_preview_asset(&site, "styles.css").unwrap();
        assert!(css.ends_with("styles.css"));
        let prev_err = resolve_preview_asset(&site, "../../secret/secret.txt").unwrap_err();
        assert_eq!(prev_err.0, StatusCode::FORBIDDEN);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_create_validated_artifact_and_workspace_files_in_thread_project() {
        let db = Database::open_in_memory().unwrap();
        let base = std::env::temp_dir().join(format!("clankers-ws-test-{}", Uuid::new_v4()));
        let proj_dir = base.join("repo");
        let site_dir = proj_dir.join("demo-site");
        let outside_dir = base.join("outside");
        fs::create_dir_all(&site_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(site_dir.join("index.html"), "<html><body>Hi</body></html>").unwrap();
        fs::write(proj_dir.join("README.md"), "# Hello").unwrap();
        fs::write(outside_dir.join("nope.txt"), "nope").unwrap();

        let project = db
            .create_project(CreateProjectReq {
                name: "Repo".into(),
                description: "Test repo".into(),
                path: Some(proj_dir.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Site Build".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![project.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        // Workspace listing finds demo-site (with has_index_html=true) and README.md
        let ws = list_scoped_workspace_files(&db, "thread", Some(&thread.id), None, None).unwrap();
        assert_eq!(ws.roots.len(), 1);
        let site_entry = ws.entries.iter().find(|e| e.name == "demo-site").unwrap();
        assert!(site_entry.is_dir);
        assert!(site_entry.has_index_html);

        // Passing demo-site/index.html with kind=website upgrades to directory artifact
        let art = create_validated_artifact(
            &db,
            CreateArtifactReq {
                scope_type: "thread".into(),
                scope_id: Some(thread.id.clone()),
                message_id: None,
                created_by_bot_id: None,
                title: "Demo Site".into(),
                kind: "website".into(),
                source_type: "file".into(),
                url: None,
                file_path: Some("demo-site/index.html".into()),
                content: None,
                language: None,
                pinned: false,
            },
        )
        .unwrap();
        assert_eq!(art.source_type, "directory");
        assert!(art.preview_url.as_deref().unwrap().ends_with('/'));

        // Outside file rejected
        let bad = create_validated_artifact(
            &db,
            CreateArtifactReq {
                scope_type: "thread".into(),
                scope_id: Some(thread.id.clone()),
                message_id: None,
                created_by_bot_id: None,
                title: "Nope".into(),
                kind: "text".into(),
                source_type: "file".into(),
                url: None,
                file_path: Some(outside_dir.join("nope.txt").to_string_lossy().to_string()),
                content: None,
                language: None,
                pinned: false,
            },
        );
        assert_eq!(bad.unwrap_err().0, StatusCode::FORBIDDEN);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_global_scope_falls_back_to_current_git_workspace_and_blocks_outside() {
        let db = Database::open_in_memory().unwrap();
        let Some(repo_root) = crate::pr_guide::current_git_workspace_root() else {
            return;
        };

        let roots = resolve_allowed_workspace_roots(&db, "global", None);
        assert!(roots.iter().any(|r| {
            r.source == "current_workspace"
                && fs::canonicalize(&r.path).ok().as_ref() == Some(&repo_root)
        }));

        // Canonical file inside current git repo is allowed under global scope
        let allowed_file = repo_root.join("backend/Cargo.toml");
        if allowed_file.is_file() {
            let art = create_validated_artifact(
                &db,
                CreateArtifactReq {
                    scope_type: "global".into(),
                    scope_id: None,
                    message_id: None,
                    created_by_bot_id: None,
                    title: "Cargo.toml".into(),
                    kind: "code".into(),
                    source_type: "file".into(),
                    url: None,
                    file_path: Some(allowed_file.to_string_lossy().to_string()),
                    content: None,
                    language: Some("toml".into()),
                    pinned: false,
                },
            )
            .expect("file inside current git repo should be allowed in global scope");
            assert_eq!(art.scope_type, "global");
        }

        // /etc/passwd and outside temp file must still be rejected with 403 Forbidden
        let etc_err = create_validated_artifact(
            &db,
            CreateArtifactReq {
                scope_type: "global".into(),
                scope_id: None,
                message_id: None,
                created_by_bot_id: None,
                title: "passwd".into(),
                kind: "text".into(),
                source_type: "file".into(),
                url: None,
                file_path: Some("/etc/passwd".into()),
                content: None,
                language: None,
                pinned: false,
            },
        )
        .unwrap_err();
        assert_eq!(etc_err.0, StatusCode::FORBIDDEN);

        let outside = std::env::temp_dir().join(format!("clankers-outside-{}.txt", Uuid::new_v4()));
        fs::write(&outside, "secret").unwrap();
        let outside_err = create_validated_artifact(
            &db,
            CreateArtifactReq {
                scope_type: "global".into(),
                scope_id: None,
                message_id: None,
                created_by_bot_id: None,
                title: "outside".into(),
                kind: "text".into(),
                source_type: "file".into(),
                url: None,
                file_path: Some(outside.to_string_lossy().to_string()),
                content: None,
                language: None,
                pinned: false,
            },
        )
        .unwrap_err();
        assert_eq!(outside_err.0, StatusCode::FORBIDDEN);
        let _ = fs::remove_file(&outside);

        // Thread without explicit projects also falls back to current git workspace
        let no_proj_thread = db
            .create_thread(CreateThreadReq {
                title: "No Project Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        let thread_roots = resolve_allowed_workspace_roots(&db, "thread", Some(&no_proj_thread.id));
        assert!(thread_roots.iter().any(|r| {
            r.source == "current_workspace"
                && fs::canonicalize(&r.path).ok().as_ref() == Some(&repo_root)
        }));
    }

    #[test]
    fn test_artifact_block_stream_filter_strips_chunked_blocks() {
        let mut filter = ArtifactBlockStreamFilter::new();
        let full = "Intro prose.\n\n```ARTIFACT\n{\"title\":\"Spec\",\"kind\":\"markdown\",\"content\":\"# Hi\"}\n```\n\nTrailing prose.";
        let mut out = String::new();
        for chunk in full.as_bytes().chunks(5) {
            let s = std::str::from_utf8(chunk).unwrap();
            out.push_str(&filter.push(s));
        }
        out.push_str(&filter.finish());
        assert!(out.contains("Intro prose."));
        assert!(out.contains("Trailing prose."));
        assert!(!out.contains("ARTIFACT"));
        assert!(!out.contains("\"title\""));
    }
}
