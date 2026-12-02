use crate::db::Database;
use crate::models::{
    AppSettings, Bot, ComputerFileEntry, ComputerLog, ComputerStateResponse, ExecComputerReq,
    UpdateBotReq,
};
use axum::http::StatusCode;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_READ_FILE_BYTES: usize = 128 * 1024;
const COMMAND_TIMEOUT_SECS: u64 = 15;
const MAX_FILE_ENTRIES: usize = 150;
const MAX_LIST_DEPTH: usize = 2;

pub fn resolve_working_dir(
    req_dir: Option<&str>,
    bot: &Bot,
    settings: &AppSettings,
) -> PathBuf {
    let candidates = [
        req_dir,
        bot.working_dir.as_deref(),
        Some(settings.antigravity_working_dir.as_str()),
    ];
    for c in candidates.into_iter().flatten() {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        if cwd.is_dir() {
            return cwd;
        }
    }
    if let Some(home) = dirs::home_dir() {
        if home.is_dir() {
            return home;
        }
    }
    PathBuf::from(".")
}

fn collect_workspace_entries(
    root: &Path,
    current: &Path,
    depth: usize,
    entries: &mut Vec<ComputerFileEntry>,
) {
    if depth > MAX_LIST_DEPTH || entries.len() >= MAX_FILE_ENTRIES {
        return;
    }

    let read_dir = match fs::read_dir(current) {
        Ok(rd) => rd,
        Err(_) => return,
    };

    let skip = [
        ".git",
        "node_modules",
        "target",
        ".DS_Store",
        ".svelte-kit",
        "dist",
    ];

    let mut level_entries = Vec::new();
    for entry in read_dir.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if skip.contains(&file_name.as_str()) {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let rel_name = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(file_name);

        level_entries.push((
            ComputerFileEntry {
                name: rel_name,
                path: path.to_string_lossy().to_string(),
                is_dir,
                size,
            },
            path,
        ));
    }

    level_entries.sort_by(|(a, _), (b, _)| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    for (item, path) in level_entries {
        if entries.len() >= MAX_FILE_ENTRIES {
            break;
        }
        let is_dir = item.is_dir;
        entries.push(item);
        if is_dir && depth < MAX_LIST_DEPTH && entries.len() < MAX_FILE_ENTRIES {
            collect_workspace_entries(root, &path, depth + 1, entries);
        }
    }
}

pub fn list_workspace_files(dir: &Path) -> Vec<ComputerFileEntry> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    collect_workspace_entries(dir, dir, 1, &mut entries);
    entries.truncate(MAX_FILE_ENTRIES);
    entries
}

#[allow(dead_code)]
pub fn read_workspace_file(working_dir: &str, rel_path: &str) -> Result<(String, bool), String> {
    let base_trimmed = working_dir.trim();
    if base_trimmed.is_empty() {
        return Err("Working directory cannot be empty".to_string());
    }
    let base_dir = Path::new(base_trimmed);
    if !base_dir.is_dir() {
        return Err(format!("Working directory does not exist: {}", base_trimmed));
    }
    let canon_base = fs::canonicalize(base_dir)
        .map_err(|e| format!("Failed to resolve working directory: {e}"))?;

    let rel_trimmed = rel_path.trim();
    if rel_trimmed.is_empty() {
        return Err("File path cannot be empty".to_string());
    }
    if rel_trimmed.starts_with('/')
        || rel_trimmed.starts_with('~')
        || rel_trimmed.starts_with('\\')
    {
        return Err("Only relative paths inside the workspace are allowed".to_string());
    }

    let rel = Path::new(rel_trimmed);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err("Path traversal outside workspace is not allowed".to_string());
    }

    let candidate = canon_base.join(rel);
    let canon_target = fs::canonicalize(&candidate)
        .map_err(|e| format!("Failed to resolve file '{}': {e}", rel_trimmed))?;

    if !canon_target.starts_with(&canon_base) {
        return Err("Resolved path escapes workspace directory".to_string());
    }
    if !canon_target.is_file() {
        return Err(format!("Path is not a regular file: {}", rel_trimmed));
    }

    let file = fs::File::open(&canon_target)
        .map_err(|e| format!("Failed to open file '{}': {e}", rel_trimmed))?;
    let mut buf = Vec::new();
    file.take((MAX_READ_FILE_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed to read file '{}': {e}", rel_trimmed))?;

    let truncated = buf.len() > MAX_READ_FILE_BYTES;
    if truncated {
        buf.truncate(MAX_READ_FILE_BYTES);
    }
    let content = String::from_utf8_lossy(&buf).to_string();
    Ok((content, truncated))
}

fn is_safe_relative_arg(token: &str) -> bool {
    let unquoted = token.trim_matches(|c| c == '"' || c == '\'');
    if unquoted.is_empty() {
        return false;
    }
    if unquoted.starts_with('/')
        || unquoted.starts_with('~')
        || unquoted.starts_with('\\')
        || unquoted.contains("..")
        || unquoted.contains("~/")
    {
        return false;
    }
    true
}

fn has_safe_read_command_args(args_str: &str, require_path: bool) -> bool {
    let mut saw_non_flag = false;
    for raw_tok in args_str.split_whitespace() {
        let tok = raw_tok.trim_matches(|c| c == '"' || c == '\'');
        if tok.is_empty() {
            return false;
        }
        if tok.starts_with('-') {
            if let Some((_, val)) = tok.split_once('=') {
                if !is_safe_relative_arg(val) {
                    return false;
                }
            }
            continue;
        }
        if !is_safe_relative_arg(tok) {
            return false;
        }
        saw_non_flag = true;
    }
    !require_path || saw_non_flag
}

pub fn is_safe_auto_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }

    // Reject shell chaining, backgrounding, variable/command substitution,
    // redirection, path traversal, and multiline input
    let forbidden_tokens = ["&", "$", "`", "$(", ";", "|", ">", "<", "\n", "\r", ".."];
    if forbidden_tokens.iter().any(|tok| trimmed.contains(tok)) {
        return false;
    }

    let lower = trimmed.to_lowercase();
    let dangerous = [
        "rm ", "sudo ", "chmod ", "chown ", "mv ", "dd ", "mkfs", "kill", "shutdown", "reboot",
        "curl", "wget",
    ];
    if dangerous.iter().any(|d| lower.contains(d)) {
        return false;
    }

    // Read commands: restrict to safe relative paths strictly inside working_dir
    for read_prefix in ["cat ", "head ", "tail ", "wc "] {
        if let Some(rest) = trimmed.strip_prefix(read_prefix) {
            return has_safe_read_command_args(rest, true);
        }
    }

    if trimmed == "ls" {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix("ls ") {
        return has_safe_read_command_args(rest, false);
    }

    if trimmed.starts_with("echo ") {
        return !trimmed.contains('~');
    }

    // Exact or space-delimited safe prefixes (note: cargo test is intentionally excluded)
    let exact_or_prefix = [
        "pwd",
        "date",
        "uname",
        "whoami",
        "git status",
        "git log",
        "git diff",
        "git branch",
        "cargo check",
        "npm run check",
        "node -v",
        "node --version",
        "python3 --version",
        "rustc --version",
    ];
    exact_or_prefix
        .iter()
        .any(|p| trimmed == *p || trimmed.starts_with(&format!("{p} ")))
}

fn truncate_output(bytes: &[u8]) -> String {
    if bytes.len() <= MAX_OUTPUT_BYTES {
        return String::from_utf8_lossy(bytes).to_string();
    }
    let mut s = String::from_utf8_lossy(&bytes[..MAX_OUTPUT_BYTES]).to_string();
    s.push_str("\n... [output truncated at 64KB]");
    s
}

pub async fn execute_command(cmd: &str, cwd: &Path) -> (bool, Option<i32>, String, String) {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(cmd)
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return (
                false,
                None,
                String::new(),
                format!("Failed to spawn command: {e}"),
            );
        }
    };

    match tokio::time::timeout(Duration::from_secs(COMMAND_TIMEOUT_SECS), child.wait_with_output())
        .await
    {
        Ok(Ok(output)) => {
            let stdout = truncate_output(&output.stdout);
            let stderr = truncate_output(&output.stderr);
            let code = output.status.code();
            (output.status.success(), code, stdout, stderr)
        }
        Ok(Err(e)) => (
            false,
            None,
            String::new(),
            format!("Command execution failed: {e}"),
        ),
        Err(_) => (
            false,
            None,
            String::new(),
            format!("Command timed out after {} seconds", COMMAND_TIMEOUT_SECS),
        ),
    }
}

pub fn get_computer_state(
    db: &Database,
    bot: &Bot,
    settings: &AppSettings,
) -> Result<ComputerStateResponse, String> {
    let working_dir = resolve_working_dir(None, bot, settings);
    let logs = db.list_computer_logs(&bot.id)?;
    let files = list_workspace_files(&working_dir);
    let pending_count = db.count_pending_computer_approvals(Some(&bot.id))?;
    Ok(ComputerStateResponse {
        bot_id: bot.id.clone(),
        status: bot.computer_status.clone(),
        working_dir: working_dir.to_string_lossy().to_string(),
        execution_mode: settings.execution_mode.clone(),
        logs,
        files,
        pending_count,
    })
}

pub async fn exec_or_queue(
    db: &Database,
    bot: &Bot,
    req: ExecComputerReq,
    settings: &AppSettings,
) -> Result<(ComputerLog, bool, Bot), (StatusCode, String)> {
    let cmd = req.command.trim();
    if cmd.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Command cannot be empty".into()));
    }

    if settings.execution_mode == "Off" {
        return Err((
            StatusCode::FORBIDDEN,
            "Computer execution is turned off in Settings → Computer".into(),
        ));
    }

    if let Some(explicit_dir) = req.working_dir.as_deref() {
        let trimmed = explicit_dir.trim();
        if !trimmed.is_empty() && !Path::new(trimmed).is_dir() {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Working directory does not exist: {}", trimmed),
            ));
        }
    }

    let cwd = resolve_working_dir(req.working_dir.as_deref(), bot, settings);
    if !cwd.is_dir() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Resolved working directory does not exist: {}", cwd.display()),
        ));
    }
    let cwd_str = cwd.to_string_lossy().to_string();

    if settings.execution_mode == "Auto-approve safe tasks" && is_safe_auto_command(cmd) {
        let log = db
            .insert_computer_log(&bot.id, cmd, &cwd_str, "running")
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        let _ = db.update_bot(
            &bot.id,
            UpdateBotReq {
                computer_status: Some("awake".to_string()),
                ..Default::default()
            },
        );

        let (ok, exit_code, stdout, stderr) = execute_command(cmd, &cwd).await;
        let final_status = if ok { "completed" } else { "failed" };

        let updated_log = db
            .update_computer_log_result(&log.id, final_status, exit_code, &stdout, &stderr)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
            .unwrap_or(log);

        let updated_bot = db
            .get_bot(&bot.id)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
            .unwrap_or_else(|| bot.clone());

        Ok((updated_log, false, updated_bot))
    } else {
        let log = db
            .insert_computer_log(&bot.id, cmd, &cwd_str, "pending_approval")
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        Ok((log, true, bot.clone()))
    }
}

pub async fn approve_log(
    db: &Database,
    bot_id: &str,
    log_id: &str,
) -> Result<(ComputerLog, Bot), (StatusCode, String)> {
    let log = db
        .get_computer_log(log_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Computer log not found".into()))?;

    if log.bot_id != bot_id {
        return Err((StatusCode::NOT_FOUND, "Computer log not found for this bot".into()));
    }
    if log.status != "pending_approval" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Log is not pending approval (current status: {})", log.status),
        ));
    }

    let _ = db.update_computer_log_result(log_id, "running", None, "", "");
    let _ = db.update_bot(
        bot_id,
        UpdateBotReq {
            computer_status: Some("awake".to_string()),
            ..Default::default()
        },
    );

    let (ok, exit_code, stdout, stderr) =
        execute_command(&log.command, Path::new(&log.working_dir)).await;
    let final_status = if ok { "completed" } else { "failed" };

    let updated_log = db
        .update_computer_log_result(log_id, final_status, exit_code, &stdout, &stderr)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Computer log not found".into()))?;

    let updated_bot = db
        .get_bot(bot_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Bot not found".into()))?;

    Ok((updated_log, updated_bot))
}

pub fn reject_log(
    db: &Database,
    bot_id: &str,
    log_id: &str,
) -> Result<ComputerLog, (StatusCode, String)> {
    let log = db
        .get_computer_log(log_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Computer log not found".into()))?;

    if log.bot_id != bot_id {
        return Err((StatusCode::NOT_FOUND, "Computer log not found for this bot".into()));
    }
    if log.status != "pending_approval" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Log is not pending approval (current status: {})", log.status),
        ));
    }

    db.update_computer_log_result(log_id, "rejected", None, "", "Rejected by user")
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Computer log not found".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_safe_auto_command() {
        assert!(is_safe_auto_command("pwd"));
        assert!(is_safe_auto_command("ls"));
        assert!(is_safe_auto_command("ls -la"));
        assert!(is_safe_auto_command("ls src"));
        assert!(is_safe_auto_command("git status"));
        assert!(is_safe_auto_command("cargo check --manifest-path backend/Cargo.toml"));
        assert!(is_safe_auto_command("echo hello world"));
        assert!(is_safe_auto_command("node --version"));
        assert!(is_safe_auto_command("cat README.md"));
        assert!(is_safe_auto_command("head -n 20 backend/Cargo.toml"));
        assert!(is_safe_auto_command("tail -n 10 src/main.rs"));
        assert!(is_safe_auto_command("wc -l README.md"));

        assert!(!is_safe_auto_command(""));
        assert!(!is_safe_auto_command("   "));
        assert!(!is_safe_auto_command("cargo test"));
        assert!(!is_safe_auto_command("cargo test --manifest-path backend/Cargo.toml"));
        assert!(!is_safe_auto_command("pwd & whoami"));
        assert!(!is_safe_auto_command("pwd && rm -rf /"));
        assert!(!is_safe_auto_command("ls | grep foo"));
        assert!(!is_safe_auto_command("ls; whoami"));
        assert!(!is_safe_auto_command("echo $HOME"));
        assert!(!is_safe_auto_command("echo $(whoami)"));
        assert!(!is_safe_auto_command("echo `whoami`"));
        assert!(!is_safe_auto_command("echo hi > /tmp/out"));
        assert!(!is_safe_auto_command("cat ~/.ssh/id_rsa"));
        assert!(!is_safe_auto_command("head -n 5 ~/.ssh/config"));
        assert!(!is_safe_auto_command("tail ~/.bashrc"));
        assert!(!is_safe_auto_command("wc -l /etc/passwd"));
        assert!(!is_safe_auto_command("cat /etc/passwd"));
        assert!(!is_safe_auto_command("cat ../secret.txt"));
        assert!(!is_safe_auto_command("ls ~/.ssh"));
        assert!(!is_safe_auto_command("ls /etc"));
        assert!(!is_safe_auto_command("ls .."));
        assert!(!is_safe_auto_command("cat -n"));
        assert!(!is_safe_auto_command("rm -rf /tmp/foo"));
        assert!(!is_safe_auto_command("sudo ls"));
        assert!(!is_safe_auto_command("curl https://example.com"));
        assert!(!is_safe_auto_command("lsof"));
    }

    #[test]
    fn test_read_workspace_file_and_traversal_protection() {
        let base = env::temp_dir().join(format!("clankers-ws-test-{}", uuid::Uuid::new_v4()));
        let sub = base.join("nested");
        fs::create_dir_all(&sub).unwrap();

        let outside = env::temp_dir().join(format!("clankers-outside-{}.txt", uuid::Uuid::new_v4()));
        fs::write(&outside, "top-secret-outside").unwrap();

        let inside_file = sub.join("hello.txt");
        fs::write(&inside_file, "hello workspace").unwrap();

        let big_file = base.join("large.txt");
        let big_data = "a".repeat(MAX_READ_FILE_BYTES + 2048);
        fs::write(&big_file, &big_data).unwrap();

        #[cfg(unix)]
        {
            let escape_link = base.join("escape_link.txt");
            std::os::unix::fs::symlink(&outside, &escape_link).unwrap();
            assert!(
                read_workspace_file(&base.to_string_lossy(), "escape_link.txt").is_err(),
                "symlink escaping workspace must be rejected"
            );
        }

        let base_str = base.to_string_lossy().to_string();

        // Valid relative read
        let (content, truncated) = read_workspace_file(&base_str, "nested/hello.txt").unwrap();
        assert_eq!(content, "hello workspace");
        assert!(!truncated);

        // Large file capped at 128KB
        let (large_content, large_truncated) = read_workspace_file(&base_str, "large.txt").unwrap();
        assert!(large_truncated);
        assert_eq!(large_content.len(), MAX_READ_FILE_BYTES);

        // Traversal & absolute/tilde paths rejected
        assert!(read_workspace_file(&base_str, "../etc/passwd").is_err());
        assert!(read_workspace_file(&base_str, "nested/../../outside.txt").is_err());
        assert!(read_workspace_file(&base_str, "/etc/passwd").is_err());
        assert!(read_workspace_file(&base_str, "~/.ssh/id_rsa").is_err());
        assert!(read_workspace_file(&base_str, "").is_err());
        assert!(read_workspace_file("/nonexistent/workspace/dir", "hello.txt").is_err());

        // Deeper listing up to depth 2
        let listed = list_workspace_files(&base);
        assert!(listed.iter().any(|e| e.name == "nested" && e.is_dir));
        assert!(listed.iter().any(|e| e.name == "nested/hello.txt" && !e.is_dir));

        let _ = fs::remove_dir_all(&base);
        let _ = fs::remove_file(&outside);
    }

    #[test]
    fn test_resolve_working_dir_fallback() {
        let db = Database::open_in_memory().unwrap();
        let mut bot = db.list_bots().unwrap().remove(0);
        let mut settings = db.get_settings().unwrap();

        bot.working_dir = Some("/definitely/nonexistent/path/clankers-bot".to_string());
        settings.antigravity_working_dir =
            "/definitely/nonexistent/path/clankers-settings".to_string();

        let resolved = resolve_working_dir(Some("/nonexistent/req/dir"), &bot, &settings);
        assert!(resolved.is_dir(), "expected fallback to an existing directory");
    }

    #[tokio::test]
    async fn test_exec_or_queue_modes_approve_and_reject() {
        let db = Database::open_in_memory().unwrap();
        let bot = db.list_bots().unwrap().remove(0);

        // 1. "Off" mode returns 403 Forbidden
        let mut settings = db.get_settings().unwrap();
        settings.execution_mode = "Off".to_string();
        let err = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "pwd".to_string(),
                working_dir: None,
            },
            &settings,
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);

        // 2. "Ask every time" queues pending_approval, then approve_log executes & completes
        settings.execution_mode = "Ask every time".to_string();
        let (queued_log, req_approval, _) = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "pwd".to_string(),
                working_dir: None,
            },
            &settings,
        )
        .await
        .unwrap();
        assert!(req_approval);
        assert_eq!(queued_log.status, "pending_approval");
        assert_eq!(db.count_pending_computer_approvals(Some(&bot.id)).unwrap(), 1);

        let (approved_log, awake_bot) = approve_log(&db, &bot.id, &queued_log.id).await.unwrap();
        assert_eq!(approved_log.status, "completed");
        assert_eq!(approved_log.exit_code, Some(0));
        assert!(!approved_log.stdout.trim().is_empty());
        assert_eq!(awake_bot.computer_status, "awake");
        assert_eq!(db.count_pending_computer_approvals(Some(&bot.id)).unwrap(), 0);

        // 3. "Auto-approve safe tasks" runs safe `pwd` immediately
        settings.execution_mode = "Auto-approve safe tasks".to_string();
        let (auto_log, auto_req_approval, _) = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "pwd".to_string(),
                working_dir: None,
            },
            &settings,
        )
        .await
        .unwrap();
        assert!(!auto_req_approval);
        assert_eq!(auto_log.status, "completed");
        assert_eq!(auto_log.exit_code, Some(0));

        // 4. Reject a queued command
        let (pending2, req2, _) = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "echo hi && pwd".to_string(),
                working_dir: None,
            },
            &settings,
        )
        .await
        .unwrap();
        assert!(req2);
        assert_eq!(pending2.status, "pending_approval");
        let rejected = reject_log(&db, &bot.id, &pending2.id).unwrap();
        assert_eq!(rejected.status, "rejected");
        assert!(rejected.completed_at.is_some());
    }
}
