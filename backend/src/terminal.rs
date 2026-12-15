use crate::ws::{EventHub, ServerEvent};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex;
use uuid::Uuid;

const MAX_SCROLLBACK_BYTES: usize = 256 * 1024;
const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalSessionInfo {
    pub id: String,
    pub chat_id: Option<String>,
    pub cwd: String,
    pub command: Option<String>,
    pub status: String,
    pub exit_code: Option<i32>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalBufferResponse {
    pub id: String,
    pub data_b64: String,
    pub status: String,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTerminalReq {
    pub chat_id: Option<String>,
    pub cwd: Option<String>,
    pub initial_command: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

struct SessionInner {
    info: TerminalSessionInfo,
    scrollback: Vec<u8>,
    write_file: Option<File>,
    child_pid: u32,
}

#[derive(Clone)]
pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, Arc<StdMutex<SessionInner>>>>>,
    events: EventHub,
}

/// Filters out pure shell comment lines (`# ...`) and surrounding blank lines when auto-running
/// a markdown code block in an interactive shell (e.g. macOS zsh does not enable
/// `INTERACTIVE_COMMENTS` by default).
pub fn extract_runnable_command(raw: &str) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(lines.join("\n"))
}

fn default_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).exists())
        .unwrap_or_else(|| {
            if Path::new("/bin/zsh").exists() {
                "/bin/zsh".to_string()
            } else {
                "/bin/sh".to_string()
            }
        })
}

fn resolve_cwd(requested: Option<&str>) -> String {
    if let Some(dir) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        if Path::new(dir).is_dir() {
            return dir.to_string();
        }
    }
    dirs::home_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "/".to_string())
}

fn set_cloexec(fd: RawFd) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags >= 0 {
            libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
        }
    }
}

fn set_pty_size(fd: RawFd, cols: u16, rows: u16) -> Result<(), String> {
    let ws = libc::winsize {
        ws_row: rows.max(2),
        ws_col: cols.max(10),
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let rc = unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &ws) };
    if rc != 0 {
        return Err(format!(
            "TIOCSWINSZ failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn spawn_pty_shell(
    cwd: &str,
    cols: u16,
    rows: u16,
) -> Result<(RawFd, RawFd, Child), String> {
    let mut master_fd: RawFd = -1;
    let mut slave_fd: RawFd = -1;
    let mut ws = libc::winsize {
        ws_row: rows.max(2),
        ws_col: cols.max(10),
        ws_xpixel: 0,
        ws_ypixel: 0,
    };

    let rc = unsafe {
        libc::openpty(
            &mut master_fd,
            &mut slave_fd,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    };
    if rc != 0 {
        return Err(format!(
            "openpty failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    set_cloexec(master_fd);
    set_cloexec(slave_fd);

    let read_fd = unsafe { libc::dup(master_fd) };
    if read_fd < 0 {
        let err = std::io::Error::last_os_error();
        unsafe {
            libc::close(master_fd);
            libc::close(slave_fd);
        }
        return Err(format!("dup(master_fd) failed: {}", err));
    }
    set_cloexec(read_fd);

    let shell = default_shell();
    let mut cmd = Command::new(&shell);
    if shell.ends_with("zsh") || shell.ends_with("bash") {
        cmd.arg("-l");
    }
    cmd.current_dir(cwd)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(slave_fd, libc::TIOCSCTTY as libc::c_ulong, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::dup2(slave_fd, 0) < 0
                || libc::dup2(slave_fd, 1) < 0
                || libc::dup2(slave_fd, 2) < 0
            {
                return Err(std::io::Error::last_os_error());
            }
            if slave_fd > 2 {
                libc::close(slave_fd);
            }
            if master_fd > 2 {
                libc::close(master_fd);
            }
            if read_fd > 2 {
                libc::close(read_fd);
            }
            Ok(())
        });
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            unsafe {
                libc::close(master_fd);
                libc::close(read_fd);
                libc::close(slave_fd);
            }
            return Err(format!("failed to spawn shell {}: {}", shell, e));
        }
    };

    // Parent no longer needs the slave end; closing it ensures EOF on master when child exits.
    unsafe {
        libc::close(slave_fd);
    }

    Ok((master_fd, read_fd, child))
}

impl TerminalManager {
    pub fn new(events: EventHub) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            events,
        }
    }

    pub async fn create_session(
        &self,
        req: CreateTerminalReq,
    ) -> Result<TerminalSessionInfo, String> {
        let cwd = resolve_cwd(req.cwd.as_deref());
        let cols = req.cols.unwrap_or(DEFAULT_COLS).clamp(10, 500);
        let rows = req.rows.unwrap_or(DEFAULT_ROWS).clamp(2, 200);
        let runnable_cmd = req
            .initial_command
            .as_deref()
            .and_then(extract_runnable_command);

        let (master_fd, read_fd, mut child) = spawn_pty_shell(&cwd, cols, rows)?;
        let child_pid = child.id();
        let write_file = unsafe { File::from_raw_fd(master_fd) };
        let mut read_file = unsafe { File::from_raw_fd(read_fd) };

        let id = Uuid::new_v4().to_string();
        let display_command = runnable_cmd
            .as_deref()
            .and_then(|s| s.lines().next())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let info = TerminalSessionInfo {
            id: id.clone(),
            chat_id: req.chat_id,
            cwd,
            command: display_command,
            status: "running".to_string(),
            exit_code: None,
            created_at: Utc::now().to_rfc3339(),
        };

        let inner = Arc::new(StdMutex::new(SessionInner {
            info: info.clone(),
            scrollback: Vec::with_capacity(8192),
            write_file: Some(write_file),
            child_pid,
        }));

        {
            let mut map = self.sessions.lock().await;
            map.insert(id.clone(), inner.clone());
        }

        // Background reader thread streams PTY output to scrollback + WebSocket EventHub.
        let reader_inner = inner.clone();
        let reader_events = self.events.clone();
        let reader_id = id.clone();
        std::thread::Builder::new()
            .name(format!("pty-read-{}", &reader_id[..8]))
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match read_file.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = &buf[..n];
                            if let Ok(mut guard) = reader_inner.lock() {
                                guard.scrollback.extend_from_slice(chunk);
                                if guard.scrollback.len() > MAX_SCROLLBACK_BYTES {
                                    let excess = guard.scrollback.len() - MAX_SCROLLBACK_BYTES;
                                    guard.scrollback.drain(0..excess);
                                }
                            }
                            let data_b64 = STANDARD.encode(chunk);
                            reader_events.publish(ServerEvent::TerminalOutput {
                                id: reader_id.clone(),
                                data_b64,
                            });
                        }
                        Err(e) => {
                            if e.kind() == std::io::ErrorKind::Interrupted {
                                continue;
                            }
                            break;
                        }
                    }
                }

                let exit_code = child.wait().ok().and_then(|s| s.code());
                if let Ok(mut guard) = reader_inner.lock() {
                    guard.info.status = "exited".to_string();
                    guard.info.exit_code = exit_code;
                    guard.write_file = None;
                }
                reader_events.publish(ServerEvent::TerminalExit {
                    id: reader_id,
                    exit_code,
                });
            })
            .map_err(|e| format!("failed to spawn PTY reader thread: {}", e))?;

        // Auto-send initial command after a brief beat so the shell prompt initializes cleanly.
        if let Some(cmd_text) = runnable_cmd {
            let mgr = self.clone();
            let sid = id.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                let payload = format!("{}\n", cmd_text);
                let _ = mgr.write_input(&sid, payload.as_bytes()).await;
            });
        }

        Ok(info)
    }

    pub async fn list_sessions(&self, chat_id: Option<&str>) -> Vec<TerminalSessionInfo> {
        let map = self.sessions.lock().await;
        let mut out: Vec<TerminalSessionInfo> = map
            .values()
            .filter_map(|s| s.lock().ok().map(|g| g.info.clone()))
            .filter(|info| match chat_id {
                Some(cid) => info.chat_id.as_deref() == Some(cid),
                None => true,
            })
            .collect();
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        out
    }

    pub async fn get_buffer(&self, id: &str) -> Option<TerminalBufferResponse> {
        let session = {
            let map = self.sessions.lock().await;
            map.get(id).cloned()
        }?;
        let guard = session.lock().ok()?;
        Some(TerminalBufferResponse {
            id: guard.info.id.clone(),
            data_b64: STANDARD.encode(&guard.scrollback),
            status: guard.info.status.clone(),
            exit_code: guard.info.exit_code,
        })
    }

    pub async fn write_input(&self, id: &str, data: &[u8]) -> Result<(), String> {
        let session = {
            let map = self.sessions.lock().await;
            map.get(id).cloned()
        }
        .ok_or_else(|| "terminal session not found".to_string())?;

        let mut guard = session
            .lock()
            .map_err(|_| "terminal session lock poisoned".to_string())?;
        let file = guard
            .write_file
            .as_mut()
            .ok_or_else(|| "terminal session has exited".to_string())?;
        file.write_all(data)
            .and_then(|_| file.flush())
            .map_err(|e| format!("failed to write to terminal: {}", e))
    }

    pub async fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let session = {
            let map = self.sessions.lock().await;
            map.get(id).cloned()
        }
        .ok_or_else(|| "terminal session not found".to_string())?;

        let guard = session
            .lock()
            .map_err(|_| "terminal session lock poisoned".to_string())?;
        if let Some(file) = guard.write_file.as_ref() {
            set_pty_size(file.as_raw_fd(), cols.clamp(10, 500), rows.clamp(2, 200))?;
        }
        Ok(())
    }

    pub async fn delete_session(&self, id: &str) -> bool {
        let session = {
            let mut map = self.sessions.lock().await;
            map.remove(id)
        };
        let Some(session) = session else {
            return false;
        };
        if let Ok(mut guard) = session.lock() {
            let pid = guard.child_pid as libc::pid_t;
            guard.write_file = None;
            if pid > 0 && guard.info.status == "running" {
                unsafe {
                    libc::kill(-pid, libc::SIGHUP);
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_runnable_strips_comments_and_blanks() {
        let raw = "\nlinear auth login\n# or export LINEAR_API_KEY=\"lin_api_...\"\n\n";
        assert_eq!(
            extract_runnable_command(raw).as_deref(),
            Some("linear auth login")
        );
    }

    #[test]
    fn extract_runnable_returns_none_for_comments_only() {
        let raw = "# just a comment\n  # another\n";
        assert_eq!(extract_runnable_command(raw), None);
    }

    #[tokio::test]
    async fn pty_session_runs_command_and_captures_output() {
        let events = EventHub::new();
        let mgr = TerminalManager::new(events);
        let info = mgr
            .create_session(CreateTerminalReq {
                chat_id: Some("chat-1".to_string()),
                cwd: Some("/tmp".to_string()),
                initial_command: Some("echo CLANKERS_PTY_OK && exit 0".to_string()),
                cols: Some(80),
                rows: Some(24),
            })
            .await
            .expect("create_session");

        assert_eq!(info.status, "running");
        assert_eq!(info.command.as_deref(), Some("echo CLANKERS_PTY_OK && exit 0"));

        // Poll briefly for output & exit
        let mut saw_marker = false;
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            if let Some(buf) = mgr.get_buffer(&info.id).await {
                let bytes = STANDARD.decode(&buf.data_b64).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes);
                if text.contains("CLANKERS_PTY_OK") && buf.status == "exited" {
                    saw_marker = true;
                    break;
                }
            }
        }
        assert!(saw_marker, "expected PTY output marker and clean exit");
        assert!(mgr.delete_session(&info.id).await);
    }
}
