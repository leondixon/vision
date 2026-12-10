use crate::db::Database;
use crate::models::{
    Bot, BotCodeExecResponse, BotCodeFileContentResponse, BotCodeFileEntry, BotCodeTreeResponse,
};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

const MAX_READ_BYTES: usize = 256 * 1024;
const MAX_EXEC_OUTPUT_BYTES: usize = 32 * 1024;
const MAX_WALK_DEPTH: usize = 3;

const SKIPPED_ENTRIES: &[&str] = &[
    ".git",
    "node_modules",
    "__pycache__",
    ".venv",
    ".DS_Store",
];

pub fn bots_base_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("CLANKERS_BOTS_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".clankers")
        .join("bots")
}

pub fn slugify_bot_name(name: &str, fallback_id: &str) -> String {
    fn slugify_raw(raw: &str) -> String {
        let mut out = String::new();
        let mut prev_dash = false;
        for ch in raw.trim().chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
                prev_dash = false;
            } else if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
        }
        out.trim_matches('-').to_string()
    }

    let primary = slugify_raw(name);
    if !primary.is_empty() {
        return primary;
    }
    let fallback = slugify_raw(fallback_id);
    if !fallback.is_empty() {
        fallback
    } else {
        "bot".to_string()
    }
}

fn scaffold_bot_code_dir(dir: &Path, bot: &Bot) -> Result<(), String> {
    fs::create_dir_all(dir.join("scripts"))
        .map_err(|e| format!("Failed to create bot scripts directory: {e}"))?;
    fs::create_dir_all(dir.join("data"))
        .map_err(|e| format!("Failed to create bot data directory: {e}"))?;

    let bot_md = dir.join("BOT.md");
    if !bot_md.exists() {
        let desc = if bot.description.trim().is_empty() {
            "Autonomous Clankers bot workspace."
        } else {
            bot.description.trim()
        };
        let content = format!(
            "# {name}\n\n\
             {desc}\n\n\
             ## Workspace Layout\n\
             - `scripts/` — Store reusable scripts (`.py`, `.ts`, `.js`, `.sh`) for recurring loops, webhooks, and tasks.\n\
             - `data/` — Store persistent local state (JSON, SQLite, caches, logs) across runs.\n\
             - `BOT.md` — Notes and conventions for this bot's code workspace.\n",
            name = bot.name.trim(),
            desc = desc,
        );
        fs::write(&bot_md, content)
            .map_err(|e| format!("Failed to scaffold BOT.md: {e}"))?;
    }
    Ok(())
}

/// Allocates (if missing), persists, and scaffolds a bot's persistent code directory
/// (`<bots_dir>/<slug>/` with `scripts/`, `data/`, and `BOT.md`).
pub fn ensure_bot_code_dir(db: &Database, bot: &Bot) -> Result<PathBuf, String> {
    if let Some(existing) = bot
        .code_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p = PathBuf::from(existing);
        scaffold_bot_code_dir(&p, bot)?;
        return Ok(p);
    }

    let base_dir = db.bots_dir.clone();
    fs::create_dir_all(&base_dir)
        .map_err(|e| format!("Failed to create bots base directory: {e}"))?;

    let base_slug = slugify_bot_name(&bot.name, &bot.id);
    let existing_dirs: HashSet<String> = db
        .list_bots_with_hidden(true)
        .unwrap_or_default()
        .into_iter()
        .filter(|b| b.id != bot.id)
        .filter_map(|b| b.code_dir)
        .map(|p| p.trim().trim_end_matches('/').to_string())
        .collect();

    let mut chosen_path = base_dir.join(&base_slug);
    let mut suffix = 2usize;
    loop {
        let norm = chosen_path
            .to_string_lossy()
            .trim()
            .trim_end_matches('/')
            .to_string();
        if !existing_dirs.contains(&norm) {
            break;
        }
        chosen_path = base_dir.join(format!("{base_slug}-{suffix}"));
        suffix += 1;
    }

    scaffold_bot_code_dir(&chosen_path, bot)?;
    let chosen_str = chosen_path.to_string_lossy().to_string();
    db.set_bot_code_dir(&bot.id, &chosen_str)?;
    Ok(chosen_path)
}

/// Strictly validates that `rel_path` stays inside `code_dir`, rejecting absolute paths,
/// `..` segments, NUL bytes, and symlinks escaping `code_dir`.
pub fn resolve_contained_path(
    code_dir: &Path,
    rel_path: &str,
    allow_missing_leaf: bool,
) -> Result<(String, PathBuf), String> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty".to_string());
    }
    if trimmed.contains('\0') {
        return Err("Invalid path: contains NUL byte".to_string());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err("Path must be relative to the bot code workspace".to_string());
    }

    let mut normalized_parts: Vec<String> = Vec::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(os) => {
                let seg = os
                    .to_str()
                    .ok_or_else(|| "Path must be valid UTF-8".to_string())?;
                if seg.is_empty() || seg == "." || seg == ".." || seg.contains('\\') {
                    return Err("Invalid path segment".to_string());
                }
                normalized_parts.push(seg.to_string());
            }
            Component::CurDir => {
                return Err("Relative '.' segments are not allowed".to_string());
            }
            Component::ParentDir => {
                return Err("Path traversal ('..') is not allowed".to_string());
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("Absolute paths are not allowed".to_string());
            }
        }
    }
    if normalized_parts.is_empty() {
        return Err("Path cannot be empty".to_string());
    }

    let canon_root = fs::canonicalize(code_dir)
        .map_err(|e| format!("Failed to resolve bot code directory: {e}"))?;

    let mut candidate = canon_root.clone();
    for part in &normalized_parts {
        candidate.push(part);
    }

    // Verify every existing ancestor (and the target itself if it exists) stays inside canon_root
    let mut probe = canon_root.clone();
    for (idx, part) in normalized_parts.iter().enumerate() {
        probe.push(part);
        let is_last = idx + 1 == normalized_parts.len();
        match fs::symlink_metadata(&probe) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    let canon = fs::canonicalize(&probe).map_err(|_| {
                        "Symlink target could not be resolved safely inside bot code workspace"
                            .to_string()
                    })?;
                    if !canon.starts_with(&canon_root) {
                        return Err(
                            "Access denied: symlink escapes bot code workspace".to_string()
                        );
                    }
                } else {
                    let canon = fs::canonicalize(&probe)
                        .map_err(|e| format!("Failed to resolve path: {e}"))?;
                    if !canon.starts_with(&canon_root) {
                        return Err("Access denied: path escapes bot code workspace".to_string());
                    }
                }
            }
            Err(_) => {
                if !allow_missing_leaf {
                    return Err(format!("File '{}' not found", normalized_parts.join("/")));
                }
                if is_last {
                    break;
                }
            }
        }
    }

    if !allow_missing_leaf {
        let final_canon = fs::canonicalize(&candidate)
            .map_err(|_| format!("File '{}' not found", normalized_parts.join("/")))?;
        if !final_canon.starts_with(&canon_root) {
            return Err("Access denied: path escapes bot code workspace".to_string());
        }
        return Ok((normalized_parts.join("/"), final_canon));
    }

    Ok((normalized_parts.join("/"), candidate))
}

fn walk_code_dir(
    canon_root: &Path,
    dir: &Path,
    rel_prefix: &str,
    depth: usize,
    out: &mut Vec<BotCodeFileEntry>,
) -> Result<(), String> {
    if depth > MAX_WALK_DEPTH {
        return Ok(());
    }
    let read_dir = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read bot code directory: {e}"))?;
    let mut entries: Vec<(String, PathBuf, fs::Metadata)> = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if SKIPPED_ENTRIES.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        let Ok(sym_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if sym_meta.file_type().is_symlink() {
            let Ok(canon) = fs::canonicalize(&path) else {
                continue;
            };
            if !canon.starts_with(canon_root) {
                continue;
            }
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        entries.push((name, path, meta));
    }

    entries.sort_by(|a, b| {
        let a_dir = a.2.is_dir();
        let b_dir = b.2.is_dir();
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()))
    });

    for (name, path, meta) in entries {
        let rel_path = if rel_prefix.is_empty() {
            name.clone()
        } else {
            format!("{rel_prefix}/{name}")
        };
        let is_dir = meta.is_dir();
        let updated_at = meta
            .modified()
            .ok()
            .map(|t| DateTime::<Utc>::from(t).to_rfc3339());
        out.push(BotCodeFileEntry {
            name,
            rel_path: rel_path.clone(),
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            updated_at,
        });
        if is_dir && depth < MAX_WALK_DEPTH {
            walk_code_dir(canon_root, &path, &rel_path, depth + 1, out)?;
        }
    }
    Ok(())
}

pub fn list_bot_code_tree(db: &Database, bot: &Bot) -> Result<BotCodeTreeResponse, String> {
    let code_dir = ensure_bot_code_dir(db, bot)?;
    let canon_root = fs::canonicalize(&code_dir)
        .map_err(|e| format!("Failed to resolve bot code directory: {e}"))?;
    let mut files = Vec::new();
    walk_code_dir(&canon_root, &canon_root, "", 1, &mut files)?;
    Ok(BotCodeTreeResponse {
        bot_id: bot.id.clone(),
        code_dir: code_dir.to_string_lossy().to_string(),
        files,
    })
}

pub fn read_bot_code_file(
    code_dir: &Path,
    rel_path: &str,
) -> Result<BotCodeFileContentResponse, String> {
    let (norm_rel, abs_path) = resolve_contained_path(code_dir, rel_path, false)?;
    let meta = fs::metadata(&abs_path).map_err(|e| format!("Failed to stat file: {e}"))?;
    if meta.is_dir() {
        return Err("Cannot read a directory as a file".to_string());
    }
    let bytes = fs::read(&abs_path).map_err(|e| format!("Failed to read file: {e}"))?;
    let total_size = bytes.len() as u64;
    let truncated = bytes.len() > MAX_READ_BYTES;
    let slice = if truncated {
        &bytes[..MAX_READ_BYTES]
    } else {
        &bytes[..]
    };
    let content = String::from_utf8_lossy(slice).to_string();
    Ok(BotCodeFileContentResponse {
        rel_path: norm_rel,
        abs_path: abs_path.to_string_lossy().to_string(),
        content,
        size: total_size,
        truncated,
    })
}

pub fn write_bot_code_file(
    code_dir: &Path,
    rel_path: &str,
    content: &str,
) -> Result<(String, u64), String> {
    let (norm_rel, abs_path) = resolve_contained_path(code_dir, rel_path, true)?;
    if abs_path.is_dir() {
        return Err("Cannot overwrite a directory".to_string());
    }
    if let Some(parent) = abs_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent directories: {e}"))?;
        let canon_root = fs::canonicalize(code_dir)
            .map_err(|e| format!("Failed to resolve bot code directory: {e}"))?;
        let canon_parent = fs::canonicalize(parent)
            .map_err(|e| format!("Failed to resolve parent directory: {e}"))?;
        if !canon_parent.starts_with(&canon_root) {
            return Err("Access denied: parent path escapes bot code workspace".to_string());
        }
    }
    fs::write(&abs_path, content.as_bytes()).map_err(|e| format!("Failed to write file: {e}"))?;
    Ok((norm_rel, content.len() as u64))
}

pub fn delete_bot_code_file(code_dir: &Path, rel_path: &str) -> Result<bool, String> {
    let (_norm_rel, abs_path) = resolve_contained_path(code_dir, rel_path, false)?;
    let meta = fs::metadata(&abs_path).map_err(|e| format!("Failed to stat file: {e}"))?;
    if meta.is_dir() {
        return Err("Deleting directories is not supported; delete individual files instead".to_string());
    }
    fs::remove_file(&abs_path).map_err(|e| format!("Failed to delete file: {e}"))?;
    Ok(true)
}

fn truncate_utf8_output(raw: &[u8], max_bytes: usize) -> String {
    let text = String::from_utf8_lossy(raw);
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = text[..end].to_string();
    out.push_str("\n...[truncated]");
    out
}

fn find_program_in_path(prog: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(prog);
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

pub async fn exec_bot_code(
    code_dir: &Path,
    path: Option<&str>,
    command: Option<&str>,
) -> Result<BotCodeExecResponse, String> {
    let started = Instant::now();
    let canon_root = fs::canonicalize(code_dir)
        .map_err(|e| format!("Failed to resolve bot code directory: {e}"))?;

    let mut cmd = if let Some(rel) = path.map(str::trim).filter(|s| !s.is_empty()) {
        let (_norm_rel, abs_path) = resolve_contained_path(&canon_root, rel, false)?;
        let meta = fs::metadata(&abs_path).map_err(|e| format!("Failed to stat script: {e}"))?;
        if meta.is_dir() {
            return Err("Cannot execute a directory".to_string());
        }
        let ext = abs_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut c = match ext.as_str() {
            "py" => {
                let mut c = tokio::process::Command::new("python3");
                c.arg(&abs_path);
                c
            }
            "ts" => {
                let mut c = tokio::process::Command::new("bun");
                c.arg(&abs_path);
                c
            }
            "js" | "mjs" => {
                if find_program_in_path("bun") {
                    let mut c = tokio::process::Command::new("bun");
                    c.arg(&abs_path);
                    c
                } else {
                    let mut c = tokio::process::Command::new("node");
                    c.arg(&abs_path);
                    c
                }
            }
            "sh" => {
                let mut c = tokio::process::Command::new("bash");
                c.arg(&abs_path);
                c
            }
            _ => tokio::process::Command::new(&abs_path),
        };
        c.current_dir(&canon_root);
        c
    } else if let Some(raw_cmd) = command.map(str::trim).filter(|s| !s.is_empty()) {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-lc").arg(raw_cmd).current_dir(&canon_root);
        c
    } else {
        return Err("Either 'path' or 'command' is required".to_string());
    };

    let output = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| "Execution timed out after 30s".to_string())?
        .map_err(|e| format!("Failed to run script/command: {e}"))?;

    let duration_ms = started.elapsed().as_millis() as i64;
    let exit_code = output.status.code().unwrap_or(-1);
    Ok(BotCodeExecResponse {
        ok: output.status.success(),
        exit_code,
        stdout: truncate_utf8_output(&output.stdout, MAX_EXEC_OUTPUT_BYTES),
        stderr: truncate_utf8_output(&output.stderr, MAX_EXEC_OUTPUT_BYTES),
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CreateBotReq;

    #[test]
    fn test_slugify_and_scaffolding_and_test_isolation() {
        assert_eq!(slugify_bot_name("QA Reviewer!", "bot-1"), "qa-reviewer");
        assert_eq!(slugify_bot_name("   ", "bot-abc"), "bot-abc");
        let default_base = bots_base_dir();
        assert!(!default_base.as_os_str().is_empty());

        let db = Database::open_in_memory().unwrap();
        // Verify bots_dir is isolated inside temp_dir, never ~/.clankers/bots
        assert!(db.bots_dir.starts_with(std::env::temp_dir()));

        let b1 = db
            .create_bot(CreateBotReq {
                name: "Deploy Watcher".into(),
                shape: "star".into(),
                color: "#5e6ad2".into(),
                description: "Watches production deploys".into(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                antigravity_model: None,
            })
            .unwrap();
        let dir1 = ensure_bot_code_dir(&db, &b1).unwrap();
        assert!(dir1.ends_with("deploy-watcher"));
        assert!(dir1.join("scripts").is_dir());
        assert!(dir1.join("data").is_dir());
        assert!(dir1.join("BOT.md").is_file());

        // Second bot with same name gets disambiguated slug
        let b2 = db
            .create_bot(CreateBotReq {
                name: "Deploy Watcher".into(),
                shape: "circle".into(),
                color: "#1884fc".into(),
                description: "Second watcher".into(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                antigravity_model: None,
            })
            .unwrap();
        let dir2 = ensure_bot_code_dir(&db, &b2).unwrap();
        assert!(dir2.ends_with("deploy-watcher-2"));
        assert_ne!(dir1, dir2);
    }

    #[tokio::test]
    async fn test_bot_code_crud_traversal_blocking_and_exec() {
        let db = Database::open_in_memory().unwrap();
        let bot = db.get_bot("bot-builder").unwrap().unwrap();
        let code_dir = ensure_bot_code_dir(&db, &bot).unwrap();

        // Path traversal & absolute path blocking
        assert!(resolve_contained_path(&code_dir, "../escape.txt", true).is_err());
        assert!(resolve_contained_path(&code_dir, "/etc/passwd", false).is_err());
        assert!(resolve_contained_path(&code_dir, "scripts/../../outside.txt", true).is_err());

        // Symlink escape blocking
        #[cfg(unix)]
        {
            let outside = std::env::temp_dir().join(format!("clankers-outside-{}", uuid::Uuid::new_v4()));
            fs::write(&outside, "secret").unwrap();
            let link_path = code_dir.join("escape_link.txt");
            let _ = std::os::unix::fs::symlink(&outside, &link_path);
            assert!(read_bot_code_file(&code_dir, "escape_link.txt").is_err());
            let _ = fs::remove_file(&link_path);
            let _ = fs::remove_file(&outside);
        }

        // Write, list, read, execute, delete script
        let (rel, sz) = write_bot_code_file(
            &code_dir,
            "scripts/hello.sh",
            "#!/usr/bin/env bash\necho \"hello from bot workspace\"\n",
        )
        .unwrap();
        assert_eq!(rel, "scripts/hello.sh");
        assert!(sz > 0);

        let tree = list_bot_code_tree(&db, &bot).unwrap();
        assert!(tree.files.iter().any(|f| f.rel_path == "BOT.md"));
        assert!(tree.files.iter().any(|f| f.rel_path == "scripts/hello.sh"));

        let read_res = read_bot_code_file(&code_dir, "scripts/hello.sh").unwrap();
        assert!(read_res.content.contains("hello from bot workspace"));
        assert!(!read_res.truncated);

        let exec_res = exec_bot_code(&code_dir, Some("scripts/hello.sh"), None)
            .await
            .unwrap();
        assert!(exec_res.ok);
        assert_eq!(exec_res.exit_code, 0);
        assert!(exec_res.stdout.contains("hello from bot workspace"));

        let cmd_res = exec_bot_code(&code_dir, None, Some("pwd"))
            .await
            .unwrap();
        assert!(cmd_res.ok);
        assert!(cmd_res.stdout.trim().ends_with(
            code_dir
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        ));

        assert!(delete_bot_code_file(&code_dir, "scripts/hello.sh").unwrap());
        assert!(read_bot_code_file(&code_dir, "scripts/hello.sh").is_err());
    }
}
