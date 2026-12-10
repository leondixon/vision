use crate::db::Database;
use crate::linear::{LinearClient, LinearIssuesFilter};
use crate::llm;
use crate::models::{Bot, BotJobRun, BotTrigger, Message, Routine};
use crate::routes;
use chrono::{DateTime, Datelike, Duration, Local, Timelike, Utc, Weekday};
use std::time::Instant;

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
    let mut bot = db
        .get_bot(&routine.bot_id)?
        .ok_or_else(|| "Bot not found".to_string())?;
    if let Ok(code_dir) = crate::bot_code::ensure_bot_code_dir(db, &bot) {
        bot.code_dir = Some(code_dir.to_string_lossy().to_string());
    }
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

    let reply = llm::generate_complete_reply_with_context(
        bot.clone(),
        history,
        skills,
        settings,
        workspace_ctx,
        Vec::new(),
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

const MAX_TRIGGER_QUERY_BYTES: usize = 16 * 1024;

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input[..end].to_string();
    out.push_str("\n...[truncated]");
    out
}

pub fn hash_query_output(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    digest
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

pub fn interpolate_trigger_prompt(
    template: &str,
    payload: Option<&str>,
    query_result: Option<&str>,
) -> String {
    let mut out = template.trim().to_string();
    if let Some(p) = payload {
        if out.contains("{{payload}}") {
            out = out.replace("{{payload}}", p);
        } else if !p.trim().is_empty() {
            out.push_str("\n\nPayload:\n");
            out.push_str(p);
        }
    }
    if let Some(q) = query_result {
        if out.contains("{{query_result}}") {
            out = out.replace("{{query_result}}", q);
        } else if !q.trim().is_empty() {
            out.push_str("\n\nQuery Result:\n");
            out.push_str(q);
        }
    }
    out
}

pub fn is_trigger_due(trigger: &BotTrigger, now: DateTime<Utc>) -> bool {
    if !trigger.enabled || (trigger.kind != "loop" && trigger.kind != "query") {
        return false;
    }
    let interval = Duration::minutes(trigger.interval_minutes.max(1));
    match trigger
        .last_run_at
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
    {
        Some(last) => now.signed_duration_since(last) >= interval,
        None => {
            if let Ok(created) = DateTime::parse_from_rfc3339(&trigger.created_at) {
                now.signed_duration_since(created.with_timezone(&Utc)) >= Duration::minutes(1)
            } else {
                true
            }
        }
    }
}

pub async fn execute_trigger_query(
    db: &Database,
    bot: &Bot,
    query_type: &str,
    query_config: &serde_json::Value,
) -> Result<String, String> {
    match query_type.trim().to_ascii_lowercase().as_str() {
        "http" => {
            let url = query_config
                .get("url")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("HTTP query URL must start with http:// or https://".to_string());
            }
            let method_str = query_config
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET")
                .trim()
                .to_ascii_uppercase();
            let method = match method_str.as_str() {
                "POST" => reqwest::Method::POST,
                "PUT" => reqwest::Method::PUT,
                "PATCH" => reqwest::Method::PATCH,
                "DELETE" => reqwest::Method::DELETE,
                _ => reqwest::Method::GET,
            };
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .map_err(|e| format!("Failed to build HTTP client: {e}"))?;
            let mut req_builder = client.request(method, url);
            if let Some(headers_obj) = query_config.get("headers").and_then(|v| v.as_object()) {
                for (k, v) in headers_obj {
                    if let Some(val_str) = v.as_str() {
                        req_builder = req_builder.header(k.as_str(), val_str);
                    }
                }
            }
            if let Some(body_val) = query_config.get("body") {
                if !body_val.is_null() {
                    if let Some(s) = body_val.as_str() {
                        if !s.is_empty() {
                            req_builder = req_builder.body(s.to_string());
                        }
                    } else {
                        req_builder = req_builder.json(body_val);
                    }
                }
            }
            let resp = req_builder
                .send()
                .await
                .map_err(|e| format!("HTTP query failed: {e}"))?;
            let status = resp.status();
            let text = resp
                .text()
                .await
                .map_err(|e| format!("Failed reading HTTP response: {e}"))?;
            let formatted = format!("HTTP {status}\n{text}");
            Ok(truncate_utf8_bytes(&formatted, MAX_TRIGGER_QUERY_BYTES))
        }
        "linear" => {
            let token = db
                .get_connector_token("conn-linear")?
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| "Linear API key is not configured".to_string())?;
            let filter = LinearIssuesFilter {
                team_id: query_config
                    .get("team_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                project_id: query_config
                    .get("project_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                cycle_id: query_config
                    .get("cycle_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                assignee: query_config
                    .get("assignee")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                state_type: query_config
                    .get("state_type")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                q: query_config
                    .get("q")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                limit: query_config
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as usize),
            };
            let issues = LinearClient::new().fetch_issues(&token, &filter).await?;
            let summary: Vec<serde_json::Value> = issues
                .into_iter()
                .map(|i| {
                    serde_json::json!({
                        "identifier": i.identifier,
                        "title": i.title,
                        "state": i.state.map(|s| s.name),
                        "priority": i.priority_label,
                        "assignee": i.assignee_name,
                        "url": i.url
                    })
                })
                .collect();
            let serialized =
                serde_json::to_string_pretty(&summary).unwrap_or_else(|_| "[]".to_string());
            Ok(truncate_utf8_bytes(&serialized, MAX_TRIGGER_QUERY_BYTES))
        }
        "shell" => {
            let command = query_config
                .get("command")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if command.is_empty() {
                return Err("Shell query requires a non-empty command".to_string());
            }
            let cwd = query_config
                .get("working_dir")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    bot.code_dir
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(std::path::PathBuf::from)
                })
                .or_else(|| {
                    bot.working_dir
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(std::path::PathBuf::from)
                })
                .filter(|p| p.is_dir());

            let mut cmd = tokio::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(command);
            if let Some(dir) = cwd {
                cmd.current_dir(dir);
            }
            let output = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
                .await
                .map_err(|_| "Shell query timed out after 30s".to_string())?
                .map_err(|e| format!("Failed to execute shell query: {e}"))?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let mut combined = String::new();
            if !stdout.trim().is_empty() {
                combined.push_str(stdout.trim());
            }
            if !stderr.trim().is_empty() {
                if !combined.is_empty() {
                    combined.push_str("\n[stderr]\n");
                }
                combined.push_str(stderr.trim());
            }
            if combined.is_empty() {
                combined = format!("(exit code {})", output.status.code().unwrap_or(-1));
            }
            Ok(truncate_utf8_bytes(&combined, MAX_TRIGGER_QUERY_BYTES))
        }
        other => Err(format!("Unsupported query_type '{other}'")),
    }
}

pub async fn execute_bot_trigger_with_run_id(
    db: &Database,
    trigger_id: &str,
    payload: Option<serde_json::Value>,
    trigger_kind_override: Option<&str>,
    existing_run_id: Option<&str>,
    respect_only_on_change: bool,
) -> Result<BotJobRun, String> {
    let started = Instant::now();
    let trigger = db
        .get_bot_trigger(trigger_id)?
        .ok_or_else(|| "Trigger not found".to_string())?;
    let mut bot = db
        .get_bot(&trigger.bot_id)?
        .ok_or_else(|| "Bot not found".to_string())?;
    if let Ok(code_dir) = crate::bot_code::ensure_bot_code_dir(db, &bot) {
        bot.code_dir = Some(code_dir.to_string_lossy().to_string());
    }
    let run_kind = trigger_kind_override.unwrap_or(&trigger.kind);

    let payload_str = payload.as_ref().map(|v| {
        if let Some(s) = v.as_str() {
            s.to_string()
        } else {
            serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
        }
    });

    // Execute query source if this is a query trigger
    let mut query_result: Option<String> = None;
    let mut new_query_hash: Option<String> = None;
    if trigger.kind == "query" {
        let qt = trigger
            .query_type
            .as_deref()
            .ok_or_else(|| "Query trigger is missing query_type".to_string())?;
        match execute_trigger_query(db, &bot, qt, &trigger.query_config).await {
            Ok(res) => {
                let hash = hash_query_output(&res);
                if respect_only_on_change
                    && trigger.only_on_change
                    && trigger.last_query_hash.as_deref() == Some(hash.as_str())
                {
                    let _ = db.mark_bot_trigger_ran(&trigger.id, Some(&hash));
                    let run_id = match existing_run_id {
                        Some(id) => id.to_string(),
                        None => {
                            db.create_bot_job_run(
                                &bot.id,
                                Some(&trigger.id),
                                &trigger.name,
                                run_kind,
                                &format!("[Query unchanged — skipped LLM]\n{res}"),
                            )?
                            .id
                        }
                    };
                    let elapsed = started.elapsed().as_millis() as i64;
                    return db
                        .finish_bot_job_run(
                            &run_id,
                            "completed",
                            "Skipped: query output unchanged (only_on_change enabled).",
                            None,
                            elapsed,
                        )?
                        .ok_or_else(|| "Job run not found".to_string());
                }
                new_query_hash = Some(hash);
                query_result = Some(res);
            }
            Err(err_msg) => {
                let _ = db.mark_bot_trigger_ran(&trigger.id, None);
                let run_id = match existing_run_id {
                    Some(id) => id.to_string(),
                    None => {
                        db.create_bot_job_run(
                            &bot.id,
                            Some(&trigger.id),
                            &trigger.name,
                            run_kind,
                            &trigger.prompt_template,
                        )?
                        .id
                    }
                };
                let elapsed = started.elapsed().as_millis() as i64;
                return db
                    .finish_bot_job_run(&run_id, "failed", "", Some(&err_msg), elapsed)?
                    .ok_or_else(|| "Job run not found".to_string());
            }
        }
    }

    let prompt = interpolate_trigger_prompt(
        &trigger.prompt_template,
        payload_str.as_deref(),
        query_result.as_deref(),
    );

    let run_id = match existing_run_id {
        Some(id) => id.to_string(),
        None => {
            db.create_bot_job_run(
                &bot.id,
                Some(&trigger.id),
                &trigger.name,
                run_kind,
                &prompt,
            )?
            .id
        }
    };

    let mut history = db.list_messages(&bot.id)?;
    let skills = db.list_skills(&bot.id)?;
    let settings = db.get_settings()?;

    history.push(Message {
        id: format!("trg-msg-{}", uuid::Uuid::new_v4()),
        bot_id: bot.id.clone(),
        role: "user".into(),
        content: format!("[Trigger: {} ({})]\n{}", trigger.name, run_kind, prompt),
        reply_to_id: None,
        attachments: vec![],
        card: None,
        reactions: vec![],
        request_id: run_id.clone(),
        created_at: Utc::now().to_rfc3339(),
        thread_ref: None,
        artifacts: vec![],
    });

    let workspace_ctx = routes::build_bot_workspace_context(db, &bot);
    let reply_res = llm::generate_complete_reply_with_context(
        bot.clone(),
        history,
        skills,
        settings,
        workspace_ctx,
        Vec::new(),
        Some(db.clone()),
    )
    .await;

    let elapsed = started.elapsed().as_millis() as i64;
    let _ = db.mark_bot_trigger_ran(&trigger.id, new_query_hash.as_deref());

    match reply_res {
        Ok(reply) => {
            let _ = db.insert_message(&bot.id, "assistant", &reply, None, vec![], None, true);
            db.finish_bot_job_run(&run_id, "completed", &reply, None, elapsed)?
                .ok_or_else(|| "Job run not found".to_string())
        }
        Err(err_msg) => db
            .finish_bot_job_run(&run_id, "failed", "", Some(&err_msg), elapsed)?
            .ok_or_else(|| "Job run not found".to_string()),
    }
}

pub async fn execute_bot_trigger(
    db: &Database,
    trigger_id: &str,
    payload: Option<serde_json::Value>,
    trigger_kind_override: Option<&str>,
) -> Result<BotJobRun, String> {
    execute_bot_trigger_with_run_id(db, trigger_id, payload, trigger_kind_override, None, true).await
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
                    Vec::new()
                }
                Err(e) => {
                    eprintln!("[scheduler] Routine poll join error: {e}");
                    Vec::new()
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

            // Poll autonomous loop & query bot triggers
            let db_trig = db.clone();
            let triggers = match tokio::task::spawn_blocking(move || {
                db_trig.list_all_enabled_scheduled_triggers()
            })
            .await
            {
                Ok(Ok(t)) => t,
                Ok(Err(e)) => {
                    eprintln!("[scheduler] Failed to list enabled bot triggers: {e}");
                    Vec::new()
                }
                Err(e) => {
                    eprintln!("[scheduler] Trigger poll join error: {e}");
                    Vec::new()
                }
            };
            for trig in triggers {
                if is_trigger_due(&trig, now) {
                    let db_clone = db.clone();
                    let tid = trig.id;
                    let tname = trig.name;
                    tokio::spawn(async move {
                        if let Err(e) = execute_bot_trigger(&db_clone, &tid, None, None).await {
                            eprintln!(
                                "[scheduler] Bot trigger '{}' ({}) failed: {}",
                                tname, tid, e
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

    #[tokio::test]
    async fn test_query_trigger_only_on_change_hash_dedupe_and_prompt_interpolation() {
        let interpolated = interpolate_trigger_prompt(
            "Analyze: {{payload}} and {{query_result}}",
            Some("{\"event\":\"push\"}"),
            Some("OK 200"),
        );
        assert_eq!(interpolated, "Analyze: {\"event\":\"push\"} and OK 200");

        let appended = interpolate_trigger_prompt("Check status", Some("body"), None);
        assert!(appended.contains("Payload:\nbody"));

        let db = Database::open_in_memory().unwrap();
        let bot = db.get_bot("bot-builder").unwrap().unwrap();

        // Reject invalid non-http(s) URL scheme
        assert!(execute_trigger_query(
            &db,
            &bot,
            "http",
            &serde_json::json!({ "url": "file:///etc/passwd" })
        )
        .await
        .is_err());

        // Shell query with only_on_change skips LLM when hash matches last_query_hash
        let trig = db
            .create_bot_trigger(
                &bot.id,
                crate::models::CreateBotTriggerReq {
                    name: "Constant Shell Check".into(),
                    kind: "query".into(),
                    enabled: true,
                    prompt_template: "Summarize: {{query_result}}".into(),
                    interval_minutes: 15,
                    webhook_secret: None,
                    query_type: Some("shell".into()),
                    query_config: Some(serde_json::json!({ "command": "echo stable-state" })),
                    only_on_change: true,
                },
            )
            .unwrap();

        let expected_out = execute_trigger_query(&db, &bot, "shell", &trig.query_config)
            .await
            .unwrap();
        assert_eq!(expected_out.trim(), "stable-state");
        let hash = hash_query_output(&expected_out);
        db.mark_bot_trigger_ran(&trig.id, Some(&hash)).unwrap();

        // Since last_query_hash matches, execute_bot_trigger skips invoking the LLM cleanly
        let skipped_run = execute_bot_trigger(&db, &trig.id, None, None)
            .await
            .unwrap();
        assert_eq!(skipped_run.status, "completed");
        assert!(skipped_run.output_preview.contains("unchanged"));
    }
}
