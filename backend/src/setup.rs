use crate::external_integrations::{augmented_path_os, find_executable_in_augmented_path};
use crate::integrations;
use crate::models::AppSettings;
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::process::Command;

const VERSION_TIMEOUT: Duration = Duration::from_secs(4);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const CLAUDE_INSTALL_SCRIPT: &str = "curl -fsSL https://claude.ai/install.sh | bash";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SetupGroup {
    Required,
    /// At least one tool in this group must be ready.
    Agent,
    Optional,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallAction {
    Auto { label: String },
    Link { label: String, url: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupTool {
    pub id: &'static str,
    pub name: &'static str,
    pub purpose: &'static str,
    pub group: SetupGroup,
    pub installed: bool,
    pub ready: bool,
    pub version: Option<String>,
    pub detail: String,
    pub install: Option<InstallAction>,
    pub can_sign_in: bool,
    pub installing: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupStatus {
    pub ready: bool,
    pub homebrew: bool,
    pub tools: Vec<SetupTool>,
}

#[derive(Default, Clone)]
struct InstallState {
    running: bool,
    error: Option<String>,
}

fn installs() -> &'static Mutex<HashMap<String, InstallState>> {
    static INSTALLS: OnceLock<Mutex<HashMap<String, InstallState>>> = OnceLock::new();
    INSTALLS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn install_state(id: &str) -> InstallState {
    installs().lock().unwrap().get(id).cloned().unwrap_or_default()
}

fn set_install_state(id: &str, state: InstallState) {
    installs().lock().unwrap().insert(id.to_string(), state);
}

fn find_brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

async fn run_quiet(bin: &Path, args: &[&str]) -> Option<std::process::Output> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env("PATH", augmented_path_os())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    tokio::time::timeout(VERSION_TIMEOUT, cmd.output()).await.ok()?.ok()
}

async fn first_line_version(bin: &Path, args: &[&str]) -> Option<String> {
    let out = run_quiet(bin, args).await?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
}

fn brew_or_link(brew: bool, formula: &str, url: &str) -> InstallAction {
    if brew {
        InstallAction::Auto {
            label: format!("Install with Homebrew (brew install {formula})"),
        }
    } else {
        InstallAction::Link {
            label: "Download".to_string(),
            url: url.to_string(),
        }
    }
}

fn tool(
    id: &'static str,
    name: &'static str,
    purpose: &'static str,
    group: SetupGroup,
) -> SetupTool {
    let state = install_state(id);
    SetupTool {
        id,
        name,
        purpose,
        group,
        installed: false,
        ready: false,
        version: None,
        detail: String::new(),
        install: None,
        can_sign_in: false,
        installing: state.running,
        last_error: state.error,
    }
}

async fn git_tool() -> SetupTool {
    let mut t = tool(
        "git",
        "Git",
        "Tracks changes and runs isolated worktrees for coding chats.",
        SetupGroup::Required,
    );
    // /usr/bin/git is a stub on a fresh Mac that only prompts to install the Command Line Tools.
    let non_stub = find_executable_in_augmented_path("git").filter(|p| p != Path::new("/usr/bin/git"));
    let clt_installed = run_quiet(Path::new("/usr/bin/xcode-select"), &["-p"])
        .await
        .is_some_and(|o| o.status.success());
    let bin = non_stub.or_else(|| clt_installed.then(|| PathBuf::from("/usr/bin/git")));
    match bin {
        Some(bin) => {
            t.installed = true;
            t.ready = true;
            t.version = first_line_version(&bin, &["--version"]).await;
            t.detail = format!("Found at {}", bin.display());
        }
        None => {
            t.detail = "Not installed. Installs with Apple's Command Line Tools.".to_string();
            t.install = Some(InstallAction::Auto {
                label: "Install Command Line Tools".to_string(),
            });
        }
    }
    t
}

async fn claude_tool(settings: &AppSettings) -> SetupTool {
    let mut t = tool(
        "claude",
        "Claude Code",
        "Runs chats and agents on your Claude subscription.",
        SetupGroup::Agent,
    );
    let check = integrations::check_claude_code(settings).await;
    t.installed = check.binary_path.is_some();
    t.ready = check.available;
    t.version = check.version;
    t.detail = check.detail;
    if !t.installed {
        t.install = Some(InstallAction::Auto {
            label: "Install Claude Code".to_string(),
        });
    }
    t.can_sign_in = t.installed && !t.ready;
    t
}

async fn antigravity_tool(settings: &AppSettings) -> SetupTool {
    let mut t = tool(
        "antigravity",
        "Antigravity",
        "Runs chats and agents on your Google Antigravity subscription.",
        SetupGroup::Agent,
    );
    t.installed = integrations::resolve_antigravity_cli(settings).is_some();
    if t.installed {
        let check = integrations::check_antigravity(settings).await;
        t.ready = check.available;
        t.version = check.version;
        t.detail = check.detail;
        t.can_sign_in = !t.ready;
    } else {
        t.detail = "Not installed. The `agy` CLI ships with the Antigravity app.".to_string();
        t.install = Some(InstallAction::Link {
            label: "Download Antigravity".to_string(),
            url: "https://antigravity.google/download".to_string(),
        });
    }
    t
}

async fn node_tool(brew: bool) -> SetupTool {
    let mut t = tool(
        "node",
        "Node.js",
        "Runs most MCP servers and the browser tool.",
        SetupGroup::Optional,
    );
    match find_executable_in_augmented_path("node") {
        Some(bin) => {
            t.installed = true;
            t.ready = find_executable_in_augmented_path("npx").is_some();
            t.version = first_line_version(&bin, &["--version"]).await;
            t.detail = if t.ready {
                format!("Found at {}", bin.display())
            } else {
                format!("Found node at {} but not npx", bin.display())
            };
        }
        None => {
            t.detail = "Not installed.".to_string();
            t.install = Some(brew_or_link(brew, "node", "https://nodejs.org/en/download"));
        }
    }
    t
}

async fn gh_tool(brew: bool) -> SetupTool {
    let mut t = tool(
        "gh",
        "GitHub CLI",
        "Shows open and merged pull requests on chats.",
        SetupGroup::Optional,
    );
    match find_executable_in_augmented_path("gh") {
        Some(bin) => {
            t.installed = true;
            t.version = first_line_version(&bin, &["--version"]).await;
            t.ready = run_quiet(&bin, &["auth", "status"])
                .await
                .is_some_and(|o| o.status.success());
            t.detail = if t.ready {
                "Signed in".to_string()
            } else {
                "Not signed in to GitHub.".to_string()
            };
            t.can_sign_in = !t.ready;
        }
        None => {
            t.detail = "Not installed.".to_string();
            t.install = Some(brew_or_link(brew, "gh", "https://cli.github.com"));
        }
    }
    t
}

async fn cloudflared_tool(brew: bool) -> SetupTool {
    let mut t = tool(
        "cloudflared",
        "Cloudflare Tunnel",
        "Lets Grok Bot reach Roger from the internet.",
        SetupGroup::Optional,
    );
    match find_executable_in_augmented_path("cloudflared") {
        Some(bin) => {
            t.installed = true;
            t.ready = true;
            t.version = first_line_version(&bin, &["--version"]).await;
            t.detail = format!("Found at {}", bin.display());
        }
        None => {
            t.detail = "Not installed.".to_string();
            t.install = Some(brew_or_link(
                brew,
                "cloudflared",
                "https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/",
            ));
        }
    }
    t
}

pub async fn status(settings: &AppSettings) -> SetupStatus {
    let brew = find_brew().is_some();
    let (git, claude, antigravity, node, gh, cloudflared) = tokio::join!(
        git_tool(),
        claude_tool(settings),
        antigravity_tool(settings),
        node_tool(brew),
        gh_tool(brew),
        cloudflared_tool(brew),
    );
    let ready = git.ready && (claude.ready || antigravity.ready);
    SetupStatus {
        ready,
        homebrew: brew,
        tools: vec![git, claude, antigravity, node, gh, cloudflared],
    }
}

fn install_command(id: &str) -> Result<(PathBuf, Vec<String>), String> {
    match id {
        "git" => Ok((
            PathBuf::from("/usr/bin/xcode-select"),
            vec!["--install".to_string()],
        )),
        "claude" => Ok((
            PathBuf::from("/bin/bash"),
            vec!["-c".to_string(), CLAUDE_INSTALL_SCRIPT.to_string()],
        )),
        "node" | "gh" | "cloudflared" => {
            let brew = find_brew().ok_or_else(|| {
                format!("Homebrew is not installed, so {id} can't be installed automatically")
            })?;
            Ok((brew, vec!["install".to_string(), id.to_string()]))
        }
        other => Err(format!("{other} can't be installed automatically")),
    }
}

async fn run_install(id: &str, bin: &Path, args: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .env("PATH", augmented_path_os())
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("NONINTERACTIVE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(INSTALL_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("Installing {id} timed out"))?
        .map_err(|e| format!("Failed to start the {id} installer: {e}"))?;
    // xcode-select exits non-zero when it hands off to the macOS installer dialog or it's already installed.
    if out.status.success() || id == "git" {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last_line = |s: &str| s.lines().rev().find(|l| !l.trim().is_empty()).map(str::to_string);
    let last = last_line(&stderr)
        .or_else(|| last_line(&stdout))
        .unwrap_or_default()
        .trim()
        .to_string();
    Err(format!("Installing {id} failed ({}): {last}", out.status))
}

/// Starts the installer in the background; poll `status` for progress.
pub fn start_install(id: &str) -> Result<(), String> {
    let (bin, args) = install_command(id)?;
    {
        let mut map = installs().lock().unwrap();
        let entry = map.entry(id.to_string()).or_default();
        if entry.running {
            return Err(format!("{id} is already installing"));
        }
        entry.running = true;
        entry.error = None;
    }
    let id = id.to_string();
    tokio::spawn(async move {
        let result = run_install(&id, &bin, &args).await;
        set_install_state(
            &id,
            InstallState {
                running: false,
                error: result.err(),
            },
        );
    });
    Ok(())
}

fn sign_in_command(id: &str, settings: &AppSettings) -> Result<(PathBuf, &'static [&'static str]), String> {
    match id {
        "claude" => integrations::resolve_claude_cli(settings)
            .map(|b| (b, &["auth", "login"][..]))
            .ok_or_else(|| "Claude Code is not installed".to_string()),
        "antigravity" => integrations::resolve_antigravity_cli(settings)
            .map(|b| (b, &["acp", "--login"][..]))
            .ok_or_else(|| "Antigravity is not installed".to_string()),
        "gh" => find_executable_in_augmented_path("gh")
            .map(|b| (b, &["auth", "login"][..]))
            .ok_or_else(|| "GitHub CLI is not installed".to_string()),
        other => Err(format!("{other} has no sign-in step")),
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Sign-in flows are interactive, so they run in Terminal via a `.command` file,
/// which avoids needing Apple Events permission to script Terminal.
pub async fn open_sign_in(id: &str, settings: &AppSettings, data_dir: &Path) -> Result<(), String> {
    let (bin, args) = sign_in_command(id, settings)?;
    let mut line = shell_quote(&bin.to_string_lossy());
    for a in args {
        line.push(' ');
        line.push_str(a);
    }
    let path_env = augmented_path_os();
    let script = format!(
        "#!/bin/bash\nexport PATH={}\nclear\n{line}\necho\necho \"Done. Close this window and return to Roger.\"\n",
        shell_quote(&path_env.to_string_lossy())
    );
    let dir = data_dir.join("setup");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
    let file = dir.join(format!("sign-in-{id}.command"));
    std::fs::write(&file, script).map_err(|e| format!("Failed to write {}: {e}", file.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to make {} executable: {e}", file.display()))?;
    }
    let out = Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(&file)
        .output()
        .await
        .map_err(|e| format!("Failed to open Terminal: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Failed to open Terminal: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("/a b/it's"), r"'/a b/it'\''s'");
    }

    #[test]
    fn install_command_rejects_link_only_tools() {
        assert!(install_command("antigravity").is_err());
        assert!(install_command("nope").is_err());
    }

    #[test]
    fn claude_installs_with_official_script() {
        let (bin, args) = install_command("claude").unwrap();
        assert_eq!(bin, PathBuf::from("/bin/bash"));
        assert_eq!(args[1], CLAUDE_INSTALL_SCRIPT);
    }
}
