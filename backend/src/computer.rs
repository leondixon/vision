use crate::db::Database;
use crate::models::{
    AppSettings, Bot, CloudComputerStatusResponse, CloudHostInfo, CloudTestResponse,
    ComputerFileEntry, ComputerFileResponse, ComputerLog, ComputerStateResponse, ExecComputerReq,
    PatchSettingsReq, UpdateBotReq,
};
use axum::http::StatusCode;
use chrono::Utc;
use serde::Deserialize;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const TRUNCATE_HEAD_BYTES: usize = 12 * 1024;
const TRUNCATE_TAIL_BYTES: usize = 20 * 1024;
const MAX_READ_FILE_BYTES: usize = 128 * 1024;
const COMMAND_TIMEOUT_SECS: u64 = 120;
const REMOTE_EXEC_TIMEOUT_SECS: u64 = 120;
const MAX_COMMAND_TIMEOUT_SECS: u64 = 1800;
const MAX_FILE_ENTRIES: usize = 150;
const MAX_LIST_DEPTH: usize = 2;

pub fn clamp_timeout_secs(requested: Option<u64>, default_secs: u64) -> u64 {
    requested
        .unwrap_or(default_secs)
        .clamp(1, MAX_COMMAND_TIMEOUT_SECS)
}

pub fn hourly_rate_for_machine(provider: &str, machine_type: &str) -> f64 {
    if provider != "gcp_vm" {
        return 0.0;
    }
    match machine_type.trim().to_ascii_lowercase().as_str() {
        "e2-micro" => 0.0084,
        "e2-small" => 0.0168,
        "e2-medium" => 0.033,
        "e2-standard-2" => 0.067,
        "e2-standard-4" => 0.134,
        "e2-standard-8" => 0.268,
        _ => 0.067,
    }
}

pub fn normalize_agent_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Remote agent URL is empty".to_string());
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("http://{trimmed}"))
    }
}

pub fn is_cloud_provider_enabled(settings: &AppSettings) -> bool {
    matches!(
        settings.cloud_computer_provider.as_str(),
        "gcp_vm" | "remote_host"
    )
}

pub fn is_cloud_agent_configured(settings: &AppSettings) -> bool {
    is_cloud_provider_enabled(settings) && !settings.cloud_computer_url.trim().is_empty()
}

fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(reqwest::Client::new)
}

#[derive(Debug, Deserialize)]
struct RemoteHealthPayload {
    ok: bool,
    host: String,
    platform: String,
    uptime_secs: u64,
    idle_secs: u64,
    playwright_available: bool,
    auto_sleep_mins: i64,
}

#[derive(Debug, Deserialize)]
struct RemoteFilesPayload {
    working_dir: String,
    files: Vec<ComputerFileEntry>,
}

#[derive(Debug, Deserialize)]
struct RemoteFilePayload {
    path: String,
    content: String,
    truncated: bool,
}

#[derive(Debug, Deserialize)]
struct RemoteExecPayload {
    ok: bool,
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    #[serde(default)]
    working_dir: String,
}

pub async fn remote_health(url: &str, _token: &str) -> Result<CloudHostInfo, String> {
    let base = normalize_agent_base_url(url)?;
    let resp = shared_http_client()
        .get(format!("{base}/health"))
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|e| format!("Could not reach remote agent at {base}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote agent /health returned HTTP {}", resp.status()));
    }
    let payload: RemoteHealthPayload = resp
        .json()
        .await
        .map_err(|e| format!("Invalid /health JSON response: {e}"))?;
    if !payload.ok {
        return Err("Remote agent reported ok=false".to_string());
    }
    Ok(CloudHostInfo {
        host: payload.host,
        platform: payload.platform,
        uptime_secs: payload.uptime_secs,
        idle_secs: payload.idle_secs,
        playwright_available: payload.playwright_available,
        auto_sleep_mins: payload.auto_sleep_mins,
    })
}

pub async fn remote_list_files(
    url: &str,
    token: &str,
    bot_id: &str,
) -> Result<(String, Vec<ComputerFileEntry>), String> {
    let base = normalize_agent_base_url(url)?;
    let mut req = shared_http_client()
        .get(format!("{base}/files"))
        .timeout(Duration::from_secs(8))
        .query(&[("bot_id", bot_id)]);
    if !token.trim().is_empty() {
        req = req.bearer_auth(token.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Could not list remote files at {base}: {e}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Remote agent rejected Bearer token (401 Unauthorized)".to_string());
    }
    if !status.is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(format!("Remote agent /files returned HTTP {status}: {txt}"));
    }
    let payload: RemoteFilesPayload = resp
        .json()
        .await
        .map_err(|e| format!("Invalid /files JSON response: {e}"))?;
    Ok((payload.working_dir, payload.files))
}

pub async fn remote_read_file(
    url: &str,
    token: &str,
    bot_id: &str,
    rel_path: &str,
) -> Result<ComputerFileResponse, (StatusCode, String)> {
    let base = normalize_agent_base_url(url).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let mut req = shared_http_client()
        .get(format!("{base}/file"))
        .timeout(Duration::from_secs(10))
        .query(&[("bot_id", bot_id), ("path", rel_path)]);
    if !token.trim().is_empty() {
        req = req.bearer_auth(token.trim());
    }
    let resp = req.send().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Could not read remote file from {base}: {e}"),
        )
    })?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err((
            StatusCode::UNAUTHORIZED,
            "Remote agent rejected Bearer token (401 Unauthorized)".to_string(),
        ));
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err((StatusCode::NOT_FOUND, "Remote file not found".to_string()));
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return Err((
            StatusCode::FORBIDDEN,
            "Access denied: path escapes remote bot workspace".to_string(),
        ));
    }
    if !status.is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err((
            StatusCode::BAD_GATEWAY,
            format!("Remote agent /file returned HTTP {status}: {txt}"),
        ));
    }
    let payload: RemoteFilePayload = resp.json().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Invalid /file JSON response: {e}"),
        )
    })?;
    Ok(ComputerFileResponse {
        path: payload.path,
        content: payload.content,
        truncated: payload.truncated,
    })
}

pub async fn remote_exec(
    url: &str,
    token: &str,
    bot_id: &str,
    command: &str,
    timeout_secs: u64,
) -> Result<(bool, Option<i32>, String, String, String), String> {
    let base = normalize_agent_base_url(url)?;
    let clamped_timeout = timeout_secs.clamp(1, MAX_COMMAND_TIMEOUT_SECS);
    let mut req = shared_http_client()
        .post(format!("{base}/exec"))
        .timeout(Duration::from_secs(clamped_timeout + 15))
        .json(&serde_json::json!({
            "bot_id": bot_id,
            "command": command,
            "timeout_secs": clamped_timeout,
        }));
    if !token.trim().is_empty() {
        req = req.bearer_auth(token.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Could not reach remote agent at {base}: {e}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Remote agent rejected Bearer token (401 Unauthorized)".to_string());
    }
    if !status.is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(format!("Remote agent /exec returned HTTP {status}: {txt}"));
    }
    let payload: RemoteExecPayload = resp
        .json()
        .await
        .map_err(|e| format!("Invalid /exec JSON response: {e}"))?;
    Ok((
        payload.ok,
        payload.exit_code,
        payload.stdout,
        payload.stderr,
        payload.working_dir,
    ))
}

fn find_gcloud_binary() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("gcloud");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let fallbacks = [
        "/opt/homebrew/bin/gcloud",
        "/usr/local/bin/gcloud",
        "/opt/homebrew/share/google-cloud-sdk/bin/gcloud",
        "/usr/local/share/google-cloud-sdk/bin/gcloud",
    ];
    for p in fallbacks {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Some(home) = dirs::home_dir() {
        let sdk = home.join("google-cloud-sdk/bin/gcloud");
        if sdk.is_file() {
            return Some(sdk);
        }
    }
    None
}

async fn run_gcloud(args: &[String], timeout_secs: u64) -> Result<(bool, String, String), String> {
    let bin = find_gcloud_binary().ok_or_else(|| {
        "gcloud CLI is not installed. Run: brew install --cask google-cloud-sdk && gcloud auth login"
            .to_string()
    })?;
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn gcloud: {e}"))?;
    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output()).await {
        Ok(Ok(output)) => Ok((
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).trim().to_string(),
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        )),
        Ok(Err(e)) => Err(format!("gcloud execution error: {e}")),
        Err(_) => Err(format!("gcloud timed out after {timeout_secs}s")),
    }
}

pub async fn check_gcloud_status() -> (bool, Option<String>) {
    if find_gcloud_binary().is_none() {
        return (false, None);
    }
    let args = vec![
        "config".to_string(),
        "get-value".to_string(),
        "account".to_string(),
    ];
    match run_gcloud(&args, 5).await {
        Ok((true, stdout, _)) => {
            let trimmed = stdout.trim();
            if trimmed.is_empty() || trimmed == "(unset)" {
                (true, None)
            } else {
                (true, Some(trimmed.to_string()))
            }
        }
        _ => (true, None),
    }
}

pub async fn gcp_vm_status(
    project: &str,
    zone: &str,
    instance: &str,
) -> Result<(String, Option<String>), String> {
    let inst = instance.trim();
    if inst.is_empty() {
        return Err("GCP instance name is not configured".to_string());
    }
    let mut args = vec![
        "compute".to_string(),
        "instances".to_string(),
        "describe".to_string(),
        inst.to_string(),
        format!("--zone={}", zone.trim()),
        "--format=value(status,networkInterfaces[0].accessConfigs[0].natIP)".to_string(),
    ];
    if !project.trim().is_empty() {
        args.push(format!("--project={}", project.trim()));
    }
    let (ok, stdout, stderr) = run_gcloud(&args, 15).await?;
    if !ok {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(format!("gcloud describe failed: {msg}"));
    }
    let mut parts = stdout.split_whitespace();
    let status = parts.next().unwrap_or("UNKNOWN").to_string();
    let ip = parts
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok((status, ip))
}

pub async fn gcp_vm_start(
    project: &str,
    zone: &str,
    instance: &str,
) -> Result<Option<String>, String> {
    let inst = instance.trim();
    if inst.is_empty() {
        return Err("GCP instance name is not configured".to_string());
    }
    let mut args = vec![
        "compute".to_string(),
        "instances".to_string(),
        "start".to_string(),
        inst.to_string(),
        format!("--zone={}", zone.trim()),
    ];
    if !project.trim().is_empty() {
        args.push(format!("--project={}", project.trim()));
    }
    let (ok, stdout, stderr) = run_gcloud(&args, 90).await?;
    if !ok {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(format!("gcloud start failed: {msg}"));
    }
    match gcp_vm_status(project, zone, instance).await {
        Ok((_, ip)) => Ok(ip),
        Err(_) => Ok(None),
    }
}

pub async fn gcp_vm_stop(project: &str, zone: &str, instance: &str) -> Result<(), String> {
    let inst = instance.trim();
    if inst.is_empty() {
        return Err("GCP instance name is not configured".to_string());
    }
    let mut args = vec![
        "compute".to_string(),
        "instances".to_string(),
        "stop".to_string(),
        inst.to_string(),
        format!("--zone={}", zone.trim()),
    ];
    if !project.trim().is_empty() {
        args.push(format!("--project={}", project.trim()));
    }
    let (ok, stdout, stderr) = run_gcloud(&args, 90).await?;
    if !ok {
        let msg = if stderr.is_empty() { stdout } else { stderr };
        return Err(format!("gcloud stop failed: {msg}"));
    }
    Ok(())
}

pub fn gcp_vm_provision_cmd(settings: &AppSettings) -> String {
    let instance = if settings.cloud_gcp_instance.trim().is_empty() {
        "clankers-cloud-vm"
    } else {
        settings.cloud_gcp_instance.trim()
    };
    let zone = if settings.cloud_gcp_zone.trim().is_empty() {
        "us-central1-a"
    } else {
        settings.cloud_gcp_zone.trim()
    };
    let machine = if settings.cloud_gcp_machine_type.trim().is_empty() {
        "e2-standard-2"
    } else {
        settings.cloud_gcp_machine_type.trim()
    };
    let token = if settings.cloud_computer_token.trim().is_empty() {
        "<YOUR_SECRET_TOKEN>"
    } else {
        settings.cloud_computer_token.trim()
    };
    let project_flag = if settings.cloud_gcp_project.trim().is_empty() {
        String::new()
    } else {
        format!(" --project={}", settings.cloud_gcp_project.trim())
    };
    format!(
        "gcloud compute instances create {instance}{project_flag} --zone={zone} --machine-type={machine} --image-family=ubuntu-2404-lts-amd64 --image-project=ubuntu-os-cloud --tags=clankers-agent --metadata=clankers-token={token},clankers-auto-sleep-mins={} --metadata-from-file=startup-script=scripts/gcp_vm_startup.sh && gcloud compute firewall-rules create allow-clankers-agent{project_flag} --allow=tcp:8787 --target-tags=clankers-agent",
        settings.cloud_auto_sleep_mins
    )
}

pub fn remote_host_launch_cmd(settings: &AppSettings) -> String {
    let token = if settings.cloud_computer_token.trim().is_empty() {
        "<YOUR_SECRET_TOKEN>"
    } else {
        settings.cloud_computer_token.trim()
    };
    format!(
        "python3 scripts/clankers_computer_agent.py --port 8787 --auto-sleep-mins 0 --token \"{token}\""
    )
}

pub async fn test_cloud_computer(settings: &AppSettings) -> CloudTestResponse {
    if settings.cloud_computer_url.trim().is_empty() {
        return CloudTestResponse {
            ok: false,
            message: "Remote agent URL is empty. Enter your GCP VM or Home Mac URL (e.g. http://100.x.y.z:8787).".to_string(),
            host_info: None,
        };
    }

    let host_info = match remote_health(&settings.cloud_computer_url, &settings.cloud_computer_token).await {
        Ok(info) => info,
        Err(e) => {
            return CloudTestResponse {
                ok: false,
                message: e,
                host_info: None,
            };
        }
    };

    // Verify Bearer token without creating a workspace directory (bot_id="" returns 400 after auth succeeds, 401 if token rejected)
    if let Ok(base) = normalize_agent_base_url(&settings.cloud_computer_url) {
        let mut req = shared_http_client()
            .get(format!("{base}/files?bot_id="))
            .timeout(Duration::from_secs(4));
        if !settings.cloud_computer_token.trim().is_empty() {
            req = req.bearer_auth(settings.cloud_computer_token.trim());
        }
        if let Ok(resp) = req.send().await {
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
                return CloudTestResponse {
                    ok: false,
                    message: format!(
                        "Reached {} ({}), but Bearer token was rejected (401 Unauthorized).",
                        host_info.host, host_info.platform
                    ),
                    host_info: Some(host_info),
                };
            }
        }
    }

    let pw = if host_info.playwright_available {
        "Playwright ready"
    } else {
        "Shell ready"
    };
    CloudTestResponse {
        ok: true,
        message: format!(
            "Connected to {} ({}) · {} · idle {}s",
            host_info.host, host_info.platform, pw, host_info.idle_secs
        ),
        host_info: Some(host_info),
    }
}

pub async fn get_cloud_status(
    db: &Database,
    settings: &AppSettings,
) -> Result<CloudComputerStatusResponse, String> {
    let provider = settings.cloud_computer_provider.clone();
    let hourly_rate = hourly_rate_for_machine(&provider, &settings.cloud_gcp_machine_type);
    let provision_command = gcp_vm_provision_cmd(settings);
    let remote_launch_command = remote_host_launch_cmd(settings);

    if provider == "none" {
        let usage = db.compute_month_cloud_usage(settings, 0.0, Utc::now())?;
        return Ok(CloudComputerStatusResponse {
            provider,
            state: "unconfigured".to_string(),
            gcloud_installed: find_gcloud_binary().is_some(),
            gcloud_account: None,
            vm_status: None,
            vm_external_ip: None,
            host_info: None,
            provision_command,
            remote_launch_command,
            usage,
            detail: "Cloud / Remote Computer is turned off. Bots use this Mac locally.".to_string(),
        });
    }

    if provider == "remote_host" {
        if settings.cloud_computer_url.trim().is_empty() {
            let _ = db.stop_open_cloud_usage_sessions();
            let usage = db.compute_month_cloud_usage(settings, 0.0, Utc::now())?;
            return Ok(CloudComputerStatusResponse {
                provider,
                state: "unconfigured".to_string(),
                gcloud_installed: find_gcloud_binary().is_some(),
                gcloud_account: None,
                vm_status: None,
                vm_external_ip: None,
                host_info: None,
                provision_command,
                remote_launch_command,
                usage,
                detail: "Enter your Home MacBook / remote host URL and Bearer token to connect.".to_string(),
            });
        }

        match remote_health(&settings.cloud_computer_url, &settings.cloud_computer_token).await {
            Ok(info) => {
                let _ = db.start_cloud_usage_session("remote_host", "home-mac", 0.0);
                let usage = db.compute_month_cloud_usage(settings, 0.0, Utc::now())?;
                return Ok(CloudComputerStatusResponse {
                    provider,
                    state: "awake".to_string(),
                    gcloud_installed: find_gcloud_binary().is_some(),
                    gcloud_account: None,
                    vm_status: Some("ONLINE".to_string()),
                    vm_external_ip: None,
                    detail: format!("Connected to {} ({})", info.host, info.platform),
                    host_info: Some(info),
                    provision_command,
                    remote_launch_command,
                    usage,
                });
            }
            Err(err) => {
                let _ = db.stop_open_cloud_usage_sessions();
                let usage = db.compute_month_cloud_usage(settings, 0.0, Utc::now())?;
                return Ok(CloudComputerStatusResponse {
                    provider,
                    state: "unreachable".to_string(),
                    gcloud_installed: find_gcloud_binary().is_some(),
                    gcloud_account: None,
                    vm_status: None,
                    vm_external_ip: None,
                    host_info: None,
                    provision_command,
                    remote_launch_command,
                    usage,
                    detail: err,
                });
            }
        }
    }

    // provider == "gcp_vm"
    let (gcloud_installed, gcloud_account) = check_gcloud_status().await;
    let mut vm_status: Option<String> = None;
    let mut vm_external_ip: Option<String> = None;
    let mut detail = String::new();

    if gcloud_installed && !settings.cloud_gcp_instance.trim().is_empty() {
        match gcp_vm_status(
            &settings.cloud_gcp_project,
            &settings.cloud_gcp_zone,
            &settings.cloud_gcp_instance,
        )
        .await
        {
            Ok((st, ip)) => {
                vm_status = Some(st);
                vm_external_ip = ip;
            }
            Err(e) => {
                detail = e;
            }
        }
    }

    let effective_url = if !settings.cloud_computer_url.trim().is_empty() {
        settings.cloud_computer_url.trim().to_string()
    } else if let Some(ref ip) = vm_external_ip {
        format!("http://{ip}:8787")
    } else {
        String::new()
    };

    let host_info = if !effective_url.is_empty() {
        remote_health(&effective_url, &settings.cloud_computer_token)
            .await
            .ok()
    } else {
        None
    };

    let state = if host_info.is_some() {
        let _ = db.start_cloud_usage_session(
            "gcp_vm",
            &settings.cloud_gcp_machine_type,
            hourly_rate,
        );
        if detail.is_empty() {
            if let Some(ref hi) = host_info {
                detail = format!("GCP VM awake · {} ({})", hi.host, hi.platform);
            }
        }
        "awake".to_string()
    } else if let Some(ref st) = vm_status {
        match st.as_str() {
            "RUNNING" | "STAGING" | "PROVISIONING" => {
                let _ = db.start_cloud_usage_session(
                    "gcp_vm",
                    &settings.cloud_gcp_machine_type,
                    hourly_rate,
                );
                if detail.is_empty() {
                    detail = format!("GCP VM is {st}; waiting for agent on port 8787.");
                }
                if st == "RUNNING" {
                    "unreachable".to_string()
                } else {
                    "asleep".to_string()
                }
            }
            "TERMINATED" | "STOPPED" | "STOPPING" | "SUSPENDED" => {
                let _ = db.stop_open_cloud_usage_sessions();
                if detail.is_empty() {
                    detail = format!("GCP VM is {st} (not billing compute).");
                }
                "asleep".to_string()
            }
            _ => "asleep".to_string(),
        }
    } else if !effective_url.is_empty() {
        let _ = db.stop_open_cloud_usage_sessions();
        if detail.is_empty() {
            detail = format!("Agent at {effective_url} is asleep or unreachable.");
        }
        "unreachable".to_string()
    } else {
        let _ = db.stop_open_cloud_usage_sessions();
        if detail.is_empty() {
            detail = if !gcloud_installed {
                "Install gcloud CLI (brew install --cask google-cloud-sdk && gcloud auth login) or enter an existing VM agent URL.".to_string()
            } else {
                "Provision your shared GCP VM with the command below, then click Wake VM.".to_string()
            };
        }
        "unconfigured".to_string()
    };

    let usage = db.compute_month_cloud_usage(settings, hourly_rate, Utc::now())?;
    Ok(CloudComputerStatusResponse {
        provider,
        state,
        gcloud_installed,
        gcloud_account,
        vm_status,
        vm_external_ip,
        host_info,
        provision_command,
        remote_launch_command,
        usage,
        detail,
    })
}

pub async fn start_cloud_computer(
    db: &Database,
    settings: &AppSettings,
) -> Result<CloudComputerStatusResponse, (StatusCode, String)> {
    let provider = settings.cloud_computer_provider.as_str();
    match provider {
        "none" => Err((
            StatusCode::BAD_REQUEST,
            "Select Shared GCP VM or Home MacBook in Settings → Computer first.".to_string(),
        )),
        "remote_host" => {
            if settings.cloud_computer_url.trim().is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Configure your Home MacBook agent URL in Settings → Computer first.".to_string(),
                ));
            }
            let _ = remote_health(&settings.cloud_computer_url, &settings.cloud_computer_token)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
            let _ = db.start_cloud_usage_session("remote_host", "home-mac", 0.0);
            get_cloud_status(db, settings).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
        }
        "gcp_vm" => {
            let ip = gcp_vm_start(
                &settings.cloud_gcp_project,
                &settings.cloud_gcp_zone,
                &settings.cloud_gcp_instance,
            )
            .await
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

            let mut updated_settings = settings.clone();
            if let Some(ref ext_ip) = ip {
                let candidate_url = format!("http://{ext_ip}:8787");
                if updated_settings.cloud_computer_url.trim().is_empty()
                    || updated_settings.cloud_computer_url.contains(":8787")
                {
                    if let Ok(patched) = db.patch_settings(PatchSettingsReq {
                        cloud_computer_url: Some(candidate_url),
                        ..Default::default()
                    }) {
                        updated_settings = patched;
                    }
                }
            }

            let hourly = hourly_rate_for_machine("gcp_vm", &updated_settings.cloud_gcp_machine_type);
            let _ = db.start_cloud_usage_session(
                "gcp_vm",
                &updated_settings.cloud_gcp_machine_type,
                hourly,
            );
            get_cloud_status(db, &updated_settings)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
        }
        _ => Err((StatusCode::BAD_REQUEST, "Unsupported cloud computer provider".to_string())),
    }
}

pub async fn stop_cloud_computer(
    db: &Database,
    settings: &AppSettings,
) -> Result<CloudComputerStatusResponse, (StatusCode, String)> {
    let provider = settings.cloud_computer_provider.as_str();
    match provider {
        "none" => {
            let _ = db.stop_open_cloud_usage_sessions();
            get_cloud_status(db, settings)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
        }
        "remote_host" => {
            let _ = db.stop_open_cloud_usage_sessions();
            get_cloud_status(db, settings)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
        }
        "gcp_vm" => {
            gcp_vm_stop(
                &settings.cloud_gcp_project,
                &settings.cloud_gcp_zone,
                &settings.cloud_gcp_instance,
            )
            .await
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            let _ = db.stop_open_cloud_usage_sessions();
            get_cloud_status(db, settings)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
        }
        _ => Err((StatusCode::BAD_REQUEST, "Unsupported cloud computer provider".to_string())),
    }
}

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
    let head = String::from_utf8_lossy(&bytes[..TRUNCATE_HEAD_BYTES]);
    let tail = String::from_utf8_lossy(&bytes[bytes.len() - TRUNCATE_TAIL_BYTES..]);
    let omitted = bytes.len() - TRUNCATE_HEAD_BYTES - TRUNCATE_TAIL_BYTES;
    format!("{head}\n... [{omitted} bytes omitted from middle] ...\n{tail}")
}

pub async fn execute_command(
    cmd: &str,
    cwd: &Path,
    timeout_secs: u64,
) -> (bool, Option<i32>, String, String) {
    let timeout_secs = clamp_timeout_secs(Some(timeout_secs), COMMAND_TIMEOUT_SECS);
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

    match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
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
            format!("Command timed out after {} seconds", timeout_secs),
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
        target: "local".to_string(),
        cloud_provider: None,
        cloud_error: None,
    })
}

pub async fn get_computer_state_async(
    db: &Database,
    bot: &Bot,
    settings: &AppSettings,
) -> Result<ComputerStateResponse, String> {
    if bot.computer_target != "cloud" {
        let db = db.clone();
        let bot = bot.clone();
        let settings = settings.clone();
        return tokio::task::spawn_blocking(move || get_computer_state(&db, &bot, &settings))
            .await
            .map_err(|e| format!("Computer state task failed: {e}"))?;
    }

    let logs = db.list_computer_logs(&bot.id)?;
    let pending_count = db.count_pending_computer_approvals(Some(&bot.id))?;
    let provider = settings.cloud_computer_provider.clone();

    if !is_cloud_provider_enabled(settings) {
        return Ok(ComputerStateResponse {
            bot_id: bot.id.clone(),
            status: "asleep".to_string(),
            working_dir: String::new(),
            execution_mode: settings.execution_mode.clone(),
            logs,
            files: Vec::new(),
            pending_count,
            target: "cloud".to_string(),
            cloud_provider: Some(provider),
            cloud_error: Some(
                "Cloud / Remote Computer is not configured yet. Open Settings → Computer to connect a GCP VM or Home Mac.".to_string(),
            ),
        });
    }

    if settings.cloud_computer_url.trim().is_empty() {
        return Ok(ComputerStateResponse {
            bot_id: bot.id.clone(),
            status: "asleep".to_string(),
            working_dir: String::new(),
            execution_mode: settings.execution_mode.clone(),
            logs,
            files: Vec::new(),
            pending_count,
            target: "cloud".to_string(),
            cloud_provider: Some(provider),
            cloud_error: Some(
                "Remote agent URL is not set. Wake your GCP VM or enter your Home Mac agent URL in Settings → Computer.".to_string(),
            ),
        });
    }

    match remote_list_files(
        &settings.cloud_computer_url,
        &settings.cloud_computer_token,
        &bot.id,
    )
    .await
    {
        Ok((working_dir, files)) => Ok(ComputerStateResponse {
            bot_id: bot.id.clone(),
            status: "awake".to_string(),
            working_dir,
            execution_mode: settings.execution_mode.clone(),
            logs,
            files,
            pending_count,
            target: "cloud".to_string(),
            cloud_provider: Some(provider),
            cloud_error: None,
        }),
        Err(err) => Ok(ComputerStateResponse {
            bot_id: bot.id.clone(),
            status: "asleep".to_string(),
            working_dir: settings.cloud_computer_url.clone(),
            execution_mode: settings.execution_mode.clone(),
            logs,
            files: Vec::new(),
            pending_count,
            target: "cloud".to_string(),
            cloud_provider: Some(provider),
            cloud_error: Some(err),
        }),
    }
}

pub async fn read_computer_file_for_bot(
    bot: &Bot,
    settings: &AppSettings,
    req_path: &str,
) -> Result<ComputerFileResponse, (StatusCode, String)> {
    let trimmed = req_path.trim();
    if trimmed.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Path is required".into()));
    }

    if bot.computer_target == "cloud" {
        if !is_cloud_agent_configured(settings) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Cloud / Remote Computer is not configured. Open Settings → Computer first.".into(),
            ));
        }
        return remote_read_file(
            &settings.cloud_computer_url,
            &settings.cloud_computer_token,
            &bot.id,
            trimmed,
        )
        .await;
    }

    let working_dir = resolve_working_dir(None, bot, settings);
    let trimmed = trimmed.to_string();
    tokio::task::spawn_blocking(move || {
        let canonical_root = fs::canonicalize(&working_dir).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Workspace directory is not accessible: {e}"),
            )
        })?;

        let candidate = {
            let p = PathBuf::from(&trimmed);
            if p.is_absolute() {
                p
            } else {
                canonical_root.join(p)
            }
        };
        let canonical_target = fs::canonicalize(&candidate)
            .map_err(|_| (StatusCode::NOT_FOUND, "File not found".into()))?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err((
                StatusCode::FORBIDDEN,
                "Access denied: path is outside bot workspace".into(),
            ));
        }
        let meta = fs::metadata(&canonical_target)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if meta.is_dir() {
            return Err((StatusCode::BAD_REQUEST, "Path is a directory".into()));
        }

        let file = fs::File::open(&canonical_target)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let mut buf = Vec::new();
        let mut limited = file.take((MAX_READ_FILE_BYTES + 1) as u64);
        limited
            .read_to_end(&mut buf)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let truncated = buf.len() > MAX_READ_FILE_BYTES;
        if truncated {
            buf.truncate(MAX_READ_FILE_BYTES);
        }
        let content = String::from_utf8_lossy(&buf).into_owned();
        Ok(ComputerFileResponse {
            path: canonical_target.to_string_lossy().to_string(),
            content,
            truncated,
        })
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("File read task failed: {e}")))?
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

    if bot.computer_target == "cloud" {
        if !is_cloud_agent_configured(settings) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Cloud / Remote Computer is not configured. Open Settings → Computer to connect a GCP VM or Home Mac.".into(),
            ));
        }

        let cwd_str = req
            .working_dir
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("remote:{}:{}", settings.cloud_computer_provider, bot.id));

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

            let timeout_secs = clamp_timeout_secs(req.timeout_secs, REMOTE_EXEC_TIMEOUT_SECS);
            let (ok, exit_code, stdout, stderr) = match remote_exec(
                &settings.cloud_computer_url,
                &settings.cloud_computer_token,
                &bot.id,
                cmd,
                timeout_secs,
            )
            .await
            {
                Ok((ok, code, out, err, _remote_dir)) => {
                    let rate = hourly_rate_for_machine(
                        &settings.cloud_computer_provider,
                        &settings.cloud_gcp_machine_type,
                    );
                    let _ = db.start_cloud_usage_session(
                        &settings.cloud_computer_provider,
                        &settings.cloud_gcp_machine_type,
                        rate,
                    );
                    (ok, code, out, err)
                }
                Err(err_msg) => (false, None, String::new(), err_msg),
            };
            let final_status = if ok { "completed" } else { "failed" };

            let updated_log = db
                .update_computer_log_result(&log.id, final_status, exit_code, &stdout, &stderr)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
                .unwrap_or(log);

            let updated_bot = db
                .get_bot(&bot.id)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
                .unwrap_or_else(|| bot.clone());

            return Ok((updated_log, false, updated_bot));
        } else {
            let log = db
                .insert_computer_log(&bot.id, cmd, &cwd_str, "pending_approval")
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
            return Ok((log, true, bot.clone()));
        }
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

        let timeout_secs = clamp_timeout_secs(req.timeout_secs, COMMAND_TIMEOUT_SECS);
        let (ok, exit_code, stdout, stderr) = execute_command(cmd, &cwd, timeout_secs).await;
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

    let bot_opt = db
        .get_bot(bot_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let is_remote = log.working_dir.starts_with("remote:")
        || bot_opt
            .as_ref()
            .map(|b| b.computer_target == "cloud")
            .unwrap_or(false);

    let (ok, exit_code, stdout, stderr) = if is_remote {
        let settings = db
            .get_settings()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !is_cloud_agent_configured(&settings) {
            (
                false,
                None,
                String::new(),
                "Cloud / Remote Computer is not configured. Open Settings → Computer first.".to_string(),
            )
        } else {
            match remote_exec(
                &settings.cloud_computer_url,
                &settings.cloud_computer_token,
                bot_id,
                &log.command,
                REMOTE_EXEC_TIMEOUT_SECS,
            )
            .await
            {
                Ok((ok, code, out, err, _remote_dir)) => {
                    let rate = hourly_rate_for_machine(
                        &settings.cloud_computer_provider,
                        &settings.cloud_gcp_machine_type,
                    );
                    let _ = db.start_cloud_usage_session(
                        &settings.cloud_computer_provider,
                        &settings.cloud_gcp_machine_type,
                        rate,
                    );
                    (ok, code, out, err)
                }
                Err(err_msg) => (false, None, String::new(), err_msg),
            }
        }
    } else {
        execute_command(&log.command, Path::new(&log.working_dir), COMMAND_TIMEOUT_SECS).await
    };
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

    #[tokio::test]
    async fn test_read_workspace_file_and_traversal_protection() {
        let base = env::temp_dir().join(format!("clankers-ws-test-{}", uuid::Uuid::new_v4()));
        let sub = base.join("nested");
        fs::create_dir_all(&sub).unwrap();

        let outside = env::temp_dir().join(format!("clankers-outside-{}.txt", uuid::Uuid::new_v4()));
        fs::write(&outside, "top-secret-outside").unwrap();

        let inside_file = sub.join("hello.txt");
        fs::write(&inside_file, "hello workspace").unwrap();

        let big_file = base.join("large.txt");
        fs::write(&big_file, "a".repeat(MAX_READ_FILE_BYTES + 2048)).unwrap();

        let db = Database::open_in_memory().unwrap();
        let mut bot = db.list_bots().unwrap().remove(0);
        bot.working_dir = Some(base.to_string_lossy().to_string());
        bot.computer_target = "local".to_string();
        let settings = db.get_settings().unwrap();

        #[cfg(unix)]
        {
            let escape_link = base.join("escape_link.txt");
            std::os::unix::fs::symlink(&outside, &escape_link).unwrap();
            assert!(
                read_computer_file_for_bot(&bot, &settings, "escape_link.txt").await.is_err(),
                "symlink escaping workspace must be rejected"
            );
        }

        let res = read_computer_file_for_bot(&bot, &settings, "nested/hello.txt").await.unwrap();
        assert_eq!(res.content, "hello workspace");
        assert!(!res.truncated);

        let large = read_computer_file_for_bot(&bot, &settings, "large.txt").await.unwrap();
        assert!(large.truncated);
        assert_eq!(large.content.len(), MAX_READ_FILE_BYTES);

        assert!(read_computer_file_for_bot(&bot, &settings, "../etc/passwd").await.is_err());
        assert!(read_computer_file_for_bot(&bot, &settings, "nested/../../outside.txt").await.is_err());
        assert!(read_computer_file_for_bot(&bot, &settings, "").await.is_err());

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
                timeout_secs: None,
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
                timeout_secs: None,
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
                timeout_secs: None,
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
                timeout_secs: None,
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

    #[test]
    fn test_cloud_settings_persistence_and_bot_target() {
        let db = Database::open_in_memory().unwrap();

        let defaults = db.get_settings().unwrap();
        assert_eq!(defaults.cloud_computer_provider, "none");
        assert_eq!(defaults.cloud_gcp_zone, "us-central1-a");
        assert_eq!(defaults.cloud_gcp_instance, "clankers-cloud-vm");
        assert_eq!(defaults.cloud_gcp_machine_type, "e2-standard-2");
        assert_eq!(defaults.cloud_auto_sleep_mins, 30);
        assert!((defaults.cloud_monthly_budget_usd - 40.0).abs() < 1e-6);

        let patched = db
            .patch_settings(PatchSettingsReq {
                cloud_computer_provider: Some("GCP".to_string()),
                cloud_computer_url: Some("http://34.1.2.3:8787/".to_string()),
                cloud_computer_token: Some("  secret-tok-123  ".to_string()),
                cloud_gcp_project: Some("my-proj".to_string()),
                cloud_gcp_zone: Some("us-west1-b".to_string()),
                cloud_gcp_instance: Some("shared-vm".to_string()),
                cloud_gcp_machine_type: Some("e2-medium".to_string()),
                cloud_auto_sleep_mins: Some(45),
                cloud_monthly_budget_usd: Some(40.0),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(patched.cloud_computer_provider, "gcp_vm");
        assert_eq!(patched.cloud_computer_url, "http://34.1.2.3:8787");
        assert_eq!(patched.cloud_computer_token, "secret-tok-123");
        assert_eq!(patched.cloud_gcp_project, "my-proj");
        assert_eq!(patched.cloud_gcp_zone, "us-west1-b");
        assert_eq!(patched.cloud_gcp_instance, "shared-vm");
        assert_eq!(patched.cloud_gcp_machine_type, "e2-medium");
        assert_eq!(patched.cloud_auto_sleep_mins, 45);

        let reloaded = db.get_settings().unwrap();
        assert_eq!(reloaded.cloud_computer_provider, "gcp_vm");
        assert_eq!(reloaded.cloud_computer_url, "http://34.1.2.3:8787");
        assert_eq!(reloaded.cloud_computer_token, "secret-tok-123");

        // Bot computer_target defaults to "local" and persists updates to "cloud"
        let bot = db.list_bots().unwrap().remove(0);
        assert_eq!(bot.computer_target, "local");

        let updated = db
            .update_bot(
                &bot.id,
                UpdateBotReq {
                    computer_target: Some("cloud".to_string()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated.computer_target, "cloud");

        let fetched = db.get_bot(&bot.id).unwrap().unwrap();
        assert_eq!(fetched.computer_target, "cloud");

        // Provision & launch command helpers
        let prov = gcp_vm_provision_cmd(&reloaded);
        assert!(prov.contains("shared-vm"));
        assert!(prov.contains("--project=my-proj"));
        assert!(prov.contains("--zone=us-west1-b"));
        assert!(prov.contains("--machine-type=e2-medium"));
        assert!(prov.contains("clankers-auto-sleep-mins=45"));
        let launch = remote_host_launch_cmd(&reloaded);
        assert!(launch.contains("clankers_computer_agent.py"));
        assert!(launch.contains("secret-tok-123"));
    }

    #[test]
    fn test_cloud_monthly_usage_calculation() {
        use chrono::TimeZone;

        let db = Database::open_in_memory().unwrap();
        let settings = db.get_settings().unwrap();

        assert!((hourly_rate_for_machine("remote_host", "e2-standard-2") - 0.0).abs() < 1e-6);
        assert!((hourly_rate_for_machine("gcp_vm", "e2-medium") - 0.033).abs() < 1e-6);
        assert!((hourly_rate_for_machine("gcp_vm", "e2-standard-2") - 0.067).abs() < 1e-6);
        assert!((hourly_rate_for_machine("gcp_vm", "e2-standard-4") - 0.134).abs() < 1e-6);

        let now = Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap();

        // 1. Previous month session: must be ignored
        db.insert_cloud_usage_session_raw(
            "2026-05-10T10:00:00Z",
            Some("2026-05-10T20:00:00Z"),
            "gcp_vm",
            "e2-standard-2",
            0.067,
        )
        .unwrap();

        // 2. Session crossing month boundary: May 31 22:00 -> June 1 02:00 (2h in June @ $0.067 = $0.134)
        db.insert_cloud_usage_session_raw(
            "2026-05-31T22:00:00Z",
            Some("2026-06-01T02:00:00Z"),
            "gcp_vm",
            "e2-standard-2",
            0.067,
        )
        .unwrap();

        // 3. Closed current-month GCP session: 10h @ $0.067 = $0.67
        db.insert_cloud_usage_session_raw(
            "2026-06-10T00:00:00Z",
            Some("2026-06-10T10:00:00Z"),
            "gcp_vm",
            "e2-standard-2",
            0.067,
        )
        .unwrap();

        // 4. Remote host ($0/hr) session: 3h @ $0.00 = $0.00
        db.insert_cloud_usage_session_raw(
            "2026-06-12T00:00:00Z",
            Some("2026-06-12T03:00:00Z"),
            "remote_host",
            "home-mac",
            0.0,
        )
        .unwrap();

        // 5. Open GCP session: June 15 10:00 -> now (12:00) = 2h @ $0.134 = $0.268
        db.insert_cloud_usage_session_raw(
            "2026-06-15T10:00:00Z",
            None,
            "gcp_vm",
            "e2-standard-4",
            0.134,
        )
        .unwrap();

        let summary = db.compute_month_cloud_usage(&settings, 0.134, now).unwrap();
        // Total June hours = 2 + 10 + 3 + 2 = 17.0h
        assert!((summary.month_hours - 17.0).abs() < 0.01);
        // Total cost = 0.134 + 0.67 + 0.0 + 0.268 = 1.072 -> rounded 1.07
        assert!((summary.estimated_cost_usd - 1.07).abs() < 0.01);
        assert!((summary.budget_usd - 40.0).abs() < 0.01);
        assert!((summary.remaining_usd - 38.93).abs() < 0.01);
        assert_eq!(summary.active_since.as_deref(), Some("2026-06-15T10:00:00Z"));

        // Starting/stopping open sessions works idempotently
        let stopped = db.stop_open_cloud_usage_sessions().unwrap();
        assert_eq!(stopped, 1);
        let s1 = db
            .start_cloud_usage_session("gcp_vm", "e2-standard-2", 0.067)
            .unwrap();
        let s2 = db
            .start_cloud_usage_session("gcp_vm", "e2-standard-2", 0.067)
            .unwrap();
        assert_eq!(s1.id, s2.id);
    }

    #[tokio::test]
    async fn test_computer_target_cloud_fallback_when_unconfigured() {
        let db = Database::open_in_memory().unwrap();
        let mut bot = db.list_bots().unwrap().remove(0);
        bot.computer_target = "cloud".to_string();
        let settings = db.get_settings().unwrap(); // provider == "none"

        let state = get_computer_state_async(&db, &bot, &settings).await.unwrap();
        assert_eq!(state.target, "cloud");
        assert_eq!(state.status, "asleep");
        assert!(state.cloud_error.is_some());
        assert!(state.files.is_empty());

        let file_err = read_computer_file_for_bot(&bot, &settings, "README.md")
            .await
            .unwrap_err();
        assert_eq!(file_err.0, StatusCode::BAD_REQUEST);

        let exec_err = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "pwd".to_string(),
                working_dir: None,
                timeout_secs: None,
            },
            &settings,
        )
        .await
        .unwrap_err();
        assert_eq!(exec_err.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_mock_remote_agent_files_file_exec_and_approval_roundtrip() {
        use axum::{
            extract::Query,
            http::HeaderMap,
            routing::{get, post},
            Json, Router,
        };
        use std::collections::HashMap;

        const TEST_TOKEN: &str = "clankers-test-bearer-xyz";

        fn authorized(headers: &HeaderMap) -> bool {
            headers
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .map(|v| v == format!("Bearer {TEST_TOKEN}"))
                .unwrap_or(false)
        }

        let app = Router::new()
            .route(
                "/health",
                get(|| async {
                    Json(serde_json::json!({
                        "ok": true,
                        "host": "mock-remote-mac",
                        "platform": "Darwin arm64",
                        "uptime_secs": 420,
                        "idle_secs": 12,
                        "playwright_available": true,
                        "auto_sleep_mins": 0
                    }))
                }),
            )
            .route(
                "/files",
                get(|headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    if !authorized(&headers) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "error": "Unauthorized" })),
                        );
                    }
                    let bot_id = q.get("bot_id").cloned().unwrap_or_default();
                    if bot_id.is_empty() {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(serde_json::json!({ "error": "Invalid bot_id" })),
                        );
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "bot_id": bot_id,
                            "working_dir": format!("/remote/workspaces/{bot_id}"),
                            "files": [
                                { "name": "notes.txt", "path": "notes.txt", "is_dir": false, "size": 19 }
                            ]
                        })),
                    )
                }),
            )
            .route(
                "/file",
                get(|headers: HeaderMap, Query(q): Query<HashMap<String, String>>| async move {
                    if !authorized(&headers) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "error": "Unauthorized" })),
                        );
                    }
                    let path = q.get("path").cloned().unwrap_or_default();
                    if path == "notes.txt" {
                        (
                            StatusCode::OK,
                            Json(serde_json::json!({
                                "path": "notes.txt",
                                "content": "hello from remote!\n",
                                "truncated": false
                            })),
                        )
                    } else {
                        (
                            StatusCode::NOT_FOUND,
                            Json(serde_json::json!({ "error": "Not found" })),
                        )
                    }
                }),
            )
            .route(
                "/exec",
                post(|headers: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                    if !authorized(&headers) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "error": "Unauthorized" })),
                        );
                    }
                    let bot_id = body["bot_id"].as_str().unwrap_or("unknown");
                    let command = body["command"].as_str().unwrap_or("");
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "ok": true,
                            "exit_code": 0,
                            "stdout": format!("ran `{command}` in /remote/workspaces/{bot_id}\n"),
                            "stderr": "",
                            "working_dir": format!("/remote/workspaces/{bot_id}")
                        })),
                    )
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let base_url = format!("http://{addr}");
        let db = Database::open_in_memory().unwrap();
        let bot_orig = db.list_bots().unwrap().remove(0);
        let bot = db
            .update_bot(
                &bot_orig.id,
                UpdateBotReq {
                    computer_target: Some("cloud".to_string()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();

        let settings = db
            .patch_settings(PatchSettingsReq {
                cloud_computer_provider: Some("remote_host".to_string()),
                cloud_computer_url: Some(base_url.clone()),
                cloud_computer_token: Some(TEST_TOKEN.to_string()),
                execution_mode: Some("Auto-approve safe tasks".to_string()),
                ..Default::default()
            })
            .unwrap();

        // 1. Test connection with valid token succeeds
        let ok_test = test_cloud_computer(&settings).await;
        assert!(ok_test.ok, "expected ok test, got: {}", ok_test.message);
        assert_eq!(
            ok_test.host_info.as_ref().map(|h| h.host.as_str()),
            Some("mock-remote-mac")
        );

        // 2. Test connection with wrong token reports 401
        let mut bad_token_settings = settings.clone();
        bad_token_settings.cloud_computer_token = "wrong-token".to_string();
        let bad_test = test_cloud_computer(&bad_token_settings).await;
        assert!(!bad_test.ok);
        assert!(bad_test.message.contains("401"));

        // 3. Remote /files listing via get_computer_state_async
        let state = get_computer_state_async(&db, &bot, &settings).await.unwrap();
        assert_eq!(state.target, "cloud");
        assert_eq!(state.status, "awake");
        assert!(state.cloud_error.is_none());
        assert_eq!(state.working_dir, format!("/remote/workspaces/{}", bot.id));
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.files[0].name, "notes.txt");

        // 4. Remote /file read via read_computer_file_for_bot
        let file_res = read_computer_file_for_bot(&bot, &settings, "notes.txt")
            .await
            .unwrap();
        assert_eq!(file_res.content, "hello from remote!\n");
        assert!(!file_res.truncated);

        // 5. Auto-approved safe command routes to remote /exec immediately
        let (auto_log, req_approval, _) = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "pwd".to_string(),
                working_dir: None,
                timeout_secs: None,
            },
            &settings,
        )
        .await
        .unwrap();
        assert!(!req_approval);
        assert_eq!(auto_log.status, "completed");
        assert_eq!(auto_log.exit_code, Some(0));
        assert!(auto_log.stdout.contains("ran `pwd` in /remote/workspaces/"));

        // 6. Unsafe command still queues for approval, then approve_log runs on remote /exec
        let (queued, needs_approval, _) = exec_or_queue(
            &db,
            &bot,
            ExecComputerReq {
                command: "echo deploy && pwd".to_string(),
                working_dir: None,
                timeout_secs: None,
            },
            &settings,
        )
        .await
        .unwrap();
        assert!(needs_approval);
        assert_eq!(queued.status, "pending_approval");

        let (approved, _) = approve_log(&db, &bot.id, &queued.id).await.unwrap();
        assert_eq!(approved.status, "completed");
        assert_eq!(approved.exit_code, Some(0));
        assert!(approved.stdout.contains("ran `echo deploy && pwd`"));

        server_handle.abort();
    }

    #[test]
    fn test_clamp_timeout_secs() {
        assert_eq!(clamp_timeout_secs(None, COMMAND_TIMEOUT_SECS), 120);
        assert_eq!(clamp_timeout_secs(Some(45), COMMAND_TIMEOUT_SECS), 45);
        assert_eq!(clamp_timeout_secs(Some(0), COMMAND_TIMEOUT_SECS), 1);
        assert_eq!(clamp_timeout_secs(Some(9999), COMMAND_TIMEOUT_SECS), 1800);
        assert_eq!(clamp_timeout_secs(Some(1800), COMMAND_TIMEOUT_SECS), 1800);
    }

    #[tokio::test]
    async fn test_execute_command_custom_timeout() {
        let cwd = env::temp_dir();
        let (ok, exit_code, _stdout, stderr) = execute_command("sleep 5", &cwd, 1).await;
        assert!(!ok);
        assert_eq!(exit_code, None);
        assert_eq!(stderr, "Command timed out after 1 seconds");
    }

    #[test]
    fn test_truncate_output_preserves_head_and_tail() {
        let small = b"hello world\nall tests passed\n";
        assert_eq!(truncate_output(small), "hello world\nall tests passed\n");

        let exact = vec![b'x'; MAX_OUTPUT_BYTES];
        assert_eq!(truncate_output(&exact).len(), MAX_OUTPUT_BYTES);

        let head_marker = "START_MARKER_HEADER\n";
        let tail_marker = "\nERROR: test_checkout_flow FAILED (1 failed, 42 passed)\n";
        let middle_len = 50 * 1024;
        let mut oversized = Vec::with_capacity(head_marker.len() + middle_len + tail_marker.len());
        oversized.extend_from_slice(head_marker.as_bytes());
        oversized.extend(std::iter::repeat_n(b'm', middle_len));
        oversized.extend_from_slice(tail_marker.as_bytes());

        let expected_omitted = oversized.len() - TRUNCATE_HEAD_BYTES - TRUNCATE_TAIL_BYTES;
        let out = truncate_output(&oversized);

        assert!(out.starts_with(head_marker), "expected head to be preserved");
        assert!(
            out.contains(&format!("\n... [{expected_omitted} bytes omitted from middle] ...\n")),
            "expected omission notice with exact omitted byte count"
        );
        assert!(out.ends_with(tail_marker), "expected tail error summary to be preserved");
    }
}
