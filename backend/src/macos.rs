use crate::db::Database;
use crate::models::{AppSettings, MacAppStatus, MacQueryReq, MacQueryResponse};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const OSASCRIPT_TIMEOUT_SECS: u64 = 15;

fn osascript_available() -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    if Path::new("/usr/bin/osascript").is_file() {
        return true;
    }
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| dir.join("osascript").is_file())
        })
        .unwrap_or(false)
}

fn mac_app_bundle_installed(app_id: &str) -> bool {
    let bundle_name = match app_id {
        "notes" => "Notes.app",
        "reminders" => "Reminders.app",
        "calendar" => "Calendar.app",
        "contacts" => "Contacts.app",
        "messages" => "Messages.app",
        _ => return false,
    };
    Path::new("/System/Applications").join(bundle_name).is_dir()
        || Path::new("/Applications").join(bundle_name).is_dir()
}

pub fn get_macos_status(
    db: &Database,
    settings: &AppSettings,
) -> Result<Vec<MacAppStatus>, String> {
    let connectors = db.list_connectors(None)?;
    let is_macos = cfg!(target_os = "macos");
    let has_osascript = osascript_available();
    let supported = is_macos && has_osascript;

    let statuses = connectors
        .into_iter()
        .filter(|c| c.category == "Mac")
        .map(|c| {
            let detail = if !is_macos {
                format!("{} integration is only available on macOS.", c.name)
            } else if !has_osascript {
                "macOS Automation (`osascript`) is not available on this system.".to_string()
            } else if c.app_id == "location" {
                "Location queries require macOS CoreLocation via a signed native location helper app (not available through AppleScript)."
                    .to_string()
            } else if !c.connected {
                format!("Connect {} in Apps to allow read-only queries.", c.name)
            } else if c.app_id == "messages" && !settings.read_texts {
                "Connected, but \"Read texts\" is turned off in Settings → Messages.".to_string()
            } else if !mac_app_bundle_installed(&c.app_id) {
                format!(
                    "{} app bundle was not detected in /System/Applications or /Applications.",
                    c.name
                )
            } else if c.app_id == "messages" && settings.read_texts {
                "Connected and ready (osascript + Messages.app detected; Read texts enabled)."
                    .to_string()
            } else {
                format!(
                    "Connected and ready (osascript + {}.app detected; Automation permission checked on first query).",
                    c.name
                )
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

fn escape_applescript_string(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', " ")
}

fn build_mac_query_script(app: &str, query_text: &str) -> Option<String> {
    let escaped = escape_applescript_string(query_text.trim());
    match app {
        "notes" => Some(format!(
            r#"tell application "Notes"
    set q to "{escaped}"
    set outLines to {{}}
    set nList to notes
    set nCount to count of nList
    set limitCount to nCount
    if limitCount > 50 then set limitCount to 50
    repeat with i from 1 to limitCount
        if (count of outLines) ≥ 8 then exit repeat
        set n to item i of nList
        set nTitle to ""
        try
            set nTitle to (name of n) as text
        end try
        set nBody to ""
        try
            set nBody to (plaintext of n) as text
        end try
        set AppleScript's text item delimiters to {{return, linefeed}}
        set bodyParts to text items of nBody
        set AppleScript's text item delimiters to " "
        set cleanBody to bodyParts as text
        set AppleScript's text item delimiters to ""
        if q is "" or (nTitle contains q) or (cleanBody contains q) then
            set previewText to cleanBody
            if (length of previewText) > 120 then
                set previewText to (text 1 thru 120 of previewText) & "..."
            end if
            if previewText is not "" and previewText is not nTitle then
                set end of outLines to nTitle & " — " & previewText
            else if nTitle is not "" then
                set end of outLines to nTitle
            end if
        end if
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
        )),
        "reminders" => Some(format!(
            r#"tell application "Reminders"
    set q to "{escaped}"
    set outLines to {{}}
    set remList to (every reminder whose completed is false)
    repeat with r in remList
        if (count of outLines) ≥ 8 then exit repeat
        set rName to ""
        try
            set rName to (name of r) as text
        end try
        set rBody to ""
        try
            set bVal to body of r
            if bVal is not missing value then set rBody to bVal as text
        end try
        set dueStr to ""
        try
            set dVal to due date of r
            if dVal is not missing value then set dueStr to (dVal as text)
        end try
        if q is "" or (rName contains q) or (rBody contains q) or (dueStr contains q) then
            if dueStr is not "" then
                set end of outLines to rName & " (due: " & dueStr & ")"
            else if rName is not "" then
                set end of outLines to rName
            end if
        end if
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
        )),
        "calendar" => Some(format!(
            r#"tell application "Calendar"
    set q to "{escaped}"
    set todayStart to current date
    set time of todayStart to 0
    set weekEnd to todayStart + (7 * days)
    set outLines to {{}}
    repeat with cal in calendars
        if (count of outLines) ≥ 8 then exit repeat
        try
            set evs to (every event of cal whose start date ≥ todayStart and start date < weekEnd)
            repeat with ev in evs
                if (count of outLines) ≥ 8 then exit repeat
                set evSummary to ""
                try
                    set evSummary to (summary of ev) as text
                end try
                set evLoc to ""
                try
                    set lVal to location of ev
                    if lVal is not missing value then set evLoc to lVal as text
                end try
                set startStr to ""
                set endStr to ""
                try
                    set startStr to ((start date of ev) as text)
                end try
                try
                    set endStr to ((end date of ev) as text)
                end try
                if q is "" or (evSummary contains q) or (evLoc contains q) then
                    set lineText to evSummary
                    if startStr is not "" and endStr is not "" then
                        set lineText to lineText & " (" & startStr & " – " & endStr & ")"
                    else if startStr is not "" then
                        set lineText to lineText & " (" & startStr & ")"
                    end if
                    if lineText is not "" then set end of outLines to lineText
                end if
            end repeat
        end try
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
        )),
        "contacts" => Some(format!(
            r#"tell application "Contacts"
    set q to "{escaped}"
    set outLines to {{}}
    set pList to people
    repeat with p in pList
        if (count of outLines) ≥ 8 then exit repeat
        set pName to ""
        try
            set pName to (name of p) as text
        end try
        set pEmail to ""
        try
            if (count of emails of p) > 0 then
                set pEmail to (value of email 1 of p) as text
            end if
        end try
        set pPhone to ""
        try
            if (count of phones of p) > 0 then
                set pPhone to (value of phone 1 of p) as text
            end if
        end try
        if q is "" or (pName contains q) or (pEmail contains q) or (pPhone contains q) then
            set entryLine to pName
            if pEmail is not "" then set entryLine to entryLine & " <" & pEmail & ">"
            if pPhone is not "" then set entryLine to entryLine & " (" & pPhone & ")"
            if entryLine is not "" then set end of outLines to entryLine
        end if
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
        )),
        "messages" => Some(format!(
            r#"tell application "Messages"
    set q to "{escaped}"
    set outLines to {{}}
    set cList to chats
    set cCount to count of cList
    set limitCount to cCount
    if limitCount > 40 then set limitCount to 40
    repeat with i from 1 to limitCount
        if (count of outLines) ≥ 8 then exit repeat
        set ch to item i of cList
        set cName to ""
        try
            set nVal to name of ch
            if nVal is not missing value then set cName to nVal as text
        end try
        if cName is "" then
            try
                set cName to (id of ch) as text
            end try
        end if
        set previewText to ""
        try
            set msgList to text messages of ch
            if (count of msgList) > 0 then
                set lastMsg to item (count of msgList) of msgList
                set mContent to (content of lastMsg) as text
                set AppleScript's text item delimiters to {{return, linefeed}}
                set mParts to text items of mContent
                set AppleScript's text item delimiters to " "
                set previewText to mParts as text
                set AppleScript's text item delimiters to ""
                if (length of previewText) > 100 then
                    set previewText to (text 1 thru 100 of previewText) & "..."
                end if
            end if
        end try
        if q is "" or (cName contains q) or (previewText contains q) then
            if previewText is not "" then
                set end of outLines to cName & " — " & previewText
            else if cName is not "" then
                set end of outLines to cName
            end if
        end if
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outLines as text
end tell"#
        )),
        _ => None,
    }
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

    if app == "location" {
        return MacQueryResponse {
            ok: false,
            app,
            items: Vec::new(),
            detail: "Location queries are unavailable via AppleScript. macOS CoreLocation requires a signed native location helper with Location Services authorization."
                .to_string(),
        };
    }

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
        let Some(script) = build_mac_query_script(&app, query_text) else {
            return MacQueryResponse {
                ok: false,
                app: app.clone(),
                items: Vec::new(),
                detail: format!("No query adapter implemented for '{}'.", app),
            };
        };

        match run_osascript(&script).await {
            Ok(items) => {
                let detail = if items.is_empty() {
                    if query_text.is_empty() {
                        format!("No items found in {}.", conn.name)
                    } else {
                        format!("No items matching '{}' found in {}.", query_text, conn.name)
                    }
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
            .all(|s| s.supported == (cfg!(target_os = "macos") && osascript_available())));
        if let Some(loc) = statuses.iter().find(|s| s.app_id == "location") {
            assert!(loc.detail.contains("CoreLocation"));
        }
    }

    #[test]
    fn test_macos_scripts_include_query_and_rich_fields() {
        assert_eq!(OSASCRIPT_TIMEOUT_SECS, 15);

        let notes = build_mac_query_script("notes", "meeting").unwrap();
        assert!(notes.contains(r#"set q to "meeting""#));
        assert!(notes.contains("plaintext of n"));

        let reminders = build_mac_query_script("reminders", "tax").unwrap();
        assert!(reminders.contains(r#"set q to "tax""#));
        assert!(reminders.contains("due date of r"));

        let calendar = build_mac_query_script("calendar", "standup").unwrap();
        assert!(calendar.contains("7 * days"));
        assert!(calendar.contains("end date of ev"));
        assert!(calendar.contains(r#"set q to "standup""#));

        let contacts = build_mac_query_script("contacts", "alice").unwrap();
        assert!(contacts.contains("emails of p"));
        assert!(contacts.contains("phones of p"));
        assert!(contacts.contains(r#"set q to "alice""#));

        let messages = build_mac_query_script("messages", "hello").unwrap();
        assert!(messages.contains("text messages of ch"));
        assert!(messages.contains(r#"set q to "hello""#));

        assert!(build_mac_query_script("location", "").is_none());
    }

    #[tokio::test]
    async fn test_location_query_returns_honest_corelocation_message() {
        let db = Database::open_in_memory().unwrap();
        let settings = db.get_settings().unwrap();
        let res = query_mac_app(
            &db,
            &settings,
            MacQueryReq {
                app: "location".to_string(),
                query: None,
            },
        )
        .await;
        assert!(!res.ok);
        if cfg!(target_os = "macos") {
            assert!(res.detail.contains("CoreLocation"));
            assert!(res.detail.contains("signed native location helper"));
        }
    }
}
