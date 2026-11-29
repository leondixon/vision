use crate::db::Database;
use crate::models::{
    AppSettings, Bot, ComputerFileEntry, ComputerLog, ComputerStateResponse, ExecComputerReq,
    UpdateBotReq,
};
use axum::http::StatusCode;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const COMMAND_TIMEOUT_SECS: u64 = 15;
const MAX_FILE_ENTRIES: usize = 60;

pub fn resolve_working_dir(
    req_dir: Option<&str>,
    bot: &Bot,
    settings: &AppSettings,
) -> PathBuf {
    let candidates = [
        req_dir,
        bot.working_dir.as_deref(),
        Some(settings.claude_working_dir.as_str()),
    ];
    for c in candidates.into_iter().flatten() {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(cwd) = env::current_dir() {
        return cwd;
    }
    if let Some(home) = dirs::home_dir() {
        return home;
    }
    PathBuf::from(".")
}

pub fn list_workspace_files(dir: &Path) -> Vec<ComputerFileEntry> {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(_) => return Vec::new(),
    };

    let skip = [".git", "node_modules", "target", ".DS_Store"];
    let mut entries = Vec::new();

    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if skip.contains(&name.as_str()) {
            continue;
        }
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        entries.push(ComputerFileEntry {
            name,
            path: path.to_string_lossy().to_string(),
            is_dir,
            size,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    entries.truncate(MAX_FILE_ENTRIES);
    entries
}

pub fn is_safe_auto_command(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }

    // Reject shell chaining, redirection, command substitution, and multiline input
    let forbidden_tokens = ["&&", "||", ";", "|", "`", "$(", ">", "<", "\n", "\r"];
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

    // Prefixes requiring arguments (trailing space)
    let arg_prefixes = ["cat ", "head ", "tail ", "wc ", "echo "];
    if arg_prefixes.iter().any(|p| trimmed.starts_with(p)) {
        return true;
    }

    // Exact or space-delimited safe prefixes
    let exact_or_prefix = [
        "ls",
        "pwd",
        "date",
        "uname",
        "whoami",
        "git status",
        "git log",
        "git diff",
        "git branch",
        "cargo check",
        "cargo test",
        "npm run check",
        "node -v",
        "node --version",
        "python3 --version",
        "rustc --version",
    ];
    exact_or_prefix.iter().any(|p| {
        trimmed == *p || trimmed.starts_with(&format!("{p} "))
    })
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

    let cwd = resolve_working_dir(req.working_dir.as_deref(), bot, settings);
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
        assert!(is_safe_auto_command("ls -la"));
        assert!(is_safe_auto_command("git status"));
        assert!(is_safe_auto_command("cargo check --manifest-path backend/Cargo.toml"));
        assert!(is_safe_auto_command("echo hello world"));
        assert!(is_safe_auto_command("node --version"));

        assert!(!is_safe_auto_command(""));
        assert!(!is_safe_auto_command("   "));
        assert!(!is_safe_auto_command("pwd && rm -rf /"));
        assert!(!is_safe_auto_command("ls | grep foo"));
        assert!(!is_safe_auto_command("ls; whoami"));
        assert!(!is_safe_auto_command("echo $(whoami)"));
        assert!(!is_safe_auto_command("echo `whoami`"));
        assert!(!is_safe_auto_command("echo hi > /tmp/out"));
        assert!(!is_safe_auto_command("rm -rf /tmp/foo"));
        assert!(!is_safe_auto_command("sudo ls"));
        assert!(!is_safe_auto_command("curl https://example.com"));
        assert!(!is_safe_auto_command("lsof"));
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
