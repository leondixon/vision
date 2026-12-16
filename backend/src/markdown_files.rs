use crate::db::Database;
use crate::git_diff;
use crate::models::{
    ChatMarkdownFile, ChatMarkdownFilesResponse, FileViewerContent, MarkdownFileContent,
    ToolCallRecord,
};
use chrono::{DateTime, Utc};
use ring::digest::{Context, SHA256};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tokio::io::AsyncReadExt;

pub const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_TEXT_PREVIEW_BYTES: u64 = 512 * 1024;
pub const MAX_RAW_SERVE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_HASH_BYTES_FOR_BINARY: u64 = 16 * 1024 * 1024;
const MAX_UNTRACKED_WALK_FILES: usize = 500;
const MAX_UNTRACKED_WALK_DEPTH: usize = 8;

#[derive(Debug)]
pub enum ReadMarkdownError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    PayloadTooLarge(String),
    Internal(String),
}

pub fn is_markdown_extension(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdx")
}

/// Returns true for internal agent/skill instruction markdown files (e.g. `SKILL.md`, `AGENTS.md`,
/// `AGENT.md`, `CLAUDE.md`, or files under `.agents/`, `.claude/`, `.gemini/`, etc.) that should
/// not be auto-listed as chat docs when merely read or referenced.
pub fn is_internal_agent_markdown_path(path: &Path) -> bool {
    let segments: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let Some(base) = segments.last() else {
        return false;
    };

    if matches!(
        base.as_str(),
        "skill.md"
            | "skills.md"
            | "agent.md"
            | "agents.md"
            | "claude.md"
            | "claude.local.md"
            | "gemini.md"
            | "cursor.md"
            | "copilot.md"
            | "copilot-instructions.md"
            | "instructions.md"
    ) {
        return true;
    }

    for i in 0..segments.len().saturating_sub(1) {
        let seg = segments[i].as_str();
        if matches!(
            seg,
            ".agents"
                | ".claude"
                | ".codex"
                | ".cursor"
                | ".gemini"
                | ".opencode"
                | ".windsurf"
                | ".clankers"
        ) {
            return true;
        }
        if seg == ".github"
            && i + 1 < segments.len().saturating_sub(1)
            && matches!(
                segments[i + 1].as_str(),
                "instructions" | "skills" | "agents" | "prompts"
            )
        {
            return true;
        }
    }

    false
}

pub fn is_allowed_external_extension(path: &str) -> bool {
    is_markdown_extension(path) || path.trim().to_ascii_lowercase().ends_with(".txt")
}

fn matches_extension(path: &str, include_txt: bool) -> bool {
    if include_txt {
        is_allowed_external_extension(path)
    } else {
        is_markdown_extension(path)
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn percent_decode(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).to_string())
}

fn strip_line_suffix(s: &str) -> &str {
    // Strip trailing `:12`, `:12-20`, `:12:5` when the base looks like a file path.
    if let Some((base, rest)) = s.rsplit_once(':') {
        let is_line_spec = !rest.is_empty()
            && rest.as_bytes()[0].is_ascii_digit()
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || c == '-' || c == ':');
        if is_line_spec {
            // Handle double colon like `file.rs:12:5`
            let candidate = strip_line_suffix(base);
            let looks_like_file = candidate.len() > 1
                && (candidate.contains('.') || candidate.contains('/') || candidate.contains('\\'));
            if looks_like_file {
                return candidate;
            }
        }
    }
    s
}

pub fn percent_encode_query_param(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        let is_unreserved =
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/');
        if is_unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Blocks secrets, private keys, and sensitive OS/account credential files from being served.
pub fn is_sensitive_file_path(path: &Path) -> bool {
    let lower_full = path.to_string_lossy().to_ascii_lowercase();
    if matches!(
        lower_full.as_str(),
        "/etc/passwd"
            | "/etc/shadow"
            | "/etc/sudoers"
            | "/etc/master.passwd"
            | "/private/etc/passwd"
            | "/private/etc/shadow"
            | "/private/etc/sudoers"
            | "/private/etc/master.passwd"
    ) {
        return true;
    }

    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            let s = seg.to_string_lossy().to_ascii_lowercase();
            if matches!(s.as_str(), ".ssh" | ".gnupg" | ".aws" | ".kube") {
                return true;
            }
        }
    }

    let Some(name_os) = path.file_name() else {
        return false;
    };
    let name = name_os.to_string_lossy().to_ascii_lowercase();

    if name == ".env" || name.starts_with(".env.") {
        let allowed_example = matches!(
            name.as_str(),
            ".env.example" | ".env.sample" | ".env.template" | ".env.dist"
        );
        if !allowed_example {
            return true;
        }
    }

    if matches!(
        name.as_str(),
        "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | "authorized_keys"
            | "known_hosts"
            | ".netrc"
            | ".npmrc"
            | ".pypirc"
            | "credentials"
            | "credentials.json"
            | "service-account.json"
            | "secrets.json"
            | "secrets.yaml"
            | "secrets.yml"
            | ".htpasswd"
    ) {
        return true;
    }

    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let ext_lower = ext.to_ascii_lowercase();
        if matches!(
            ext_lower.as_str(),
            "pem" | "key" | "p12" | "pfx" | "jks" | "keystore" | "kdbx"
        ) {
            return true;
        }
    }

    false
}

/// Returns `(viewer_kind, mime)` for a path based on extension and well-known basenames.
/// Returns `("unknown", "application/octet-stream")` when unrecognized so callers can sniff UTF-8.
pub fn classify_file_kind_and_mime(path: &Path) -> (&'static str, &'static str) {
    let base = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    if base == "dockerfile" || base.starts_with("dockerfile.") {
        return ("code", "text/x-dockerfile; charset=utf-8");
    }
    if matches!(
        base.as_str(),
        "makefile"
            | "gnumakefile"
            | "justfile"
            | "procfile"
            | "gemfile"
            | "rakefile"
            | "brewfile"
            | "vagrantfile"
            | "cmakelists.txt"
    ) {
        return ("code", "text/plain; charset=utf-8");
    }
    if matches!(
        base.as_str(),
        "license"
            | "licence"
            | "readme"
            | "changelog"
            | "authors"
            | "notice"
            | "codeowners"
            | ".gitignore"
            | ".gitattributes"
            | ".dockerignore"
            | ".editorconfig"
            | ".prettierrc"
            | ".eslintrc"
            | ".babelrc"
            | ".browserslistrc"
            | ".nvmrc"
            | ".env.example"
            | ".env.sample"
            | ".env.template"
            | ".env.dist"
    ) {
        return ("text", "text/plain; charset=utf-8");
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    match ext.as_deref() {
        // Markdown
        Some("md" | "markdown" | "mdx") => ("markdown", "text/markdown; charset=utf-8"),

        // Structured data
        Some("json" | "geojson" | "webmanifest" | "jsonc") => {
            ("json", "application/json; charset=utf-8")
        }
        Some("jsonl" | "ndjson") => ("json", "application/x-ndjson; charset=utf-8"),
        Some("csv") => ("csv", "text/csv; charset=utf-8"),
        Some("tsv") => ("csv", "text/tab-separated-values; charset=utf-8"),

        // Web previewable formats
        Some("svg") => ("svg", "image/svg+xml"),
        Some("html" | "htm") => ("html", "text/html; charset=utf-8"),

        // PDF
        Some("pdf") => ("pdf", "application/pdf"),

        // Images
        Some("png") => ("image", "image/png"),
        Some("jpg" | "jpeg" | "jfif") => ("image", "image/jpeg"),
        Some("gif") => ("image", "image/gif"),
        Some("webp") => ("image", "image/webp"),
        Some("avif") => ("image", "image/avif"),
        Some("bmp") => ("image", "image/bmp"),
        Some("ico") => ("image", "image/x-icon"),
        Some("tif" | "tiff") => ("image", "image/tiff"),

        // Video
        Some("mp4" | "m4v") => ("video", "video/mp4"),
        Some("webm") => ("video", "video/webm"),
        Some("mov") => ("video", "video/quicktime"),
        Some("ogv") => ("video", "video/ogg"),
        Some("mkv") => ("video", "video/x-matroska"),

        // Audio
        Some("mp3") => ("audio", "audio/mpeg"),
        Some("wav") => ("audio", "audio/wav"),
        Some("ogg" | "oga") => ("audio", "audio/ogg"),
        Some("m4a") => ("audio", "audio/mp4"),
        Some("flac") => ("audio", "audio/flac"),
        Some("aac") => ("audio", "audio/aac"),
        Some("opus") => ("audio", "audio/opus"),
        Some("weba") => ("audio", "audio/webm"),
        Some("aiff" | "aif") => ("audio", "audio/aiff"),

        // Fonts
        Some("woff2") => ("font", "font/woff2"),
        Some("woff") => ("font", "font/woff"),
        Some("ttf") => ("font", "font/ttf"),
        Some("otf") => ("font", "font/otf"),

        // Code & config
        Some("rs") => ("code", "text/x-rust; charset=utf-8"),
        Some("ts" | "mts" | "cts" | "tsx") => ("code", "text/typescript; charset=utf-8"),
        Some("js" | "mjs" | "cjs" | "jsx") => ("code", "text/javascript; charset=utf-8"),
        Some("svelte" | "vue" | "astro") => ("code", "text/plain; charset=utf-8"),
        Some("css") => ("code", "text/css; charset=utf-8"),
        Some("scss" | "sass" | "less") => ("code", "text/plain; charset=utf-8"),
        Some("xml" | "xhtml" | "plist" | "xsl" | "xsd") => ("code", "application/xml; charset=utf-8"),
        Some("yaml" | "yml") => ("code", "text/yaml; charset=utf-8"),
        Some("toml") => ("code", "application/toml; charset=utf-8"),
        Some(
            "py" | "pyi" | "go" | "java" | "kt" | "kts" | "swift" | "c" | "h" | "cpp" | "cc"
            | "cxx" | "hpp" | "hh" | "cs" | "rb" | "rake" | "php" | "sh" | "bash" | "zsh"
            | "fish" | "ps1" | "sql" | "graphql" | "gql" | "ini" | "cfg" | "conf" | "properties"
            | "tf" | "tfvars" | "hcl" | "lua" | "r" | "scala" | "ex" | "exs" | "erl" | "zig"
            | "dart" | "gradle" | "cmake" | "nix" | "proto" | "prisma" | "diff" | "patch"
            | "pl" | "pm" | "tex" | "hs" | "clj" | "cljs" | "groovy" | "dockerfile" | "mk"
            | "make" | "nginx" | "vim" | "wat",
        ) => ("code", "text/plain; charset=utf-8"),

        // Plain text & logs
        Some("txt" | "log" | "out" | "rst" | "adoc" | "org" | "lock" | "sum" | "mod") => {
            ("text", "text/plain; charset=utf-8")
        }

        // Known binary types
        Some("zip") => ("binary", "application/zip"),
        Some("gz" | "tgz") => ("binary", "application/gzip"),
        Some("tar") => ("binary", "application/x-tar"),
        Some("7z") => ("binary", "application/x-7z-compressed"),
        Some("rar") => ("binary", "application/vnd.rar"),
        Some("wasm") => ("binary", "application/wasm"),
        Some("sqlite" | "sqlite3" | "db") => ("binary", "application/vnd.sqlite3"),
        Some("doc") => ("binary", "application/msword"),
        Some("docx") => (
            "binary",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        Some("xls") => ("binary", "application/vnd.ms-excel"),
        Some("xlsx") => (
            "binary",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        Some("ppt") => ("binary", "application/vnd.ms-powerpoint"),
        Some("pptx") => (
            "binary",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        Some("dmg" | "pkg" | "exe" | "dll" | "so" | "dylib" | "o" | "a" | "bin" | "pyc" | "class" | "jar") => {
            ("binary", "application/octet-stream")
        }

        _ => ("unknown", "application/octet-stream"),
    }
}

pub fn is_text_viewer_kind(kind: &str) -> bool {
    matches!(
        kind,
        "markdown" | "code" | "text" | "json" | "csv" | "svg" | "html"
    )
}

pub fn clean_raw_file_path(raw: &str) -> String {
    clean_raw_file_path_inner(raw, false)
}

fn clean_raw_file_path_inner(raw: &str, decode_non_uri_percent: bool) -> String {
    let mut s = raw.trim();
    // Strip wrapping quotes, backticks, or angle brackets
    loop {
        let trimmed = s
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .or_else(|| s.strip_prefix('`').and_then(|v| v.strip_suffix('`')))
            .or_else(|| s.strip_prefix('<').and_then(|v| v.strip_suffix('>')));
        match trimmed {
            Some(inner) => s = inner.trim(),
            None => break,
        }
    }

    // Strip file:// scheme (remember whether this was a URI so we only percent-decode URIs,
    // avoiding double-decoding Axum Query params for files literally named `a%20b.md`).
    let mut is_file_uri = false;
    if s.starts_with("file://localhost/") {
        s = &s["file://localhost".len()..];
        is_file_uri = true;
    } else if s.starts_with("file:///") {
        s = &s["file://".len()..];
        is_file_uri = true;
    } else if let Some(rest) = s.strip_prefix("file://") {
        s = rest;
        is_file_uri = true;
    }

    // Strip #fragment and ?query
    if let Some((before, _)) = s.split_once('#') {
        s = before;
    }
    if let Some((before, _)) = s.split_once('?') {
        s = before;
    }

    let decoded = if is_file_uri || decode_non_uri_percent {
        percent_decode(s.trim())
    } else {
        s.trim().to_string()
    };
    let without_line = strip_line_suffix(decoded.trim()).trim();

    // Expand leading ~/
    if let Some(rest) = without_line.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest).to_string_lossy().to_string();
        }
    }
    without_line.to_string()
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

fn to_forward_slashes(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            parts.push(seg.to_string_lossy().to_string());
        }
    }
    parts.join("/")
}

fn shorten_home_display(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        let canonical_home = std::fs::canonicalize(&home).unwrap_or(home);
        if let Ok(rel) = path.strip_prefix(&canonical_home) {
            let rel_str = to_forward_slashes(rel);
            if !rel_str.is_empty() {
                return format!("~/{rel_str}");
            }
        }
    }
    path.to_string_lossy().to_string()
}

/// Returns `(canonical_key, display_path, outside_workspace)`.
fn format_path_fields(target: &Path, canonical_workspace: &Path) -> (String, String, bool) {
    if let Ok(rel) = target.strip_prefix(canonical_workspace) {
        let rel_str = to_forward_slashes(rel);
        (rel_str.clone(), rel_str, false)
    } else {
        let abs = target.to_string_lossy().to_string();
        let display = shorten_home_display(target);
        (abs, display, true)
    }
}

fn file_basename(path: &Path, fallback: &str) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            fallback
                .rsplit('/')
                .next()
                .unwrap_or(fallback)
                .to_string()
        })
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    let digest = ctx.finish();
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for b in digest.as_ref() {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

/// Normalizes a document `file_path` into the canonical key convention:
/// workspace-relative forward-slash path for workspace files, or canonical absolute path
/// for files outside the workspace.
pub fn normalize_doc_path_key(workspace_root: &Path, raw_path: &str) -> String {
    let cleaned = clean_raw_file_path(raw_path);
    if cleaned.is_empty() {
        return String::new();
    }
    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| lexical_normalize(workspace_root));
    let candidate = PathBuf::from(&cleaned);
    let joined = if candidate.is_absolute() {
        candidate
    } else {
        canonical_workspace.join(&candidate)
    };
    let resolved = std::fs::canonicalize(&joined).unwrap_or_else(|_| lexical_normalize(&joined));
    format_path_fields(&resolved, &canonical_workspace).0
}

fn source_rank(source: &str) -> u8 {
    match source {
        "generated" => 3,
        "modified" => 2,
        _ => 1,
    }
}

fn source_sort_group(source: &str) -> u8 {
    match source {
        "generated" | "modified" => 0,
        _ => 1,
    }
}

fn is_git_added_or_untracked(status: &str) -> bool {
    let s = status.trim();
    let lower = s.to_ascii_lowercase();
    lower == "added"
        || lower == "untracked"
        || s == "??"
        || s == "?"
        || s.starts_with('A')
        || s.ends_with('A')
}

fn is_git_deleted(status: &str) -> bool {
    let s = status.trim();
    let lower = s.to_ascii_lowercase();
    lower == "deleted" || s == "D" || s == "DD"
}

fn classify_tool_call_source(kind: &str, title: &str) -> &'static str {
    let k = kind.trim().to_ascii_lowercase();
    let t = title.trim().to_ascii_lowercase();

    if matches!(
        k.as_str(),
        "write" | "write_file" | "write_to_file" | "create" | "create_file" | "new_file" | "save"
    ) {
        return "generated";
    }
    if t.contains("write_to_file")
        || t.contains("write_file")
        || t.contains("create_file")
        || t.contains("new_file")
        || t.starts_with("write ")
        || t.starts_with("create ")
    {
        return "generated";
    }

    if matches!(
        k.as_str(),
        "edit"
            | "edit_file"
            | "replace"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "patch"
            | "apply_patch"
            | "modify"
            | "update"
            | "str_replace"
            | "multiedit"
            | "multi_edit"
    ) {
        return "modified";
    }
    if !t.starts_with("read")
        && !t.starts_with("view")
        && (t.contains("edit_file")
            || t.contains("replace_file")
            || t.contains("apply_patch")
            || t.contains("str_replace")
            || t.starts_with("edit ")
            || t.starts_with("modify ")
            || t.starts_with("patch ")
            || t.starts_with("update "))
    {
        return "modified";
    }

    "referenced"
}

fn collect_paths_from_json_value(val: &Value, out: &mut Vec<String>) {
    const KEYS: [&str; 7] = [
        "file_path",
        "path",
        "filePath",
        "abs_path",
        "target_file",
        "TargetFile",
        "Path",
    ];
    let Some(obj) = val.as_object() else {
        return;
    };
    for key in KEYS {
        if let Some(s) = obj.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    for arr_key in ["files", "paths"] {
        if let Some(arr) = obj.get(arr_key).and_then(Value::as_array) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_string());
                    }
                }
            }
        }
    }
    for nested_key in ["args", "arguments", "input"] {
        if let Some(nested) = obj.get(nested_key) {
            if nested.is_object() {
                collect_paths_from_json_value(nested, out);
            }
        }
    }
}

fn extract_tool_call_files(tc: &ToolCallRecord, include_txt: bool) -> Vec<(String, &'static str)> {
    let source = classify_tool_call_source(&tc.kind, &tc.title);
    let mut raw_paths = Vec::new();
    if let Some(ref input) = tc.input {
        collect_paths_from_json_value(input, &mut raw_paths);
    }
    if raw_paths.is_empty() && !tc.title.is_empty() {
        raw_paths.extend(extract_file_refs_from_text(&tc.title, include_txt));
    }
    let mut out = Vec::new();
    for raw in raw_paths {
        let cleaned = clean_raw_file_path(&raw);
        if !cleaned.is_empty() && matches_extension(&cleaned, include_txt) {
            out.push((cleaned, source));
        }
    }
    out
}

fn is_url_like_non_file(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("data:")
        || lower.starts_with("javascript:")
        || lower.starts_with('#')
}

fn strip_token_punctuation(token: &str) -> &str {
    let mut s = token.trim();
    // Trim leading wrappers (preserve `.` for `./` and `../`, `/` for abs, `~` for home)
    while let Some(first) = s.chars().next() {
        if matches!(first, '(' | '[' | '{' | '<' | '"' | '\'' | '`' | '*' | '_') {
            s = &s[first.len_utf8()..];
        } else {
            break;
        }
    }
    // Trim trailing punctuation
    while let Some(last) = s.chars().last() {
        if matches!(
            last,
            ')' | ']' | '}' | '>' | '"' | '\'' | '`' | ',' | ';' | '!' | '?' | '.' | ':' | '*' | '_'
        ) {
            s = &s[..s.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    s
}

/// Extracts candidate file paths (`.md`/`.markdown`/`.mdx`, and optionally `.txt`) from message text.
/// Handles `file://` URLs, markdown links `[label](path)`, inline backticks `` `path` ``, and bare paths.
pub fn extract_file_refs_from_text(content: &str, include_txt: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push_candidate = |raw: &str, decode_percent: bool| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_url_like_non_file(trimmed) {
            return;
        }
        let cleaned = clean_raw_file_path_inner(trimmed, decode_percent);
        if cleaned.is_empty()
            || cleaned.contains('\n')
            || cleaned.contains('\r')
            || !matches_extension(&cleaned, include_txt)
        {
            return;
        }
        if seen.insert(cleaned.clone()) {
            out.push(cleaned);
        }
    };

    let mut in_fence = false;
    let mut fence_char = '`';

    for line in content.lines() {
        let trimmed_line = line.trim_start();
        if !in_fence {
            if trimmed_line.starts_with("```") {
                in_fence = true;
                fence_char = '`';
                continue;
            } else if trimmed_line.starts_with("~~~") {
                in_fence = true;
                fence_char = '~';
                continue;
            }
        } else {
            if (fence_char == '`' && trimmed_line.starts_with("```"))
                || (fence_char == '~' && trimmed_line.starts_with("~~~"))
            {
                in_fence = false;
            }
            continue;
        }

        // 1. Markdown links: `[...](target)`
        let mut rest = line;
        while let Some(idx) = rest.find("](") {
            let after = &rest[idx + 2..];
            // Find closing `)` allowing balanced parentheses inside paths
            let mut depth = 1usize;
            let mut end_idx = None;
            for (ci, ch) in after.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end_idx = Some(ci);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(end) = end_idx {
                let raw_target = after[..end].trim();
                // Handle optional title: `path "title"` or `<path with spaces> "title"`
                let target = if let Some(inner) = raw_target.strip_prefix('<') {
                    inner.split_once('>').map(|(p, _)| p).unwrap_or(raw_target)
                } else {
                    raw_target.split_whitespace().next().unwrap_or("")
                };
                push_candidate(target, true);
                rest = &after[end + 1..];
            } else {
                break;
            }
        }

        // 2. Inline code spans: `` `...` ``
        let mut code_rest = line;
        while let Some(start) = code_rest.find('`') {
            let after_start = &code_rest[start + 1..];
            if let Some(end) = after_start.find('`') {
                let inner = after_start[..end].trim();
                if !inner.is_empty() && !is_url_like_non_file(inner) {
                    push_candidate(inner, false);
                }
                code_rest = &after_start[end + 1..];
            } else {
                break;
            }
        }

        // 3. `file://` URLs directly in the line
        let mut file_rest = line;
        while let Some(idx) = file_rest.find("file://") {
            let after = &file_rest[idx..];
            let end = after
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '`' | ',' | ';')
                })
                .unwrap_or(after.len());
            let url = &after[..end];
            push_candidate(url, true);
            file_rest = &after[end..];
        }

        // 4. Bare path tokens in prose
        for raw_tok in line.split_whitespace() {
            let tok = strip_token_punctuation(raw_tok);
            if tok.is_empty() || is_url_like_non_file(tok) {
                continue;
            }
            // Skip unknown URL schemes like `ssh://` or `ftp://`, but allow `file://`
            if let Some(scheme_idx) = tok.find("://") {
                if !tok[..scheme_idx].eq_ignore_ascii_case("file") {
                    continue;
                }
            }
            push_candidate(tok, false);
        }
    }

    out
}

fn walk_untracked_markdown_dir(
    dir: &Path,
    canonical_workspace: &Path,
    depth: usize,
    out: &mut Vec<PathBuf>,
) {
    if depth > MAX_UNTRACKED_WALK_DEPTH || out.len() >= MAX_UNTRACKED_WALK_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_UNTRACKED_WALK_FILES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            ".git" | "node_modules" | "target" | ".svelte-kit" | "dist" | "build"
        ) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_untracked_markdown_dir(&path, canonical_workspace, depth + 1, out);
        } else if meta.is_file() && is_markdown_extension(&name_str) {
            if let Ok(canon) = std::fs::canonicalize(&path) {
                if canon.starts_with(canonical_workspace) {
                    out.push(canon);
                }
            }
        }
    }
}

struct DiscoveredEntry {
    path: String,
    resolved_path: String,
    display_path: String,
    name: String,
    source: String,
    exists: bool,
    modified_at: Option<String>,
    byte_size: Option<u64>,
    open_comment_count: usize,
    total_comment_count: usize,
    message_id: Option<String>,
}

fn inspect_disk_file(path: &Path) -> (bool, Option<String>, Option<u64>) {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            let modified_at = meta
                .modified()
                .ok()
                .map(|t| DateTime::<Utc>::from(t).to_rfc3339());
            (true, modified_at, Some(meta.len()))
        }
        _ => (false, None, None),
    }
}

fn upsert_discovered(
    map: &mut HashMap<String, DiscoveredEntry>,
    target: &Path,
    canonical_workspace: &Path,
    source: &str,
    message_id: Option<&str>,
    require_exists_if_new: bool,
) {
    let resolved_path_buf = std::fs::canonicalize(target).unwrap_or_else(|_| lexical_normalize(target));
    let (exists, modified_at, byte_size) = inspect_disk_file(&resolved_path_buf);
    let (key, display_path, _outside) = format_path_fields(&resolved_path_buf, canonical_workspace);
    if key.is_empty() {
        return;
    }

    if let Some(existing) = map.get_mut(&key) {
        if source_rank(source) > source_rank(&existing.source) {
            existing.source = source.to_string();
        }
        if let Some(mid) = message_id {
            existing.message_id = Some(mid.to_string());
        }
        if exists && !existing.exists {
            existing.exists = true;
            existing.modified_at = modified_at;
            existing.byte_size = byte_size;
        }
        return;
    }

    if require_exists_if_new && !exists {
        return;
    }

    let name = file_basename(&resolved_path_buf, &key);
    let resolved_path = resolved_path_buf.to_string_lossy().to_string();
    map.insert(
        key.clone(),
        DiscoveredEntry {
            path: key,
            resolved_path,
            display_path,
            name,
            source: source.to_string(),
            exists,
            modified_at,
            byte_size,
            open_comment_count: 0,
            total_comment_count: 0,
            message_id: message_id.map(str::to_string),
        },
    );
}

pub async fn list_chat_markdown_files(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
) -> Result<ChatMarkdownFilesResponse, String> {
    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| lexical_normalize(workspace_root));

    let mut entries: HashMap<String, DiscoveredEntry> = HashMap::new();

    // (a) Git diff for chat workspace
    let diff = git_diff::capture_git_diff(workspace_root).await;
    if diff.available {
        let git_base = diff
            .repo_root
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| workspace_root.to_path_buf());
        for f in &diff.files {
            let raw_rel = f
                .path
                .split_once(" -> ")
                .map(|(_, new_p)| new_p)
                .unwrap_or(f.path.as_str())
                .trim();
            if raw_rel.is_empty() {
                continue;
            }
            let full = git_base.join(raw_rel);
            let added = is_git_added_or_untracked(&f.status);
            if is_git_deleted(&f.status) && !full.is_file() {
                continue;
            }
            if added && full.is_dir() {
                let mut walked = Vec::new();
                walk_untracked_markdown_dir(&full, &canonical_workspace, 0, &mut walked);
                for md_path in walked {
                    upsert_discovered(
                        &mut entries,
                        &md_path,
                        &canonical_workspace,
                        "generated",
                        None,
                        true,
                    );
                }
                continue;
            }
            if !is_markdown_extension(raw_rel) {
                continue;
            }
            // Ensure git entries don't follow symlinks outside the workspace
            if let Ok(canon) = std::fs::canonicalize(&full) {
                if !canon.starts_with(&canonical_workspace) {
                    continue;
                }
                let src = if added { "generated" } else { "modified" };
                upsert_discovered(&mut entries, &canon, &canonical_workspace, src, None, true);
            }
        }
    }

    // (b) & (c) Persisted chat_messages: tool_calls + content references
    let messages = db.list_messages(chat_id)?;
    for msg in &messages {
        // (b) Tool calls
        for tc in &msg.tool_calls {
            for (raw_path, src) in extract_tool_call_files(tc, false) {
                let p = PathBuf::from(&raw_path);
                let target = if p.is_absolute() {
                    p
                } else {
                    canonical_workspace.join(&p)
                };
                if src == "referenced" && is_internal_agent_markdown_path(&target) {
                    continue;
                }
                let require_exists = src == "referenced";
                upsert_discovered(
                    &mut entries,
                    &target,
                    &canonical_workspace,
                    src,
                    Some(&msg.id),
                    require_exists,
                );
            }
        }

        // (c) Message content references
        for raw_path in extract_file_refs_from_text(&msg.content, false) {
            let p = PathBuf::from(&raw_path);
            let target = if p.is_absolute() {
                p
            } else {
                canonical_workspace.join(&p)
            };
            if is_internal_agent_markdown_path(&target) {
                continue;
            }
            // Only add as "referenced" if it exists on disk (or already exists in entries from tool calls/git)
            upsert_discovered(
                &mut entries,
                &target,
                &canonical_workspace,
                "referenced",
                Some(&msg.id),
                true,
            );
        }
    }

    // (d) Attach comment counts & ensure commented files never vanish
    let comments = db.list_doc_comments(chat_id, None)?;
    let mut comment_counts: HashMap<String, (usize, usize)> = HashMap::new();
    for c in &comments {
        let key = normalize_doc_path_key(workspace_root, &c.file_path);
        if key.is_empty() {
            continue;
        }
        let counter = comment_counts.entry(key).or_insert((0, 0));
        if c.status == "open" {
            counter.0 += 1;
        }
        counter.1 += 1;
    }

    for (key, (open_count, total_count)) in comment_counts {
        if let Some(entry) = entries.get_mut(&key) {
            entry.open_comment_count = open_count;
            entry.total_comment_count = total_count;
        } else {
            let p = PathBuf::from(&key);
            let target = if p.is_absolute() {
                p
            } else {
                canonical_workspace.join(&p)
            };
            upsert_discovered(
                &mut entries,
                &target,
                &canonical_workspace,
                "referenced",
                None,
                false,
            );
            let normalized_key = normalize_doc_path_key(workspace_root, &key);
            if let Some(entry) = entries.get_mut(&normalized_key) {
                entry.open_comment_count = open_count;
                entry.total_comment_count = total_count;
            }
        }
    }

    let mut files: Vec<ChatMarkdownFile> = entries
        .into_values()
        .map(|e| ChatMarkdownFile {
            path: e.path,
            resolved_path: e.resolved_path,
            display_path: e.display_path,
            name: e.name,
            source: e.source,
            exists: e.exists,
            modified_at: e.modified_at,
            byte_size: e.byte_size,
            open_comment_count: e.open_comment_count,
            total_comment_count: e.total_comment_count,
            message_id: e.message_id,
        })
        .collect();

    files.sort_by(|a, b| {
        source_sort_group(&a.source)
            .cmp(&source_sort_group(&b.source))
            .then_with(|| b.modified_at.cmp(&a.modified_at))
            .then_with(|| source_rank(&b.source).cmp(&source_rank(&a.source)))
            .then_with(|| a.display_path.cmp(&b.display_path))
    });

    Ok(ChatMarkdownFilesResponse {
        chat_id: chat_id.to_string(),
        workspace_root: canonical_workspace.to_string_lossy().to_string(),
        files,
    })
}

pub fn is_embeddable_media_kind(kind: &str) -> bool {
    matches!(kind, "image" | "svg" | "video" | "audio")
}

fn parse_markdown_fence_open(trimmed_line: &str) -> Option<(char, usize, &str)> {
    let first = trimmed_line.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed_line.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    let info = trimmed_line[count..].trim();
    if first == '`' && info.contains('`') {
        return None;
    }
    Some((first, count, info))
}

fn is_markdown_fence_close(trimmed_line: &str, fence_char: char, fence_len: usize) -> bool {
    let count = trimmed_line.chars().take_while(|&c| c == fence_char).count();
    count >= fence_len && trimmed_line[count..].trim().is_empty()
}

fn is_carousel_fence_info(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|lang| lang.eq_ignore_ascii_case("carousel"))
}

fn parse_markdown_destination_target(raw_target: &str) -> &str {
    let trimmed = raw_target.trim();
    if let Some(inner) = trimmed.strip_prefix('<') {
        return inner.split_once('>').map(|(p, _)| p.trim()).unwrap_or(trimmed);
    }
    // Handle optional quoted title: `path/to/img.png "Caption"` or `path with spaces.png "Caption"`,
    // while keeping unquoted spaces in paths like `/Library/Application Support/foo.png`.
    if let Some(quote_idx) = trimmed.find(" \"") {
        let rest = &trimmed[quote_idx + 1..];
        if rest.ends_with('"') && rest.len() >= 2 {
            return trimmed[..quote_idx].trim();
        }
    }
    if let Some(quote_idx) = trimmed.find(" '") {
        let rest = &trimmed[quote_idx + 1..];
        if rest.ends_with('\'') && rest.len() >= 2 {
            return trimmed[..quote_idx].trim();
        }
    }
    trimmed
}

/// Extracts local image paths (`![alt](target)`) referenced in a markdown document,
/// including inside ````carousel` blocks, while skipping ordinary code fences.
pub fn extract_markdown_image_refs(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut carousel_fence: Option<(char, usize)> = None;
    let mut code_fence: Option<(char, usize)> = None;

    for line in content.lines() {
        let trimmed = line.trim_start();
        if let Some((fc, fl)) = code_fence {
            if is_markdown_fence_close(trimmed, fc, fl) {
                code_fence = None;
            }
            continue;
        }
        if let Some((fc, fl)) = carousel_fence {
            if is_markdown_fence_close(trimmed, fc, fl) {
                carousel_fence = None;
                continue;
            }
        }
        if let Some((fc, fl, info)) = parse_markdown_fence_open(trimmed) {
            if carousel_fence.is_none() && is_carousel_fence_info(info) {
                carousel_fence = Some((fc, fl));
            } else {
                code_fence = Some((fc, fl));
            }
            continue;
        }

        let mut rest = line;
        while let Some(bang_idx) = rest.find("![") {
            let after_bang = &rest[bang_idx + 2..];
            let Some(close_bracket) = after_bang.find("](") else {
                break;
            };
            let after_open_paren = &after_bang[close_bracket + 2..];
            let mut depth = 1usize;
            let mut end_idx = None;
            for (ci, ch) in after_open_paren.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end_idx = Some(ci);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(end) = end_idx {
                let raw_target = &after_open_paren[..end];
                let target = parse_markdown_destination_target(raw_target);
                if !target.is_empty() && !is_url_like_non_file(target) {
                    let cleaned = clean_raw_file_path_inner(target, true);
                    if !cleaned.is_empty()
                        && !cleaned.contains('\n')
                        && !cleaned.contains('\r')
                        && seen.insert(cleaned.clone())
                    {
                        out.push(cleaned);
                    }
                }
                rest = &after_open_paren[end + 1..];
            } else {
                break;
            }
        }
    }

    out
}

fn collect_embedded_media_paths_from_markdown(md_path: &Path) -> Vec<PathBuf> {
    let Ok(meta) = std::fs::metadata(md_path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_READ_BYTES {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(md_path) else {
        return Vec::new();
    };
    let content = String::from_utf8_lossy(&bytes);
    let base_dir = md_path.parent();
    let mut resolved = Vec::new();
    for raw in extract_markdown_image_refs(&content) {
        let p = PathBuf::from(&raw);
        let joined = if p.is_absolute() {
            p
        } else if let Some(dir) = base_dir {
            dir.join(&p)
        } else {
            continue;
        };
        let Ok(canon) = std::fs::canonicalize(&joined) else {
            continue;
        };
        if is_sensitive_file_path(&canon) {
            continue;
        }
        let (kind, _) = classify_file_kind_and_mime(&canon);
        if is_embeddable_media_kind(kind) {
            resolved.push(canon);
        }
    }
    resolved
}

/// Extracts candidate file paths of ANY type from message text for external-file allowlisting.
fn extract_any_file_refs_from_text(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push_candidate = |raw: &str, decode_percent: bool| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || is_url_like_non_file(trimmed) {
            return;
        }
        let cleaned = clean_raw_file_path_inner(trimmed, decode_percent);
        if cleaned.is_empty() || cleaned.contains('\n') || cleaned.contains('\r') {
            return;
        }
        let looks_like_path = cleaned.starts_with('/')
            || cleaned.starts_with("./")
            || cleaned.starts_with("../")
            || cleaned.contains('/')
            || cleaned.contains('.');
        if !looks_like_path {
            return;
        }
        if seen.insert(cleaned.clone()) {
            out.push(cleaned);
        }
    };

    let mut carousel_fence: Option<(char, usize)> = None;
    let mut code_fence: Option<(char, usize)> = None;

    for line in content.lines() {
        let trimmed_line = line.trim_start();
        if let Some((fc, fl)) = code_fence {
            if is_markdown_fence_close(trimmed_line, fc, fl) {
                code_fence = None;
            }
            continue;
        }
        if let Some((fc, fl)) = carousel_fence {
            if is_markdown_fence_close(trimmed_line, fc, fl) {
                carousel_fence = None;
                continue;
            }
        }
        if let Some((fc, fl, info)) = parse_markdown_fence_open(trimmed_line) {
            if carousel_fence.is_none() && is_carousel_fence_info(info) {
                carousel_fence = Some((fc, fl));
            } else {
                code_fence = Some((fc, fl));
            }
            continue;
        }

        // 1. Markdown links: `[...](target)`
        let mut rest = line;
        while let Some(idx) = rest.find("](") {
            let after = &rest[idx + 2..];
            let mut depth = 1usize;
            let mut end_idx = None;
            for (ci, ch) in after.char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end_idx = Some(ci);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(end) = end_idx {
                let raw_target = after[..end].trim();
                let target = parse_markdown_destination_target(raw_target);
                push_candidate(target, true);
                rest = &after[end + 1..];
            } else {
                break;
            }
        }

        // 2. Inline code spans: `` `...` ``
        let mut code_rest = line;
        while let Some(start) = code_rest.find('`') {
            let after_start = &code_rest[start + 1..];
            if let Some(end) = after_start.find('`') {
                let inner = after_start[..end].trim();
                if !inner.is_empty() && !is_url_like_non_file(inner) {
                    push_candidate(inner, false);
                }
                code_rest = &after_start[end + 1..];
            } else {
                break;
            }
        }

        // 3. `file://` URLs directly in the line
        let mut file_rest = line;
        while let Some(idx) = file_rest.find("file://") {
            let after = &file_rest[idx..];
            let end = after
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '`' | ',' | ';')
                })
                .unwrap_or(after.len());
            let url = &after[..end];
            push_candidate(url, true);
            file_rest = &after[end..];
        }

        // 4. Bare path tokens in prose
        for raw_tok in line.split_whitespace() {
            let tok = strip_token_punctuation(raw_tok);
            if tok.is_empty() || is_url_like_non_file(tok) {
                continue;
            }
            if let Some(scheme_idx) = tok.find("://") {
                if !tok[..scheme_idx].eq_ignore_ascii_case("file") {
                    continue;
                }
            }
            push_candidate(tok, false);
        }
    }

    out
}

fn extract_any_tool_call_files(tc: &ToolCallRecord) -> Vec<String> {
    let mut raw_paths = Vec::new();
    if let Some(ref input) = tc.input {
        collect_paths_from_json_value(input, &mut raw_paths);
    }
    if raw_paths.is_empty() && !tc.title.is_empty() {
        raw_paths.extend(extract_any_file_refs_from_text(&tc.title));
    }
    raw_paths
        .into_iter()
        .map(|raw| clean_raw_file_path(&raw))
        .filter(|c| !c.is_empty())
        .collect()
}

/// Collects the set of canonical absolute paths outside the workspace that are explicitly
/// referenced by this chat (any non-sensitive file type).
fn collect_allowed_external_file_paths(
    db: &Database,
    chat_id: &str,
    canonical_workspace: &Path,
    include_comments: bool,
) -> Result<HashSet<PathBuf>, String> {
    let mut allowed: HashSet<PathBuf> = HashSet::new();
    let mut referenced_markdown_docs: HashSet<PathBuf> = HashSet::new();

    let mut try_register = |raw: &str| {
        let cleaned = clean_raw_file_path(raw);
        if cleaned.is_empty() {
            return;
        }
        let p = PathBuf::from(&cleaned);
        let joined = if p.is_absolute() {
            p
        } else {
            canonical_workspace.join(&p)
        };
        if let Ok(canon) = std::fs::canonicalize(&joined) {
            if !is_sensitive_file_path(&canon) {
                if !canon.starts_with(canonical_workspace) {
                    allowed.insert(canon.clone());
                }
                if is_markdown_extension(&canon.to_string_lossy()) {
                    referenced_markdown_docs.insert(canon);
                }
            }
        }
    };

    let messages = db.list_messages(chat_id)?;
    for msg in &messages {
        for tc in &msg.tool_calls {
            for raw_path in extract_any_tool_call_files(tc) {
                try_register(&raw_path);
            }
        }
        for raw_path in extract_any_file_refs_from_text(&msg.content) {
            try_register(&raw_path);
        }
    }

    if include_comments {
        let comments = db.list_doc_comments(chat_id, None)?;
        for c in &comments {
            try_register(&c.file_path);
        }
    }

    // Transitively allow safe media/images explicitly embedded inside referenced markdown docs
    // (e.g. screenshots inside an Antigravity visual evidence report).
    for doc_path in referenced_markdown_docs {
        for media_path in collect_embedded_media_paths_from_markdown(&doc_path) {
            if !media_path.starts_with(canonical_workspace) {
                allowed.insert(media_path);
            }
        }
    }

    Ok(allowed)
}

/// Collects the set of canonical absolute paths outside the workspace that are explicitly
/// referenced by this chat (via tool calls, message content, and optionally existing `doc_comments`).
fn collect_allowed_external_paths(
    db: &Database,
    chat_id: &str,
    canonical_workspace: &Path,
    include_comments: bool,
) -> Result<HashSet<PathBuf>, String> {
    let mut allowed: HashSet<PathBuf> = HashSet::new();

    let mut try_register = |raw: &str| {
        let cleaned = clean_raw_file_path(raw);
        if cleaned.is_empty() || !is_allowed_external_extension(&cleaned) {
            return;
        }
        let p = PathBuf::from(&cleaned);
        let joined = if p.is_absolute() {
            p
        } else {
            canonical_workspace.join(&p)
        };
        if let Ok(canon) = std::fs::canonicalize(&joined) {
            if !canon.starts_with(canonical_workspace)
                && is_allowed_external_extension(&canon.to_string_lossy())
            {
                allowed.insert(canon);
            }
        }
    };

    let messages = db.list_messages(chat_id)?;
    for msg in &messages {
        for tc in &msg.tool_calls {
            for (raw_path, _src) in extract_tool_call_files(tc, true) {
                try_register(&raw_path);
            }
        }
        for raw_path in extract_file_refs_from_text(&msg.content, true) {
            try_register(&raw_path);
        }
    }

    if include_comments {
        let comments = db.list_doc_comments(chat_id, None)?;
        for c in &comments {
            try_register(&c.file_path);
        }
    }

    Ok(allowed)
}

/// Validates that `raw_path` is permitted for creating a `doc_comment` in this chat, and
/// returns its canonical path key.
///
/// Accepts non-sensitive text/code/markdown/structured files inside the chat workspace or
/// explicitly referenced by the chat's persisted messages/tool calls (never self-allowlisted
/// via `doc_comments`).
pub fn validate_comment_file_path(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
) -> Result<String, ReadMarkdownError> {
    if raw_path.contains('\0') {
        return Err(ReadMarkdownError::BadRequest("Invalid file_path".to_string()));
    }
    let cleaned = clean_raw_file_path(raw_path);
    if cleaned.is_empty() || cleaned.contains('\0') {
        return Err(ReadMarkdownError::BadRequest(
            "file_path is required".to_string(),
        ));
    }

    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| lexical_normalize(workspace_root));

    let candidate = PathBuf::from(&cleaned);
    let joined = if candidate.is_absolute() {
        candidate
    } else {
        canonical_workspace.join(&candidate)
    };

    let (resolved, existed_on_disk) = match std::fs::canonicalize(&joined) {
        Ok(canon) => (canon, true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (lexical_normalize(&joined), false),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(ReadMarkdownError::Forbidden(format!("Access denied: {e}")));
        }
        Err(e) => {
            return Err(ReadMarkdownError::BadRequest(format!(
                "Invalid file_path '{cleaned}': {e}"
            )));
        }
    };

    if is_sensitive_file_path(&resolved) {
        return Err(ReadMarkdownError::Forbidden(
            "Access denied: sensitive files cannot be commented on".to_string(),
        ));
    }

    let (kind, _mime) = classify_file_kind_and_mime(&resolved);
    if !is_text_viewer_kind(kind) && kind != "unknown" {
        return Err(ReadMarkdownError::Forbidden(
            "Access denied: inline comments are only allowed on text and code files".to_string(),
        ));
    }

    let outside_workspace = !resolved.starts_with(&canonical_workspace);
    if outside_workspace {
        if !existed_on_disk {
            return Err(ReadMarkdownError::Forbidden(
                "Access denied: file_path is outside the chat workspace".to_string(),
            ));
        }
        let allowed =
            collect_allowed_external_file_paths(db, chat_id, &canonical_workspace, false)
                .map_err(ReadMarkdownError::Internal)?;
        if !allowed.contains(&resolved) {
            return Err(ReadMarkdownError::Forbidden(
                "Access denied: external file is not referenced in this chat".to_string(),
            ));
        }
    }

    let (key, _, _) = format_path_fields(&resolved, &canonical_workspace);
    if key.is_empty() {
        return Err(ReadMarkdownError::BadRequest(
            "file_path is required".to_string(),
        ));
    }
    Ok(key)
}

#[derive(Debug, Clone)]
pub struct ResolvedChatFile {
    pub canonical_target: PathBuf,
    pub path_key: String,
    pub display_path: String,
    pub name: String,
    pub outside_workspace: bool,
}

/// Validates and resolves access to any viewable file for the chat file viewer.
pub async fn resolve_chat_file_access(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
) -> Result<ResolvedChatFile, ReadMarkdownError> {
    resolve_chat_file_access_with_referrer(db, chat_id, workspace_root, raw_path, None).await
}

async fn resolve_chat_file_access_with_referrer(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
    referrer_doc: Option<&str>,
) -> Result<ResolvedChatFile, ReadMarkdownError> {
    if raw_path.contains('\0') {
        return Err(ReadMarkdownError::BadRequest("Invalid path".to_string()));
    }
    let cleaned = clean_raw_file_path(raw_path);
    if cleaned.is_empty() || cleaned.contains('\0') {
        return Err(ReadMarkdownError::BadRequest(
            "Query parameter 'path' is required".to_string(),
        ));
    }

    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| lexical_normalize(workspace_root));

    let candidate = PathBuf::from(&cleaned);
    let joined = if candidate.is_absolute() {
        candidate
    } else {
        canonical_workspace.join(&candidate)
    };

    let canonical_target = match std::fs::canonicalize(&joined) {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let lex = lexical_normalize(&joined);
            if !lex.starts_with(&canonical_workspace) {
                return Err(ReadMarkdownError::Forbidden(
                    "Access denied: path is outside the chat workspace".to_string(),
                ));
            }
            return Err(ReadMarkdownError::NotFound(format!(
                "File not found: {cleaned}"
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(ReadMarkdownError::Forbidden(format!(
                "Access denied: {e}"
            )));
        }
        Err(e) => {
            return Err(ReadMarkdownError::BadRequest(format!(
                "Invalid path '{cleaned}': {e}"
            )));
        }
    };

    let outside_workspace = !canonical_target.starts_with(&canonical_workspace);

    if !outside_workspace {
        if let Ok(m) = tokio::fs::metadata(&canonical_target).await {
            if !m.is_file() {
                return Err(ReadMarkdownError::BadRequest(
                    "Path must point to a regular file".to_string(),
                ));
            }
        }
    }

    if is_sensitive_file_path(&canonical_target) {
        return Err(ReadMarkdownError::Forbidden(
            "Access denied: sensitive credential and environment files cannot be viewed"
                .to_string(),
        ));
    }

    if outside_workspace {
        let allowed =
            collect_allowed_external_file_paths(db, chat_id, &canonical_workspace, true)
                .map_err(ReadMarkdownError::Internal)?;
        let mut permitted = allowed.contains(&canonical_target);
        if !permitted {
            if let Some(ref_raw) = referrer_doc.map(str::trim).filter(|s| !s.is_empty()) {
                let (kind, _) = classify_file_kind_and_mime(&canonical_target);
                if is_embeddable_media_kind(kind) {
                    if let Ok(ref_resolved) =
                        Box::pin(resolve_chat_file_access_with_referrer(
                            db,
                            chat_id,
                            workspace_root,
                            ref_raw,
                            None,
                        ))
                        .await
                    {
                        if is_markdown_extension(&ref_resolved.canonical_target.to_string_lossy())
                            && collect_embedded_media_paths_from_markdown(
                                &ref_resolved.canonical_target,
                            )
                            .contains(&canonical_target)
                        {
                            permitted = true;
                        }
                    }
                }
            }
        }
        if !permitted {
            return Err(ReadMarkdownError::Forbidden(
                "Access denied: external file is not referenced in this chat".to_string(),
            ));
        }
    }

    let (path_key, display_path, outside_flag) =
        format_path_fields(&canonical_target, &canonical_workspace);
    let name = file_basename(&canonical_target, &path_key);

    Ok(ResolvedChatFile {
        canonical_target,
        path_key,
        display_path,
        name,
        outside_workspace: outside_flag,
    })
}

fn looks_like_utf8_text(sample: &[u8]) -> bool {
    if sample.is_empty() {
        return true;
    }
    if sample.contains(&0u8) {
        return false;
    }
    // Check prefix up to valid UTF-8 boundary (sample may be cut mid-codepoint if truncated).
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none(),
    }
}

pub async fn open_chat_file_raw(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
    referrer_doc: Option<&str>,
) -> Result<(ResolvedChatFile, tokio::fs::File, std::fs::Metadata, &'static str, &'static str), ReadMarkdownError> {
    let resolved = resolve_chat_file_access_with_referrer(
        db,
        chat_id,
        workspace_root,
        raw_path,
        referrer_doc,
    )
    .await?;
    let file = tokio::fs::File::open(&resolved.canonical_target)
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                ReadMarkdownError::NotFound(format!("File not found: {}", resolved.display_path))
            }
            std::io::ErrorKind::PermissionDenied => {
                ReadMarkdownError::Forbidden(format!("Access denied: {e}"))
            }
            _ => ReadMarkdownError::Internal(format!("Failed to open file: {e}")),
        })?;
    let meta = file
        .metadata()
        .await
        .map_err(|e| ReadMarkdownError::Internal(format!("Failed to inspect file: {e}")))?;
    if !meta.is_file() {
        return Err(ReadMarkdownError::BadRequest(
            "Path must point to a regular file".to_string(),
        ));
    }
    if meta.len() > MAX_RAW_SERVE_BYTES {
        return Err(ReadMarkdownError::PayloadTooLarge(format!(
            "File exceeds the maximum streamable size of {} bytes",
            MAX_RAW_SERVE_BYTES
        )));
    }
    let (mut kind, mut mime) = classify_file_kind_and_mime(&resolved.canonical_target);
    if kind == "unknown" {
        kind = "binary";
        mime = "application/octet-stream";
    }
    Ok((resolved, file, meta, kind, mime))
}

pub async fn read_chat_file(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
) -> Result<FileViewerContent, ReadMarkdownError> {
    let resolved = resolve_chat_file_access(db, chat_id, workspace_root, raw_path).await?;
    let mut file = tokio::fs::File::open(&resolved.canonical_target)
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                ReadMarkdownError::NotFound(format!("File not found: {}", resolved.display_path))
            }
            std::io::ErrorKind::PermissionDenied => {
                ReadMarkdownError::Forbidden(format!("Access denied: {e}"))
            }
            _ => ReadMarkdownError::Internal(format!("Failed to open file: {e}")),
        })?;
    let meta = file
        .metadata()
        .await
        .map_err(|e| ReadMarkdownError::Internal(format!("Failed to inspect file: {e}")))?;
    if !meta.is_file() {
        return Err(ReadMarkdownError::BadRequest(
            "Path must point to a regular file".to_string(),
        ));
    }

    let byte_size = meta.len();
    let modified_at = meta
        .modified()
        .ok()
        .map(|t| DateTime::<Utc>::from(t).to_rfc3339());
    let extension = resolved
        .canonical_target
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    let (mut kind, mut mime) = classify_file_kind_and_mime(&resolved.canonical_target);

    // Sniff unknown extensions to distinguish UTF-8 text files (like LICENSE, Procfile, custom configs) from binaries.
    let mut sniff_buf: Vec<u8> = Vec::new();
    if kind == "unknown" {
        let sniff_len = byte_size.min(8192);
        sniff_buf.reserve(sniff_len as usize);
        (&mut file)
            .take(sniff_len)
            .read_to_end(&mut sniff_buf)
            .await
            .map_err(|e| ReadMarkdownError::Internal(format!("Failed to read file: {e}")))?;
        if looks_like_utf8_text(&sniff_buf) {
            kind = "text";
            mime = "text/plain; charset=utf-8";
        } else {
            kind = "binary";
            mime = "application/octet-stream";
        }
    }

    let resolved_path = resolved.canonical_target.to_string_lossy().to_string();
    let raw_url = format!(
        "/api/chats/{}/files/raw?path={}",
        percent_encode_query_param(chat_id),
        percent_encode_query_param(&resolved.path_key)
    );

    if is_text_viewer_kind(kind) {
        let truncated = byte_size > MAX_READ_BYTES;
        let read_cap = if truncated {
            MAX_TEXT_PREVIEW_BYTES
        } else {
            MAX_READ_BYTES
        };
        let remaining = read_cap.saturating_sub(sniff_buf.len() as u64);
        let mut bytes = sniff_buf;
        if remaining > 0 {
            file.take(remaining)
                .read_to_end(&mut bytes)
                .await
                .map_err(|e| ReadMarkdownError::Internal(format!("Failed to read file: {e}")))?;
        }
        // If we truncated mid-codepoint, trim trailing incomplete UTF-8 sequence cleanly.
        let text = if truncated {
            match std::str::from_utf8(&bytes) {
                Ok(s) => s.to_string(),
                Err(e) if e.error_len().is_none() => {
                    String::from_utf8_lossy(&bytes[..e.valid_up_to()]).to_string()
                }
                Err(_) => String::from_utf8_lossy(&bytes).to_string(),
            }
        } else {
            String::from_utf8_lossy(&bytes).to_string()
        };
        let line_count = if text.is_empty() {
            0
        } else {
            text.lines().count()
        };
        let content_hash = if !truncated {
            Some(sha256_hex(&bytes))
        } else {
            None
        };
        return Ok(FileViewerContent {
            path: resolved.path_key,
            resolved_path,
            display_path: resolved.display_path,
            name: resolved.name,
            extension,
            mime: mime.to_string(),
            viewer_kind: kind.to_string(),
            content: Some(text),
            raw_url,
            modified_at,
            byte_size,
            line_count,
            content_hash,
            is_markdown: kind == "markdown",
            supports_comments: true,
            truncated,
            outside_workspace: resolved.outside_workspace,
        });
    }

    // Binary / media / PDF / font: avoid loading large blobs into JSON; compute hash only for modest sizes.
    let content_hash = if byte_size <= MAX_HASH_BYTES_FOR_BINARY {
        let mut ctx = Context::new(&SHA256);
        if !sniff_buf.is_empty() {
            ctx.update(&sniff_buf);
        }
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = file
                .read(&mut buf)
                .await
                .map_err(|e| ReadMarkdownError::Internal(format!("Failed to read file: {e}")))?;
            if n == 0 {
                break;
            }
            ctx.update(&buf[..n]);
        }
        let digest = ctx.finish();
        let mut hex = String::with_capacity(digest.as_ref().len() * 2);
        for b in digest.as_ref() {
            hex.push_str(&format!("{b:02x}"));
        }
        Some(hex)
    } else {
        None
    };

    Ok(FileViewerContent {
        path: resolved.path_key,
        resolved_path,
        display_path: resolved.display_path,
        name: resolved.name,
        extension,
        mime: mime.to_string(),
        viewer_kind: kind.to_string(),
        content: None,
        raw_url,
        modified_at,
        byte_size,
        line_count: 0,
        content_hash,
        is_markdown: false,
        supports_comments: false,
        truncated: false,
        outside_workspace: resolved.outside_workspace,
    })
}

pub async fn read_chat_markdown_file(
    db: &Database,
    chat_id: &str,
    workspace_root: &Path,
    raw_path: &str,
) -> Result<MarkdownFileContent, ReadMarkdownError> {
    if raw_path.contains('\0') {
        return Err(ReadMarkdownError::BadRequest("Invalid path".to_string()));
    }
    let cleaned = clean_raw_file_path(raw_path);
    if cleaned.is_empty() || cleaned.contains('\0') {
        return Err(ReadMarkdownError::BadRequest(
            "Query parameter 'path' is required".to_string(),
        ));
    }

    let canonical_workspace =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| lexical_normalize(workspace_root));

    let candidate = PathBuf::from(&cleaned);
    let joined = if candidate.is_absolute() {
        candidate
    } else {
        canonical_workspace.join(&candidate)
    };

    let canonical_target = match std::fs::canonicalize(&joined) {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Prevent existence oracle outside workspace: reject traversal / external nonexistent paths with 403.
            let lex = lexical_normalize(&joined);
            if !lex.starts_with(&canonical_workspace) {
                return Err(ReadMarkdownError::Forbidden(
                    "Access denied: path is outside the chat workspace".to_string(),
                ));
            }
            return Err(ReadMarkdownError::NotFound(format!(
                "File not found: {cleaned}"
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(ReadMarkdownError::Forbidden(format!(
                "Access denied: {e}"
            )));
        }
        Err(e) => {
            return Err(ReadMarkdownError::BadRequest(format!(
                "Invalid path '{cleaned}': {e}"
            )));
        }
    };

    let target_str = canonical_target.to_string_lossy();
    let outside_workspace = !canonical_target.starts_with(&canonical_workspace);

    // Reject directories / non-regular files early if we're inside workspace, before extension check
    // so requesting a directory like `docs` returns 400 Bad Request rather than 403.
    if !outside_workspace {
        if let Ok(m) = tokio::fs::metadata(&canonical_target).await {
            if !m.is_file() {
                return Err(ReadMarkdownError::BadRequest(
                    "Path must point to a regular file".to_string(),
                ));
            }
        }
    }

    // Enforce markdown/text extension allowlist on EVERY read (both inside and outside workspace),
    // preventing arbitrary sensitive file reads (e.g. `.env`, SSH keys) even if workspace falls back to `/`.
    if !is_allowed_external_extension(&target_str) {
        return Err(ReadMarkdownError::Forbidden(
            "Access denied: only markdown and text files (.md, .markdown, .mdx, .txt) can be read"
                .to_string(),
        ));
    }

    if outside_workspace {
        let allowed = collect_allowed_external_paths(db, chat_id, &canonical_workspace, true)
            .map_err(ReadMarkdownError::Internal)?;
        if !allowed.contains(&canonical_target) {
            return Err(ReadMarkdownError::Forbidden(
                "Access denied: external file is not referenced in this chat".to_string(),
            ));
        }
    }

    // Open once and validate metadata + bounded read on the same file handle to avoid TOCTOU races.
    let file = tokio::fs::File::open(&canonical_target)
        .await
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                ReadMarkdownError::NotFound(format!("File not found: {cleaned}"))
            }
            std::io::ErrorKind::PermissionDenied => {
                ReadMarkdownError::Forbidden(format!("Access denied: {e}"))
            }
            _ => ReadMarkdownError::Internal(format!("Failed to open file: {e}")),
        })?;

    let meta = file
        .metadata()
        .await
        .map_err(|e| ReadMarkdownError::Internal(format!("Failed to inspect file: {e}")))?;

    if !meta.is_file() {
        return Err(ReadMarkdownError::BadRequest(
            "Path must point to a regular file".to_string(),
        ));
    }

    if meta.len() > MAX_READ_BYTES {
        return Err(ReadMarkdownError::PayloadTooLarge(format!(
            "File exceeds the maximum readable size of {} bytes",
            MAX_READ_BYTES
        )));
    }

    let mut bytes = Vec::with_capacity((meta.len() as usize).min(MAX_READ_BYTES as usize));
    file.take(MAX_READ_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| ReadMarkdownError::Internal(format!("Failed to read file: {e}")))?;
    let byte_size = bytes.len() as u64;
    if byte_size > MAX_READ_BYTES {
        return Err(ReadMarkdownError::PayloadTooLarge(format!(
            "File exceeds the maximum readable size of {} bytes",
            MAX_READ_BYTES
        )));
    }

    let content_hash = sha256_hex(&bytes);
    let content = String::from_utf8_lossy(&bytes).to_string();
    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };
    let modified_at = meta
        .modified()
        .ok()
        .map(|t| DateTime::<Utc>::from(t).to_rfc3339());

    let (path_key, display_path, outside_flag) =
        format_path_fields(&canonical_target, &canonical_workspace);
    let resolved_path = canonical_target.to_string_lossy().to_string();
    let name = file_basename(&canonical_target, &path_key);
    let is_markdown = is_markdown_extension(&resolved_path);

    Ok(MarkdownFileContent {
        path: path_key,
        resolved_path,
        display_path,
        name,
        content,
        modified_at,
        byte_size,
        line_count,
        content_hash,
        is_markdown,
        outside_workspace: outside_flag,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateChatReq, CreateDocCommentReq};
    use serde_json::json;
    use std::process::Command;
    use uuid::Uuid;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clankers-md-test-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {:?} failed", args);
    }

    #[test]
    fn test_clean_raw_file_path_and_extract_refs() {
        assert_eq!(
            clean_raw_file_path("file:///tmp/my%20spec.md#L10-L20"),
            "/tmp/my spec.md"
        );
        assert_eq!(
            clean_raw_file_path("docs/spec-audit.md:12-24"),
            "docs/spec-audit.md"
        );
        assert_eq!(
            clean_raw_file_path("`./docs/README.md#overview`"),
            "./docs/README.md"
        );

        let text = "\
See [Spec Audit](docs/spec-audit.md#L5-L12) and `specs/plan.markdown`.
Also check file:///Users/test/notes%20v1.md#L3 and bare ./README.md!
Ignore https://github.com/org/repo/blob/main/README.md and #anchor.
```md
fake/in-code-block.md
```
";
        let refs = extract_file_refs_from_text(text, false);
        assert!(refs.contains(&"docs/spec-audit.md".to_string()));
        assert!(refs.contains(&"specs/plan.markdown".to_string()));
        assert!(refs.contains(&"/Users/test/notes v1.md".to_string()));
        assert!(refs.contains(&"./README.md".to_string()));
        assert!(!refs.iter().any(|r| r.contains("github.com")));
        assert!(!refs.iter().any(|r| r.contains("in-code-block.md")));
    }

    #[tokio::test]
    async fn test_discovery_combines_git_tools_content_and_priority() {
        let workspace = make_temp_dir("discover");
        git(&workspace, &["init"]);
        git(&workspace, &["config", "user.email", "test@example.com"]);
        git(&workspace, &["config", "user.name", "Test User"]);

        // Initial committed files
        std::fs::create_dir_all(workspace.join("docs")).unwrap();
        std::fs::write(workspace.join("README.md"), "# Original\n").unwrap();
        std::fs::write(workspace.join("docs/existing.md"), "# Existing\n").unwrap();
        std::fs::write(workspace.join("docs/ref-only.md"), "# Referenced\n").unwrap();
        git(&workspace, &["add", "."]);
        git(&workspace, &["commit", "-m", "initial"]);

        // Modify committed markdown file + create untracked markdown file in a new dir
        std::fs::write(workspace.join("README.md"), "# Modified\n").unwrap();
        std::fs::create_dir_all(workspace.join("specs")).unwrap();
        std::fs::write(workspace.join("specs/new-audit.md"), "# Audit\n").unwrap();

        // Also create an external markdown file referenced in a message
        let ext_dir = make_temp_dir("ext");
        let ext_plan = ext_dir.join("external-plan.md");
        std::fs::write(&ext_plan, "# External Plan\n").unwrap();
        let ext_plan_canon = std::fs::canonicalize(&ext_plan).unwrap();

        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Spec Audit".into()),
                ..Default::default()
            })
            .unwrap();

        // Message 1: tool call writes docs/existing.md (should upgrade to "generated" over referenced)
        // and edits README.md
        let m1 = db
            .create_message_full(
                &chat.id,
                "assistant",
                &format!(
                    "Created [New Audit](specs/new-audit.md), referenced `docs/ref-only.md`, bogus `docs/does-not-exist.md`, and external file://{}.",
                    ext_plan.to_string_lossy()
                ),
                Some("neon"),
                vec![],
                vec![],
                vec![
                    ToolCallRecord {
                        id: "tc-1".into(),
                        title: "write_file".into(),
                        kind: "write".into(),
                        status: "completed".into(),
                        input: Some(json!({ "file_path": "docs/existing.md" })),
                        output: None,
                        diff: None,
                    },
                    ToolCallRecord {
                        id: "tc-2".into(),
                        title: "read_file".into(),
                        kind: "read".into(),
                        status: "completed".into(),
                        input: Some(json!({ "path": "docs/ref-only.md" })),
                        output: None,
                        diff: None,
                    },
                ],
                vec![],
                vec![],
            )
            .unwrap();

        // Add comments on docs/ref-only.md (1 open, 1 resolved)
        db.create_doc_comment(
            &chat.id,
            CreateDocCommentReq {
                file_path: "docs/ref-only.md".into(),
                quote: "# Referenced".into(),
                heading: Some("Referenced".into()),
                block_index: Some(0),
                line_start: Some(1),
                line_end: Some(1),
                body: "Expand this section".into(),
            },
        )
        .unwrap();
        let c2 = db
            .create_doc_comment(
                &chat.id,
                CreateDocCommentReq {
                    file_path: "docs/ref-only.md".into(),
                    quote: String::new(),
                    heading: None,
                    block_index: None,
                    line_start: None,
                    line_end: None,
                    body: "Already resolved".into(),
                },
            )
            .unwrap();
        db.update_doc_comment(
            &c2.id,
            crate::models::UpdateDocCommentReq {
                status: Some("resolved".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let resp = list_chat_markdown_files(&db, &chat.id, &workspace)
            .await
            .unwrap();
        assert_eq!(resp.chat_id, chat.id);

        let by_path: HashMap<&str, &ChatMarkdownFile> =
            resp.files.iter().map(|f| (f.path.as_str(), f)).collect();

        // Untracked git file in newly created subdir -> generated
        assert_eq!(by_path["specs/new-audit.md"].source, "generated");
        assert!(by_path["specs/new-audit.md"].exists);
        assert_eq!(
            by_path["specs/new-audit.md"].message_id.as_deref(),
            Some(m1.id.as_str())
        );

        // Modified git file -> modified
        assert_eq!(by_path["README.md"].source, "modified");

        // Write tool call -> generated (higher priority than referenced)
        assert_eq!(by_path["docs/existing.md"].source, "generated");
        assert_eq!(
            by_path["docs/existing.md"].message_id.as_deref(),
            Some(m1.id.as_str())
        );

        // Message/read referenced existing file -> referenced + comment counts
        assert_eq!(by_path["docs/ref-only.md"].source, "referenced");
        assert_eq!(by_path["docs/ref-only.md"].open_comment_count, 1);
        assert_eq!(by_path["docs/ref-only.md"].total_comment_count, 2);

        // External referenced file -> canonical absolute path key
        let ext_key = ext_plan_canon.to_string_lossy().to_string();
        assert_eq!(by_path[ext_key.as_str()].source, "referenced");
        assert!(by_path[ext_key.as_str()].exists);

        // Bogus non-existent path must NOT appear
        assert!(!by_path.contains_key("docs/does-not-exist.md"));

        // Sorting: generated/modified entries come before referenced entries
        let first_ref_idx = resp
            .files
            .iter()
            .position(|f| f.source == "referenced")
            .unwrap();
        assert!(resp.files[..first_ref_idx]
            .iter()
            .all(|f| f.source == "generated" || f.source == "modified"));

        let _ = std::fs::remove_dir_all(&workspace);
        let _ = std::fs::remove_dir_all(&ext_dir);
    }

    #[tokio::test]
    async fn test_read_security_boundaries_and_size_limit() {
        let workspace = make_temp_dir("sec-ws");
        let outside = make_temp_dir("sec-out");

        std::fs::create_dir_all(workspace.join("docs")).unwrap();
        let ws_doc = workspace.join("docs/spec.md");
        std::fs::write(&ws_doc, "# Spec\nLine 2\n").unwrap();
        let ws_percent_doc = workspace.join("docs/a%20b.md");
        std::fs::write(&ws_percent_doc, "# Literal Percent\n").unwrap();
        let ws_env = workspace.join(".env");
        std::fs::write(&ws_env, "SECRET=hunter2\n").unwrap();

        let big_doc = workspace.join("docs/huge.md");
        std::fs::write(&big_doc, vec![b'a'; (MAX_READ_BYTES as usize) + 64]).unwrap();

        let ext_referenced = outside.join("brain-plan.md");
        std::fs::write(&ext_referenced, "# Brain Plan\n").unwrap();
        let ext_unreferenced = outside.join("secret-notes.md");
        std::fs::write(&ext_unreferenced, "# Private\n").unwrap();

        // Symlink inside workspace escaping to outside unreferenced file
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(&ext_unreferenced, workspace.join("docs/escape.md"));
        }

        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Security Test".into()),
                ..Default::default()
            })
            .unwrap();
        db.create_message(
            &chat.id,
            "assistant",
            &format!("See plan at {}", ext_referenced.to_string_lossy()),
            Some("neon"),
            vec![],
        )
        .unwrap();

        // 1. Inside workspace works (including file:// + #L fragment)
        let ok = read_chat_markdown_file(&db, &chat.id, &workspace, "docs/spec.md#L1-L2")
            .await
            .unwrap();
        assert_eq!(ok.path, "docs/spec.md");
        assert_eq!(ok.line_count, 2);
        assert!(ok.is_markdown);
        assert!(!ok.outside_workspace);
        assert_eq!(ok.content_hash.len(), 64);

        // 2. Traversal outside workspace rejected with Forbidden
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, "../../../etc/passwd")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::Forbidden(_)));

        // 3. Direct /etc/passwd rejected with Forbidden
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, "/etc/passwd")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::Forbidden(_)));

        // 4. External unreferenced .md rejected with Forbidden
        let err = read_chat_markdown_file(
            &db,
            &chat.id,
            &workspace,
            &ext_unreferenced.to_string_lossy(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::Forbidden(_)));

        // 5. Symlink inside workspace escaping to unreferenced external file rejected with Forbidden
        #[cfg(unix)]
        {
            let err = read_chat_markdown_file(&db, &chat.id, &workspace, "docs/escape.md")
                .await
                .unwrap_err();
            assert!(matches!(err, ReadMarkdownError::Forbidden(_)));
        }

        // 6. External explicitly referenced .md IS allowed
        let ext_ok = read_chat_markdown_file(
            &db,
            &chat.id,
            &workspace,
            &ext_referenced.to_string_lossy(),
        )
        .await
        .unwrap();
        assert!(ext_ok.outside_workspace);
        assert_eq!(ext_ok.content, "# Brain Plan\n");
        assert_eq!(ext_ok.name, "brain-plan.md");

        // 7. File > 2MB rejected with PayloadTooLarge
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, "docs/huge.md")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::PayloadTooLarge(_)));

        // 8. Directory inside workspace rejected with BadRequest
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, "docs")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::BadRequest(_)));

        // 9. Missing file inside workspace returns NotFound
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, "docs/missing.md")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::NotFound(_)));

        // 10. Non-markdown/text file inside workspace (.env) rejected with Forbidden
        let err = read_chat_markdown_file(&db, &chat.id, &workspace, ".env")
            .await
            .unwrap_err();
        assert!(matches!(err, ReadMarkdownError::Forbidden(_)));

        // 11. Literal percent filename `a%20b.md` is not double-decoded
        let pct_ok = read_chat_markdown_file(&db, &chat.id, &workspace, "docs/a%20b.md")
            .await
            .unwrap();
        assert_eq!(pct_ok.name, "a%20b.md");
        assert_eq!(pct_ok.content, "# Literal Percent\n");

        // 12. validate_comment_file_path blocks unreferenced external files and non-markdown files
        assert_eq!(
            validate_comment_file_path(&db, &chat.id, &workspace, "./docs/spec.md").unwrap(),
            "docs/spec.md"
        );
        assert!(validate_comment_file_path(
            &db,
            &chat.id,
            &workspace,
            &ext_referenced.to_string_lossy()
        )
        .is_ok());
        assert!(matches!(
            validate_comment_file_path(
                &db,
                &chat.id,
                &workspace,
                &ext_unreferenced.to_string_lossy()
            ),
            Err(ReadMarkdownError::Forbidden(_))
        ));
        assert!(matches!(
            validate_comment_file_path(&db, &chat.id, &workspace, ".env"),
            Err(ReadMarkdownError::Forbidden(_))
        ));

        let _ = std::fs::remove_dir_all(&workspace);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[tokio::test]
    async fn test_internal_agent_markdown_files_skipped_when_only_read_or_referenced() {
        let tmp = make_temp_dir("internal-agent-md");
        let workspace = tmp.join("ws");
        std::fs::create_dir_all(workspace.join(".agents/skills/spec")).unwrap();
        std::fs::create_dir_all(workspace.join("docs")).unwrap();
        std::fs::write(workspace.join("AGENTS.md"), "# Agent Rules\n").unwrap();
        std::fs::write(workspace.join("AGENT.md"), "# Agent\n").unwrap();
        std::fs::write(workspace.join(".agents/skills/spec/SKILL.md"), "# Spec Skill\n").unwrap();
        std::fs::write(workspace.join("CLAUDE.md"), "# Claude\n").unwrap();
        std::fs::write(workspace.join("docs/real.md"), "# Real Doc\n").unwrap();

        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Internal MD test".into()),
                ..Default::default()
            })
            .unwrap();

        let read_calls = vec![
            ToolCallRecord {
                id: "tc1".into(),
                title: "Read AGENTS.md".into(),
                kind: "read".into(),
                status: "completed".into(),
                input: Some(json!({ "file_path": "AGENTS.md" })),
                output: None,
                diff: None,
            },
            ToolCallRecord {
                id: "tc2".into(),
                title: "Read SKILL.md".into(),
                kind: "read".into(),
                status: "completed".into(),
                input: Some(json!({ "file_path": ".agents/skills/spec/SKILL.md" })),
                output: None,
                diff: None,
            },
            ToolCallRecord {
                id: "tc3".into(),
                title: "Read docs/real.md".into(),
                kind: "read".into(),
                status: "completed".into(),
                input: Some(json!({ "file_path": "docs/real.md" })),
                output: None,
                diff: None,
            },
            ToolCallRecord {
                id: "tc4".into(),
                title: "Edit CLAUDE.md".into(),
                kind: "edit".into(),
                status: "completed".into(),
                input: Some(json!({ "file_path": "CLAUDE.md" })),
                output: None,
                diff: None,
            },
        ];

        db.create_message_full(
            &chat.id,
            "assistant",
            "Followed AGENTS.md, AGENT.md, and .agents/skills/spec/SKILL.md. See docs/real.md.",
            Some("claude"),
            vec![],
            vec![],
            read_calls,
            vec![],
            vec![],
        )
        .unwrap();

        let resp = list_chat_markdown_files(&db, &chat.id, &workspace)
            .await
            .unwrap();
        let paths: Vec<&str> = resp.files.iter().map(|f| f.path.as_str()).collect();
        assert!(paths.contains(&"docs/real.md"));
        assert!(paths.contains(&"CLAUDE.md"));
        assert!(!paths.contains(&"AGENTS.md"));
        assert!(!paths.contains(&"AGENT.md"));
        assert!(!paths.contains(&".agents/skills/spec/SKILL.md"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_extract_markdown_image_refs_supports_carousels_and_skips_code_blocks() {
        let md = r#"# Evidence

````carousel
![Button card](/tmp/brain/screenshots/00-button.png)
<!-- slide -->
![Space shot](/tmp/brain/Application Support/shot (1).png)
<!-- slide -->
```ts
// ![Should be ignored](/tmp/brain/ignored-in-slide-code.png)
```
````

![Relative shot](./screenshots/rel.png "Title")
![Remote](https://example.com/remote.png)

```markdown
![Ignored code](/tmp/brain/ignored.png)
```
"#;
        let refs = extract_markdown_image_refs(md);
        assert!(refs.contains(&"/tmp/brain/screenshots/00-button.png".to_string()));
        assert!(refs.contains(&"/tmp/brain/Application Support/shot (1).png".to_string()));
        assert!(refs.contains(&"./screenshots/rel.png".to_string()));
        assert!(!refs.iter().any(|r| r.contains("ignored")));
        assert!(!refs.iter().any(|r| r.contains("example.com")));
    }

    #[tokio::test]
    async fn test_embedded_images_in_markdown_docs_are_allowed_safely() {
        let workspace = make_temp_dir("md-img-ws");
        let outside = make_temp_dir("md-img-outside");
        std::fs::create_dir_all(outside.join("screenshots")).unwrap();

        let png_bytes = b"\x89PNG\r\n\x1a\nfake";
        let shot_carousel = outside.join("screenshots/00-card.png");
        let shot_relative = outside.join("screenshots/01-rel.png");
        let shot_unreferenced = outside.join("screenshots/99-secret.png");
        let non_image_txt = outside.join("secret.txt");
        std::fs::write(&shot_carousel, png_bytes).unwrap();
        std::fs::write(&shot_relative, png_bytes).unwrap();
        std::fs::write(&shot_unreferenced, png_bytes).unwrap();
        std::fs::write(&non_image_txt, "do not serve").unwrap();

        let evidence_md = outside.join("visual_evidence.md");
        std::fs::write(
            &evidence_md,
            format!(
                "# Visual Evidence\n\n````carousel\n![Card]({})\n<!-- slide -->\n![Rel](./screenshots/01-rel.png)\n````\n\n![Sneaky]({})\n",
                shot_carousel.display(),
                non_image_txt.display()
            ),
        )
        .unwrap();

        // Workspace markdown doc (not mentioned in chat messages) referencing an external screenshot
        let ws_shot = outside.join("screenshots/ws-linked.png");
        std::fs::write(&ws_shot, png_bytes).unwrap();
        std::fs::write(
            workspace.join("evidence.md"),
            format!("# Local Evidence\n\n![WS Shot]({})\n", ws_shot.display()),
        )
        .unwrap();

        let db = Database::open_in_memory().unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Evidence test".into()),
                ..Default::default()
            })
            .unwrap();

        // Reference ONLY the external markdown doc (NOT the PNGs) in the chat message
        db.create_message(
            &chat.id,
            "assistant",
            &format!("See evidence at file://{}", evidence_md.display()),
            Some("agy"),
            vec![],
        )
        .unwrap();

        // 1. Both absolute and relative PNGs embedded in the external evidence doc are allowed directly
        let (_, _, _, kind1, mime1) = open_chat_file_raw(
            &db,
            &chat.id,
            &workspace,
            &shot_carousel.to_string_lossy(),
            None,
        )
        .await
        .expect("carousel absolute PNG should be allowed");
        assert_eq!(kind1, "image");
        assert_eq!(mime1, "image/png");

        let (_, _, _, kind2, _) = open_chat_file_raw(
            &db,
            &chat.id,
            &workspace,
            &shot_relative.to_string_lossy(),
            Some(&evidence_md.to_string_lossy()),
        )
        .await
        .expect("carousel relative PNG should be allowed");
        assert_eq!(kind2, "image");

        // 2. Workspace markdown doc referencing external PNG allows it via `from` referrer
        let (_, _, _, kind3, _) = open_chat_file_raw(
            &db,
            &chat.id,
            &workspace,
            &ws_shot.to_string_lossy(),
            Some("evidence.md"),
        )
        .await
        .expect("workspace doc referrer should allow its embedded external PNG");
        assert_eq!(kind3, "image");

        // 3. Unreferenced external PNG is STILL forbidden
        let err_unref = open_chat_file_raw(
            &db,
            &chat.id,
            &workspace,
            &shot_unreferenced.to_string_lossy(),
            Some(&evidence_md.to_string_lossy()),
        )
        .await
        .unwrap_err();
        assert!(matches!(err_unref, ReadMarkdownError::Forbidden(_)));

        // 4. Non-image external text file embedded with `![]()` is STILL forbidden
        let err_txt = open_chat_file_raw(
            &db,
            &chat.id,
            &workspace,
            &non_image_txt.to_string_lossy(),
            Some(&evidence_md.to_string_lossy()),
        )
        .await
        .unwrap_err();
        assert!(matches!(err_txt, ReadMarkdownError::Forbidden(_)));

        let _ = std::fs::remove_dir_all(&workspace);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
