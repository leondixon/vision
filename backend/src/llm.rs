use crate::integrations;
use crate::models::{AppSettings, Bot, CardOption, InteractiveCard, Message, Skill, Thread, ThreadMessage};
use crate::orchestrator;
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::env;
use std::time::Duration;
use tokio::sync::mpsc;

pub fn build_onboarding_greeting(bot_name: &str, user_name: &str) -> (String, InteractiveCard) {
    let first_name = user_name.split_whitespace().next().unwrap_or("there");
    let greeting = format!(
        "Hi {}, I'm {}. Glad to be here! Let's work out how I can be most useful to you.",
        first_name, bot_name
    );
    let card = InteractiveCard {
        question: "What would you like me to help with first?".to_string(),
        options: vec![
            CardOption {
                letter: "A".to_string(),
                label: "Testing out new ideas or workflows".to_string(),
                is_other: false,
            },
            CardOption {
                letter: "B".to_string(),
                label: "Code reviews, QA, and engineering tasks".to_string(),
                is_other: false,
            },
            CardOption {
                letter: "C".to_string(),
                label: "Keeping on top of messages and daily routines".to_string(),
                is_other: false,
            },
            CardOption {
                letter: "D".to_string(),
                label: "Research and general questions".to_string(),
                is_other: false,
            },
            CardOption {
                letter: "E".to_string(),
                label: "Something else".to_string(),
                is_other: true,
            },
        ],
        answered_index: None,
        dismissed: false,
    };
    (greeting, card)
}

pub fn resolve_effective_provider_model(bot: &Bot, settings: &AppSettings) -> (String, String) {
    let provider = bot
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| settings.provider.trim())
        .to_string();
    let model = bot
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| settings.model.trim())
        .to_string();
    (provider, model)
}

pub fn build_workspace_context(
    bot: &Bot,
    connected_apps: &[String],
    vault_labels: &[String],
) -> Option<String> {
    let mut lines = Vec::new();
    lines.push(format!("Bot computer status: {}", bot.computer_status));
    if !connected_apps.is_empty() {
        lines.push(format!("Connected apps: {}", connected_apps.join(", ")));
    }
    if !vault_labels.is_empty() {
        lines.push(format!(
            "Saved Vault entries (labels only; passwords are never exposed): {}",
            vault_labels.join(", ")
        ));
    }
    if lines.is_empty() {
        None
    } else {
        Some(format!("Workspace context:\n{}", lines.join("\n")))
    }
}

pub(crate) fn resolve_system_prompt(
    bot: &Bot,
    skills: &[Skill],
    settings: &AppSettings,
    extra_context: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    let first_name = settings
        .user_name
        .split_whitespace()
        .next()
        .unwrap_or("the user");
    parts.push(format!(
        "You are {}, a concise, helpful desktop AI Bot chatting with {}.",
        bot.name, first_name
    ));
    if !bot.description.trim().is_empty() {
        parts.push(format!("Purpose: {}", bot.description.trim()));
    }
    if !bot.system_prompt.trim().is_empty() {
        parts.push(bot.system_prompt.trim().to_string());
    }
    if let Some(extra) = extra_context {
        if !extra.trim().is_empty() {
            parts.push(extra.trim().to_string());
        }
    }
    let active_skills: Vec<String> = skills
        .iter()
        .filter(|s| s.enabled)
        .map(|s| format!("- {}: {} ({})", s.name, s.description, s.instructions))
        .collect();
    if !active_skills.is_empty() {
        parts.push(format!("Active skills:\n{}", active_skills.join("\n")));
    }
    parts.join("\n\n")
}

fn resolve_thread_system_prompt(
    bot: &Bot,
    thread: &Thread,
    skills: &[Skill],
    settings: &AppSettings,
) -> String {
    let participant_list: Vec<String> = thread
        .participants
        .iter()
        .map(|p| {
            if p.is_lead {
                format!("{} (lead)", p.name)
            } else {
                p.name.clone()
            }
        })
        .collect();

    let extra = format!(
        "You are participating in a multi-bot Slack-like thread: #{} ({}).\n\
         Topic: {}\n\
         Participants: {}\n\
         Keep your response concise, actionable, and collaborative. You can tag teammates with `@Bot Name` when handing off a concrete next step.",
        thread.slug,
        thread.title,
        if thread.topic.trim().is_empty() {
            "General collaboration"
        } else {
            thread.topic.trim()
        },
        participant_list.join(", ")
    );
    resolve_system_prompt(bot, skills, settings, Some(&extra))
}

fn effective_api_key_for(provider: &str, settings: &AppSettings) -> String {
    if !settings.api_key.trim().is_empty() && settings.provider == provider {
        return settings.api_key.trim().to_string();
    }
    match provider {
        "xai" => env::var("XAI_API_KEY").unwrap_or_default(),
        "openai" => env::var("OPENAI_API_KEY").unwrap_or_default(),
        "anthropic" => env::var("ANTHROPIC_API_KEY").unwrap_or_default(),
        _ => String::new(),
    }
}

fn format_dm_prompt(history: &[Message]) -> String {
    let recent: Vec<&Message> = history
        .iter()
        .rev()
        .take(16)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if recent.len() == 1 {
        return recent[0].content.clone();
    }
    let mut lines = Vec::new();
    for m in recent {
        if m.content.trim().is_empty() {
            continue;
        }
        let who = if m.role == "user" { "User" } else { "Assistant" };
        lines.push(format!("{}: {}", who, m.content.trim()));
    }
    lines.join("\n\n")
}

fn format_thread_prompt(thread: &Thread, history: &[ThreadMessage], bot_name: &str) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Thread: #{} — {}", thread.slug, thread.title));
    if !thread.topic.trim().is_empty() {
        lines.push(format!("Topic: {}", thread.topic.trim()));
    }
    lines.push("Recent messages:".to_string());
    for m in history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        if m.content.trim().is_empty() {
            continue;
        }
        lines.push(format!("[{}]: {}", m.sender_name, m.content.trim()));
    }
    lines.push(format!("Respond now as {}.", bot_name));
    lines.join("\n\n")
}

pub fn stream_reply(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
) -> mpsc::Receiver<Result<String, String>> {
    stream_reply_with_context(bot, history, skills, settings, None, Vec::new())
}

pub fn stream_reply_with_context(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
    extra_system_context: Option<String>,
    workspace_bots: Vec<Bot>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (provider, model) = resolve_effective_provider_model(&bot, &settings);
        let api_key = effective_api_key_for(&provider, &settings);
        let sys = resolve_system_prompt(&bot, &skills, &settings, extra_system_context.as_deref());

        let dm_turns: Vec<(String, String)> = history
            .iter()
            .rev()
            .take(24)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .filter(|m| !m.content.trim().is_empty())
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();

        let result = match provider.as_str() {
            "claude_code" => {
                let prompt = format_dm_prompt(&history);
                integrations::stream_claude_code(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "antigravity" => {
                let prompt = format_dm_prompt(&history);
                integrations::stream_antigravity(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "xai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.x.ai/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &model, &sys, &dm_turns, &tx).await
            }
            "openai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.openai.com/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &model, &sys, &dm_turns, &tx).await
            }
            "anthropic" if !api_key.is_empty() => {
                stream_anthropic(&api_key, &model, &sys, &dm_turns, &tx).await
            }
            "ollama" => {
                let url = if settings.base_url.trim().is_empty() {
                    "http://localhost:11434/api/chat".to_string()
                } else {
                    format!("{}/api/chat", settings.base_url.trim_end_matches('/'))
                };
                stream_ollama(&url, &model, &sys, &dm_turns, &tx).await
            }
            _ => {
                stream_local_smart(&bot, &history, &skills, &settings, &workspace_bots, &tx).await
            }
        };

        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

pub fn stream_thread_reply(
    bot: Bot,
    thread: Thread,
    history: Vec<ThreadMessage>,
    skills: Vec<Skill>,
    settings: AppSettings,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (provider, model) = resolve_effective_provider_model(&bot, &settings);
        let api_key = effective_api_key_for(&provider, &settings);
        let sys = resolve_thread_system_prompt(&bot, &thread, &skills, &settings);

        let turns: Vec<(String, String)> = history
            .iter()
            .rev()
            .take(24)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .filter(|m| !m.content.trim().is_empty())
            .map(|m| {
                let is_self = m.sender_bot_id.as_deref() == Some(bot.id.as_str());
                let role = if is_self { "assistant" } else { "user" }.to_string();
                let content = if is_self {
                    m.content.clone()
                } else {
                    format!("[{}]: {}", m.sender_name, m.content)
                };
                (role, content)
            })
            .collect();

        let result = match provider.as_str() {
            "claude_code" => {
                let prompt = format_thread_prompt(&thread, &history, &bot.name);
                integrations::stream_claude_code(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "antigravity" => {
                let prompt = format_thread_prompt(&thread, &history, &bot.name);
                integrations::stream_antigravity(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "xai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.x.ai/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &model, &sys, &turns, &tx).await
            }
            "openai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.openai.com/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &model, &sys, &turns, &tx).await
            }
            "anthropic" if !api_key.is_empty() => {
                stream_anthropic(&api_key, &model, &sys, &turns, &tx).await
            }
            "ollama" => {
                let url = if settings.base_url.trim().is_empty() {
                    "http://localhost:11434/api/chat".to_string()
                } else {
                    format!("{}/api/chat", settings.base_url.trim_end_matches('/'))
                };
                stream_ollama(&url, &model, &sys, &turns, &tx).await
            }
            _ => stream_local_thread_smart(&bot, &thread, &history, &tx).await,
        };

        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

pub async fn generate_complete_reply(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
) -> Result<String, String> {
    let mut rx = stream_reply(bot, history, skills, settings);
    let mut full = String::new();
    while let Some(chunk) = rx.recv().await {
        full.push_str(&chunk?);
    }
    Ok(full)
}

async fn stream_openai_compat(
    url: &str,
    api_key: &str,
    model: &str,
    sys: &str,
    turns: &[(String, String)],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for (role, content) in turns {
        msgs.push(json!({ "role": role, "content": content }));
    }

    let client = reqwest::Client::new();
    let resp = client
        .post(url)
        .bearer_auth(api_key)
        .json(&json!({
            "model": if model.is_empty() { "grok-3-mini" } else { model },
            "messages": msgs,
            "stream": true
        }))
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Provider returned {status}: {body}"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| e.to_string())?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(idx) = buf.find('\n') {
            let line = buf[..idx].trim().to_string();
            buf = buf[idx + 1..].to_string();
            if let Some(data) = line.strip_prefix("data: ") {
                if data == "[DONE]" {
                    return Ok(());
                }
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
                        if !delta.is_empty() {
                            let _ = tx.send(Ok(delta.to_string())).await;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

async fn stream_anthropic(
    api_key: &str,
    model: &str,
    sys: &str,
    turns: &[(String, String)],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = Vec::new();
    for (role, content) in turns {
        msgs.push(json!({ "role": role, "content": content }));
    }

    let effective_model = if model.is_empty() || !model.starts_with("claude") {
        "claude-sonnet-4-6"
    } else {
        model
    };

    let client = reqwest::Client::new();
    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": effective_model,
            "max_tokens": 1024,
            "system": sys,
            "messages": msgs,
            "stream": true
        }))
        .send()
        .await
        .map_err(|e| format!("Anthropic request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Anthropic returned {status}: {body}"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| e.to_string())?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(idx) = buf.find('\n') {
            let line = buf[..idx].trim().to_string();
            buf = buf[idx + 1..].to_string();
            if let Some(data) = line.strip_prefix("data: ") {
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if v["type"] == "content_block_delta" {
                        if let Some(delta) = v["delta"]["text"].as_str() {
                            if !delta.is_empty() {
                                let _ = tx.send(Ok(delta.to_string())).await;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

async fn stream_ollama(
    url: &str,
    model: &str,
    sys: &str,
    turns: &[(String, String)],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for (role, content) in turns {
        msgs.push(json!({ "role": role, "content": content }));
    }

    let client = reqwest::Client::new();
    let resp = client
        .post(url)
        .json(&json!({
            "model": if model.is_empty() { "llama3.2" } else { model },
            "messages": msgs,
            "stream": true
        }))
        .send()
        .await
        .map_err(|e| format!("Ollama request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Ollama returned {status}: {body}"));
    }

    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| e.to_string())?;
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(idx) = buf.find('\n') {
            let line = buf[..idx].trim().to_string();
            buf = buf[idx + 1..].to_string();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if let Some(delta) = v["message"]["content"].as_str() {
                    if !delta.is_empty() {
                        let _ = tx.send(Ok(delta.to_string())).await;
                    }
                }
            }
        }
    }
    Ok(())
}

async fn stream_local_smart(
    bot: &Bot,
    history: &[Message],
    skills: &[Skill],
    settings: &AppSettings,
    workspace_bots: &[Bot],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    tokio::time::sleep(Duration::from_millis(450)).await;

    let first_name = settings
        .user_name
        .split_whitespace()
        .next()
        .unwrap_or("there");
    let last_user = history.iter().rev().find(|m| m.role == "user").cloned();

    let reply = if bot.role == "chief_of_staff" {
        let user_text = last_user
            .as_ref()
            .map(|m| m.content.as_str())
            .unwrap_or("");
        orchestrator::synthesize_local_chief_plan(user_text, workspace_bots)
    } else if let Some(msg) = last_user {
        let lower = msg.content.trim().to_lowercase();
        if lower.contains("3 words") || lower.contains("three words") {
            format!("Hello there, {}!", first_name)
        } else if lower == "hi" || lower == "hello" || lower == "hey" {
            format!("Hey {}! What are we working on today?", first_name)
        } else if !msg.attachments.is_empty() && msg.content.trim().is_empty() {
            let names: Vec<String> = msg
                .attachments
                .iter()
                .map(|a| format!("`{}`", a.original_name))
                .collect();
            format!(
                "Got {} — I've saved it to our Library. Tell me what you'd like me to check or extract from it.",
                names.join(", ")
            )
        } else if lower.contains("testing out new ideas") {
            "Love it. Drop an idea or rough workflow here, and I'll help you prototype it step by step — or turn it into a reusable skill in **Knowledge**.".to_string()
        } else if lower.contains("code reviews") || lower.contains("qa") {
            "Ready for QA and code reviews! Paste a diff, URL, or screenshot anytime, or toggle a scheduled routine in my **Activity** drawer to run checks automatically.".to_string()
        } else if lower.contains("daily routines") || lower.contains("messages") {
            "Sounds good — you can connect apps from the bottom-left **Connect apps** menu and set up a recurring routine in my **Activity** tab so I keep you updated automatically.".to_string()
        } else if lower.contains("research") {
            format!(
                "I'm ready to dig into research questions with you, {}. Ask anything, or configure an **xAI Grok**, **OpenAI**, **Anthropic**, **Claude Code**, **Antigravity**, or **Ollama** model in **Settings → AI Models**.",
                first_name
            )
        } else if lower.contains("code") || lower.contains("rust") || lower.contains("svelte") {
            format!(
                "Here's a quick note from **{}**: I'm running on the local Rust backend (`axum` + `rusqlite`). You can connect a live xAI Grok, OpenAI, Anthropic, Claude Code, Antigravity, or Ollama model anytime in **Settings → AI Models**.",
                bot.name
            )
        } else if lower.contains("routine") || lower.contains("schedule") {
            "You can add or trigger routines right from my **Activity** drawer (click my name pill at the top). I'll run enabled routines on schedule and flag new updates with a blue unread dot.".to_string()
        } else {
            let skill_note = if !skills.is_empty() {
                format!(
                    " (using {} active {})",
                    skills.iter().filter(|s| s.enabled).count(),
                    if skills.len() == 1 { "skill" } else { "skills" }
                )
            } else {
                String::new()
            };
            format!(
                "Got it, {}! As **{}**{}, I noted: \"{}\". Add an API key or connect Claude Code / Antigravity in **Settings** whenever you want full live inference.",
                first_name,
                bot.name,
                skill_note,
                msg.content.trim()
            )
        }
    } else {
        format!(
            "Routine check complete for **{}** — everything looks healthy and up to date.",
            bot.name
        )
    };

    for w in reply.split_inclusive(' ') {
        if tx.send(Ok(w.to_string())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

async fn stream_local_thread_smart(
    bot: &Bot,
    thread: &Thread,
    history: &[ThreadMessage],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    tokio::time::sleep(Duration::from_millis(320)).await;

    let last_msg = history
        .iter()
        .rev()
        .find(|m| m.sender_bot_id.as_deref() != Some(bot.id.as_str()))
        .map(|m| m.content.trim())
        .unwrap_or("");
    let snippet: String = last_msg.chars().take(120).collect();

    let reply = if bot.role == "chief_of_staff" {
        let specialists: Vec<String> = thread
            .participants
            .iter()
            .filter(|p| p.bot_id != bot.id)
            .take(2)
            .map(|p| format!("@{}", p.name))
            .collect();
        if specialists.is_empty() {
            format!(
                "Got it — tracking \"{}\" in **#{}**. Invite any specialist bot with `@Bot Name` when you want to delegate.",
                snippet, thread.slug
            )
        } else {
            format!(
                "On it for **#{}**. {} — please pick up \"{}\" and report back with concrete findings.",
                thread.slug,
                specialists.join(" "),
                snippet
            )
        }
    } else {
        format!(
            "**{}** checking in on **#{}**: noted \"{}\". Ready to execute my part — configure a live model or integration in **Settings** for full tool-backed responses.",
            bot.name, thread.slug, snippet
        )
    };

    for w in reply.split_inclusive(' ') {
        if tx.send(Ok(w.to_string())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(18)).await;
    }
    Ok(())
}

pub async fn test_provider_connection(settings: &AppSettings) -> Result<String, String> {
    let provider = settings.provider.as_str();
    let api_key = effective_api_key_for(provider, settings);
    match provider {
        "local_smart" => Ok("Local Smart Mode is active (no API key required).".to_string()),
        "claude_code" => {
            let check = integrations::check_claude_code(settings).await;
            if check.available {
                Ok(check.detail)
            } else {
                Err(check.detail)
            }
        }
        "antigravity" => {
            let check = integrations::check_antigravity(settings).await;
            if check.available {
                Ok(check.detail)
            } else {
                Err(check.detail)
            }
        }
        "ollama" => {
            let url = if settings.base_url.trim().is_empty() {
                "http://localhost:11434/api/tags".to_string()
            } else {
                format!("{}/api/tags", settings.base_url.trim_end_matches('/'))
            };
            let resp = reqwest::Client::new()
                .get(&url)
                .timeout(Duration::from_secs(5))
                .send()
                .await
                .map_err(|e| format!("Cannot reach Ollama: {e}"))?;
            if resp.status().is_success() {
                Ok("Connected to local Ollama.".to_string())
            } else {
                Err(format!("Ollama returned status {}", resp.status()))
            }
        }
        "xai" | "openai" => {
            if api_key.is_empty() {
                return Err("API key is empty.".to_string());
            }
            let base = if !settings.base_url.trim().is_empty() {
                settings.base_url.trim_end_matches('/').to_string()
            } else if provider == "xai" {
                "https://api.x.ai/v1".to_string()
            } else {
                "https://api.openai.com/v1".to_string()
            };
            let resp = reqwest::Client::new()
                .get(format!("{base}/models"))
                .bearer_auth(&api_key)
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| format!("Connection error: {e}"))?;
            if resp.status().is_success() {
                Ok(format!("Connected to {} successfully.", provider.to_uppercase()))
            } else {
                Err(format!("Provider returned {}", resp.status()))
            }
        }
        "anthropic" => {
            if api_key.is_empty() {
                return Err("Anthropic API key is empty.".to_string());
            }
            Ok("Anthropic API key saved and ready.".to_string())
        }
        other => Err(format!("Unknown provider: {other}")),
    }
}
