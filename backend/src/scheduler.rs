use crate::db::Database;
use crate::llm;
use crate::models::{Bot, Message, Routine};
use crate::orchestrator;
use crate::routes;
use chrono::{DateTime, Datelike, Duration, Local, Timelike, Utc, Weekday};

/// Parses a time-of-day like "9:00 AM", "5:30 pm", or "14:30" from a schedule label.
pub(crate) fn parse_schedule_time(label: &str) -> Option<(u32, u32)> {
    let tokens: Vec<&str> = label.split_whitespace().collect();
    for (i, tok) in tokens.iter().enumerate() {
        let cleaned = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':');
        if let Some((h_str, m_str)) = cleaned.split_once(':') {
            let Ok(mut hour) = h_str.parse::<u32>() else {
                continue;
            };
            // Support "9:00am" attached or "9:00 AM" separated
            let lower_m = m_str.to_lowercase();
            let (min_digits, inline_meridiem) = if let Some(d) = lower_m.strip_suffix("am") {
                (d, Some("am"))
            } else if let Some(d) = lower_m.strip_suffix("pm") {
                (d, Some("pm"))
            } else {
                (lower_m.as_str(), None)
            };
            let Ok(minute) = min_digits.parse::<u32>() else {
                continue;
            };
            if minute > 59 {
                continue;
            }
            let next_meridiem = tokens
                .get(i + 1)
                .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphabetic()).to_lowercase());
            let meridiem = inline_meridiem.or_else(|| match next_meridiem.as_deref() {
                Some("am") => Some("am"),
                Some("pm") => Some("pm"),
                _ => None,
            });
            match meridiem {
                Some("am") => {
                    if hour == 12 {
                        hour = 0;
                    } else if hour > 12 {
                        continue;
                    }
                }
                Some("pm") => {
                    if hour >= 1 && hour < 12 {
                        hour += 12;
                    } else if hour > 12 {
                        continue;
                    }
                }
                _ => {
                    if hour > 23 {
                        continue;
                    }
                }
            }
            return Some((hour, minute));
        }
    }
    None
}

fn weekday_matches(label_lower: &str, wd: Weekday) -> bool {
    let is_weekday = matches!(
        wd,
        Weekday::Mon | Weekday::Tue | Weekday::Wed | Weekday::Thu | Weekday::Fri
    );
    let is_weekend = matches!(wd, Weekday::Sat | Weekday::Sun);

    if label_lower.contains("weekday") && !label_lower.contains("weekend") {
        return is_weekday;
    }
    if label_lower.contains("weekend") {
        return is_weekend;
    }

    let named = [
        ("monday", Weekday::Mon),
        ("tuesday", Weekday::Tue),
        ("wednesday", Weekday::Wed),
        ("thursday", Weekday::Thu),
        ("friday", Weekday::Fri),
        ("saturday", Weekday::Sat),
        ("sunday", Weekday::Sun),
    ];
    let mut matched_any_day_name = false;
    let mut current_matches = false;
    for (name, day) in named {
        if label_lower.contains(name) {
            matched_any_day_name = true;
            if day == wd {
                current_matches = true;
            }
        }
    }
    if matched_any_day_name {
        return current_matches;
    }
    true
}

pub fn is_routine_due_at(
    r: &Routine,
    now_utc: DateTime<Utc>,
    local_weekday: Weekday,
    local_hour: u32,
    local_minute: u32,
) -> bool {
    if !r.enabled {
        return false;
    }
    let interval = Duration::minutes(r.interval_minutes.max(1));
    let ref_ts = r.last_run_at.as_deref().unwrap_or(&r.created_at);
    let Ok(ref_dt) = DateTime::parse_from_rfc3339(ref_ts) else {
        return false;
    };
    let elapsed = now_utc - ref_dt.with_timezone(&Utc);
    if elapsed < interval {
        return false;
    }

    let label_lower = r.schedule_label.to_lowercase();
    if !weekday_matches(&label_lower, local_weekday) {
        return false;
    }

    // Apply time-of-day matching when schedule_label specifies a clock time
    if let Some((target_h, target_m)) = parse_schedule_time(&r.schedule_label) {
        let current_mins = (local_hour * 60 + local_minute) as i64;
        let target_mins = (target_h * 60 + target_m) as i64;
        // Fire within a 60-minute window starting at target time, OR if overdue by >= 24h past interval
        let in_window = current_mins >= target_mins && current_mins < target_mins + 60;
        let severely_overdue = elapsed >= interval + Duration::hours(24);
        if !in_window && !severely_overdue {
            return false;
        }
    }

    true
}

pub fn is_routine_due(r: &Routine, now_utc: DateTime<Utc>) -> bool {
    let local = now_utc.with_timezone(&Local);
    is_routine_due_at(r, now_utc, local.weekday(), local.hour(), local.minute())
}

pub async fn run_routine_now(db: &Database, routine_id: &str) -> Result<(Message, Bot), String> {
    let routine = db
        .get_routine(routine_id)?
        .ok_or_else(|| "Routine not found".to_string())?;
    let bot = db
        .get_bot(&routine.bot_id)?
        .ok_or_else(|| "Bot not found".to_string())?;
    let skills = db.list_skills(&bot.id)?;
    let settings = db.get_settings()?;
    let mut history = db.list_messages(&bot.id)?;
    history.push(Message {
        id: "routine-trigger".into(),
        bot_id: bot.id.clone(),
        role: "user".into(),
        content: format!("[Scheduled Routine: {}] {}", routine.title, routine.prompt),
        reply_to_id: None,
        attachments: vec![],
        card: None,
        reactions: vec![],
        request_id: "routine".into(),
        created_at: Utc::now().to_rfc3339(),
        thread_ref: None,
        artifacts: vec![],
    });

    let workspace_ctx = routes::build_bot_workspace_context(db, &bot);
    let (extra_ctx, workspace_bots) = if bot.role == "chief_of_staff" {
        let bots = db.list_bots().unwrap_or_default();
        let threads = db.list_threads().unwrap_or_default();
        let chief_ctx = orchestrator::build_chief_of_staff_context(&bots, &threads);
        let combined = match workspace_ctx {
            Some(ws) => format!("{chief_ctx}\n\n{ws}"),
            None => chief_ctx,
        };
        (Some(combined), bots)
    } else {
        (workspace_ctx, Vec::new())
    };

    let reply = llm::generate_complete_reply_with_context(
        bot.clone(),
        history,
        skills,
        settings,
        extra_ctx,
        workspace_bots,
        Some(db.clone()),
    )
    .await?;

    let msg = db.insert_message(&bot.id, "assistant", &reply, None, vec![], None, true)?;
    db.mark_routine_ran(&routine.id)?;
    let updated_bot = db
        .get_bot(&bot.id)?
        .ok_or_else(|| "Bot not found".to_string())?;
    Ok((msg, updated_bot))
}

pub fn spawn_scheduler(db: Database) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        // Skip immediate tick on startup
        interval.tick().await;
        loop {
            interval.tick().await;
            let db_poll = db.clone();
            let routines = match tokio::task::spawn_blocking(move || {
                db_poll.list_all_enabled_routines()
            })
            .await
            {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    eprintln!("[scheduler] Failed to list enabled routines: {e}");
                    continue;
                }
                Err(e) => {
                    eprintln!("[scheduler] Routine poll join error: {e}");
                    continue;
                }
            };
            let now = Utc::now();
            for r in routines {
                if is_routine_due(&r, now) {
                    let db_clone = db.clone();
                    let routine_id = r.id;
                    let routine_title = r.title;
                    tokio::spawn(async move {
                        if let Err(e) = run_routine_now(&db_clone, &routine_id).await {
                            eprintln!(
                                "[scheduler] Routine '{}' ({}) failed: {}",
                                routine_title, routine_id, e
                            );
                        }
                    });
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_routine(
        schedule_label: &str,
        interval_minutes: i64,
        created_at: DateTime<Utc>,
        last_run_at: Option<DateTime<Utc>>,
    ) -> Routine {
        Routine {
            id: "rtn-test".into(),
            bot_id: "bot-1".into(),
            title: "Test".into(),
            schedule_label: schedule_label.into(),
            prompt: "Check".into(),
            enabled: true,
            interval_minutes,
            last_run_at: last_run_at.map(|d| d.to_rfc3339()),
            created_at: created_at.to_rfc3339(),
        }
    }

    #[test]
    fn test_never_run_routine_uses_created_at() {
        let now = Utc::now();
        let fresh = make_routine("Every hour", 60, now - Duration::minutes(30), None);
        assert!(!is_routine_due_at(&fresh, now, Weekday::Mon, 10, 0));

        let ready = make_routine("Every hour", 60, now - Duration::minutes(61), None);
        assert!(is_routine_due_at(&ready, now, Weekday::Mon, 10, 0));
    }

    #[test]
    fn test_weekday_and_time_of_day_matching() {
        let now = Utc::now();
        let r = make_routine(
            "Weekdays around 9:00 AM",
            1440,
            now - Duration::hours(25),
            None,
        );
        // Saturday should not run
        assert!(!is_routine_due_at(&r, now, Weekday::Sat, 9, 15));
        // Monday 8:30 AM (before 9:00 AM window) should not run
        assert!(!is_routine_due_at(&r, now, Weekday::Mon, 8, 30));
        // Monday 9:15 AM (inside 9:00..10:00 window) should run
        assert!(is_routine_due_at(&r, now, Weekday::Mon, 9, 15));
        // Monday 11:00 AM (past 60m window, not 24h overdue) should not run
        assert!(!is_routine_due_at(&r, now, Weekday::Mon, 11, 0));
        // Severely overdue (49h elapsed) on a weekday should still run
        let overdue = make_routine(
            "Weekdays around 9:00 AM",
            1440,
            now - Duration::hours(49),
            None,
        );
        assert!(is_routine_due_at(&overdue, now, Weekday::Tue, 15, 0));
    }

    #[test]
    fn test_parse_schedule_time() {
        assert_eq!(parse_schedule_time("Weekdays around 9:00 AM"), Some((9, 0)));
        assert_eq!(parse_schedule_time("Daily at 5:30 PM"), Some((17, 30)));
        assert_eq!(parse_schedule_time("Every day 14:45"), Some((14, 45)));
        assert_eq!(parse_schedule_time("Midnight 12:00 AM"), Some((0, 0)));
        assert_eq!(parse_schedule_time("Noon 12:00 PM"), Some((12, 0)));
        assert_eq!(parse_schedule_time("Every 30 minutes"), None);
    }

    #[tokio::test]
    async fn test_run_routine_runs_on_antigravity_acp() {
        use crate::models::{CreateBotReq, CreateRoutineReq, PatchSettingsReq};
        use std::os::unix::fs::PermissionsExt;

        let script_path = std::env::temp_dir().join(format!(
            "mock-agy-routine-{}.py",
            uuid::Uuid::new_v4()
        ));
        let script = r#"#!/usr/bin/env python3
import json, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    m = msg.get("method")
    rid = msg.get("id")
    if m == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": 1}})
    elif m == "session/new":
        send({"jsonrpc": "2.0", "id": rid, "result": {"sessionId": "sess-routine-1"}})
    elif m == "session/prompt":
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sess-routine-1",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "Routine completed via ACP."}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": rid, "result": {"stopReason": "end_turn"}})
        break
"#;
        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let db = Database::open_in_memory().unwrap();
        db.patch_settings(PatchSettingsReq {
            antigravity_cli_path: Some(script_path.to_string_lossy().to_string()),
            ..Default::default()
        })
        .unwrap();

        let bot = db
            .create_bot(CreateBotReq {
                name: "ACP Bot".into(),
                shape: "star".into(),
                color: "#4285f4".into(),
                description: "ACP bot".into(),
                system_prompt: String::new(),
                role: Some("specialist".into()),
                provider: Some("antigravity".into()),
                model: None,
                working_dir: None,
                antigravity_model: None,
                rex_command: None,
                rex_model: None,
                rex_effort: None,
            })
            .unwrap();
        let routine = db
            .create_routine(
                &bot.id,
                CreateRoutineReq {
                    title: "Morning check".into(),
                    schedule_label: "Daily at 9:00 AM".into(),
                    prompt: "Check status".into(),
                    enabled: true,
                    interval_minutes: 1440,
                },
            )
            .unwrap();

        let (msg, _) = run_routine_now(&db, &routine.id)
            .await
            .expect("routine should run via ACP");
        assert_eq!(msg.content, "Routine completed via ACP.");

        let _ = std::fs::remove_file(&script_path);
    }
}
