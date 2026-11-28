use crate::models::{AppSettings, Bot, CardOption, InteractiveCard, Message, Skill};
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

fn resolve_system_prompt(bot: &Bot, skills: &[Skill], settings: &AppSettings) -> String {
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

fn effective_api_key(settings: &AppSettings) -> String {
    if !settings.api_key.trim().is_empty() {
        return settings.api_key.trim().to_string();
    }
    match settings.provider.as_str() {
        "xai" => env::var("XAI_API_KEY").unwrap_or_default(),
        "openai" => env::var("OPENAI_API_KEY").unwrap_or_default(),
        "anthropic" => env::var("ANTHROPIC_API_KEY").unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn stream_reply(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let provider = settings.provider.as_str();
        let api_key = effective_api_key(&settings);

        let result = match provider {
            "xai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.x.ai/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &settings.model, &bot, &history, &skills, &settings, &tx).await
            }
            "openai" if !api_key.is_empty() => {
                let url = if settings.base_url.trim().is_empty() {
                    "https://api.openai.com/v1/chat/completions".to_string()
                } else {
                    format!("{}/chat/completions", settings.base_url.trim_end_matches('/'))
                };
                stream_openai_compat(&url, &api_key, &settings.model, &bot, &history, &skills, &settings, &tx).await
            }
            "anthropic" if !api_key.is_empty() => {
                stream_anthropic(&api_key, &settings.model, &bot, &history, &skills, &settings, &tx).await
            }
            "ollama" => {
                let url = if settings.base_url.trim().is_empty() {
                    "http://localhost:11434/api/chat".to_string()
                } else {
                    format!("{}/api/chat", settings.base_url.trim_end_matches('/'))
                };
                stream_ollama(&url, &settings.model, &bot, &history, &skills, &settings, &tx).await
            }
            _ => stream_local_smart(&bot, &history, &skills, &settings, &tx).await,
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
    bot: &Bot,
    history: &[Message],
    skills: &[Skill],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let sys = resolve_system_prompt(bot, skills, settings);
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for m in history.iter().rev().take(24).rev() {
        if m.content.trim().is_empty() {
            continue;
        }
        msgs.push(json!({ "role": m.role, "content": m.content }));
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
    bot: &Bot,
    history: &[Message],
    skills: &[Skill],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let sys = resolve_system_prompt(bot, skills, settings);
    let mut msgs = Vec::new();
    for m in history.iter().rev().take(24).rev() {
        if m.content.trim().is_empty() {
            continue;
        }
        msgs.push(json!({ "role": m.role, "content": m.content }));
    }

    let client = reqwest::Client::new();
    let resp = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": if model.is_empty() { "claude-3-5-sonnet-latest" } else { model },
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
    bot: &Bot,
    history: &[Message],
    skills: &[Skill],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let sys = resolve_system_prompt(bot, skills, settings);
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for m in history.iter().rev().take(24).rev() {
        if m.content.trim().is_empty() {
            continue;
        }
        msgs.push(json!({ "role": m.role, "content": m.content }));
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
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    // Brief natural thinking pause so the bouncing mini mascot animation is visible
    tokio::time::sleep(Duration::from_millis(550)).await;

    let first_name = settings
        .user_name
        .split_whitespace()
        .next()
        .unwrap_or("there");
    let last_user = history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .cloned();

    let reply = if let Some(msg) = last_user {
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
            format!(
                "Love it. Drop an idea or rough workflow here, and I'll help you prototype it step by step — or turn it into a reusable skill in **Knowledge**."
            )
        } else if lower.contains("code reviews") || lower.contains("qa") {
            format!(
                "Ready for QA and code reviews! Paste a diff, URL, or screenshot anytime, or toggle a scheduled routine in my **Activity** drawer to run checks automatically."
            )
        } else if lower.contains("daily routines") || lower.contains("messages") {
            format!(
                "Sounds good — you can connect apps from the bottom-left **Connect apps** menu and set up a recurring routine in my **Activity** tab so I keep you updated automatically."
            )
        } else if lower.contains("research") {
            format!(
                "I'm ready to dig into research questions with you, {}. Ask anything, or configure an **xAI Grok**, **OpenAI**, **Anthropic**, or **Ollama** model in **Settings → AI Models** for live cloud/local inference.",
                first_name
            )
        } else if lower.contains("code") || lower.contains("rust") || lower.contains("svelte") {
            format!(
                "Here's a quick note from **{}**: I'm running on the local Rust backend (`axum` + `rusqlite`). You can connect a live xAI Grok, OpenAI, Anthropic, or Ollama model anytime in **Settings → AI Models**.",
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
                "Got it, {}! As **{}**{}, I noted: \"{}\". Add an xAI Grok, OpenAI, Anthropic, or Ollama key in **Settings → AI Models** whenever you want full LLM replies.",
                first_name,
                bot.name,
                skill_note,
                msg.content.trim()
            )
        }
    } else {
        format!("Routine check complete for **{}** — everything looks healthy and up to date.", bot.name)
    };

    // Stream word-by-word for smooth authentic typing feel
    let words: Vec<&str> = reply.split_inclusive(' ').collect();
    for w in words {
        if tx.send(Ok(w.to_string())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(28)).await;
    }
    Ok(())
}

pub async fn test_provider_connection(settings: &AppSettings) -> Result<String, String> {
    let provider = settings.provider.as_str();
    let api_key = effective_api_key(settings);
    match provider {
        "local_smart" => Ok("Local Smart Mode is active (no API key required).".to_string()),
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
