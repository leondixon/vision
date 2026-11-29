use crate::db::Database;
use crate::llm;
use crate::models::{Bot, Message};
use chrono::{DateTime, Duration, Utc};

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
    });

    let reply = llm::generate_complete_reply(bot.clone(), history, skills, settings).await?;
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
            let routines = match db.list_all_enabled_routines() {
                Ok(r) => r,
                Err(_) => continue,
            };
            let now = Utc::now();
            for r in routines {
                let due = match &r.last_run_at {
                    None => false, // Only auto-run once interval elapses after creation
                    Some(ts) => DateTime::parse_from_rfc3339(ts)
                        .map(|dt| now - dt.with_timezone(&Utc) >= Duration::minutes(r.interval_minutes.max(1)))
                        .unwrap_or(false),
                };
                if due {
                    let _ = run_routine_now(&db, &r.id).await;
                }
            }
        }
    });
}
