use crate::db::Database;
use crate::models::{AppSettings, MacAppStatus, MacQueryReq, MacQueryResponse};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const OSASCRIPT_TIMEOUT_SECS: u64 = 4;

pub fn get_macos_status(
    db: &Database,
    settings: &AppSettings,
) -> Result<Vec<MacAppStatus>, String> {
    let connectors = db.list_connectors(None)?;
    let supported = cfg!(target_os = "macos");

    let statuses = connectors
        .into_iter()
        .filter(|c| c.category == "Mac")
        .map(|c| {
            let detail = if !supported {
                format!("{} integration is only available on macOS.", c.name)
            } else if !c.connected {
                format!("Connect {} in Apps to allow read-only queries.", c.name)
            } else if c.app_id == "messages" && !settings.read_texts {
                "Connected, but \"Read texts\" is turned off in Settings → Messages.".to_string()
            } else if c.app_id == "messages" && settings.read_texts {
                "Connected and authorized to read recent Messages chats.".to_string()
            } else if c.app_id == "location" {
                "Connected. Location services require macOS Location Services permission.".to_string()
            } else {
                format!("Connected and ready to query {} via macOS Automation.", c.name)
            };

            MacAppStatus {
                app_id: c.app_id,
                name: c.name,
                connected: c.connected,
                supported,
                detail,
            }
        })
        .collect();

    Ok(statuses)
}

#[cfg(target_os = "macos")]
fn escape_applescript_string(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', " ")
}

#[cfg(target_os = "macos")]
async fn run_osascript(script: &str) -> Result<Vec<String>, String> {
    let child = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to launch osascript: {e}"))?;

    let output = tokio::time::timeout(
        Duration::from_secs(OSASCRIPT_TIMEOUT_SECS),
        child.wait_with_output(),
    )
    .await
    .map_err(|_| {
        "Timed out waiting for macOS app permission. Check System Settings → Privacy & Security → Automation."
            .to_string()
    })?
    .map_err(|e| format!("osascript execution failed: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let lower = stderr.to_lowercase();
        if lower.contains("not authorized")
            || lower.contains("1743")
            || lower.contains("not permitted")
            || lower.contains("permission")
        {
            return Err(
                "Permission denied by macOS. Grant Automation access in System Settings → Privacy & Security → Automation."
                    .to_string(),
            );
        }
        return Err(if stderr.is_empty() {
            "macOS Automation query failed.".to_string()
        } else {
            stderr
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let items: Vec<String> = stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .take(8)
        .collect();
    Ok(items)
}

pub async fn query_mac_app(
    db: &Database,
    settings: &AppSettings,
    req: MacQueryReq,
) -> MacQueryResponse {
    let app = req.app.trim().to_lowercase();

    if !cfg!(target_os = "macos") {
        return MacQueryResponse {
            ok: false,
            app,
            items: Vec::new(),
            detail: "macOS native app queries are only supported on macOS.".to_string(),
        };
    }

    let connectors = match db.list_connectors(None) {
        Ok(c) => c,
        Err(e) => {
            return MacQueryResponse {
                ok: false,
                app,
                items: Vec::new(),
                detail: format!("Failed to read connectors: {e}"),
            };
        }
    };

    let connector = connectors
        .into_iter()
        .find(|c| c.category == "Mac" && c.app_id == app);

    let Some(conn) = connector else {
        return MacQueryResponse {
            ok: false,
            app: app.clone(),
            items: Vec::new(),
            detail: format!("Unknown macOS app '{}'. Supported apps: notes, reminders, calendar, contacts, messages.", app),
        };
    };

    if !conn.connected {
        return MacQueryResponse {
            ok: false,
            app,
            items: Vec::new(),
            detail: format!(
                "{} is not connected. Enable it in Connect apps → Mac first.",
                conn.name
            ),
        };
    }

    if app == "messages" && !settings.read_texts {
        return MacQueryResponse {
            ok: false,
            app,
            items: Vec::new(),
            detail: "Reading Messages is disabled. Enable \"Read texts\" in Settings → Messages."
                .to_string(),
        };
    }

    #[cfg(target_os = "macos")]
    {
        let query_text = req.query.as_deref().unwrap_or("").trim();
        let script = match app.as_str() {
            "notes" => {
                r#"tell application "Notes"
    set outLines to {}
    set noteCount to count of notes
    if noteCount > 8 then set noteCount to 8
    repeat with i from 1 to noteCount
        set end of outLines to (name of note i) as text
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                    .to_string()
            }
            "reminders" => {
                r#"tell application "Reminders"
    set outLines to {}
    set remList to (every reminder whose completed is false)
    set remCount to count of remList
    if remCount > 8 then set remCount to 8
    repeat with i from 1 to remCount
        set end of outLines to (name of item i of remList) as text
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                    .to_string()
            }
            "calendar" => {
                r#"tell application "Calendar"
    set todayStart to current date
    set time of todayStart to 0
    set todayEnd to todayStart + (1 * days)
    set outLines to {}
    repeat with cal in calendars
        try
            set evs to (every event of cal whose start date ≥ todayStart and start date < todayEnd)
            repeat with ev in evs
                if (count of outLines) < 8 then
                    set end of outLines to (summary of ev) as text
                end if
            end repeat
        end try
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                    .to_string()
            }
            "contacts" => {
                if query_text.is_empty() {
                    r#"tell application "Contacts"
    set outLines to {}
    set pList to people
    set pCount to count of pList
    if pCount > 8 then set pCount to 8
    repeat with i from 1 to pCount
        set end of outLines to (name of item i of pList) as text
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                        .to_string()
                } else {
                    let escaped = escape_applescript_string(query_text);
                    format!(
                        r#"tell application "Contacts"
    set outLines to {{}}
    set pList to (every person whose name contains "{escaped}")
    set pCount to count of pList
    if pCount > 8 then set pCount to 8
    repeat with i from 1 to pCount
        set end of outLines to (name of item i of pList) as text
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                    )
                }
            }
            "messages" => {
                r#"tell application "Messages"
    set outLines to {}
    set cList to chats
    set cCount to count of cList
    if cCount > 8 then set cCount to 8
    repeat with i from 1 to cCount
        set cName to name of item i of cList
        if cName is missing value or cName is "" then
            set cName to id of item i of cList
        end if
        set end of outLines to (cName as text)
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
                    .to_string()
            }
            "location" => {
                return MacQueryResponse {
                    ok: false,
                    app,
                    items: Vec::new(),
                    detail: "Location queries require native CoreLocation authorization and are not available via AppleScript."
                        .to_string(),
                };
            }
            _ => {
                return MacQueryResponse {
                    ok: false,
                    app: app.clone(),
                    items: Vec::new(),
                    detail: format!("No query adapter implemented for '{}'.", app),
                };
            }
        };

        match run_osascript(&script).await {
            Ok(items) => {
                let detail = if items.is_empty() {
                    format!("No items found in {}.", conn.name)
                } else {
                    format!("Found {} item(s) in {}.", items.len(), conn.name)
                };
                MacQueryResponse {
                    ok: true,
                    app,
                    items,
                    detail,
                }
            }
            Err(err) => MacQueryResponse {
                ok: false,
                app,
                items: Vec::new(),
                detail: err,
            },
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (req, conn);
        MacQueryResponse {
            ok: false,
            app,
            items: Vec::new(),
            detail: "macOS native app queries are only supported on macOS.".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_macos_status() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        settings.read_texts = false;

        let statuses = get_macos_status(&db, &settings).unwrap();
        assert!(statuses.len() >= 5);
        assert!(statuses.iter().any(|s| s.app_id == "notes" && s.connected));
        assert!(statuses.iter().any(|s| s.app_id == "calendar" && s.connected));
        assert!(statuses.iter().any(|s| s.app_id == "messages"));
        assert!(statuses
            .iter()
            .all(|s| s.supported == cfg!(target_os = "macos")));
    }
}
