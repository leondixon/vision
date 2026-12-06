#![allow(dead_code)]

use axum::http::StatusCode;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_GEMINI_TEACH_MODEL: &str = "gemini-2.5-pro";
pub const INLINE_MEDIA_LIMIT_BYTES: usize = 15 * 1024 * 1024; // 15 MB
pub const MAX_MEDIA_BYTES: usize = 100 * 1024 * 1024; // 100 MB safety cap

pub const ACCESSIBILITY_FIRST_DIRECTIVE: &str = "Accessibility-First UI Rule: Prefer semantic accessibility tree roles/labels, ARIA attributes, macOS Accessibility API, or Playwright getByRole/getByLabel; avoid raw x/y pixel clicking; pause for approval if a target lacks accessible labels.";

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyzeTeachMediaReq {
    pub filename: String,
    pub mime_type: String,
    pub base64_data: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "default_true")]
    pub enforce_accessibility: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedTeachStep {
    pub instruction: String,
    #[serde(default)]
    pub requires_approval: bool,
    #[serde(default)]
    pub approval_reason: Option<String>,
    #[serde(default)]
    pub accessibility_target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AnalyzeTeachMediaResponse {
    pub name: String,
    pub description: String,
    pub steps: Vec<ExtractedTeachStep>,
    pub suggested_schedule_label: Option<String>,
    pub suggested_interval_minutes: Option<i64>,
    pub enforce_accessibility: bool,
    pub model_used: String,
    pub summary: String,
}

#[derive(Debug, Deserialize)]
struct GeminiExtractedPayload {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    steps: Vec<ExtractedTeachStep>,
    #[serde(default)]
    suggested_schedule_label: Option<String>,
    #[serde(default)]
    suggested_interval_minutes: Option<i64>,
    #[serde(default)]
    summary: String,
}

/// Normalize and validate the media MIME type, falling back to filename extension if needed.
pub fn normalize_media_mime(mime_type: &str, filename: &str) -> Result<String, (StatusCode, String)> {
    let base_mime = mime_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let canonical = match base_mime.as_str() {
        "video/mp4" => Some("video/mp4"),
        "video/quicktime" => Some("video/quicktime"),
        "video/webm" => Some("video/webm"),
        "audio/webm" => Some("audio/webm"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("audio/mp4"),
        "audio/mpeg" | "audio/mp3" => Some("audio/mpeg"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("audio/wav"),
        "audio/ogg" => Some("audio/ogg"),
        "video/ogg" => Some("video/ogg"),
        "" | "application/octet-stream" => infer_mime_from_filename(filename),
        _ => None,
    };

    canonical.map(str::to_string).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!(
                "Unsupported media format '{}'. Supported formats: .mp4, .mov, .webm, .m4a, .mp3, .wav, .ogg.",
                if base_mime.is_empty() { filename } else { &base_mime }
            ),
        )
    })
}

fn infer_mime_from_filename(filename: &str) -> Option<&'static str> {
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" => Some("video/mp4"),
        "mov" => Some("video/quicktime"),
        "webm" => Some("video/webm"),
        "m4a" => Some("audio/mp4"),
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        _ => None,
    }
}

fn decode_media_base64(raw: &str) -> Result<(Vec<u8>, String), (StatusCode, String)> {
    let trimmed = raw.trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix("data:") {
        rest.split_once(",")
            .map(|(_, payload)| payload)
            .unwrap_or(trimmed)
    } else {
        trimmed
    };

    let compact: String = stripped.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Media payload is empty. Please record or select a video/audio file.".to_string(),
        ));
    }

    let decoded = BASE64.decode(&compact).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Invalid base64 media payload: {e}"),
        )
    })?;

    if decoded.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Decoded media file is empty.".to_string(),
        ));
    }

    if decoded.len() > MAX_MEDIA_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Media file is too large ({:.1} MB). Maximum supported size is {} MB.",
                decoded.len() as f64 / (1024.0 * 1024.0),
                MAX_MEDIA_BYTES / (1024 * 1024)
            ),
        ));
    }

    Ok((decoded, compact))
}

fn non_empty_trimmed(val: Option<&str>) -> Option<String> {
    val.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn resolve_api_key(
    req_key: Option<&str>,
    configured_key: Option<&str>,
    env_key: Option<&str>,
) -> Result<String, (StatusCode, String)> {
    non_empty_trimmed(req_key)
        .or_else(|| non_empty_trimmed(configured_key))
        .or_else(|| non_empty_trimmed(env_key))
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Gemini API key is not configured. Set the GEMINI_API_KEY environment variable, save your Gemini API key in Settings, or paste a one-time key in the Teach Task modal."
                    .to_string(),
            )
        })
}

fn resolve_model(
    req_model: Option<&str>,
    configured_model: Option<&str>,
    env_model: Option<&str>,
) -> String {
    non_empty_trimmed(req_model)
        .or_else(|| non_empty_trimmed(configured_model))
        .or_else(|| non_empty_trimmed(env_model))
        .unwrap_or_else(|| DEFAULT_GEMINI_TEACH_MODEL.to_string())
}

fn build_teach_prompt(req: &AnalyzeTeachMediaReq, mime_type: &str) -> String {
    let media_kind = if mime_type.starts_with("audio/") {
        "audio walkthrough"
    } else {
        "screen/video recording"
    };

    let accessibility_section = if req.enforce_accessibility {
        r#"
ACCESSIBILITY-FIRST UI INTERACTION (REQUIRED):
- For every step that interacts with a UI (web, desktop, or native app), describe the target in `accessibility_target` using semantic accessibility tree roles, accessible labels, ARIA attributes, macOS Accessibility API identifiers, or Playwright `getByRole`/`getByLabel` locators (for example: `role="button" label="Send"` or `getByRole('textbox', { name: 'Subject' })`).
- NEVER instruct raw x/y pixel coordinates or fragile visual-only clicking.
- If a visible UI control lacks clear accessible labels or semantics, set `requires_approval: true` and explain in `approval_reason` that human confirmation is needed because the UI target lacks accessible labels.
"#
    } else {
        r#"
UI TARGETS:
- Whenever a step interacts with a UI control, prefer naming its visible label, role, or semantic selector in `accessibility_target` when identifiable.
"#
    };

    let hint_section = match non_empty_trimmed(req.hint.as_deref()) {
        Some(hint) => format!("\nUSER CONTEXT / HINT:\n{}\n", hint),
        None => String::new(),
    };

    format!(
        r#"You are analyzing a user's {media_kind} (filename: "{filename}") to teach an autonomous AI bot a repeatable task workflow.
Carefully watch/listen to everything shown or spoken and extract a clean, actionable, ordered workflow.
{hint_section}{accessibility_section}
APPROVAL CHECKPOINTS:
- Set `requires_approval: true` and provide a concise `approval_reason` for any step that performs external communication (sending email/Slack/chat/posting publicly), modifies or deletes important data, submits forms/orders, triggers deployments/billing, or touches sensitive credentials.

RETURN STRICT JSON ONLY matching this schema:
{{
  "name": "Short concise workflow title (3-7 words)",
  "description": "1-2 sentence description of the workflow's goal and expected output",
  "summary": "Brief 1-2 sentence summary of what was observed in the recording",
  "steps": [
    {{
      "instruction": "Clear imperative step instruction",
      "requires_approval": false,
      "approval_reason": null,
      "accessibility_target": "Semantic role/label/selector if UI interaction, otherwise null"
    }}
  ],
  "suggested_schedule_label": "Optional human-readable schedule if mentioned (e.g. 'Weekdays around 9:00 AM'), otherwise null",
  "suggested_interval_minutes": null
}}

Guidelines:
- Produce 2 to 15 ordered, concrete, non-redundant steps.
- `suggested_interval_minutes` must be a positive integer (e.g. 60, 360, 1440, 10080) ONLY if the user mentioned a recurring cadence; otherwise `null`.
- Output valid JSON with no surrounding markdown commentary."#,
        media_kind = media_kind,
        filename = req.filename.trim(),
        hint_section = hint_section,
        accessibility_section = accessibility_section
    )
}

/// Format structured extracted steps into plain `Vec<String>` instructions compatible with
/// `/api/bots/{id}/teach`, preserving approval checkpoints, semantic UI targets, and the
/// accessibility-first directive.
pub fn format_steps_for_skill(
    steps: &[ExtractedTeachStep],
    enforce_accessibility: bool,
) -> Vec<String> {
    let mut formatted: Vec<String> = Vec::with_capacity(steps.len() + 1);

    for step in steps {
        let instruction = step.instruction.trim();
        if instruction.is_empty() {
            continue;
        }

        let mut line = instruction.to_string();

        if let Some(target) = non_empty_trimmed(step.accessibility_target.as_deref()) {
            if !line.contains(&target) {
                line.push_str(&format!(" [Target: {}]", target));
            }
        }

        if step.requires_approval {
            let reason = non_empty_trimmed(step.approval_reason.as_deref());
            let marker = match reason {
                Some(r) => format!("[APPROVAL REQUIRED: {}]", r),
                None => "[APPROVAL REQUIRED]".to_string(),
            };
            if !line.contains("[APPROVAL REQUIRED") {
                line = format!("{} {}", marker, line);
            }
        }

        formatted.push(line);
    }

    if enforce_accessibility {
        let already_has_rule = formatted
            .iter()
            .any(|s| s.to_ascii_lowercase().contains("accessibility-first ui rule"));
        if !already_has_rule {
            formatted.push(ACCESSIBILITY_FIRST_DIRECTIVE.to_string());
        }
    }

    formatted
}

/// Analyze a recorded or uploaded video/audio clip with Gemini multimodal models and extract
/// a structured repeatable workflow.
pub async fn analyze_teach_media(
    req: AnalyzeTeachMediaReq,
    configured_api_key: Option<&str>,
    configured_model: Option<&str>,
) -> Result<AnalyzeTeachMediaResponse, (StatusCode, String)> {
    analyze_teach_media_with_base_url(
        req,
        configured_api_key,
        configured_model,
        DEFAULT_GEMINI_BASE_URL,
    )
    .await
}

/// Testable entry point allowing callers/tests to override the Gemini API base URL.
pub async fn analyze_teach_media_with_base_url(
    req: AnalyzeTeachMediaReq,
    configured_api_key: Option<&str>,
    configured_model: Option<&str>,
    base_url: &str,
) -> Result<AnalyzeTeachMediaResponse, (StatusCode, String)> {
    let env_key = std::env::var("GEMINI_API_KEY").ok();
    let env_model = std::env::var("GEMINI_TEACH_MODEL").ok();

    analyze_teach_media_internal(
        req,
        configured_api_key,
        configured_model,
        env_key.as_deref(),
        env_model.as_deref(),
        base_url,
        INLINE_MEDIA_LIMIT_BYTES,
        Duration::from_secs(2),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn analyze_teach_media_internal(
    req: AnalyzeTeachMediaReq,
    configured_api_key: Option<&str>,
    configured_model: Option<&str>,
    env_api_key: Option<&str>,
    env_model: Option<&str>,
    base_url: &str,
    inline_limit_bytes: usize,
    poll_interval: Duration,
) -> Result<AnalyzeTeachMediaResponse, (StatusCode, String)> {
    let api_key = resolve_api_key(req.api_key.as_deref(), configured_api_key, env_api_key)?;
    let model = resolve_model(req.model.as_deref(), configured_model, env_model);
    let mime_type = normalize_media_mime(&req.mime_type, &req.filename)?;
    let (decoded_bytes, clean_base64) = decode_media_base64(&req.base64_data)?;

    let client = Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to initialize HTTP client: {e}"),
            )
        })?;

    let base = base_url.trim_end_matches('/');
    let prompt = build_teach_prompt(&req, &mime_type);

    let (media_part, uploaded_file_name) = if decoded_bytes.len() <= inline_limit_bytes {
        (
            json!({
                "inlineData": {
                    "mimeType": mime_type,
                    "data": clean_base64,
                }
            }),
            None,
        )
    } else {
        let uploaded = upload_and_wait_gemini_file(
            &client,
            base,
            &api_key,
            &req.filename,
            &mime_type,
            decoded_bytes,
            poll_interval,
        )
        .await?;
        let part = json!({
            "fileData": {
                "mimeType": mime_type,
                "fileUri": uploaded.uri,
            }
        });
        (part, Some(uploaded.name))
    };

    let generate_result = call_gemini_generate_content(
        &client,
        base,
        &api_key,
        &model,
        &prompt,
        media_part,
        req.enforce_accessibility,
        &req.filename,
    )
    .await;

    // Best-effort cleanup of uploaded Gemini file regardless of generateContent outcome.
    if let Some(file_name) = uploaded_file_name {
        let _ = delete_gemini_file(&client, base, &api_key, &file_name).await;
    }

    generate_result
}

struct UploadedGeminiFile {
    name: String,
    uri: String,
}

async fn upload_and_wait_gemini_file(
    client: &Client,
    base_url: &str,
    api_key: &str,
    filename: &str,
    mime_type: &str,
    bytes: Vec<u8>,
    poll_interval: Duration,
) -> Result<UploadedGeminiFile, (StatusCode, String)> {
    let display_name = if filename.trim().is_empty() {
        "teach-recording"
    } else {
        filename.trim()
    };
    let num_bytes = bytes.len();

    // Step 1: Initiate resumable upload session.
    let start_url = format!("{base_url}/upload/v1beta/files");
    let start_resp = client
        .post(&start_url)
        .header("x-goog-api-key", api_key)
        .header("X-Goog-Upload-Protocol", "resumable")
        .header("X-Goog-Upload-Command", "start")
        .header("X-Goog-Upload-Header-Content-Length", num_bytes.to_string())
        .header("X-Goog-Upload-Header-Content-Type", mime_type)
        .json(&json!({
            "file": {
                "display_name": display_name
            }
        }))
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Failed to start Gemini file upload: {e}"),
            )
        })?;

    if !start_resp.status().is_success() {
        let status = start_resp.status();
        let body = start_resp.text().await.unwrap_or_default();
        return Err(map_gemini_http_error(status, &body, "start file upload"));
    }

    let raw_upload_url = start_resp
        .headers()
        .get("x-goog-upload-url")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                StatusCode::BAD_GATEWAY,
                "Gemini resumable upload did not return an upload URL header.".to_string(),
            )
        })?
        .to_string();

    let upload_url = if raw_upload_url.starts_with("http://") || raw_upload_url.starts_with("https://")
    {
        raw_upload_url
    } else {
        format!("{base_url}/{}", raw_upload_url.trim_start_matches('/'))
    };

    // Step 2: Upload raw bytes and finalize.
    let upload_resp = client
        .post(&upload_url)
        .header("x-goog-api-key", api_key)
        .header("Content-Length", num_bytes.to_string())
        .header("X-Goog-Upload-Offset", "0")
        .header("X-Goog-Upload-Command", "upload, finalize")
        .header("Content-Type", mime_type)
        .body(bytes)
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Failed to upload media bytes to Gemini: {e}"),
            )
        })?;

    if !upload_resp.status().is_success() {
        let status = upload_resp.status();
        let body = upload_resp.text().await.unwrap_or_default();
        return Err(map_gemini_http_error(status, &body, "upload media file"));
    }

    let upload_json: Value = upload_resp.json().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Invalid JSON from Gemini file upload: {e}"),
        )
    })?;

    let (file_name, mut file_uri, mut state) = extract_file_metadata(&upload_json).ok_or_else(|| {
        (
            StatusCode::BAD_GATEWAY,
            "Gemini file upload response missing file name or URI.".to_string(),
        )
    })?;

    // Step 3: Poll until ACTIVE.
    let file_resource_path = normalize_file_resource_path(&file_name);
    let poll_url = format!("{base_url}/v1beta/{file_resource_path}");
    let max_polls = 30;
    let mut polls = 0;

    while !state.eq_ignore_ascii_case("ACTIVE") {
        if state.eq_ignore_ascii_case("FAILED") {
            let _ = delete_gemini_file(client, base_url, api_key, &file_name).await;
            return Err((
                StatusCode::BAD_GATEWAY,
                "Gemini failed to process the uploaded media file.".to_string(),
            ));
        }
        if polls >= max_polls {
            let _ = delete_gemini_file(client, base_url, api_key, &file_name).await;
            return Err((
                StatusCode::GATEWAY_TIMEOUT,
                "Timed out waiting for Gemini to finish processing the uploaded recording."
                    .to_string(),
            ));
        }

        tokio::time::sleep(poll_interval).await;
        polls += 1;

        let poll_resp = client
            .get(&poll_url)
            .header("x-goog-api-key", api_key)
            .send()
            .await
            .map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("Failed polling Gemini file status: {e}"),
                )
            })?;

        if !poll_resp.status().is_success() {
            let status = poll_resp.status();
            let body = poll_resp.text().await.unwrap_or_default();
            return Err(map_gemini_http_error(status, &body, "poll file status"));
        }

        let poll_json: Value = poll_resp.json().await.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Invalid JSON polling Gemini file status: {e}"),
            )
        })?;

        if let Some((_, next_uri, next_state)) = extract_file_metadata(&poll_json) {
            if !next_uri.is_empty() {
                file_uri = next_uri;
            }
            state = next_state;
        } else {
            state = "ACTIVE".to_string();
        }
    }

    Ok(UploadedGeminiFile {
        name: file_name,
        uri: file_uri,
    })
}

fn extract_file_metadata(val: &Value) -> Option<(String, String, String)> {
    let file_obj = val.get("file").unwrap_or(val);
    let name = file_obj.get("name")?.as_str()?.trim().to_string();
    let uri = file_obj
        .get("uri")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let state = file_obj
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("ACTIVE")
        .trim()
        .to_string();

    if name.is_empty() || uri.is_empty() {
        return None;
    }
    Some((name, uri, state))
}

fn normalize_file_resource_path(file_name: &str) -> String {
    let trimmed = file_name.trim().trim_start_matches('/');
    if let Some(rest) = trimmed.strip_prefix("v1beta/") {
        rest.to_string()
    } else if trimmed.starts_with("files/") {
        trimmed.to_string()
    } else {
        format!("files/{trimmed}")
    }
}

async fn delete_gemini_file(
    client: &Client,
    base_url: &str,
    api_key: &str,
    file_name: &str,
) -> Result<(), ()> {
    let resource_path = normalize_file_resource_path(file_name);
    let delete_url = format!("{base_url}/v1beta/{resource_path}");
    let _ = client
        .delete(&delete_url)
        .header("x-goog-api-key", api_key)
        .send()
        .await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn call_gemini_generate_content(
    client: &Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    prompt: &str,
    media_part: Value,
    enforce_accessibility: bool,
    filename: &str,
) -> Result<AnalyzeTeachMediaResponse, (StatusCode, String)> {
    let clean_model = model.trim().trim_start_matches("models/");
    let url = format!("{base_url}/v1beta/models/{clean_model}:generateContent");

    let body = json!({
        "contents": [
            {
                "role": "user",
                "parts": [
                    media_part,
                    { "text": prompt }
                ]
            }
        ],
        "generationConfig": {
            "responseMimeType": "application/json",
            "temperature": 0.2
        }
    });

    let resp = client
        .post(&url)
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Failed to call Gemini API: {e}"),
            )
        })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = resp.text().await.unwrap_or_default();
        return Err(map_gemini_http_error(status, &err_body, "analyze recording"));
    }

    let resp_json: Value = resp.json().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Invalid JSON returned by Gemini API: {e}"),
        )
    })?;

    let raw_text = extract_candidate_text(&resp_json).ok_or_else(|| {
        (
            StatusCode::BAD_GATEWAY,
            "Gemini returned an empty response with no extracted workflow steps.".to_string(),
        )
    })?;

    let cleaned_json = strip_markdown_json_fence(&raw_text);
    let parsed: GeminiExtractedPayload = serde_json::from_str(cleaned_json).map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("Could not parse Gemini workflow JSON: {e}"),
        )
    })?;

    let steps: Vec<ExtractedTeachStep> = parsed
        .steps
        .into_iter()
        .filter_map(|s| {
            let instruction = s.instruction.trim().to_string();
            if instruction.is_empty() {
                return None;
            }
            Some(ExtractedTeachStep {
                instruction,
                requires_approval: s.requires_approval,
                approval_reason: non_empty_trimmed(s.approval_reason.as_deref()),
                accessibility_target: non_empty_trimmed(s.accessibility_target.as_deref()),
            })
        })
        .collect();

    if steps.is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "Gemini could not identify any actionable steps in this recording. Try adding a short context note or recording with narration."
                .to_string(),
        ));
    }

    let fallback_name = filename
        .rsplit('/')
        .next()
        .unwrap_or(filename)
        .split('.')
        .next()
        .unwrap_or("Recorded Workflow")
        .trim();

    let name = if parsed.name.trim().is_empty() {
        if fallback_name.is_empty() {
            "Recorded Workflow".to_string()
        } else {
            fallback_name.to_string()
        }
    } else {
        parsed.name.trim().to_string()
    };

    let description = parsed.description.trim().to_string();
    let summary = if parsed.summary.trim().is_empty() {
        format!(
            "Extracted {} step{} from {}.",
            steps.len(),
            if steps.len() == 1 { "" } else { "s" },
            if filename.trim().is_empty() {
                "recording"
            } else {
                filename.trim()
            }
        )
    } else {
        parsed.summary.trim().to_string()
    };

    let suggested_schedule_label = non_empty_trimmed(parsed.suggested_schedule_label.as_deref());
    let suggested_interval_minutes = parsed.suggested_interval_minutes.filter(|&m| m > 0);

    Ok(AnalyzeTeachMediaResponse {
        name,
        description,
        steps,
        suggested_schedule_label,
        suggested_interval_minutes,
        enforce_accessibility,
        model_used: clean_model.to_string(),
        summary,
    })
}

fn extract_candidate_text(resp_json: &Value) -> Option<String> {
    let parts = resp_json
        .get("candidates")?
        .as_array()?
        .first()?
        .get("content")?
        .get("parts")?
        .as_array()?;

    let mut combined = String::new();
    for part in parts {
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            combined.push_str(text);
        }
    }
    let trimmed = combined.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn strip_markdown_json_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(without_open) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
    {
        if let Some(without_close) = without_open.trim().strip_suffix("```") {
            return without_close.trim();
        }
    }
    trimmed
}

fn map_gemini_http_error(
    status: reqwest::StatusCode,
    body: &str,
    action: &str,
) -> (StatusCode, String) {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            v.get("error")
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            let trimmed = body.trim();
            if trimmed.len() > 280 {
                format!("{}...", &trimmed[..280])
            } else {
                trimmed.to_string()
            }
        });

    let mapped_status = match status.as_u16() {
        400 => StatusCode::BAD_REQUEST,
        401 | 403 => StatusCode::UNAUTHORIZED,
        429 => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_GATEWAY,
    };

    let msg = if status.as_u16() == 401 || status.as_u16() == 403 {
        format!(
            "Gemini API authentication failed while attempting to {action}: {}",
            if detail.is_empty() {
                "check your Gemini API key".to_string()
            } else {
                detail
            }
        )
    } else if detail.is_empty() {
        format!("Gemini API returned HTTP {} while attempting to {action}.", status.as_u16())
    } else {
        format!("Gemini API error ({}): {}", status.as_u16(), detail)
    };

    (mapped_status, msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Bytes,
        extract::State,
        http::{HeaderMap, HeaderValue},
        response::IntoResponse,
        routing::{delete, get, post},
        Json, Router,
    };
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_normalize_media_mime_and_extension_fallback() {
        assert_eq!(
            normalize_media_mime("video/webm;codecs=vp9,opus", "rec.webm").unwrap(),
            "video/webm"
        );
        assert_eq!(
            normalize_media_mime("audio/x-m4a", "voice.m4a").unwrap(),
            "audio/mp4"
        );
        assert_eq!(
            normalize_media_mime("application/octet-stream", "demo.mov").unwrap(),
            "video/quicktime"
        );
        assert_eq!(
            normalize_media_mime("", "walkthrough.ogg").unwrap(),
            "audio/ogg"
        );

        let err = normalize_media_mime("image/png", "screenshot.png").unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("Unsupported media format"));
    }

    #[test]
    fn test_format_steps_for_skill_with_approvals_targets_and_a11y() {
        let steps = vec![
            ExtractedTeachStep {
                instruction: "Open the inbox and filter by unread messages".to_string(),
                requires_approval: false,
                approval_reason: None,
                accessibility_target: Some(r#"role="button" label="Unread""#.to_string()),
            },
            ExtractedTeachStep {
                instruction: "Send the summary email to the team".to_string(),
                requires_approval: true,
                approval_reason: Some("External email sent to team members".to_string()),
                accessibility_target: Some(r#"role="button" label="Send""#.to_string()),
            },
            ExtractedTeachStep {
                instruction: "Archive resolved threads".to_string(),
                requires_approval: true,
                approval_reason: None,
                accessibility_target: None,
            },
        ];

        let with_a11y = format_steps_for_skill(&steps, true);
        assert_eq!(with_a11y.len(), 4);
        assert_eq!(
            with_a11y[0],
            r#"Open the inbox and filter by unread messages [Target: role="button" label="Unread"]"#
        );
        assert_eq!(
            with_a11y[1],
            r#"[APPROVAL REQUIRED: External email sent to team members] Send the summary email to the team [Target: role="button" label="Send"]"#
        );
        assert_eq!(with_a11y[2], "[APPROVAL REQUIRED] Archive resolved threads");
        assert_eq!(with_a11y[3], ACCESSIBILITY_FIRST_DIRECTIVE);

        let without_a11y = format_steps_for_skill(&steps, false);
        assert_eq!(without_a11y.len(), 3);
        assert!(!without_a11y
            .iter()
            .any(|s| s.contains("Accessibility-First UI Rule")));
    }

    #[tokio::test]
    async fn test_missing_api_key_returns_actionable_400() {
        let req = AnalyzeTeachMediaReq {
            filename: "demo.mp4".to_string(),
            mime_type: "video/mp4".to_string(),
            base64_data: BASE64.encode(b"fake-mp4-bytes"),
            hint: None,
            api_key: None,
            model: None,
            enforce_accessibility: true,
        };

        let err = analyze_teach_media_internal(
            req,
            None,
            None,
            None,
            None,
            "http://127.0.0.1:1",
            INLINE_MEDIA_LIMIT_BYTES,
            Duration::from_millis(5),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("GEMINI_API_KEY"));
        assert!(err.1.contains("Settings"));
    }

    #[tokio::test]
    async fn test_invalid_base64_returns_400() {
        let req = AnalyzeTeachMediaReq {
            filename: "demo.webm".to_string(),
            mime_type: "video/webm".to_string(),
            base64_data: "!!!not-valid-base64!!!".to_string(),
            hint: None,
            api_key: Some("test-key".to_string()),
            model: None,
            enforce_accessibility: true,
        };

        let err = analyze_teach_media_internal(
            req,
            None,
            None,
            None,
            None,
            "http://127.0.0.1:1",
            INLINE_MEDIA_LIMIT_BYTES,
            Duration::from_millis(5),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("Invalid base64"));
    }

    #[derive(Default)]
    struct MockInlineState {
        last_api_key: Mutex<Option<String>>,
        last_body: Mutex<Option<Value>>,
    }

    #[tokio::test]
    async fn test_inline_multimodal_analysis_against_mock_server() {
        let state = Arc::new(MockInlineState::default());

        let app = Router::new()
            .route(
                "/v1beta/models/gemini-2.5-pro:generateContent",
                post(
                    |State(st): State<Arc<MockInlineState>>,
                     headers: HeaderMap,
                     Json(body): Json<Value>| async move {
                        *st.last_api_key.lock().unwrap() = headers
                            .get("x-goog-api-key")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        *st.last_body.lock().unwrap() = Some(body);

                        let payload = r#"```json
{
  "name": "Morning Triage Routine",
  "description": "Review overnight GitHub issues and draft replies.",
  "summary": "User opens Issues tab, filters urgent bugs, and drafts a response.",
  "steps": [
    {
      "instruction": "Open the Issues tab and filter by label:urgent",
      "requires_approval": false,
      "approval_reason": null,
      "accessibility_target": "role=\"tab\" label=\"Issues\""
    },
    {
      "instruction": "Post a triage status reply on the top urgent issue",
      "requires_approval": true,
      "approval_reason": "Posts a public GitHub comment",
      "accessibility_target": "role=\"button\" label=\"Comment\""
    }
  ],
  "suggested_schedule_label": "Weekdays at 9:00 AM",
  "suggested_interval_minutes": 1440
}
```"#;

                        Json(json!({
                            "candidates": [
                                {
                                    "content": {
                                        "parts": [
                                            { "text": payload }
                                        ]
                                    }
                                }
                            ]
                        }))
                    },
                ),
            )
            .with_state(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let sample_bytes = b"simulated-webm-video-data";
        let req = AnalyzeTeachMediaReq {
            filename: "triage-demo.webm".to_string(),
            mime_type: "video/webm;codecs=vp9,opus".to_string(),
            base64_data: format!("data:video/webm;base64,{}", BASE64.encode(sample_bytes)),
            hint: Some("Ask before posting public comments".to_string()),
            api_key: None,
            model: None,
            enforce_accessibility: true,
        };

        let res = analyze_teach_media_internal(
            req,
            Some("configured-secret-key"),
            None,
            None,
            None,
            &format!("http://{addr}"),
            INLINE_MEDIA_LIMIT_BYTES,
            Duration::from_millis(5),
        )
        .await
        .expect("inline analysis should succeed");

        assert_eq!(
            state.last_api_key.lock().unwrap().as_deref(),
            Some("configured-secret-key")
        );

        let sent_body = state.last_body.lock().unwrap().clone().unwrap();
        assert_eq!(
            sent_body["generationConfig"]["responseMimeType"],
            "application/json"
        );
        assert_eq!(
            sent_body["contents"][0]["parts"][0]["inlineData"]["mimeType"],
            "video/webm"
        );
        assert_eq!(
            sent_body["contents"][0]["parts"][0]["inlineData"]["data"],
            BASE64.encode(sample_bytes)
        );
        let sent_prompt = sent_body["contents"][0]["parts"][1]["text"]
            .as_str()
            .unwrap();
        assert!(sent_prompt.contains("ACCESSIBILITY-FIRST UI INTERACTION"));
        assert!(sent_prompt.contains("Ask before posting public comments"));

        assert_eq!(res.name, "Morning Triage Routine");
        assert_eq!(res.model_used, "gemini-2.5-pro");
        assert!(res.enforce_accessibility);
        assert_eq!(res.steps.len(), 2);
        assert!(!res.steps[0].requires_approval);
        assert!(res.steps[1].requires_approval);
        assert_eq!(
            res.steps[1].approval_reason.as_deref(),
            Some("Posts a public GitHub comment")
        );
        assert_eq!(
            res.suggested_schedule_label.as_deref(),
            Some("Weekdays at 9:00 AM")
        );
        assert_eq!(res.suggested_interval_minutes, Some(1440));

        let formatted = format_steps_for_skill(&res.steps, res.enforce_accessibility);
        assert_eq!(formatted.len(), 3);
        assert!(formatted[1].starts_with("[APPROVAL REQUIRED: Posts a public GitHub comment]"));
        assert_eq!(formatted[2], ACCESSIBILITY_FIRST_DIRECTIVE);
    }

    #[derive(Default)]
    struct MockFilesApiState {
        started: Mutex<bool>,
        uploaded_len: Mutex<usize>,
        poll_count: Mutex<usize>,
        generate_file_uri: Mutex<Option<String>>,
        deleted: Mutex<bool>,
    }

    #[tokio::test]
    async fn test_files_api_resumable_upload_poll_and_delete_flow() {
        let state = Arc::new(MockFilesApiState::default());

        let app = Router::new()
            .route(
                "/upload/v1beta/files",
                post(|State(st): State<Arc<MockFilesApiState>>| async move {
                    *st.started.lock().unwrap() = true;
                    let mut headers = HeaderMap::new();
                    headers.insert(
                        "x-goog-upload-url",
                        HeaderValue::from_static("/upload-session/abc123"),
                    );
                    (StatusCode::OK, headers, "")
                }),
            )
            .route(
                "/upload-session/abc123",
                post(
                    |State(st): State<Arc<MockFilesApiState>>, body: Bytes| async move {
                        *st.uploaded_len.lock().unwrap() = body.len();
                        Json(json!({
                            "file": {
                                "name": "files/test-vid-99",
                                "uri": "https://generativelanguage.googleapis.com/v1beta/files/test-vid-99",
                                "state": "PROCESSING"
                            }
                        }))
                    },
                ),
            )
            .route(
                "/v1beta/files/test-vid-99",
                get(|State(st): State<Arc<MockFilesApiState>>| async move {
                    let mut count = st.poll_count.lock().unwrap();
                    *count += 1;
                    let file_state = if *count >= 2 { "ACTIVE" } else { "PROCESSING" };
                    Json(json!({
                        "name": "files/test-vid-99",
                        "uri": "https://generativelanguage.googleapis.com/v1beta/files/test-vid-99",
                        "state": file_state
                    }))
                }),
            )
            .route(
                "/v1beta/files/test-vid-99",
                delete(|State(st): State<Arc<MockFilesApiState>>| async move {
                    *st.deleted.lock().unwrap() = true;
                    StatusCode::OK.into_response()
                }),
            )
            .route(
                "/v1beta/models/gemini-2.5-flash:generateContent",
                post(
                    |State(st): State<Arc<MockFilesApiState>>, Json(body): Json<Value>| async move {
                        *st.generate_file_uri.lock().unwrap() = body["contents"][0]["parts"][0]
                            ["fileData"]["fileUri"]
                            .as_str()
                            .map(str::to_string);

                        Json(json!({
                            "candidates": [
                                {
                                    "content": {
                                        "parts": [
                                            {
                                                "text": json!({
                                                    "name": "Weekly Expense Export",
                                                    "description": "Export receipts from accounting portal.",
                                                    "summary": "Recorded audio walkthrough of weekly export.",
                                                    "steps": [
                                                        {
                                                            "instruction": "Download CSV export for the past 7 days",
                                                            "requires_approval": false,
                                                            "approval_reason": null,
                                                            "accessibility_target": "role=\"button\" label=\"Export CSV\""
                                                        }
                                                    ],
                                                    "suggested_schedule_label": "Fridays at 5:00 PM",
                                                    "suggested_interval_minutes": 10080
                                                }).to_string()
                                            }
                                        ]
                                    }
                                }
                            ]
                        }))
                    },
                ),
            )
            .with_state(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let payload_bytes = vec![42u8; 64];
        let req = AnalyzeTeachMediaReq {
            filename: "long-walkthrough.mp4".to_string(),
            mime_type: "video/mp4".to_string(),
            base64_data: BASE64.encode(&payload_bytes),
            hint: None,
            api_key: Some("req-override-key".to_string()),
            model: Some("gemini-2.5-flash".to_string()),
            enforce_accessibility: false,
        };

        // Trigger Files API path with a small inline limit (16 bytes < 64 bytes)
        let res = analyze_teach_media_internal(
            req,
            None,
            None,
            None,
            None,
            &format!("http://{addr}"),
            16,
            Duration::from_millis(5),
        )
        .await
        .expect("files API flow should succeed");

        assert!(*state.started.lock().unwrap());
        assert_eq!(*state.uploaded_len.lock().unwrap(), 64);
        assert_eq!(*state.poll_count.lock().unwrap(), 2);
        assert_eq!(
            state.generate_file_uri.lock().unwrap().as_deref(),
            Some("https://generativelanguage.googleapis.com/v1beta/files/test-vid-99")
        );
        assert!(*state.deleted.lock().unwrap());

        assert_eq!(res.name, "Weekly Expense Export");
        assert_eq!(res.model_used, "gemini-2.5-flash");
        assert!(!res.enforce_accessibility);
        assert_eq!(res.suggested_interval_minutes, Some(10080));
    }

    #[tokio::test]
    async fn test_upstream_auth_error_is_mapped_cleanly() {
        let app = Router::new().route(
            "/v1beta/models/gemini-2.5-pro:generateContent",
            post(|| async {
                (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": {
                            "code": 403,
                            "message": "API key not valid. Please pass a valid API key."
                        }
                    })),
                )
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let req = AnalyzeTeachMediaReq {
            filename: "clip.mp3".to_string(),
            mime_type: "audio/mpeg".to_string(),
            base64_data: BASE64.encode(b"audio-bytes"),
            hint: None,
            api_key: Some("bad-key".to_string()),
            model: None,
            enforce_accessibility: true,
        };

        let err = analyze_teach_media_internal(
            req,
            None,
            None,
            None,
            None,
            &format!("http://{addr}"),
            INLINE_MEDIA_LIMIT_BYTES,
            Duration::from_millis(5),
        )
        .await
        .unwrap_err();

        assert_eq!(err.0, StatusCode::UNAUTHORIZED);
        assert!(err.1.contains("API key not valid"));
    }
}
