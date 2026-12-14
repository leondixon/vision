use crate::git_diff::{ScopedDiffFile, ScopedGitDiff};
use crate::integrations;
use crate::models::{
    AppSettings, ChangeGuideChapter, ChangeGuideFile, ChangeGuideLowPriority, ChangeGuideResponse,
    ChangeGuideStats, ChatMessage, FileCategory, ReversibilityLevel, ReviewTier, RiskLevel,
};
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::mpsc;

const AI_SYNTHESIS_TIMEOUT_SECS: u64 = 45;
const AI_MAX_TOTAL_HUNK_CHARS: usize = 28_000;
const AI_MAX_FILE_HUNK_CHARS: usize = 3_600;
const MAX_CHAPTERS: usize = 6;

fn now_iso_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

// ============================================================================
// Unified Diff Hunk Extraction
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct FileHunkInfo {
    pub raw_hunk: String,
    pub added_lines: Vec<String>,
    pub deleted_lines: Vec<String>,
}

fn unquote_git_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        trimmed.to_string()
    }
}

const GIT_DIFF_PREFIXES: [&str; 6] = ["b/", "w/", "i/", "c/", "o/", "a/"];

fn extract_path_from_diff_header(line: &str) -> Option<String> {
    let rest = line.strip_prefix("diff --git ")?;
    // Handle standard `a/... b/...` as well as git mnemonicPrefix (`c/... w/...`, `i/... w/...`, `o/...`)
    for prefix in ["b/", "w/", "i/", "c/", "o/"] {
        let needle = format!(" {prefix}");
        if let Some(idx) = rest.rfind(&needle) {
            return Some(unquote_git_path(&rest[idx + needle.len()..]));
        }
        let quoted_needle = format!(" \"{prefix}");
        if let Some(idx) = rest.rfind(&quoted_needle) {
            let quoted = format!("\"{}", &rest[idx + quoted_needle.len()..]);
            return Some(unquote_git_path(&quoted));
        }
    }
    None
}

fn strip_git_header_path(line: &str, marker: &str) -> Option<String> {
    let rest = line.strip_prefix(marker)?;
    if rest.trim() == "/dev/null" {
        return None;
    }
    for prefix in GIT_DIFF_PREFIXES {
        if let Some(p) = rest.strip_prefix(prefix) {
            let cleaned = unquote_git_path(p);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
        let quoted_prefix = format!("\"{prefix}");
        if let Some(p) = rest.strip_prefix(&quoted_prefix) {
            let cleaned = unquote_git_path(&format!("\"{p}"));
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    let cleaned = unquote_git_path(rest);
    (!cleaned.is_empty()).then_some(cleaned)
}

pub fn parse_diff_hunks_by_file(raw_diff: &str) -> HashMap<String, FileHunkInfo> {
    let mut map: HashMap<String, FileHunkInfo> = HashMap::new();
    let mut current_path: Option<String> = None;
    let mut current_buf = String::new();
    let mut added: Vec<String> = Vec::new();
    let mut deleted: Vec<String> = Vec::new();
    let mut in_file = false;
    let mut in_hunk = false;

    let flush = |map: &mut HashMap<String, FileHunkInfo>,
                 path: &mut Option<String>,
                 buf: &mut String,
                 added: &mut Vec<String>,
                 deleted: &mut Vec<String>| {
        if let Some(p) = path.take() {
            let entry = map.entry(p).or_default();
            if !entry.raw_hunk.is_empty() && !entry.raw_hunk.ends_with('\n') {
                entry.raw_hunk.push('\n');
            }
            entry.raw_hunk.push_str(buf);
            entry.added_lines.append(added);
            entry.deleted_lines.append(deleted);
        }
        buf.clear();
        added.clear();
        deleted.clear();
    };

    for line in raw_diff.lines() {
        if line.starts_with("diff --git ") {
            flush(
                &mut map,
                &mut current_path,
                &mut current_buf,
                &mut added,
                &mut deleted,
            );
            current_path = extract_path_from_diff_header(line);
            in_file = true;
            in_hunk = false;
            current_buf.push_str(line);
            current_buf.push('\n');
            continue;
        }

        if !in_file {
            continue;
        }

        if !in_hunk {
            if let Some(cleaned) = strip_git_header_path(line, "+++ ") {
                current_path = Some(cleaned);
            } else if current_path.is_none() && line.starts_with("--- ") {
                current_path = strip_git_header_path(line, "--- ");
            } else if line.starts_with("@@ ") {
                in_hunk = true;
            }
        } else if line.starts_with("@@ ") {
            // Subsequent hunk header within the same file
        } else if let Some(content) = line.strip_prefix('+') {
            added.push(content.to_string());
        } else if let Some(content) = line.strip_prefix('-') {
            deleted.push(content.to_string());
        }

        current_buf.push_str(line);
        current_buf.push('\n');
    }

    flush(
        &mut map,
        &mut current_path,
        &mut current_buf,
        &mut added,
        &mut deleted,
    );

    map
}

// ============================================================================
// Stage 1 Deterministic Risk × Reversibility Classifier
// ============================================================================

#[derive(Debug, Clone)]
pub struct ClassifiedFile {
    pub file: ChangeGuideFile,
    pub hard_escalated: bool,
}

fn path_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_lockfile(path: &str) -> bool {
    let base = path_basename(path).to_ascii_lowercase();
    matches!(
        base.as_str(),
        "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "bun.lockb"
            | "cargo.lock"
            | "go.sum"
            | "poetry.lock"
            | "uv.lock"
            | "gemfile.lock"
            | "composer.lock"
            | "flake.lock"
            | "pipfile.lock"
            | "npm-shrinkwrap.json"
    )
}

fn is_static_asset(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    // Note: `.svg` is XML text (can contain `<script>`/`onload=`) and is NOT skipped before security checks.
    [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".icns", ".woff", ".woff2", ".ttf",
        ".otf", ".eot", ".mp3", ".mp4", ".wav", ".pdf",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

fn is_svg_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".svg")
}

fn is_generated_or_vendored(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.contains("/__snapshots__/")
        || lower.starts_with("__snapshots__/")
        || lower.contains("/dist/")
        || lower.starts_with("dist/")
        || lower.contains("/vendor/")
        || lower.starts_with("vendor/")
        || lower.contains("/third_party/")
        || lower.starts_with("third_party/")
        || lower.contains("/node_modules/")
        || base.ends_with(".pb.go")
        || base.ends_with(".pb.rs")
        || base.contains(".generated.")
        || base.contains("_generated.")
        || base.ends_with(".gen.ts")
        || base.ends_with(".gen.js")
        || base.ends_with(".gen.go")
        || base.ends_with(".snap")
        || base.ends_with(".min.js")
        || base.ends_with(".min.css")
        || base.ends_with(".js.map")
        || base.ends_with(".css.map")
}

fn is_agent_instruction_doc(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.starts_with(".agents/")
        || lower.contains("/.agents/")
        || base == "agents.md"
        || base == "claude.md"
        || lower.starts_with(".claude/")
        || lower.contains("/.claude/")
}

fn is_plain_doc(path: &str) -> bool {
    if is_agent_instruction_doc(path) {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    base.ends_with(".md")
        || base.ends_with(".mdx")
        || base.ends_with(".rst")
        || base.ends_with(".txt")
        || base == "license"
        || base.starts_with("license.")
        || base.starts_with("changelog")
        || base.starts_with("readme")
}

fn is_test_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.starts_with("tests/")
        || lower.contains("/tests/")
        || lower.starts_with("__tests__/")
        || lower.contains("/__tests__/")
        || lower.starts_with("test/")
        || lower.contains("/test/")
        || lower.starts_with("spec/")
        || lower.contains("/spec/")
        || base.contains(".test.")
        || base.contains(".spec.")
        || base.contains("_test.")
        || base.contains("_tests.")
        || base.starts_with("test_")
}

fn is_ui_style_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".css", ".scss", ".sass", ".less"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_ui_component_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".svelte", ".tsx", ".jsx", ".vue", ".html"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_small_helper_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    [
        "util",
        "utils",
        "helper",
        "helpers",
        "format",
        "constants",
        "icons",
        "theme",
        "colors",
    ]
    .iter()
    .any(|kw| base.contains(kw))
}

fn path_has_token(path: &str, tokens: &[&str]) -> bool {
    let lower = path.to_ascii_lowercase();
    for segment in lower.split(['/', '\\', '.', '-', '_']) {
        if tokens.iter().any(|t| segment == *t) {
            return true;
        }
    }
    false
}

fn is_security_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    if base == ".env" || base.starts_with(".env.") {
        return true;
    }
    if [
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".der",
        ".pem",
        ".key",
        ".crt",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
    {
        return true;
    }
    if lower.contains(".claude/settings")
        || lower.contains(".agents/hooks")
        || base == "hooks.json"
        || base == "permissions.json"
        || base == "mcp.json"
        || base == ".mcp.json"
    {
        return true;
    }
    if lower.contains("approval_gate") || lower.contains("session_token") {
        return true;
    }
    path_has_token(
        &lower,
        &[
            "auth",
            "security",
            "rbac",
            "permission",
            "permissions",
            "middleware",
            "token",
            "secret",
            "secrets",
            "oauth",
            "cors",
            "csp",
            "jwt",
            "crypto",
            "acl",
            "policy",
            "cert",
            "certs",
        ],
    )
}

fn is_schema_or_migration_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.starts_with("migrations/")
        || lower.contains("/migrations/")
        || lower.contains("/migration/")
        || lower.ends_with(".sql")
        || lower.ends_with(".sqlite")
        || lower.ends_with(".sqlite3")
        || lower.ends_with(".db")
        || lower.ends_with(".db3")
        || base.starts_with("schema.")
        || base.starts_with("migration")
        || base == "db.rs"
        || base == "database.rs"
        || base == "database.ts"
        || base == "prisma.schema"
}

fn is_api_contract_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.contains("/routes/")
        || lower.starts_with("routes/")
        || lower.contains("/api/")
        || lower.starts_with("api/")
        || lower.ends_with(".proto")
        || lower.ends_with(".graphql")
        || lower.ends_with(".gql")
        || base.starts_with("openapi")
        || base.starts_with("swagger")
        || base.contains("webhook")
        || base.contains("tool_schema")
        || matches!(
            base,
            "routes.rs" | "router.rs" | "models.rs" | "api.ts" | "api.rs" | "types.ts"
        )
        || lower.ends_with("src/bin/clankers.rs")
}

fn is_infra_config_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let base = path_basename(&lower);
    lower.starts_with(".github/workflows/")
        || lower.contains("/.github/workflows/")
        || lower.starts_with("terraform/")
        || lower.contains("/terraform/")
        || lower.ends_with(".tf")
        || lower.starts_with("k8s/")
        || lower.contains("/k8s/")
        || lower.starts_with("helm/")
        || lower.contains("/helm/")
        || base.starts_with("dockerfile")
        || base.starts_with("docker-compose")
        || base.starts_with(".gitlab-ci")
        || base.starts_with("electron-builder")
        || matches!(
            base,
            "cargo.toml"
                | "package.json"
                | "procfile"
                | "fly.toml"
                | "vercel.json"
                | "netlify.toml"
                | "makefile"
                | "justfile"
        )
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("<!--")
}

fn has_secret_literal(line: &str) -> bool {
    let trimmed = line.trim();
    if is_comment_line(trimmed) {
        return false;
    }
    if trimmed.contains("AKIA") && trimmed.len() >= 20 {
        // Check for AWS access key pattern AKIA + 16 alnum uppercase
        if let Some(pos) = trimmed.find("AKIA") {
            let tail = &trimmed[pos + 4..];
            if tail.len() >= 16
                && tail
                    .chars()
                    .take(16)
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            {
                return true;
            }
        }
    }
    if trimmed.contains("-----BEGIN PRIVATE KEY")
        || trimmed.contains("-----BEGIN RSA PRIVATE KEY")
        || trimmed.contains("-----BEGIN EC PRIVATE KEY")
        || trimmed.contains("ghp_")
        || trimmed.contains("sk_live_")
        || trimmed.contains("sk-proj-")
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if (lower.contains("api_key")
        || lower.contains("secret_key")
        || lower.contains("client_secret")
        || lower.contains("private_key")
        || lower.contains("password"))
        && !lower.contains("env::var")
        && !lower.contains("process.env")
        && !lower.contains("placeholder")
        && !lower.contains("example")
        && !lower.contains("dummy")
        && !lower.contains("default")
    {
        for quote in ['"', '\''] {
            if let Some(eq_idx) = trimmed.find('=').or_else(|| trimmed.find(':')) {
                let rhs = trimmed[eq_idx + 1..].trim();
                if let Some(after_q) = rhs.strip_prefix(quote) {
                    if let Some(end_q) = after_q.find(quote) {
                        let val = &after_q[..end_q];
                        if val.len() >= 12 && !val.contains(' ') && !val.starts_with("http") {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Checks for standalone function calls like `eval(` or `exec(` without matching
/// longer identifiers such as `retrieval(`. When `allow_dot` is false, also ignores
/// method calls like `regex.exec(`.
fn contains_call_ident(line: &str, ident: &str, allow_dot: bool) -> bool {
    let needle = format!("{ident}(");
    let mut start = 0;
    while let Some(rel_idx) = line[start..].find(&needle) {
        let idx = start + rel_idx;
        let prev_ok = if idx == 0 {
            true
        } else {
            let prev = line[..idx].chars().next_back().unwrap_or(' ');
            let is_ident = prev.is_ascii_alphanumeric() || prev == '_';
            !is_ident && (allow_dot || prev != '.')
        };
        if prev_ok {
            return true;
        }
        start = idx + needle.len();
    }
    false
}

fn detect_security_hunk(hunk: &FileHunkInfo, is_markup: bool) -> Option<&'static str> {
    for line in &hunk.added_lines {
        let trimmed = line.trim();
        if is_comment_line(trimmed) {
            continue;
        }
        if has_secret_literal(trimmed) {
            return Some("secret-literal");
        }
        let lower = trimmed.to_ascii_lowercase();
        if is_markup
            && (lower.contains("<script")
                || lower.contains("onload=")
                || lower.contains("onerror=")
                || lower.contains("javascript:"))
        {
            return Some("unsafe-sink");
        }
        if trimmed.contains("dangerouslySetInnerHTML")
            || trimmed.contains("innerHTML =")
            || trimmed.contains("outerHTML =")
            || contains_call_ident(trimmed, "eval", true)
            || contains_call_ident(trimmed, "exec", false)
            || trimmed.contains("new Function(")
            || trimmed.contains("execSync(")
            || trimmed.contains("child_process")
            || trimmed.contains("os.system(")
            || trimmed.contains("os.popen(")
            || (lower.contains("subprocess") && lower.contains("shell=true"))
            || trimmed.contains("Command::new(\"sh\")")
            || trimmed.contains("Command::new(\"bash\")")
            || trimmed.contains("unsafe {")
        {
            return Some("unsafe-sink");
        }
        // Dynamic SQL interpolation
        let upper = trimmed.to_ascii_uppercase();
        if (trimmed.contains("format!(\"") && (upper.contains("SELECT ") || upper.contains("DELETE ") || upper.contains("UPDATE ") || upper.contains("INSERT ")))
            || (trimmed.contains("${")
                && (upper.contains("SELECT ")
                    || upper.contains("DELETE ")
                    || upper.contains("UPDATE ")
                    || upper.contains("INSERT ")))
        {
            return Some("sql-interpolation");
        }
    }
    None
}

fn detect_schema_ddl_hunk(hunk: &FileHunkInfo) -> Option<(&'static str, bool)> {
    let mut destructive = false;
    let mut found = false;
    for line in hunk.added_lines.iter().chain(hunk.deleted_lines.iter()) {
        let trimmed = line.trim();
        if is_comment_line(trimmed) {
            continue;
        }
        let upper = trimmed.to_ascii_uppercase();
        if upper.contains("DROP TABLE")
            || upper.contains("DROP COLUMN")
            || upper.contains("TRUNCATE TABLE")
            || upper.contains("DELETE FROM ")
        {
            destructive = true;
            found = true;
        } else if upper.contains("CREATE TABLE")
            || upper.contains("ALTER TABLE")
            || trimmed.contains("ensure_column(")
            || upper.contains("PRAGMA USER_VERSION")
        {
            found = true;
        }
    }
    if found {
        Some((
            if destructive {
                "destructive-ddl"
            } else {
                "schema-ddl"
            },
            destructive,
        ))
    } else {
        None
    }
}

fn detect_api_contract_hunk(hunk: &FileHunkInfo) -> Option<bool> {
    let mut matched = false;
    let mut has_breaking_deletion = false;
    for line in &hunk.added_lines {
        let trimmed = line.trim();
        if trimmed.contains(".route(\"/api/")
            || trimmed.contains("pub struct ")
            || trimmed.contains("export interface ")
            || trimmed.contains("app.get(")
            || trimmed.contains("app.post(")
            || trimmed.contains("router.get(")
            || trimmed.contains("router.post(")
        {
            matched = true;
        }
    }
    for line in &hunk.deleted_lines {
        let trimmed = line.trim();
        if trimmed.contains(".route(\"/api/")
            || trimmed.starts_with("pub ")
            || trimmed.starts_with("export interface ")
        {
            matched = true;
            has_breaking_deletion = true;
        }
    }
    matched.then_some(has_breaking_deletion)
}

fn detect_removed_guard_hunk(hunk: &FileHunkInfo) -> bool {
    let added_set: HashSet<&str> = hunk.added_lines.iter().map(|s| s.trim()).collect();
    for line in &hunk.deleted_lines {
        let trimmed = line.trim();
        if is_comment_line(trimmed) || added_set.contains(trimmed) {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_throw_or_err = trimmed.contains("return Err(")
            || trimmed.contains("bail!(")
            || trimmed.contains("ensure!(")
            || trimmed.starts_with("throw ")
            || trimmed.contains(" throw ")
            || trimmed == "raise"
            || trimmed.starts_with("raise ")
            || trimmed.contains(" raise ")
            || trimmed.contains("StatusCode::UNAUTHORIZED")
            || trimmed.contains("StatusCode::FORBIDDEN")
            || lower.contains("check_auth");
        if is_throw_or_err {
            return true;
        }
        let is_if_guard = (lower.starts_with("if ") || lower.starts_with("} else if "))
            && (lower.contains("err")
                || lower.contains("auth")
                || lower.contains("allow")
                || lower.contains("perm")
                || lower.contains("valid")
                || lower.contains("forbidden")
                || lower.contains("unauthorized")
                || lower.contains("is_empty")
                || lower.contains("is_none")
                || lower.contains("== null")
                || lower.contains("=== null")
                || lower.contains("== undefined")
                || lower.contains("return"));
        if is_if_guard {
            return true;
        }
    }
    false
}

fn is_assertion_line(trimmed: &str) -> bool {
    trimmed.contains("assert!(")
        || trimmed.contains("assert_eq!(")
        || trimmed.contains("assert_ne!(")
        || trimmed.contains("expect(")
        || trimmed.contains("assert.")
        || trimmed.starts_with("assert ")
}

fn detect_weakened_test_hunk(hunk: &FileHunkInfo, status: &str) -> bool {
    // Deleting an entire test file is the strongest form of test weakening.
    if status == "D" {
        return true;
    }
    for line in &hunk.added_lines {
        let trimmed = line.trim();
        if is_comment_line(trimmed) {
            continue;
        }
        if trimmed.contains(".skip(")
            || trimmed.contains("test.skip")
            || trimmed.contains("it.skip")
            || trimmed.contains("describe.skip")
            || trimmed.contains("xit(")
            || trimmed.contains("xdescribe(")
            || trimmed.contains("#[ignore")
            || trimmed.contains("@pytest.mark.skip")
            || trimmed.contains("t.Skip(")
        {
            return true;
        }
    }
    let deleted_asserts = hunk
        .deleted_lines
        .iter()
        .filter(|l| !is_comment_line(l.trim()) && is_assertion_line(l.trim()))
        .count();
    let added_asserts = hunk
        .added_lines
        .iter()
        .filter(|l| !is_comment_line(l.trim()) && is_assertion_line(l.trim()))
        .count();
    if deleted_asserts > 0 && deleted_asserts > added_asserts {
        return true;
    }
    false
}

fn push_unique_signal(signals: &mut Vec<String>, sig: &str) {
    if !signals.iter().any(|s| s == sig) {
        signals.push(sig.to_string());
    }
}

pub fn classify_file(file: &ScopedDiffFile, hunk: Option<&FileHunkInfo>) -> ClassifiedFile {
    let path = &file.path;
    let empty_hunk = FileHunkInfo::default();
    let h = hunk.unwrap_or(&empty_hunk);
    let loc = file.additions + file.deletions;

    // 1. Verified lockfiles never run code-hunk heuristics
    if is_lockfile(path) {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Lockfile,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Auto-generated dependency lockfile; review manifest changes instead."
                    .to_string(),
                signals: vec!["lockfile".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    // 2. Hard Escalation Overrides (inspecting BOTH path and diff hunks — runs BEFORE static-asset/binary)
    let mut hard_escalated = false;
    let mut signals: Vec<String> = Vec::new();
    let mut reasons: Vec<String> = Vec::new();
    let mut best_category: Option<FileCategory> = None;
    let mut risk = RiskLevel::Low;
    let mut reversibility = ReversibilityLevel::TwoWay;

    let is_test = is_test_path(path);
    let is_doc = is_plain_doc(path);
    let is_agent_doc = is_agent_instruction_doc(path);
    let is_gen = is_generated_or_vendored(path);
    let is_svg = is_svg_path(path);
    let is_markup = is_svg || is_ui_component_path(path);

    // 2a. Security / Auth / Permissions / Secrets (including binary certs/keys & SVG <script>)
    let sec_path = is_security_path(path);
    let sec_hunk = if !is_doc && !is_gen && !file.is_binary {
        detect_security_hunk(h, is_markup)
    } else {
        None
    };
    let agent_doc_security = is_agent_doc
        && h.added_lines.iter().any(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("permission")
                || low.contains("bypass")
                || low.contains("hook")
                || low.contains("sudo")
                || low.contains("secret")
        });

    if sec_path || sec_hunk.is_some() || agent_doc_security {
        hard_escalated = true;
        best_category = Some(FileCategory::SecurityAuth);
        push_unique_signal(&mut signals, "security");
        if let Some(sig) = sec_hunk {
            push_unique_signal(&mut signals, sig);
            risk = risk.max(RiskLevel::VeryHigh);
            reversibility = reversibility.max(if sig == "secret-literal" {
                ReversibilityLevel::OneWay
            } else {
                ReversibilityLevel::Costly
            });
            reasons.push(match sig {
                "secret-literal" => "Potential hardcoded secret or credential literal detected in diff hunk.".to_string(),
                "sql-interpolation" => "Dynamic SQL string interpolation detected; verify injection safety.".to_string(),
                _ => "Potentially unsafe execution/DOM sink detected in diff hunk.".to_string(),
            });
        } else if agent_doc_security {
            push_unique_signal(&mut signals, "agent-permissions");
            risk = risk.max(RiskLevel::High);
            reversibility = reversibility.max(ReversibilityLevel::Costly);
            reasons.push("Modifies agent permission/hook policy instructions.".to_string());
        } else {
            risk = risk.max(RiskLevel::High);
            reversibility = reversibility.max(ReversibilityLevel::Costly);
            reasons.push(
                "Touches auth, permissions, middleware, or secret configuration; verify access boundaries."
                    .to_string(),
            );
        }
    }

    // 2b. Irreversible / One-Way Door Data & Schema Changes
    let schema_path = is_schema_or_migration_path(path);
    let schema_hunk = if !is_test && !is_doc && !is_gen {
        detect_schema_ddl_hunk(h)
    } else {
        None
    };
    if schema_path || schema_hunk.is_some() {
        hard_escalated = true;
        if best_category.is_none() {
            best_category = Some(FileCategory::SchemaMigration);
        }
        push_unique_signal(&mut signals, "one-way-door");
        push_unique_signal(&mut signals, "schema");
        reversibility = reversibility.max(ReversibilityLevel::OneWay);
        if let Some((sig, destructive)) = schema_hunk {
            push_unique_signal(&mut signals, sig);
            risk = risk.max(if destructive {
                RiskLevel::VeryHigh
            } else {
                RiskLevel::High
            });
            reasons.push(if destructive {
                "Destructive DDL/data mutation in hunk; hard to reverse once applied.".to_string()
            } else {
                "Persisted schema/DDL change; verify migration idempotency and backward compatibility."
                    .to_string()
            });
        } else {
            risk = risk.max(RiskLevel::High);
            reasons.push(
                "Modifies database/schema persistence layer; verify migration safety and rollback impact."
                    .to_string(),
            );
        }
    }

    // 2c. Public / External API & Wire Contracts
    let api_path = is_api_contract_path(path);
    let api_hunk_breaking = if api_path && !is_doc && !is_gen {
        detect_api_contract_hunk(h)
    } else {
        None
    };
    if api_path {
        hard_escalated = true;
        if best_category.is_none() {
            best_category = Some(FileCategory::ApiContract);
        }
        push_unique_signal(&mut signals, "api-contract");
        let breaking = api_hunk_breaking.unwrap_or(false) && file.deletions > 0;
        if breaking {
            push_unique_signal(&mut signals, "breaking-surface");
            reversibility = reversibility.max(ReversibilityLevel::OneWay);
            risk = risk.max(RiskLevel::High);
            reasons.push(
                "Modifies or removes public API/wire contract fields or routes; verify client compatibility."
                    .to_string(),
            );
        } else {
            push_unique_signal(&mut signals, "costly-rollback");
            reversibility = reversibility.max(ReversibilityLevel::Costly);
            risk = risk.max(RiskLevel::High);
            reasons.push(
                "Changes HTTP route, CLI contract, or serialized wire types shared across boundaries."
                    .to_string(),
            );
        }
    }

    // 2d. Infra / CI / Deploy / Dependency manifests
    if is_infra_config_path(path) {
        hard_escalated = true;
        if best_category.is_none() {
            best_category = Some(FileCategory::InfraConfig);
        }
        push_unique_signal(&mut signals, "infra-config");
        push_unique_signal(&mut signals, "costly-rollback");
        let base = path_basename(path).to_ascii_lowercase();
        let high_infra = base != "cargo.toml" && base != "package.json";
        risk = risk.max(if high_infra {
            RiskLevel::High
        } else {
            RiskLevel::Typical
        });
        reversibility = reversibility.max(ReversibilityLevel::Costly);
        reasons.push(if high_infra {
            "Changes CI, deployment, or infrastructure configuration with broad blast radius."
                .to_string()
        } else {
            "Updates package dependencies or build scripts; verify supply-chain and build impact."
                .to_string()
        });
    }

    // 2e. Weakened tests (including deleted test files or skipped/removed assertions)
    if is_test && detect_weakened_test_hunk(h, &file.status) {
        hard_escalated = true;
        if best_category.is_none() {
            best_category = Some(FileCategory::Test);
        }
        push_unique_signal(&mut signals, "weakened-test");
        risk = risk.max(RiskLevel::High);
        reasons.push(if file.status == "D" {
            "Deletes an entire test file; verify test coverage was not silently lost.".to_string()
        } else {
            "Skips tests or removes assertions while keeping test file; verify coverage wasn't weakened."
                .to_string()
        });
    }

    // 2f. Removed guards / validations / error paths in hunks
    if !is_test && !is_doc && !is_gen && !file.is_binary && !file.is_rename_only && !file.is_whitespace_only {
        if detect_removed_guard_hunk(h) {
            hard_escalated = true;
            push_unique_signal(&mut signals, "removed-guard");
            risk = risk.max(RiskLevel::High);
            reversibility = reversibility.max(ReversibilityLevel::Costly);
            reasons.push(
                "Removes a guard clause, validation, or error-handling path; verify edge cases remain protected."
                    .to_string(),
            );
        }
    }

    // 2g. Fail-safe: non-binary code/markup file with changed lines but no parsed hunk available
    let has_parsed_hunk = hunk.is_some_and(|info| !info.added_lines.is_empty() || !info.deleted_lines.is_empty());
    if !hard_escalated
        && !file.is_binary
        && !file.is_rename_only
        && !file.is_whitespace_only
        && !is_gen
        && !is_doc
        && !is_static_asset(path)
        && loc > 0
        && !has_parsed_hunk
    {
        hard_escalated = true;
        push_unique_signal(&mut signals, "hunk-unavailable");
        risk = risk.max(RiskLevel::High);
        reasons.push(
            "Diff hunk was unavailable for automated safety inspection; promoted to Must Review."
                .to_string(),
        );
    }

    if hard_escalated {
        let category = best_category.unwrap_or_else(|| {
            if is_ui_component_path(path) || is_ui_style_path(path) {
                FileCategory::Ui
            } else if is_test {
                FileCategory::Test
            } else if is_svg {
                FileCategory::Asset
            } else {
                FileCategory::Implementation
            }
        });
        let reason = if reasons.is_empty() {
            "Escalated for careful review due to high risk or reversibility impact.".to_string()
        } else {
            reasons.join(" ")
        };
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::MustReview,
                category,
                risk,
                reversibility,
                additions: file.additions,
                deletions: file.deletions,
                reason,
                signals,
                default_collapsed: false,
            },
            hard_escalated: true,
        };
    }

    // 3. Low Priority Signals (ONLY when no Hard Escalation triggered)
    if is_static_asset(path) || is_svg || file.is_binary {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Asset,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: if file.is_binary {
                    "Binary file change without security/schema triggers; inspect externally if needed."
                        .to_string()
                } else {
                    "Static media/vector/font asset without script triggers; low behavioral risk."
                        .to_string()
                },
                signals: vec!["static-asset".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_gen {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Generated,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Generated, vendored, or snapshot artifact.".to_string(),
                signals: vec!["generated".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if file.is_rename_only {
        let reason = match file.old_path.as_deref() {
            Some(old) => format!("Pure file rename from `{old}` with zero content changes (R100)."),
            None => "Pure file rename with zero content changes (R100).".to_string(),
        };
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Rename,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason,
                signals: vec!["rename-only".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if file.is_whitespace_only {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Formatting,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Whitespace/formatting-only change with zero semantic diff.".to_string(),
                signals: vec!["whitespace-only".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_agent_doc {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::Skim,
                category: FileCategory::Documentation,
                risk: RiskLevel::Typical,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Updates agent instructions or skill guidance; skim for behavior changes."
                    .to_string(),
                signals: vec!["agent-instructions".to_string(), "two-way-door".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_doc {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: FileCategory::Documentation,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Documentation/markdown edit without runtime behavior impact.".to_string(),
                signals: vec!["docs-only".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    // 4. Skim Signals (two-way door, low blast radius, real behavior)
    if is_test {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::Skim,
                category: FileCategory::Test,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Test coverage update with intact assertions; two-way door.".to_string(),
                signals: vec!["test-coverage".to_string(), "two-way-door".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_ui_style_path(path) {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::Skim,
                category: FileCategory::Ui,
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Isolated styling/CSS change; easily reversible two-way door.".to_string(),
                signals: vec!["ui-style".to_string(), "two-way-door".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_ui_component_path(path) {
        let ui_risk = if loc <= 30 {
            RiskLevel::Low
        } else {
            RiskLevel::Typical
        };
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::Skim,
                category: FileCategory::Ui,
                risk: ui_risk,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Isolated UI component/view change without security or contract triggers; two-way door."
                    .to_string(),
                signals: vec!["ui-component".to_string(), "two-way-door".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    if is_small_helper_path(path) && loc <= 40 {
        return ClassifiedFile {
            file: ChangeGuideFile {
                path: path.clone(),
                status: file.status.clone(),
                tier: ReviewTier::Skim,
                category: FileCategory::Implementation,
                risk: RiskLevel::Typical,
                reversibility: ReversibilityLevel::TwoWay,
                additions: file.additions,
                deletions: file.deletions,
                reason: "Small isolated helper/utility change; low blast radius two-way door."
                    .to_string(),
                signals: vec!["isolated-helper".to_string(), "two-way-door".to_string()],
                default_collapsed: true,
            },
            hard_escalated: false,
        };
    }

    // 5. Default: Core backend / domain implementation — promote upward when uncertain!
    let impl_risk = if loc > 150 {
        RiskLevel::High
    } else {
        RiskLevel::Typical
    };
    let impl_rev = if loc > 250 {
        ReversibilityLevel::Costly
    } else {
        ReversibilityLevel::TwoWay
    };
    let mut impl_signals = vec!["core-logic".to_string()];
    if loc > 150 {
        impl_signals.push("large-change".to_string());
    }

    ClassifiedFile {
        file: ChangeGuideFile {
            path: path.clone(),
            status: file.status.clone(),
            tier: ReviewTier::MustReview,
            category: FileCategory::Implementation,
            risk: impl_risk,
            reversibility: impl_rev,
            additions: file.additions,
            deletions: file.deletions,
            reason: format!(
                "Core implementation change (+{} / -{}); review behavioral logic and edge cases.",
                file.additions, file.deletions
            ),
            signals: impl_signals,
            default_collapsed: false,
        },
        hard_escalated: false,
    }
}

// ============================================================================
// Deterministic Chapter Grouping & Guide Builder
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ChapterBucket {
    Security,
    Schema,
    Api,
    Infra,
    Core,
    Ui,
    Tests,
}

impl ChapterBucket {
    fn canonical_order(self) -> usize {
        match self {
            Self::Security => 0,
            Self::Schema => 1,
            Self::Api => 2,
            Self::Infra => 3,
            Self::Core => 4,
            Self::Ui => 5,
            Self::Tests => 6,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Security => "Security, Auth & Permissions",
            Self::Schema => "Data & Schema Changes",
            Self::Api => "API & Wire Contracts",
            Self::Infra => "Infrastructure & Dependencies",
            Self::Core => "Core Backend & Domain Logic",
            Self::Ui => "UI & Interactive Views",
            Self::Tests => "Tests & Verification",
        }
    }

    fn from_file(f: &ChangeGuideFile) -> Self {
        match f.category {
            FileCategory::SecurityAuth => Self::Security,
            FileCategory::SchemaMigration => Self::Schema,
            FileCategory::ApiContract => Self::Api,
            FileCategory::InfraConfig => Self::Infra,
            FileCategory::Ui => Self::Ui,
            FileCategory::Test => Self::Tests,
            FileCategory::Implementation
            | FileCategory::Documentation
            | FileCategory::Lockfile
            | FileCategory::Generated
            | FileCategory::Formatting
            | FileCategory::Rename
            | FileCategory::Asset => Self::Core,
        }
    }
}

fn format_risk_phrase(risk: RiskLevel) -> &'static str {
    match risk {
        RiskLevel::VeryHigh => "very high risk",
        RiskLevel::High => "high risk",
        RiskLevel::Typical => "typical risk",
        RiskLevel::Low => "low risk",
    }
}

fn format_reversibility_phrase(rev: ReversibilityLevel) -> &'static str {
    match rev {
        ReversibilityLevel::OneWay => "one-way door (hard to roll back once deployed/persisted)",
        ReversibilityLevel::Costly => "costly rollback (cross-boundary or stateful impact)",
        ReversibilityLevel::TwoWay => "two-way door (isolated and easy to revert)",
    }
}

fn build_chapter_narrative(
    bucket: ChapterBucket,
    files: &[ChangeGuideFile],
    commit_subjects: &[String],
) -> (String, String) {
    let add: usize = files.iter().map(|f| f.additions).sum();
    let del: usize = files.iter().map(|f| f.deletions).sum();
    let file_names: Vec<&str> = files.iter().take(4).map(|f| path_basename(&f.path)).collect();
    let list_str = if files.len() > 4 {
        format!(
            "{} and {} more",
            file_names.join(", "),
            files.len() - 4
        )
    } else {
        file_names.join(", ")
    };

    let max_risk = files
        .iter()
        .map(|f| f.risk)
        .max()
        .unwrap_or(RiskLevel::Low);
    let max_rev = files
        .iter()
        .map(|f| f.reversibility)
        .max()
        .unwrap_or(ReversibilityLevel::TwoWay);

    let base_narrative = match bucket {
        ChapterBucket::Security => format!(
            "Modifies security-sensitive paths across {} ({}, +{} / -{}). Review permission checks, auth boundaries, and any sensitive sinks or secret handling before shipping.",
            if files.len() == 1 { "1 file".to_string() } else { format!("{} files", files.len()) },
            list_str,
            add,
            del
        ),
        ChapterBucket::Schema => format!(
            "Updates persisted storage or schema definitions in {} (+{} / -{}). Confirm table migrations are idempotent and existing records remain readable on upgrade.",
            list_str, add, del
        ),
        ChapterBucket::Api => format!(
            "Changes external HTTP routes, CLI surfaces, or serialized wire types in {} (+{} / -{}). Verify request/response shapes match callers and handle optional fields cleanly.",
            list_str, add, del
        ),
        ChapterBucket::Infra => format!(
            "Adjusts build, dependency, or deployment configuration in {} (+{} / -{}). Check version bounds, build scripts, and CI/runtime side effects.",
            list_str, add, del
        ),
        ChapterBucket::Core => format!(
            "Implements core behavioral logic across {} (+{} / -{}). Focus on control flow, state transitions, and error handling.",
            list_str, add, del
        ),
        ChapterBucket::Ui => format!(
            "Updates UI views and styling in {} (+{} / -{}). Skim visual structure, accessibility semantics, and interactive state bindings.",
            list_str, add, del
        ),
        ChapterBucket::Tests => format!(
            "Updates automated tests in {} (+{} / -{}). Verify test assertions cover key behaviors and no existing coverage was weakened.",
            list_str, add, del
        ),
    };

    let narrative = if let Some(first_commit) = commit_subjects.first() {
        if matches!(
            bucket,
            ChapterBucket::Core | ChapterBucket::Schema | ChapterBucket::Api
        ) {
            format!("{base_narrative} Latest branch commit: \"{first_commit}\".")
        } else {
            base_narrative
        }
    } else {
        base_narrative
    };

    let has_removed_guard = files
        .iter()
        .any(|f| f.signals.iter().any(|s| s == "removed-guard"));
    let has_weakened_test = files
        .iter()
        .any(|f| f.signals.iter().any(|s| s == "weakened-test"));

    let mut why_parts = vec![format!(
        "Rated {} · {}.",
        format_risk_phrase(max_risk),
        format_reversibility_phrase(max_rev)
    )];
    if has_removed_guard {
        why_parts.push("Contains removed validation or error guard — verify edge cases.".to_string());
    }
    if has_weakened_test {
        why_parts.push("Contains skipped test or removed assertion — confirm intentional.".to_string());
    }

    (narrative, why_parts.join(" "))
}

fn build_low_priority_summary(files: &[ChangeGuideFile]) -> String {
    if files.is_empty() {
        return "No low-priority files".to_string();
    }
    let mut counts: Vec<(FileCategory, usize)> = Vec::new();
    for cat in [
        FileCategory::Lockfile,
        FileCategory::Generated,
        FileCategory::Rename,
        FileCategory::Formatting,
        FileCategory::Documentation,
        FileCategory::Asset,
    ] {
        let c = files.iter().filter(|f| f.category == cat).count();
        if c > 0 {
            counts.push((cat, c));
        }
    }
    let other = files
        .iter()
        .filter(|f| {
            !matches!(
                f.category,
                FileCategory::Lockfile
                    | FileCategory::Generated
                    | FileCategory::Rename
                    | FileCategory::Formatting
                    | FileCategory::Documentation
                    | FileCategory::Asset
            )
        })
        .count();
    if other > 0 {
        counts.push((FileCategory::Implementation, other));
    }

    let labels: Vec<String> = counts
        .into_iter()
        .map(|(cat, c)| match cat {
            FileCategory::Lockfile => {
                if c == 1 {
                    "1 lockfile".to_string()
                } else {
                    format!("{c} lockfiles")
                }
            }
            FileCategory::Generated => {
                if c == 1 {
                    "1 generated file".to_string()
                } else {
                    format!("{c} generated files")
                }
            }
            FileCategory::Rename => {
                if c == 1 {
                    "1 pure rename".to_string()
                } else {
                    format!("{c} pure renames")
                }
            }
            FileCategory::Formatting => {
                if c == 1 {
                    "1 formatting-only edit".to_string()
                } else {
                    format!("{c} formatting-only edits")
                }
            }
            FileCategory::Documentation => {
                if c == 1 {
                    "1 doc update".to_string()
                } else {
                    format!("{c} doc updates")
                }
            }
            FileCategory::Asset => {
                if c == 1 {
                    "1 static asset".to_string()
                } else {
                    format!("{c} static assets")
                }
            }
            _ => {
                if c == 1 {
                    "1 low-priority file".to_string()
                } else {
                    format!("{c} low-priority files")
                }
            }
        })
        .collect();

    labels.join(", ")
}

fn humanize_branch_title(branch: &str) -> String {
    let stripped = branch
        .rsplit('/')
        .next()
        .unwrap_or(branch)
        .replace(['-', '_'], " ");
    let trimmed = stripped.trim();
    if trimmed.is_empty() {
        return "Branch Changes".to_string();
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "Branch Changes".to_string(),
    }
}

pub fn compute_stats_and_overall(
    chapters: &[ChangeGuideChapter],
    low_priority_files: &[ChangeGuideFile],
) -> (ChangeGuideStats, RiskLevel, ReversibilityLevel) {
    let mut stats = ChangeGuideStats::default();
    let mut overall_risk = RiskLevel::Low;
    let mut overall_rev = ReversibilityLevel::TwoWay;

    for ch in chapters {
        for f in &ch.files {
            stats.total_additions += f.additions;
            stats.total_deletions += f.deletions;
            overall_risk = overall_risk.max(f.risk);
            overall_rev = overall_rev.max(f.reversibility);
            match f.tier {
                ReviewTier::MustReview => {
                    stats.must_review_files += 1;
                    stats.reviewable_additions += f.additions;
                    stats.reviewable_deletions += f.deletions;
                }
                ReviewTier::Skim => {
                    stats.skim_files += 1;
                    stats.reviewable_additions += f.additions;
                    stats.reviewable_deletions += f.deletions;
                }
                ReviewTier::LowPriority => {
                    stats.low_priority_files += 1;
                }
            }
        }
    }

    for f in low_priority_files {
        stats.total_additions += f.additions;
        stats.total_deletions += f.deletions;
        stats.low_priority_files += 1;
        overall_risk = overall_risk.max(f.risk);
        overall_rev = overall_rev.max(f.reversibility);
    }

    (stats, overall_risk, overall_rev)
}

pub fn build_deterministic_guide_with_metadata(
    diff: &ScopedGitDiff,
    reviewed_files: Vec<String>,
) -> (ChangeGuideResponse, HashMap<String, ClassifiedFile>) {
    let now = now_iso_utc();
    if !diff.available {
        return (
            ChangeGuideResponse {
                available: false,
                error: diff
                    .error
                    .clone()
                    .or_else(|| Some("Git repository not available".to_string())),
                source: "deterministic".to_string(),
                scope: diff.scope.clone(),
                requested_scope: diff.requested_scope.clone(),
                branch: diff.branch.clone(),
                base_ref: diff.base_ref.clone(),
                diff_fingerprint: diff.diff_fingerprint.clone(),
                generated_at: now,
                title: "No git repository".to_string(),
                summary: "Open a git repository workspace to generate a Change Guide.".to_string(),
                overall_risk: RiskLevel::Low,
                overall_reversibility: ReversibilityLevel::TwoWay,
                stats: ChangeGuideStats::default(),
                chapters: vec![],
                low_priority: ChangeGuideLowPriority {
                    summary: "No low-priority files".to_string(),
                    files: vec![],
                },
                reviewed_files,
                raw_diff: String::new(),
                truncated: false,
            },
            HashMap::new(),
        );
    }

    if diff.files.is_empty() {
        let scope_label = if diff.scope == "branch" {
            match diff.base_ref.as_deref() {
                Some(b) => format!("branch vs `{b}`"),
                None => "current branch".to_string(),
            }
        } else {
            "uncommitted working tree".to_string()
        };
        return (
            ChangeGuideResponse {
                available: true,
                error: None,
                source: "deterministic".to_string(),
                scope: diff.scope.clone(),
                requested_scope: diff.requested_scope.clone(),
                branch: diff.branch.clone(),
                base_ref: diff.base_ref.clone(),
                diff_fingerprint: diff.diff_fingerprint.clone(),
                generated_at: now,
                title: "Working tree clean".to_string(),
                summary: format!("No changed files detected in {scope_label}."),
                overall_risk: RiskLevel::Low,
                overall_reversibility: ReversibilityLevel::TwoWay,
                stats: ChangeGuideStats::default(),
                chapters: vec![],
                low_priority: ChangeGuideLowPriority {
                    summary: "No low-priority files".to_string(),
                    files: vec![],
                },
                reviewed_files,
                raw_diff: diff.raw_diff.clone(),
                truncated: diff.truncated,
            },
            HashMap::new(),
        );
    }

    let diff_for_hunks = if diff.full_diff.is_empty() {
        &diff.raw_diff
    } else {
        &diff.full_diff
    };
    let hunks = parse_diff_hunks_by_file(diff_for_hunks);
    let mut classified_map: HashMap<String, ClassifiedFile> = HashMap::new();
    let mut bucket_files: HashMap<ChapterBucket, Vec<ChangeGuideFile>> = HashMap::new();
    let mut low_priority_files: Vec<ChangeGuideFile> = Vec::new();

    for f in &diff.files {
        let cf = classify_file(f, hunks.get(&f.path));
        classified_map.insert(f.path.clone(), cf.clone());
        if cf.file.tier == ReviewTier::LowPriority {
            low_priority_files.push(cf.file);
        } else {
            let bucket = ChapterBucket::from_file(&cf.file);
            bucket_files.entry(bucket).or_default().push(cf.file);
        }
    }

    // Cap chapters at MAX_CHAPTERS (6) by folding Infra into Core if all 7 buckets are populated
    if bucket_files.len() > MAX_CHAPTERS {
        if let Some(infra_files) = bucket_files.remove(&ChapterBucket::Infra) {
            bucket_files
                .entry(ChapterBucket::Core)
                .or_default()
                .extend(infra_files);
        }
    }

    let mut chapter_entries: Vec<(ChapterBucket, ChangeGuideChapter)> = bucket_files
        .into_iter()
        .map(|(bucket, mut files)| {
            files.sort_by(|a, b| {
                b.tier
                    .cmp(&a.tier)
                    .then_with(|| b.reversibility.cmp(&a.reversibility))
                    .then_with(|| b.risk.cmp(&a.risk))
                    .then_with(|| (b.additions + b.deletions).cmp(&(a.additions + a.deletions)))
                    .then_with(|| a.path.cmp(&b.path))
            });
            let ch_tier = files
                .iter()
                .map(|f| f.tier)
                .max()
                .unwrap_or(ReviewTier::Skim);
            let ch_risk = files
                .iter()
                .map(|f| f.risk)
                .max()
                .unwrap_or(RiskLevel::Low);
            let ch_rev = files
                .iter()
                .map(|f| f.reversibility)
                .max()
                .unwrap_or(ReversibilityLevel::TwoWay);
            let (narrative, why_review) =
                build_chapter_narrative(bucket, &files, &diff.commit_subjects);

            (
                bucket,
                ChangeGuideChapter {
                    id: String::new(),
                    index: 0,
                    title: bucket.title().to_string(),
                    tier: ch_tier,
                    risk: ch_risk,
                    reversibility: ch_rev,
                    narrative,
                    why_review,
                    intent_mismatch: None,
                    files,
                },
            )
        })
        .collect();

    // Order chapters by Risk × Reversibility (highest tier / one-way doors / highest risk first)
    chapter_entries.sort_by(|(b_a, ch_a), (b_b, ch_b)| {
        ch_b.tier
            .cmp(&ch_a.tier)
            .then_with(|| ch_b.reversibility.cmp(&ch_a.reversibility))
            .then_with(|| ch_b.risk.cmp(&ch_a.risk))
            .then_with(|| b_a.canonical_order().cmp(&b_b.canonical_order()))
    });

    let chapters: Vec<ChangeGuideChapter> = chapter_entries
        .into_iter()
        .enumerate()
        .map(|(idx, (_, mut ch))| {
            ch.index = idx + 1;
            ch.id = format!("ch-{}", idx + 1);
            ch
        })
        .collect();

    low_priority_files.sort_by(|a, b| a.path.cmp(&b.path));
    let low_priority_summary = build_low_priority_summary(&low_priority_files);

    let (stats, overall_risk, overall_reversibility) =
        compute_stats_and_overall(&chapters, &low_priority_files);

    let title = if let Some(first_commit) = diff.commit_subjects.first() {
        first_commit.clone()
    } else if let Some(b) = diff
        .branch
        .as_deref()
        .filter(|b| !matches!(*b, "main" | "master"))
    {
        humanize_branch_title(b)
    } else if let Some(first_ch) = chapters.first() {
        first_ch.title.clone()
    } else {
        "Low-Priority Maintenance Changes".to_string()
    };

    let reviewable_files = stats.must_review_files + stats.skim_files;
    let summary = if reviewable_files == 0 {
        format!(
            "All {} changed file{} are low-priority ({}). No high-risk behavioral changes detected.",
            stats.low_priority_files,
            if stats.low_priority_files == 1 { "" } else { "s" },
            low_priority_summary
        )
    } else {
        let lp_clause = if stats.low_priority_files > 0 {
            format!(
                " ({} low-priority file{} collapsed separately)",
                stats.low_priority_files,
                if stats.low_priority_files == 1 { "" } else { "s" }
            )
        } else {
            String::new()
        };
        format!(
            "{} must-review and {} skim file{} (+{} / -{} reviewable LOC){}. Overall: {}, {}.",
            stats.must_review_files,
            stats.skim_files,
            if stats.skim_files == 1 { "" } else { "s" },
            stats.reviewable_additions,
            stats.reviewable_deletions,
            lp_clause,
            format_risk_phrase(overall_risk),
            format_reversibility_phrase(overall_reversibility)
        )
    };

    let guide = ChangeGuideResponse {
        available: true,
        error: None,
        source: "deterministic".to_string(),
        scope: diff.scope.clone(),
        requested_scope: diff.requested_scope.clone(),
        branch: diff.branch.clone(),
        base_ref: diff.base_ref.clone(),
        diff_fingerprint: diff.diff_fingerprint.clone(),
        generated_at: now,
        title,
        summary,
        overall_risk,
        overall_reversibility,
        stats,
        chapters,
        low_priority: ChangeGuideLowPriority {
            summary: low_priority_summary,
            files: low_priority_files,
        },
        reviewed_files,
        raw_diff: diff.raw_diff.clone(),
        truncated: diff.truncated,
    };

    (guide, classified_map)
}

#[allow(dead_code)]
pub fn build_deterministic_guide(
    diff: &ScopedGitDiff,
    reviewed_files: Vec<String>,
) -> ChangeGuideResponse {
    build_deterministic_guide_with_metadata(diff, reviewed_files).0
}

// ============================================================================
// Stage 2 Optional AI Synthesis
// ============================================================================

#[derive(Debug, Deserialize)]
struct AiGuideFile {
    path: String,
    #[serde(default)]
    tier: Option<ReviewTier>,
    #[serde(default)]
    category: Option<FileCategory>,
    #[serde(default)]
    risk: Option<RiskLevel>,
    #[serde(default)]
    reversibility: Option<ReversibilityLevel>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    signals: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct AiGuideChapter {
    title: String,
    #[serde(default)]
    tier: Option<ReviewTier>,
    #[serde(default)]
    risk: Option<RiskLevel>,
    #[serde(default)]
    reversibility: Option<ReversibilityLevel>,
    #[serde(default)]
    narrative: String,
    #[serde(default)]
    why_review: String,
    #[serde(default)]
    intent_mismatch: Option<String>,
    #[serde(default)]
    files: Vec<AiGuideFile>,
}

#[derive(Debug, Deserialize, Default)]
struct AiLowPriority {
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    files: Vec<AiGuideFile>,
}

#[derive(Debug, Deserialize)]
struct AiGuidePayload {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    chapters: Vec<AiGuideChapter>,
    #[serde(default)]
    low_priority: AiLowPriority,
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Some(trimmed);
    }
    if let Some(fence_start) = trimmed.find("```") {
        let after_fence = &trimmed[fence_start + 3..];
        let body_start = after_fence.find('\n').map(|i| i + 1).unwrap_or(0);
        let body = &after_fence[body_start..];
        if let Some(fence_end) = body.find("```") {
            let inner = body[..fence_end].trim();
            if inner.starts_with('{') && inner.ends_with('}') {
                return Some(inner);
            }
        }
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start {
        Some(&trimmed[start..=end])
    } else {
        None
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("\n... [truncated] ...");
    out
}

fn build_ai_synthesis_prompts(
    diff: &ScopedGitDiff,
    baseline: &ChangeGuideResponse,
    classified: &HashMap<String, ClassifiedFile>,
    chat_title: &str,
    recent_messages: &[ChatMessage],
) -> (String, String) {
    let system_prompt = "You are a senior code reviewer generating a concise, Linear-style Change Guide.\n\
Do NOT invoke any tools, shell commands, or file readers — all diff data is provided in the user prompt.\n\
Respond ONLY with a single valid JSON object (no surrounding markdown prose) matching the requested schema.\n\
Prioritize Risk × Reversibility: one-way doors, security/auth, schema migrations, API contracts, removed guards, and weakened tests MUST be `must_review`.\n\
Never drop any changed file; every file from the input list must appear exactly once across `chapters` or `low_priority.files`.";

    let mut prompt = String::new();
    prompt.push_str("## Change Intent Context\n");
    prompt.push_str(&format!("- Chat title: {}\n", chat_title));
    if let Some(b) = diff.branch.as_deref() {
        prompt.push_str(&format!("- Branch: {}\n", b));
    }
    if let Some(base) = diff.base_ref.as_deref() {
        prompt.push_str(&format!("- Base ref: {}\n", base));
    }
    prompt.push_str(&format!("- Scope: {}\n", diff.scope));

    if !diff.commit_subjects.is_empty() {
        prompt.push_str("- Commit subjects:\n");
        for s in diff.commit_subjects.iter().take(12) {
            prompt.push_str(&format!("  - {}\n", s));
        }
    }

    let user_prompts: Vec<&ChatMessage> = recent_messages
        .iter()
        .filter(|m| m.role == "user" && !m.content.trim().is_empty())
        .rev()
        .take(2)
        .collect();
    if !user_prompts.is_empty() {
        prompt.push_str("- Recent user request(s):\n");
        for m in user_prompts.into_iter().rev() {
            prompt.push_str(&format!("  - {}\n", truncate_chars(m.content.trim(), 500)));
        }
    }

    prompt.push_str("\n## Stage-1 Classified Changed Files\n");
    for f in &diff.files {
        if let Some(cf) = classified.get(&f.path) {
            prompt.push_str(&format!(
                "- `{}` [status={}, +{} -{}, tier={:?}, cat={:?}, risk={:?}, rev={:?}, hard_escalated={}, signals={:?}]\n",
                f.path,
                f.status,
                f.additions,
                f.deletions,
                cf.file.tier,
                cf.file.category,
                cf.file.risk,
                cf.file.reversibility,
                cf.hard_escalated,
                cf.file.signals
            ));
        }
    }

    // Include hunks for non-low-priority files up to budget
    let diff_for_hunks = if diff.full_diff.is_empty() {
        &diff.raw_diff
    } else {
        &diff.full_diff
    };
    let hunks = parse_diff_hunks_by_file(diff_for_hunks);
    prompt.push_str("\n## Diff Hunks (non-low-priority files)\n");
    let mut used_chars = 0usize;
    for ch in &baseline.chapters {
        for f in &ch.files {
            if used_chars >= AI_MAX_TOTAL_HUNK_CHARS {
                break;
            }
            if let Some(h) = hunks.get(&f.path) {
                let rem = AI_MAX_TOTAL_HUNK_CHARS.saturating_sub(used_chars);
                let budget = rem.min(AI_MAX_FILE_HUNK_CHARS);
                if budget < 120 {
                    break;
                }
                let snippet = truncate_chars(&h.raw_hunk, budget);
                used_chars += snippet.chars().count();
                prompt.push_str(&format!("\n### {}\n```diff\n{}\n```\n", f.path, snippet));
            }
        }
    }

    prompt.push_str(
        "\n## Required Output JSON Schema\n\
Return ONLY a JSON object with this exact shape:\n\
{\n\
  \"title\": \"Concise change title (5-10 words)\",\n\
  \"summary\": \"1-2 sentence executive summary of intent and architecture impact.\",\n\
  \"chapters\": [\n\
    {\n\
      \"title\": \"Chapter title\",\n\
      \"tier\": \"must_review | skim\",\n\
      \"risk\": \"low | typical | high | very_high\",\n\
      \"reversibility\": \"two_way | costly | one_way\",\n\
      \"narrative\": \"2-4 sentences explaining why and how these files connect.\",\n\
      \"why_review\": \"Concrete risk + reversibility rationale.\",\n\
      \"intent_mismatch\": null,\n\
      \"files\": [\n\
        {\n\
          \"path\": \"exact/path/from/list\",\n\
          \"tier\": \"must_review | skim\",\n\
          \"category\": \"implementation | schema_migration | api_contract | security_auth | infra_config | ui | test | documentation | lockfile | generated | formatting | rename | asset\",\n\
          \"risk\": \"low | typical | high | very_high\",\n\
          \"reversibility\": \"two_way | costly | one_way\",\n\
          \"reason\": \"Specific 1-sentence reason grounded in the hunk.\",\n\
          \"signals\": [\"short-tag\"]\n\
        }\n\
      ]\n\
    }\n\
  ],\n\
  \"low_priority\": {\n\
    \"summary\": \"Short summary of collapsed low-priority files\",\n\
    \"files\": [\n\
      { \"path\": \"exact/path\", \"category\": \"lockfile\", \"reason\": \"Short reason\" }\n\
    ]\n\
  }\n\
}\n\
Rules:\n\
- Group into 1-6 logical narrative chapters ordered highest Risk × Reversibility first.\n\
- Set `intent_mismatch` to a short warning string ONLY if a chapter contains changes unrelated to or contradicting the stated intent; otherwise `null`.\n\
- Never downgrade any file with `hard_escalated=true` below `must_review`.\n",
    );

    (system_prompt.to_string(), prompt)
}

/// Merges parsed AI JSON with the deterministic baseline while strictly enforcing:
/// - Zero hallucinated paths
/// - Zero duplicate paths
/// - Zero dropped paths
/// - Stage 1 hard-escalation floor preserved
pub fn merge_ai_json_with_baseline(
    raw_ai_text: &str,
    baseline: &ChangeGuideResponse,
    classified: &HashMap<String, ClassifiedFile>,
) -> Result<ChangeGuideResponse, String> {
    let json_slice =
        extract_json_object(raw_ai_text).ok_or_else(|| "No JSON object found in AI response".to_string())?;
    let payload: AiGuidePayload = serde_json::from_str(json_slice)
        .map_err(|e| format!("Failed to parse AI Change Guide JSON: {e}"))?;

    if payload.chapters.is_empty() && payload.low_priority.files.is_empty() {
        return Err("AI Change Guide returned no files".to_string());
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut chapters: Vec<ChangeGuideChapter> = Vec::new();
    let mut low_priority_files: Vec<ChangeGuideFile> = Vec::new();
    let mut forced_escalated_files: Vec<ChangeGuideFile> = Vec::new();

    for ai_ch in payload.chapters {
        let mut ch_files: Vec<ChangeGuideFile> = Vec::new();
        for ai_f in ai_ch.files {
            let Some(base_cf) = classified.get(&ai_f.path) else {
                continue; // ignore hallucinated paths
            };
            if !seen.insert(ai_f.path.clone()) {
                continue; // prevent duplicates
            }

            let mut tier = ai_f.tier.unwrap_or(base_cf.file.tier);
            let mut risk = ai_f.risk.unwrap_or(base_cf.file.risk);
            let mut reversibility = ai_f.reversibility.unwrap_or(base_cf.file.reversibility);
            let category = ai_f.category.unwrap_or(base_cf.file.category);

            if base_cf.hard_escalated {
                tier = ReviewTier::MustReview;
                risk = risk.max(base_cf.file.risk);
                reversibility = reversibility.max(base_cf.file.reversibility);
            }

            let mut signals = base_cf.file.signals.clone();
            for s in ai_f.signals {
                let trimmed = s.trim();
                if !trimmed.is_empty() && signals.len() < 6 {
                    push_unique_signal(&mut signals, trimmed);
                }
            }

            let reason = ai_f
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| base_cf.file.reason.clone());

            let built = ChangeGuideFile {
                path: base_cf.file.path.clone(),
                status: base_cf.file.status.clone(),
                tier,
                category,
                risk,
                reversibility,
                additions: base_cf.file.additions,
                deletions: base_cf.file.deletions,
                reason,
                signals,
                default_collapsed: tier != ReviewTier::MustReview,
            };

            if tier == ReviewTier::LowPriority {
                low_priority_files.push(built);
            } else {
                ch_files.push(built);
            }
        }

        if ch_files.is_empty() {
            continue;
        }

        let max_tier = ch_files
            .iter()
            .map(|f| f.tier)
            .max()
            .unwrap_or(ai_ch.tier.unwrap_or(ReviewTier::Skim));
        let max_risk = ch_files
            .iter()
            .map(|f| f.risk)
            .max()
            .unwrap_or(ai_ch.risk.unwrap_or(RiskLevel::Low));
        let max_rev = ch_files
            .iter()
            .map(|f| f.reversibility)
            .max()
            .unwrap_or(ai_ch.reversibility.unwrap_or(ReversibilityLevel::TwoWay));

        let title = if ai_ch.title.trim().is_empty() {
            "Code Changes".to_string()
        } else {
            ai_ch.title.trim().to_string()
        };
        let narrative = if ai_ch.narrative.trim().is_empty() {
            format!("Covers {} file(s).", ch_files.len())
        } else {
            ai_ch.narrative.trim().to_string()
        };
        let why_review = if ai_ch.why_review.trim().is_empty() {
            format!(
                "Rated {} · {}.",
                format_risk_phrase(max_risk),
                format_reversibility_phrase(max_rev)
            )
        } else {
            ai_ch.why_review.trim().to_string()
        };
        let intent_mismatch = ai_ch
            .intent_mismatch
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        chapters.push(ChangeGuideChapter {
            id: String::new(),
            index: 0,
            title,
            tier: max_tier,
            risk: max_risk,
            reversibility: max_rev,
            narrative,
            why_review,
            intent_mismatch,
            files: ch_files,
        });
    }

    // Process AI low_priority files — enforcing hard-escalation floor!
    for ai_lp in payload.low_priority.files {
        let Some(base_cf) = classified.get(&ai_lp.path) else {
            continue;
        };
        if !seen.insert(ai_lp.path.clone()) {
            continue;
        }
        if base_cf.hard_escalated {
            // Floor enforcement: AI cannot demote a hard-escalated file into low_priority
            forced_escalated_files.push(base_cf.file.clone());
        } else {
            let reason = ai_lp
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| base_cf.file.reason.clone());
            low_priority_files.push(ChangeGuideFile {
                path: base_cf.file.path.clone(),
                status: base_cf.file.status.clone(),
                tier: ReviewTier::LowPriority,
                category: ai_lp.category.unwrap_or(base_cf.file.category),
                risk: RiskLevel::Low,
                reversibility: ReversibilityLevel::TwoWay,
                additions: base_cf.file.additions,
                deletions: base_cf.file.deletions,
                reason,
                signals: base_cf.file.signals.clone(),
                default_collapsed: true,
            });
        }
    }

    // Re-attach any missing files so zero files are ever dropped
    let mut missing_reviewable: Vec<ChangeGuideFile> = Vec::new();
    let mut base_paths: Vec<&String> = classified.keys().collect();
    base_paths.sort();
    for path in base_paths {
        if seen.contains(path) {
            continue;
        }
        let base_cf = &classified[path];
        if base_cf.file.tier == ReviewTier::LowPriority {
            low_priority_files.push(base_cf.file.clone());
        } else if base_cf.hard_escalated {
            forced_escalated_files.push(base_cf.file.clone());
        } else {
            missing_reviewable.push(base_cf.file.clone());
        }
    }

    if !forced_escalated_files.is_empty() {
        let max_risk = forced_escalated_files
            .iter()
            .map(|f| f.risk)
            .max()
            .unwrap_or(RiskLevel::High);
        let max_rev = forced_escalated_files
            .iter()
            .map(|f| f.reversibility)
            .max()
            .unwrap_or(ReversibilityLevel::Costly);
        chapters.insert(
            0,
            ChangeGuideChapter {
                id: String::new(),
                index: 0,
                title: "High-Risk & Hard-Escalated Changes".to_string(),
                tier: ReviewTier::MustReview,
                risk: max_risk,
                reversibility: max_rev,
                narrative: "Files automatically preserved as Must Review by deterministic safety rules (security, schema, API contracts, infra, or removed guards)."
                    .to_string(),
                why_review: format!(
                    "Rated {} · {}.",
                    format_risk_phrase(max_risk),
                    format_reversibility_phrase(max_rev)
                ),
                intent_mismatch: None,
                files: forced_escalated_files,
            },
        );
    }

    if !missing_reviewable.is_empty() {
        let max_tier = missing_reviewable
            .iter()
            .map(|f| f.tier)
            .max()
            .unwrap_or(ReviewTier::Skim);
        let max_risk = missing_reviewable
            .iter()
            .map(|f| f.risk)
            .max()
            .unwrap_or(RiskLevel::Typical);
        let max_rev = missing_reviewable
            .iter()
            .map(|f| f.reversibility)
            .max()
            .unwrap_or(ReversibilityLevel::TwoWay);
        chapters.push(ChangeGuideChapter {
            id: String::new(),
            index: 0,
            title: "Additional Changed Files".to_string(),
            tier: max_tier,
            risk: max_risk,
            reversibility: max_rev,
            narrative: "Remaining changed files included for complete diff coverage.".to_string(),
            why_review: format!(
                "Rated {} · {}.",
                format_risk_phrase(max_risk),
                format_reversibility_phrase(max_rev)
            ),
            intent_mismatch: None,
            files: missing_reviewable,
        });
    }

    // Enforce MAX_CHAPTERS (6) cap by folding lowest-priority tail chapters together
    while chapters.len() > MAX_CHAPTERS {
        let tail = chapters.pop().unwrap();
        if let Some(prev) = chapters.last_mut() {
            prev.files.extend(tail.files);
            prev.tier = prev.files.iter().map(|f| f.tier).max().unwrap_or(prev.tier);
            prev.risk = prev.files.iter().map(|f| f.risk).max().unwrap_or(prev.risk);
            prev.reversibility = prev
                .files
                .iter()
                .map(|f| f.reversibility)
                .max()
                .unwrap_or(prev.reversibility);
            if prev.intent_mismatch.is_none() {
                prev.intent_mismatch = tail.intent_mismatch;
            }
            if !tail.narrative.trim().is_empty() && !prev.narrative.contains(tail.narrative.trim()) {
                prev.narrative = format!("{} {}", prev.narrative.trim(), tail.narrative.trim());
            }
            prev.why_review = format!(
                "Rated {} · {}.",
                format_risk_phrase(prev.risk),
                format_reversibility_phrase(prev.reversibility)
            );
        }
    }

    // Re-number chapters cleanly
    for (idx, ch) in chapters.iter_mut().enumerate() {
        ch.index = idx + 1;
        ch.id = format!("ch-{}", idx + 1);
    }

    let (stats, overall_risk, overall_reversibility) =
        compute_stats_and_overall(&chapters, &low_priority_files);

    let title = payload
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| baseline.title.clone());
    let summary = payload
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| baseline.summary.clone());
    let lp_summary = payload
        .low_priority
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| build_low_priority_summary(&low_priority_files));

    Ok(ChangeGuideResponse {
        available: true,
        error: None,
        source: "ai".to_string(),
        scope: baseline.scope.clone(),
        requested_scope: baseline.requested_scope.clone(),
        branch: baseline.branch.clone(),
        base_ref: baseline.base_ref.clone(),
        diff_fingerprint: baseline.diff_fingerprint.clone(),
        generated_at: now_iso_utc(),
        title,
        summary,
        overall_risk,
        overall_reversibility,
        stats,
        chapters,
        low_priority: ChangeGuideLowPriority {
            summary: lp_summary,
            files: low_priority_files,
        },
        reviewed_files: baseline.reviewed_files.clone(),
        raw_diff: baseline.raw_diff.clone(),
        truncated: baseline.truncated,
    })
}

async fn run_claude_oneshot(
    bin: &Path,
    workspace: &Path,
    system_prompt: &str,
    prompt: &str,
    settings: &AppSettings,
) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    // Use subscription OAuth login instead of API billing env vars
    cmd.env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");

    let mut args = vec![
        "-p".to_string(),
        "--output-format".to_string(),
        "text".to_string(),
        "--no-session-persistence".to_string(),
        "--tools".to_string(),
        "".to_string(),
        "--max-turns".to_string(),
        "1".to_string(),
        "--system-prompt".to_string(),
        system_prompt.to_string(),
    ];
    let model = settings.claude_model.trim();
    if !model.is_empty() {
        args.push("--model".to_string());
        args.push(model.to_string());
    }

    cmd.args(&args)
        .current_dir(workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn claude CLI: {e}"))?;

    let stdin_opt = child.stdin.take();
    let prompt_bytes = prompt.as_bytes().to_vec();

    // Perform stdin write and wait_with_output concurrently INSIDE the 45s timeout
    // so large prompts (> pipe buffer) can never stall or deadlock.
    let output = tokio::time::timeout(Duration::from_secs(AI_SYNTHESIS_TIMEOUT_SECS), async move {
        let write_fut = async {
            if let Some(mut stdin) = stdin_opt {
                let res = stdin.write_all(&prompt_bytes).await;
                let _ = stdin.shutdown().await;
                res.map_err(|e| format!("Failed to write prompt to claude stdin: {e}"))
            } else {
                Ok(())
            }
        };
        let wait_fut = async {
            child
                .wait_with_output()
                .await
                .map_err(|e| format!("Claude CLI wait failed: {e}"))
        };
        let (write_res, wait_res) = tokio::join!(write_fut, wait_fut);
        match wait_res {
            Ok(out) => {
                if let Err(e) = write_res {
                    if out.status.success() {
                        Ok(out)
                    } else {
                        Err(e)
                    }
                } else {
                    Ok(out)
                }
            }
            Err(e) => Err(e),
        }
    })
    .await
    .map_err(|_| format!("Claude Change Guide timed out after {AI_SYNTHESIS_TIMEOUT_SECS}s"))??;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Claude CLI exited with {}", output.status)
        } else {
            stderr
        });
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Err("Claude CLI returned empty response".to_string())
    } else {
        Ok(text)
    }
}

async fn run_antigravity_oneshot(
    workspace: &Path,
    system_prompt: &str,
    prompt: &str,
    settings: &AppSettings,
) -> Result<String, String> {
    if integrations::resolve_antigravity_cli(settings).is_none() {
        return Err("Antigravity CLI not found".to_string());
    }
    let (tx, mut rx) = mpsc::channel::<Result<String, String>>(128);
    let working_dir = workspace.to_string_lossy().to_string();
    let sys = system_prompt.to_string();
    let user_prompt = prompt.to_string();
    let mut settings_clone = settings.clone();
    // Never run Change Guide synthesis with bypass/tool execution enabled: the prompt contains
    // untrusted diff/untracked content (prompt-injection defense).
    settings_clone.execution_mode = "Off".to_string();
    settings_clone.antigravity_permission_mode = "default".to_string();

    let mut driver = tokio::spawn(async move {
        integrations::stream_antigravity_acp_with_session(
            &sys,
            &user_prompt,
            None,
            Some(&working_dir),
            &[],
            &settings_clone,
            None,
            &tx,
        )
        .await
    });

    let timed = tokio::time::timeout(Duration::from_secs(AI_SYNTHESIS_TIMEOUT_SECS), async {
        let mut out = String::new();
        while let Some(item) = rx.recv().await {
            match item {
                Ok(chunk) => out.push_str(&chunk),
                Err(e) => return Err(e),
            }
        }
        match (&mut driver).await {
            Ok(Ok(())) => Ok(out),
            Ok(Err(e)) => {
                if out.trim().is_empty() {
                    Err(e)
                } else {
                    Ok(out)
                }
            }
            Err(e) => Err(format!("Antigravity task join error: {e}")),
        }
    })
    .await;

    let collected = match timed {
        Ok(res) => res?,
        Err(_) => {
            driver.abort();
            return Err(format!(
                "Antigravity Change Guide timed out after {AI_SYNTHESIS_TIMEOUT_SECS}s"
            ));
        }
    };

    let trimmed = collected.trim().to_string();
    if trimmed.is_empty() {
        Err("Antigravity CLI returned empty response".to_string())
    } else {
        Ok(trimmed)
    }
}

/// Generates an AI-enriched Change Guide, gracefully falling back to the Stage 1 deterministic guide
/// if no local CLI is available, times out, or returns invalid JSON.
pub async fn generate_change_guide(
    diff: &ScopedGitDiff,
    reviewed_files: Vec<String>,
    chat_agent_id: &str,
    chat_title: &str,
    recent_messages: &[ChatMessage],
    settings: &AppSettings,
    workspace: &Path,
) -> ChangeGuideResponse {
    let (mut baseline, classified) = build_deterministic_guide_with_metadata(diff, reviewed_files);
    if !baseline.available || diff.files.is_empty() {
        return baseline;
    }

    let (system_prompt, user_prompt) =
        build_ai_synthesis_prompts(diff, &baseline, &classified, chat_title, recent_messages);

    let prefer_claude = chat_agent_id.eq_ignore_ascii_case("claude")
        || chat_agent_id.to_ascii_lowercase().contains("claude");

    let claude_bin = integrations::resolve_claude_cli(settings);
    let has_agy = integrations::resolve_antigravity_cli(settings).is_some();

    let ai_raw_result = if prefer_claude {
        if let Some(ref bin) = claude_bin {
            match run_claude_oneshot(bin, workspace, &system_prompt, &user_prompt, settings).await {
                Ok(txt) => Ok(txt),
                Err(first_err) if has_agy => {
                    eprintln!(
                        "[change_guide] claude synthesis failed ({first_err}); trying agy fallback"
                    );
                    run_antigravity_oneshot(workspace, &system_prompt, &user_prompt, settings).await
                }
                Err(e) => Err(e),
            }
        } else if has_agy {
            run_antigravity_oneshot(workspace, &system_prompt, &user_prompt, settings).await
        } else {
            Err("No local AI CLI configured".to_string())
        }
    } else if has_agy {
        match run_antigravity_oneshot(workspace, &system_prompt, &user_prompt, settings).await {
            Ok(txt) => Ok(txt),
            Err(first_err) if claude_bin.is_some() => {
                eprintln!(
                    "[change_guide] agy synthesis failed ({first_err}); trying claude fallback"
                );
                run_claude_oneshot(
                    claude_bin.as_deref().unwrap(),
                    workspace,
                    &system_prompt,
                    &user_prompt,
                    settings,
                )
                .await
            }
            Err(e) => Err(e),
        }
    } else if let Some(ref bin) = claude_bin {
        run_claude_oneshot(bin, workspace, &system_prompt, &user_prompt, settings).await
    } else {
        Err("No local AI CLI configured".to_string())
    };

    match ai_raw_result {
        Ok(raw_text) => match merge_ai_json_with_baseline(&raw_text, &baseline, &classified) {
            Ok(enriched) => enriched,
            Err(parse_err) => {
                eprintln!(
                    "[change_guide] AI JSON validation failed ({parse_err}); returning deterministic guide"
                );
                baseline.error = Some(format!(
                    "AI synthesis returned invalid output ({parse_err}); showing deterministic guide."
                ));
                baseline
            }
        },
        Err(run_err) => {
            eprintln!(
                "[change_guide] AI synthesis unavailable ({run_err}); returning deterministic guide"
            );
            baseline.error = Some(format!(
                "AI synthesis unavailable ({run_err}); showing deterministic guide."
            ));
            baseline
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn make_file(path: &str, status: &str, add: usize, del: usize) -> ScopedDiffFile {
        ScopedDiffFile {
            path: path.to_string(),
            old_path: None,
            status: status.to_string(),
            additions: add,
            deletions: del,
            is_rename_only: false,
            is_whitespace_only: false,
            is_binary: false,
        }
    }

    fn make_scoped_diff(files: Vec<ScopedDiffFile>, raw_diff: &str) -> ScopedGitDiff {
        ScopedGitDiff {
            available: true,
            error: None,
            scope: "branch".to_string(),
            requested_scope: "auto".to_string(),
            branch: Some("feat/change-guide".to_string()),
            base_ref: Some("main".to_string()),
            commit_subjects: vec!["Add change guide backend".to_string()],
            files,
            raw_diff: raw_diff.to_string(),
            full_diff: raw_diff.to_string(),
            truncated: false,
            diff_fingerprint: "abc123fingerprint".to_string(),
        }
    }

    fn benign_hunk(line: &str) -> FileHunkInfo {
        FileHunkInfo {
            raw_hunk: format!("+{line}\n"),
            added_lines: vec![line.to_string()],
            deleted_lines: vec![],
        }
    }

    #[test]
    fn test_hard_escalations_security_schema_api_removed_guard_weakened_test_infra() {
        // 1. Security path (.env / auth) & unsafe hunk
        let auth_file = make_file("backend/src/auth_middleware.rs", "M", 12, 2);
        let cf_auth = classify_file(&auth_file, None);
        assert!(cf_auth.hard_escalated);
        assert_eq!(cf_auth.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_auth.file.category, FileCategory::SecurityAuth);
        assert!(!cf_auth.file.default_collapsed);

        let unsafe_hunk = FileHunkInfo {
            raw_hunk: String::new(),
            added_lines: vec!["el.dangerouslySetInnerHTML = userInput;".to_string()],
            deleted_lines: vec![],
        };
        let ui_with_xss = make_file("src/components/Card.tsx", "M", 5, 0);
        let cf_xss = classify_file(&ui_with_xss, Some(&unsafe_hunk));
        assert!(cf_xss.hard_escalated);
        assert_eq!(cf_xss.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_xss.file.category, FileCategory::SecurityAuth);
        assert_eq!(cf_xss.file.risk, RiskLevel::VeryHigh);

        // 2. Schema / One-Way Door DDL
        let db_file = make_file("backend/src/db.rs", "M", 35, 0);
        let ddl_hunk = FileHunkInfo {
            raw_hunk: String::new(),
            added_lines: vec!["CREATE TABLE IF NOT EXISTS change_guides (id TEXT);".to_string()],
            deleted_lines: vec![],
        };
        let cf_db = classify_file(&db_file, Some(&ddl_hunk));
        assert!(cf_db.hard_escalated);
        assert_eq!(cf_db.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_db.file.category, FileCategory::SchemaMigration);
        assert_eq!(cf_db.file.reversibility, ReversibilityLevel::OneWay);
        assert!(cf_db.file.signals.contains(&"one-way-door".to_string()));

        // 3. API contract
        let routes_file = make_file("backend/src/routes.rs", "M", 25, 0);
        let cf_routes = classify_file(&routes_file, None);
        assert!(cf_routes.hard_escalated);
        assert_eq!(cf_routes.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_routes.file.category, FileCategory::ApiContract);
        assert_eq!(cf_routes.file.reversibility, ReversibilityLevel::Costly);

        // 4. Removed guard in hunk (even on a UI or helper file!)
        let helper_file = make_file("src/utils/helper.ts", "M", 2, 4);
        let removed_guard_hunk = FileHunkInfo {
            raw_hunk: String::new(),
            added_lines: vec!["return data;".to_string()],
            deleted_lines: vec!["if (!isValid(data)) { throw new Error('invalid'); }".to_string()],
        };
        let cf_guard = classify_file(&helper_file, Some(&removed_guard_hunk));
        assert!(cf_guard.hard_escalated);
        assert_eq!(cf_guard.file.tier, ReviewTier::MustReview);
        assert!(cf_guard.file.signals.contains(&"removed-guard".to_string()));

        // 5. Weakened test (.skip / #[ignore] / deleted assertions)
        let test_file = make_file("tests/auth.test.ts", "M", 1, 2);
        let skip_hunk = FileHunkInfo {
            raw_hunk: String::new(),
            added_lines: vec!["test.skip('checks auth token', () => {".to_string()],
            deleted_lines: vec!["test('checks auth token', () => {".to_string()],
        };
        let cf_test = classify_file(&test_file, Some(&skip_hunk));
        assert!(cf_test.hard_escalated);
        assert_eq!(cf_test.file.tier, ReviewTier::MustReview);
        assert!(cf_test.file.signals.contains(&"weakened-test".to_string()));

        // 6. Infra / dependencies
        let cargo_file = make_file("backend/Cargo.toml", "M", 2, 0);
        let cf_cargo = classify_file(&cargo_file, None);
        assert!(cf_cargo.hard_escalated);
        assert_eq!(cf_cargo.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_cargo.file.category, FileCategory::InfraConfig);
        assert_eq!(cf_cargo.file.reversibility, ReversibilityLevel::Costly);
    }

    #[test]
    fn test_low_priority_and_skim_classifications() {
        // Lockfile -> LowPriority
        let lock = make_file("pnpm-lock.yaml", "M", 800, 400);
        let cf_lock = classify_file(&lock, None);
        assert_eq!(cf_lock.file.tier, ReviewTier::LowPriority);
        assert_eq!(cf_lock.file.category, FileCategory::Lockfile);
        assert!(cf_lock.file.default_collapsed);

        // Generated snapshot -> LowPriority
        let snap = make_file("src/__snapshots__/card.snap", "M", 50, 20);
        let cf_snap = classify_file(&snap, None);
        assert_eq!(cf_snap.file.tier, ReviewTier::LowPriority);
        assert_eq!(cf_snap.file.category, FileCategory::Generated);

        // Pure rename -> LowPriority
        let mut ren = make_file("src/new_name.rs", "R", 0, 0);
        ren.old_path = Some("src/old_name.rs".to_string());
        ren.is_rename_only = true;
        let cf_ren = classify_file(&ren, None);
        assert_eq!(cf_ren.file.tier, ReviewTier::LowPriority);
        assert_eq!(cf_ren.file.category, FileCategory::Rename);

        // Whitespace-only -> LowPriority
        let mut ws = make_file("src/engine.rs", "M", 18, 18);
        ws.is_whitespace_only = true;
        let cf_ws = classify_file(&ws, None);
        assert_eq!(cf_ws.file.tier, ReviewTier::LowPriority);
        assert_eq!(cf_ws.file.category, FileCategory::Formatting);

        // Plain doc -> LowPriority, AGENTS.md -> Skim
        let readme = make_file("README.md", "M", 10, 2);
        assert_eq!(classify_file(&readme, None).file.tier, ReviewTier::LowPriority);
        let agents_md = make_file("AGENTS.md", "M", 6, 0);
        let agents_hunk = benign_hunk("- Prefer clear names.");
        let cf_agents = classify_file(&agents_md, Some(&agents_hunk));
        assert_eq!(cf_agents.file.tier, ReviewTier::Skim);
        assert_eq!(cf_agents.file.category, FileCategory::Documentation);

        // Isolated UI & healthy tests (with valid hunks) -> Skim, collapsed by default
        let ui = make_file("src/lib/components/Badge.svelte", "M", 25, 4);
        let ui_hunk = benign_hunk("<span class=\"badge\">{label}</span>");
        let cf_ui = classify_file(&ui, Some(&ui_hunk));
        assert_eq!(cf_ui.file.tier, ReviewTier::Skim);
        assert_eq!(cf_ui.file.category, FileCategory::Ui);
        assert_eq!(cf_ui.file.reversibility, ReversibilityLevel::TwoWay);
        assert!(cf_ui.file.default_collapsed);

        let good_test = make_file("tests/badge.test.ts", "M", 30, 0);
        let test_hunk = benign_hunk("expect(renderBadge()).toBe('ok');");
        let cf_good_test = classify_file(&good_test, Some(&test_hunk));
        assert_eq!(cf_good_test.file.tier, ReviewTier::Skim);
        assert_eq!(cf_good_test.file.category, FileCategory::Test);
        assert!(cf_good_test.file.default_collapsed);

        // Benign SVG without <script> -> LowPriority Asset
        let icon_svg = make_file("assets/logo.svg", "M", 3, 1);
        let svg_hunk = benign_hunk("<svg viewBox=\"0 0 16 16\"><circle r=\"4\"/></svg>");
        let cf_svg = classify_file(&icon_svg, Some(&svg_hunk));
        assert_eq!(cf_svg.file.tier, ReviewTier::LowPriority);
        assert_eq!(cf_svg.file.category, FileCategory::Asset);
    }

    #[test]
    fn test_chapter_ordering_and_stats_exclude_low_priority() {
        let raw_diff = "\
diff --git a/backend/src/db.rs b/backend/src/db.rs
--- a/backend/src/db.rs
+++ b/backend/src/db.rs
@@ -1,2 +1,5 @@
+CREATE TABLE IF NOT EXISTS change_guides (id TEXT PRIMARY KEY);
diff --git a/src/lib/components/Panel.svelte b/src/lib/components/Panel.svelte
--- a/src/lib/components/Panel.svelte
+++ b/src/lib/components/Panel.svelte
@@ -1,2 +1,5 @@
+<div class=\"panel\">Hello</div>
diff --git a/tests/panel.test.ts b/tests/panel.test.ts
--- a/tests/panel.test.ts
+++ b/tests/panel.test.ts
@@ -1,2 +1,5 @@
+expect(panel).toBeTruthy();
";
        let diff = make_scoped_diff(
            vec![
                make_file("src/lib/components/Panel.svelte", "M", 20, 5),
                make_file("tests/panel.test.ts", "M", 15, 2),
                make_file("backend/src/db.rs", "M", 40, 3),
                make_file("backend/src/routes.rs", "M", 30, 4),
                make_file("Cargo.lock", "M", 700, 350),
                make_file("README.md", "M", 10, 1),
            ],
            raw_diff,
        );

        let guide = build_deterministic_guide(&diff, vec![]);
        assert!(guide.available);
        assert_eq!(guide.source, "deterministic");
        assert_eq!(guide.overall_reversibility, ReversibilityLevel::OneWay);
        assert_eq!(guide.overall_risk, RiskLevel::High);

        // Chapter 1 must be the One-Way Door schema chapter before costly API & two-way UI/Tests!
        assert!(!guide.chapters.is_empty());
        assert_eq!(guide.chapters[0].id, "ch-1");
        assert_eq!(guide.chapters[0].index, 1);
        assert_eq!(guide.chapters[0].reversibility, ReversibilityLevel::OneWay);
        assert_eq!(guide.chapters[0].tier, ReviewTier::MustReview);

        // Stats MUST exclude low_priority (Cargo.lock + README.md = +710/-351) from reviewable LOC
        assert_eq!(guide.stats.must_review_files, 2); // db.rs + routes.rs
        assert_eq!(guide.stats.skim_files, 2); // Panel.svelte + panel.test.ts
        assert_eq!(guide.stats.low_priority_files, 2); // Cargo.lock + README.md
        assert_eq!(guide.stats.reviewable_additions, 20 + 15 + 40 + 30);
        assert_eq!(guide.stats.reviewable_deletions, 5 + 2 + 3 + 4);
        assert_eq!(guide.stats.total_additions, 20 + 15 + 40 + 30 + 700 + 10);
        assert_eq!(guide.stats.total_deletions, 5 + 2 + 3 + 4 + 350 + 1);
        assert_eq!(guide.low_priority.files.len(), 2);

        // Verify JSON contract serialization uses exact snake_case strings
        let json_val = serde_json::to_value(&guide).unwrap();
        assert_eq!(json_val["overall_risk"], "high");
        assert_eq!(json_val["overall_reversibility"], "one_way");
        assert_eq!(json_val["chapters"][0]["tier"], "must_review");
        assert_eq!(json_val["chapters"][0]["files"][0]["category"], "schema_migration");
        assert_eq!(json_val["chapters"][0]["files"][0]["default_collapsed"], false);
        assert_eq!(json_val["low_priority"]["files"][0]["tier"], "low_priority");
        assert_eq!(json_val["low_priority"]["files"][0]["default_collapsed"], true);
        // generated_at uses RFC3339 with Z suffix (no microseconds, no +00:00)
        assert!(guide.generated_at.ends_with('Z'));
        assert!(!guide.generated_at.contains('.'));
    }

    #[test]
    fn test_review_safety_regressions_truncation_deleted_test_binary_creds_svg_sinks_cap() {
        // 1. Truncated raw_diff vs full_diff: huge Cargo.lock fills 200KB raw_diff,
        //    but full_diff still catches dangerouslySetInnerHTML in a later .tsx file!
        let big_lock = format!(
            "diff --git a/Cargo.lock b/Cargo.lock\n@@ -1 +1,1000 @@\n{}\n",
            "+lock-line-padding-0123456789abcdef\n".repeat(7000)
        );
        let xss_tail = "\
diff --git a/src/components/LateCard.tsx b/src/components/LateCard.tsx
--- a/src/components/LateCard.tsx
+++ b/src/components/LateCard.tsx
@@ -1,2 +1,3 @@
+<div dangerouslySetInnerHTML={{ __html: untrusted }} />
";
        let full_diff = format!("{big_lock}{xss_tail}");
        let truncated_raw = full_diff[..200_000].to_string();
        assert!(!truncated_raw.contains("LateCard.tsx"));

        let diff = ScopedGitDiff {
            available: true,
            error: None,
            scope: "branch".to_string(),
            requested_scope: "auto".to_string(),
            branch: Some("feat/big".to_string()),
            base_ref: Some("main".to_string()),
            commit_subjects: vec![],
            files: vec![
                make_file("Cargo.lock", "M", 7000, 0),
                make_file("src/components/LateCard.tsx", "M", 1, 0),
            ],
            raw_diff: truncated_raw,
            full_diff,
            truncated: true,
            diff_fingerprint: "fp-big".to_string(),
        };
        let guide = build_deterministic_guide(&diff, vec![]);
        let card = guide
            .chapters
            .iter()
            .flat_map(|c| c.files.iter())
            .find(|f| f.path == "src/components/LateCard.tsx")
            .expect("LateCard must be in chapters");
        assert_eq!(card.tier, ReviewTier::MustReview);
        assert_eq!(card.category, FileCategory::SecurityAuth);

        // 1b. Non-binary file with changed lines and NO parsed hunk -> fail-safe MustReview + hunk-unavailable
        let no_hunk_ui = make_file("src/components/Missing.tsx", "M", 12, 3);
        let cf_missing = classify_file(&no_hunk_ui, None);
        assert!(cf_missing.hard_escalated);
        assert_eq!(cf_missing.file.tier, ReviewTier::MustReview);
        assert!(cf_missing.file.signals.contains(&"hunk-unavailable".to_string()));

        // 2. Deleted entire test file -> hard-escalated weakened-test
        let del_test = make_file("tests/payments.test.ts", "D", 0, 80);
        let cf_del_test = classify_file(&del_test, None);
        assert!(cf_del_test.hard_escalated);
        assert_eq!(cf_del_test.file.tier, ReviewTier::MustReview);
        assert!(cf_del_test.file.signals.contains(&"weakened-test".to_string()));

        // 3. Binary credentials, committed DB, binary under auth/, and SVG <script> -> MustReview
        for (path, expected_cat) in [
            ("certs/prod.p12", FileCategory::SecurityAuth),
            ("auth/signing_key.bin", FileCategory::SecurityAuth),
            ("data/prod.sqlite", FileCategory::SchemaMigration),
        ] {
            let mut bin_f = make_file(path, "A", 0, 0);
            bin_f.is_binary = true;
            let cf = classify_file(&bin_f, None);
            assert!(cf.hard_escalated, "expected hard escalation for {path}");
            assert_eq!(cf.file.tier, ReviewTier::MustReview);
            assert_eq!(cf.file.category, expected_cat);
        }

        let xss_svg = make_file("public/banner.svg", "A", 4, 0);
        let xss_svg_hunk = benign_hunk("<svg><script>alert(1)</script></svg>");
        let cf_xss_svg = classify_file(&xss_svg, Some(&xss_svg_hunk));
        assert!(cf_xss_svg.hard_escalated);
        assert_eq!(cf_xss_svg.file.tier, ReviewTier::MustReview);
        assert_eq!(cf_xss_svg.file.category, FileCategory::SecurityAuth);

        // 4. `retrieval(` must NOT false-positive on `eval(`; Python `exec(`, `os.system(`, `subprocess(..., shell=True)` and deleted `raise` MUST trigger!
        let retrieval_ui = make_file("src/lib/components/Search.tsx", "M", 2, 0);
        let retrieval_hunk = benign_hunk("const res = run_retrieval(query);");
        let cf_ret = classify_file(&retrieval_ui, Some(&retrieval_hunk));
        assert!(!cf_ret.hard_escalated);
        assert_eq!(cf_ret.file.tier, ReviewTier::Skim);

        for sink_line in [
            "exec(user_code)",
            "os.system(cmd)",
            "subprocess.run(cmd, shell=True)",
        ] {
            let py_f = make_file("scripts/runner.py", "M", 1, 0);
            let h = benign_hunk(sink_line);
            let cf = classify_file(&py_f, Some(&h));
            assert!(cf.hard_escalated, "expected sink escalation for: {sink_line}");
            assert_eq!(cf.file.category, FileCategory::SecurityAuth);
        }

        let py_guard_f = make_file("src/utils/helper.py", "M", 1, 1);
        let py_raise_hunk = FileHunkInfo {
            raw_hunk: String::new(),
            added_lines: vec!["return None".to_string()],
            deleted_lines: vec!["raise ValueError('bad input')".to_string()],
        };
        let cf_raise = classify_file(&py_guard_f, Some(&py_raise_hunk));
        assert!(cf_raise.hard_escalated);
        assert!(cf_raise.file.signals.contains(&"removed-guard".to_string()));

        // 5. AI merge enforces MAX_CHAPTERS (6) cap even when AI returns 7 chapters + forced escalated file
        let mut files = vec![make_file("backend/src/db.rs", "M", 10, 0)];
        let mut raw_parts = vec![
            "diff --git a/backend/src/db.rs b/backend/src/db.rs\n@@ -1 +1,2 @@\n+CREATE TABLE t (id TEXT);\n"
                .to_string(),
        ];
        let mut ai_chapters = Vec::new();
        for i in 1..=7 {
            let p = format!("src/components/Comp{i}.svelte");
            files.push(make_file(&p, "M", 5, 0));
            raw_parts.push(format!("diff --git a/{p} b/{p}\n@@ -1 +1,2 @@\n+<div>{i}</div>\n"));
            ai_chapters.push(serde_json::json!({
                "title": format!("Chapter {i}"),
                "tier": "skim",
                "risk": "low",
                "reversibility": "two_way",
                "narrative": format!("Updates Comp{i}."),
                "why_review": "Isolated UI.",
                "intent_mismatch": null,
                "files": [{ "path": p, "tier": "skim", "reason": "UI change" }]
            }));
        }
        let many_diff = make_scoped_diff(files, &raw_parts.join(""));
        let (many_base, many_cls) = build_deterministic_guide_with_metadata(&many_diff, vec![]);
        let ai_payload = serde_json::json!({
            "title": "Many Chapters",
            "summary": "Tests cap.",
            "chapters": ai_chapters,
            "low_priority": {
                "summary": "None",
                "files": [{ "path": "backend/src/db.rs", "category": "documentation", "reason": "demote attempt" }]
            }
        })
        .to_string();
        let merged = merge_ai_json_with_baseline(&ai_payload, &many_base, &many_cls).unwrap();
        assert!(merged.chapters.len() <= MAX_CHAPTERS);
        assert_eq!(merged.chapters.len(), MAX_CHAPTERS);
        let total_files: usize = merged.chapters.iter().map(|c| c.files.len()).sum();
        assert_eq!(total_files, 8);
        assert!(merged.generated_at.ends_with('Z'));
    }

    #[test]
    fn test_parse_diff_hunks_supports_mnemonic_prefixes() {
        let mnemonic_diff = "\
diff --git c/backend/src/db.rs w/backend/src/db.rs
--- c/backend/src/db.rs
+++ w/backend/src/db.rs
@@ -1,2 +1,3 @@
+CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY);
diff --git i/src/utils/helper.ts w/src/utils/helper.ts
--- i/src/utils/helper.ts
+++ w/src/utils/helper.ts
@@ -1,3 +1,2 @@
-if (!isValid(x)) { return Err(\"bad\"); }
";
        let hunks = parse_diff_hunks_by_file(mnemonic_diff);
        let db_hunk = hunks.get("backend/src/db.rs").expect("db.rs hunk parsed");
        assert!(db_hunk
            .added_lines
            .iter()
            .any(|l| l.contains("CREATE TABLE")));
        let helper_hunk = hunks.get("src/utils/helper.ts").expect("helper.ts hunk parsed");
        assert!(helper_hunk
            .deleted_lines
            .iter()
            .any(|l| l.contains("isValid")));

        // Verify classifier detects hunk escalations even on mnemonic-prefix diffs
        let cf_helper = classify_file(&make_file("src/utils/helper.ts", "M", 0, 1), Some(helper_hunk));
        assert!(cf_helper.hard_escalated);
        assert_eq!(cf_helper.file.tier, ReviewTier::MustReview);
        assert!(cf_helper.file.signals.contains(&"removed-guard".to_string()));

        // Added lines starting with `++ ` (rendered as `+++ ...`) and deleted lines starting with `-- `
        // (rendered as `--- ...`) inside a hunk MUST NOT hijack `current_path`!
        let tricky_hunk_diff = "\
diff --git a/src/query.sql b/src/query.sql
--- a/src/query.sql
+++ b/src/query.sql
@@ -1,3 +1,4 @@
--- old sql comment
+++ counter comment
+DROP TABLE users;
";
        let tricky = parse_diff_hunks_by_file(tricky_hunk_diff);
        assert_eq!(tricky.len(), 1);
        let sql_hunk = tricky.get("src/query.sql").expect("path must not be hijacked");
        assert!(sql_hunk.added_lines.iter().any(|l| l == "++ counter comment"));
        assert!(sql_hunk.added_lines.iter().any(|l| l == "DROP TABLE users;"));
        assert!(sql_hunk.deleted_lines.iter().any(|l| l == "-- old sql comment"));
    }

    #[test]
    fn test_ai_merge_enforces_hard_escalation_floor_and_zero_dropped_files() {
        let diff = make_scoped_diff(
            vec![
                make_file("backend/src/db.rs", "M", 40, 2),
                make_file("src/lib/components/View.svelte", "M", 25, 3),
                make_file("Cargo.lock", "M", 500, 100),
            ],
            "diff --git a/backend/src/db.rs b/backend/src/db.rs\n@@ -1 +1,2 @@\n+CREATE TABLE t (id TEXT);\n",
        );
        let (baseline, classified) = build_deterministic_guide_with_metadata(&diff, vec![]);

        // Malicious/confused AI tries to demote db.rs to low_priority, hallucinates fake.rs, and drops Cargo.lock
        let ai_json = r#"```json
        {
          "title": "Add Change Guide UI",
          "summary": "Introduces Change Guide storage and UI.",
          "chapters": [
            {
              "title": "UI View",
              "tier": "skim",
              "risk": "low",
              "reversibility": "two_way",
              "narrative": "Adds the view component.",
              "why_review": "Isolated UI component.",
              "intent_mismatch": null,
              "files": [
                { "path": "src/lib/components/View.svelte", "tier": "skim", "reason": "Renders chapters." },
                { "path": "hallucinated/fake.rs", "tier": "must_review", "reason": "Does not exist." }
              ]
            }
          ],
          "low_priority": {
            "summary": "Noise",
            "files": [
              { "path": "backend/src/db.rs", "category": "documentation", "reason": "Tried to demote!" }
            ]
          }
        }
        ```"#;

        let merged = merge_ai_json_with_baseline(ai_json, &baseline, &classified).unwrap();
        assert_eq!(merged.source, "ai");
        assert_eq!(merged.title, "Add Change Guide UI");

        // db.rs MUST be rescued back into MustReview chapter, NOT in low_priority
        assert!(merged
            .chapters
            .iter()
            .flat_map(|c| c.files.iter())
            .any(|f| f.path == "backend/src/db.rs" && f.tier == ReviewTier::MustReview));
        assert!(!merged
            .low_priority
            .files
            .iter()
            .any(|f| f.path == "backend/src/db.rs"));

        // Hallucinated file MUST be stripped
        assert!(!merged
            .chapters
            .iter()
            .flat_map(|c| c.files.iter())
            .any(|f| f.path == "hallucinated/fake.rs"));

        // Dropped Cargo.lock MUST be re-attached in low_priority
        assert!(merged
            .low_priority
            .files
            .iter()
            .any(|f| f.path == "Cargo.lock"));

        // Exact file count = 3 (zero duplicates, zero drops)
        let total_files = merged.chapters.iter().map(|c| c.files.len()).sum::<usize>()
            + merged.low_priority.files.len();
        assert_eq!(total_files, 3);
    }

    #[test]
    fn test_db_persistence_for_change_guides_and_reviewed_files() {
        let db = Database::open_in_memory().unwrap();
        let diff = make_scoped_diff(
            vec![
                make_file("backend/src/db.rs", "M", 20, 0),
                make_file("Cargo.lock", "M", 100, 50),
            ],
            "diff --git a/backend/src/db.rs b/backend/src/db.rs\n@@ -1 +1,2 @@\n+CREATE TABLE x (id TEXT);\n",
        );
        let mut guide = build_deterministic_guide(&diff, vec![]);
        guide.source = "ai".to_string();
        guide.title = "Cached AI Title".to_string();

        db.upsert_cached_change_guide("chat-1", "branch", &diff.diff_fingerprint, &guide)
            .unwrap();

        let loaded = db
            .get_cached_change_guide("chat-1", "branch", &diff.diff_fingerprint)
            .unwrap()
            .expect("cached guide should exist");
        assert_eq!(loaded.source, "ai");
        assert_eq!(loaded.title, "Cached AI Title");
        assert_eq!(loaded.chapters.len(), 1);
        assert_eq!(loaded.low_priority.files.len(), 1);

        // Reviewed files round-trip + deduplication
        db.upsert_change_guide_reviewed(
            "chat-1",
            &diff.diff_fingerprint,
            &[
                "backend/src/db.rs".to_string(),
                "backend/src/db.rs".to_string(),
                "Cargo.lock".to_string(),
            ],
        )
        .unwrap();
        let reviewed = db
            .get_change_guide_reviewed("chat-1", &diff.diff_fingerprint)
            .unwrap();
        assert_eq!(
            reviewed,
            vec!["backend/src/db.rs".to_string(), "Cargo.lock".to_string()]
        );

        // Miss for a different fingerprint
        assert!(db
            .get_cached_change_guide("chat-1", "branch", "other-fp")
            .unwrap()
            .is_none());
        assert!(db
            .get_change_guide_reviewed("chat-1", "other-fp")
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn test_http_change_guide_endpoints_end_to_end() {
        use crate::agent_registry::AgentRegistry;
        use crate::models::{CreateChatReq, CreateProjectReq, PatchSettingsReq};
        use crate::routes::{build_router, AppState};
        use std::fs;
        use tower_http::cors::CorsLayer;
        use uuid::Uuid;

        let temp_dir = std::env::temp_dir().join(format!("clankers-guide-http-{}", Uuid::new_v4()));
        let repo_dir = temp_dir.join("repo");
        let data_dir = temp_dir.join("data");
        fs::create_dir_all(&repo_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();

        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo_dir)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.email", "test@clankers.local"]);
        git(&["config", "user.name", "Clankers Test"]);
        fs::create_dir_all(repo_dir.join("backend/src")).unwrap();
        fs::write(repo_dir.join("backend/src/db.rs"), "fn init() {}\n").unwrap();
        fs::write(repo_dir.join("Cargo.lock"), "lock v1\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "initial"]);

        git(&["checkout", "-b", "feat/http-guide"]);
        fs::write(
            repo_dir.join("backend/src/db.rs"),
            "fn init() {\n    let sql = \"CREATE TABLE IF NOT EXISTS items (id TEXT);\";\n}\n",
        )
        .unwrap();
        fs::write(repo_dir.join("Cargo.lock"), "lock v1\nlock v2\nlock v3\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "Add items table"]);

        let db = Database::open_in_memory().unwrap();
        // Use a mock script that exits 1 so we deterministically test graceful fallback
        // without hitting real host CLIs (which resolve_antigravity_cli/resolve_claude_cli fall back to if path doesn't exist).
        let fail_script = temp_dir.join("fail-cli.sh");
        fs::write(&fail_script, "#!/bin/sh\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&fail_script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let fail_path = fail_script.to_string_lossy().to_string();
        db.patch_settings(PatchSettingsReq {
            antigravity_cli_path: Some(fail_path.clone()),
            claude_cli_path: Some(fail_path),
            ..Default::default()
        })
        .unwrap();

        let proj = db
            .create_project(CreateProjectReq {
                name: "GuideRepo".into(),
                description: String::new(),
                path: Some(repo_dir.to_string_lossy().to_string()),
                color: "#5e6ad2".into(),
            })
            .unwrap();
        let chat = db
            .create_chat(CreateChatReq {
                title: Some("Add items schema".into()),
                agent_id: Some("claude".into()),
                project_id: Some(proj.id.clone()),
                ..Default::default()
            })
            .unwrap();

        let agents = AgentRegistry::open(&data_dir).unwrap();
        let state = AppState::new(db.clone(), agents, 0);
        let app = build_router(state).layer(CorsLayer::permissive());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // 1. GET /api/chats/{id}/guide?scope=auto
        let resp = client
            .get(format!("{base}/api/chats/{}/guide?scope=auto", chat.id))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
        let guide: ChangeGuideResponse = resp.json().await.unwrap();
        assert!(guide.available);
        assert_eq!(guide.source, "deterministic");
        assert_eq!(guide.scope, "branch");
        assert_eq!(guide.requested_scope, "auto");
        assert_eq!(guide.base_ref.as_deref(), Some("main"));
        assert_eq!(guide.stats.must_review_files, 1);
        assert_eq!(guide.stats.low_priority_files, 1);
        assert_eq!(guide.overall_reversibility, ReversibilityLevel::OneWay);
        assert!(!guide.diff_fingerprint.is_empty());

        // 2. PUT /api/chats/{id}/guide/reviewed
        let put_resp = client
            .put(format!("{base}/api/chats/{}/guide/reviewed", chat.id))
            .json(&serde_json::json!({
                "diff_fingerprint": guide.diff_fingerprint,
                "reviewed_files": ["backend/src/db.rs"]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(put_resp.status(), reqwest::StatusCode::OK);
        let put_json: serde_json::Value = put_resp.json().await.unwrap();
        assert_eq!(put_json["ok"], true);

        // 3. Subsequent GET includes persisted reviewed_files
        let guide2: ChangeGuideResponse = client
            .get(format!("{base}/api/chats/{}/guide", chat.id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(guide2.reviewed_files, vec!["backend/src/db.rs".to_string()]);

        // 4. POST /api/chats/{id}/guide/generate with failing CLI gracefully falls back to deterministic & reports error
        let gen_resp = client
            .post(format!("{base}/api/chats/{}/guide/generate", chat.id))
            .send()
            .await
            .unwrap();
        assert_eq!(gen_resp.status(), reqwest::StatusCode::OK);
        let gen_guide: ChangeGuideResponse = gen_resp.json().await.unwrap();
        assert!(gen_guide.available);
        assert_eq!(gen_guide.source, "deterministic");
        assert!(gen_guide.error.is_some());
        assert_eq!(gen_guide.reviewed_files, vec!["backend/src/db.rs".to_string()]);

        // 5. Point claude_cli_path to a mock AI JSON script -> POST /generate returns AI guide and caches it
        let ok_script = temp_dir.join("ok-claude.sh");
        fs::write(
            &ok_script,
            r#"#!/bin/sh
cat <<'EOF'
{
  "title": "Add Items SQLite Table",
  "summary": "Introduces the persisted items table in db.rs alongside lockfile refresh.",
  "chapters": [
    {
      "title": "Items Table Schema",
      "tier": "must_review",
      "risk": "high",
      "reversibility": "one_way",
      "narrative": "Adds a new CREATE TABLE statement in db.rs.",
      "why_review": "One-way schema change; verify idempotency.",
      "intent_mismatch": null,
      "files": [
        {
          "path": "backend/src/db.rs",
          "tier": "must_review",
          "category": "schema_migration",
          "risk": "high",
          "reversibility": "one_way",
          "reason": "Creates items table in init().",
          "signals": ["one-way-door", "schema"]
        }
      ]
    }
  ],
  "low_priority": {
    "summary": "1 lockfile",
    "files": [
      { "path": "Cargo.lock", "category": "lockfile", "reason": "Lockfile update" }
    ]
  }
}
EOF
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&ok_script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        db.patch_settings(PatchSettingsReq {
            claude_cli_path: Some(ok_script.to_string_lossy().to_string()),
            ..Default::default()
        })
        .unwrap();

        let ai_resp: ChangeGuideResponse = client
            .post(format!("{base}/api/chats/{}/guide/generate", chat.id))
            .json(&serde_json::json!({ "scope": "branch" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(ai_resp.source, "ai");
        assert_eq!(ai_resp.title, "Add Items SQLite Table");
        assert_eq!(ai_resp.chapters.len(), 1);
        assert_eq!(ai_resp.low_priority.files.len(), 1);

        // 6. GET /api/chats/{id}/guide now serves the cached AI guide with live raw_diff & reviewed_files!
        let cached_resp: ChangeGuideResponse = client
            .get(format!("{base}/api/chats/{}/guide?scope=auto", chat.id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(cached_resp.source, "ai");
        assert_eq!(cached_resp.title, "Add Items SQLite Table");
        assert_eq!(cached_resp.reviewed_files, vec!["backend/src/db.rs".to_string()]);
        assert!(cached_resp.raw_diff.contains("CREATE TABLE IF NOT EXISTS items"));

        // 7. A subsequent failed POST /generate MUST NOT overwrite the cached AI guide!
        db.patch_settings(PatchSettingsReq {
            claude_cli_path: Some(fail_script.to_string_lossy().to_string()),
            ..Default::default()
        })
        .unwrap();
        let failed_regen: ChangeGuideResponse = client
            .post(format!("{base}/api/chats/{}/guide/generate", chat.id))
            .json(&serde_json::json!({ "scope": "branch" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(failed_regen.source, "deterministic");
        assert!(failed_regen.error.is_some());

        let still_cached: ChangeGuideResponse = client
            .get(format!("{base}/api/chats/{}/guide?scope=auto", chat.id))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(still_cached.source, "ai");
        assert_eq!(still_cached.title, "Add Items SQLite Table");

        server.abort();
        let _ = fs::remove_dir_all(&temp_dir);
    }
}
