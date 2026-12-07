use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{oneshot, Mutex as AsyncMutex, Notify};
use tokio::task::JoinHandle;
use tokio::time::timeout;

const MAX_POOL_SERVERS: usize = 4;
const MAX_LSP_FRAME_BYTES: usize = 32 * 1024 * 1024;
const LSP_INIT_TIMEOUT: Duration = Duration::from_secs(7);
const LSP_REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
const LSP_DIAGNOSTICS_SETTLE_WAIT: Duration = Duration::from_millis(450);

// ---------------------------------------------------------------------------
// Public API Types (exact match with frontend contract)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspStatusResponse {
    pub available: bool,
    pub server_name: Option<String>,
    pub binary_path: Option<String>,
    pub language: String,
    pub root: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LspSymbolItem {
    pub name: String,
    pub kind: String,
    pub detail: Option<String>,
    pub line: u32,
    pub end_line: u32,
    pub children: Vec<LspSymbolItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspSymbolsResponse {
    pub symbols: Vec<LspSymbolItem>,
    pub source: String,
    pub server_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LspRange {
    pub start_line: u32,
    pub start_char: u32,
    pub end_line: u32,
    pub end_char: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspHoverResponse {
    pub contents: Option<String>,
    pub range: Option<LspRange>,
    pub server_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LspDefinitionLocation {
    pub path: String,
    pub line: u32,
    pub character: u32,
    pub end_line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspDefinitionResponse {
    pub locations: Vec<LspDefinitionLocation>,
    pub server_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LspDiagnosticItem {
    pub line: u32,
    pub character: u32,
    pub end_line: u32,
    pub severity: String,
    pub message: String,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspDiagnosticsResponse {
    pub diagnostics: Vec<LspDiagnosticItem>,
    pub server_name: Option<String>,
}

// ---------------------------------------------------------------------------
// Language Detection & URI Helpers
// ---------------------------------------------------------------------------

pub fn detect_language(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "svelte" => "svelte",
        "py" | "pyi" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "json" | "jsonl" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" | "markdown" | "mdx" => "markdown",
        "html" | "htm" | "xml" | "svg" => "html",
        "css" | "scss" | "sass" | "less" => "css",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        _ => "plaintext",
    }
}

fn lsp_language_id(language: &str, path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "tsx" => "typescriptreact",
        "jsx" => "javascriptreact",
        _ => match language {
            "rust" => "rust",
            "typescript" => "typescript",
            "javascript" => "javascript",
            "svelte" => "svelte",
            "python" => "python",
            "go" => "go",
            "c" => "c",
            "cpp" => "cpp",
            "json" => "json",
            "toml" => "toml",
            "yaml" => "yaml",
            "markdown" => "markdown",
            "html" => "html",
            "css" => "css",
            "bash" => "shellscript",
            "sql" => "sql",
            _ => "plaintext",
        },
    }
}

pub fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 16);
    for b in raw.as_bytes() {
        let ch = *b as char;
        if b.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~' | '/' | ':') {
            encoded.push(ch);
        } else {
            encoded.push_str(&format!("%{:02X}", b));
        }
    }
    if encoded.starts_with('/') {
        format!("file://{}", encoded)
    } else {
        format!("file:///{}", encoded)
    }
}

pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    let rest = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("file://") {
        &trimmed[7..]
    } else {
        return None;
    };
    let path_part = if let Some(after_local) = rest.strip_prefix("localhost/") {
        format!("/{}", after_local)
    } else {
        rest.to_string()
    };

    let bytes = path_part.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                decoded.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }

    let s = String::from_utf8(decoded).ok()?;
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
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

fn canonical_path_key(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string()
}

fn uri_to_canonical_key(uri: &str) -> String {
    if let Some(p) = file_uri_to_path(uri) {
        canonical_path_key(&p)
    } else {
        uri.to_string()
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn file_mtime_nanos(path: &Path) -> Option<u128> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_nanos())
}

// ---------------------------------------------------------------------------
// LSP Binary Auto-Detection & Workspace Root Resolution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LspServerSpec {
    pub server_id: String,
    pub binary: PathBuf,
    pub args: Vec<String>,
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_binary(name: &str, workspace_roots: &[&Path]) -> Option<PathBuf> {
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut push_dir = |d: PathBuf| {
        if seen.insert(d.clone()) {
            search_dirs.push(d);
        }
    };

    for root in workspace_roots {
        push_dir(root.join("node_modules").join(".bin"));
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            push_dir(dir);
        }
    }

    if let Some(home) = dirs::home_dir() {
        push_dir(home.join(".cargo").join("bin"));
    }
    push_dir(PathBuf::from("/opt/homebrew/bin"));
    push_dir(PathBuf::from("/usr/local/bin"));

    for dir in search_dirs {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_lsp_workspace_root(file_path: &Path, boundary_root: Option<&Path>, language: &str) -> PathBuf {
    let canon_file = fs::canonicalize(file_path).unwrap_or_else(|_| file_path.to_path_buf());
    let start_dir = canon_file
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/"));

    let canon_boundary = boundary_root.map(|r| fs::canonicalize(r).unwrap_or_else(|_| r.to_path_buf()));

    let mut ancestors: Vec<PathBuf> = Vec::new();
    let mut cur = start_dir.as_path();
    loop {
        ancestors.push(cur.to_path_buf());
        if let Some(ref b) = canon_boundary {
            if cur == b.as_path() {
                break;
            }
        }
        match cur.parent() {
            Some(parent) if parent != cur => {
                if let Some(ref b) = canon_boundary {
                    if !parent.starts_with(b) {
                        break;
                    }
                }
                cur = parent;
            }
            _ => break,
        }
    }

    match language {
        "rust" => {
            // Prefer outermost Cargo workspace manifest inside boundary; otherwise nearest Cargo.toml.
            let mut nearest: Option<PathBuf> = None;
            let mut workspace_dir: Option<PathBuf> = None;
            for dir in &ancestors {
                let manifest = dir.join("Cargo.toml");
                if manifest.is_file() {
                    if nearest.is_none() {
                        nearest = Some(dir.clone());
                    }
                    if let Ok(text) = fs::read_to_string(&manifest) {
                        if text.contains("[workspace]") {
                            workspace_dir = Some(dir.clone());
                        }
                    }
                }
            }
            if let Some(ws) = workspace_dir.or(nearest) {
                return ws;
            }
        }
        "typescript" | "javascript" | "svelte" => {
            for marker in ["tsconfig.json", "jsconfig.json", "package.json"] {
                if let Some(dir) = ancestors.iter().find(|d| d.join(marker).is_file()) {
                    return dir.clone();
                }
            }
        }
        "go" => {
            if let Some(dir) = ancestors.iter().find(|d| d.join("go.mod").is_file()) {
                return dir.clone();
            }
        }
        "python" => {
            for marker in ["pyproject.toml", "pyrightconfig.json", "setup.py"] {
                if let Some(dir) = ancestors.iter().find(|d| d.join(marker).is_file()) {
                    return dir.clone();
                }
            }
        }
        "c" | "cpp" => {
            for marker in ["compile_commands.json", "CMakeLists.txt"] {
                if let Some(dir) = ancestors.iter().find(|d| d.join(marker).is_file()) {
                    return dir.clone();
                }
            }
        }
        _ => {}
    }

    canon_boundary.unwrap_or(start_dir)
}

pub fn detect_lsp_server(language: &str, lsp_root: &Path, extra_root: Option<&Path>) -> Option<LspServerSpec> {
    let mut roots: Vec<&Path> = vec![lsp_root];
    if let Some(r) = extra_root {
        if r != lsp_root {
            roots.push(r);
        }
    }

    let candidates: &[(&str, &[&str])] = match language {
        "rust" => &[("rust-analyzer", &[])],
        "typescript" | "javascript" => &[("typescript-language-server", &["--stdio"])],
        "svelte" => &[("svelteserver", &["--stdio"])],
        "c" | "cpp" => &[("clangd", &[])],
        "python" => &[("pyright-langserver", &["--stdio"]), ("pylsp", &[])],
        "go" => &[("gopls", &[])],
        _ => return None,
    };

    for &(bin_name, args) in candidates {
        if let Some(binary) = find_binary(bin_name, &roots) {
            return Some(LspServerSpec {
                server_id: bin_name.to_string(),
                binary,
                args: args.iter().map(|s| (*s).to_string()).collect(),
            });
        }
    }
    None
}

fn expected_server_hint(language: &str) -> Option<&'static str> {
    match language {
        "rust" => Some("rust-analyzer"),
        "typescript" | "javascript" => Some("typescript-language-server"),
        "svelte" => Some("svelteserver"),
        "c" | "cpp" => Some("clangd"),
        "python" => Some("pyright-langserver or pylsp"),
        "go" => Some("gopls"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// LSP Process Session & Warm Pool
// ---------------------------------------------------------------------------

struct OpenedDoc {
    version: i32,
    content_hash: u64,
    mtime_nanos: Option<u128>,
}

struct CachedDiagnostics {
    seq: u64,
    items: Vec<LspDiagnosticItem>,
}

struct LspSession {
    server_id: String,
    child: Child,
    stdin: Arc<AsyncMutex<ChildStdin>>,
    next_id: AtomicU64,
    pending: Arc<StdMutex<HashMap<u64, oneshot::Sender<Value>>>>,
    diagnostics: Arc<StdMutex<HashMap<String, CachedDiagnostics>>>,
    diag_notify: Arc<Notify>,
    alive: Arc<AtomicBool>,
    reader_task: JoinHandle<()>,
    opened_docs: HashMap<String, OpenedDoc>,
}

impl Drop for LspSession {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        self.reader_task.abort();
        let _ = self.child.start_kill();
    }
}

async fn write_lsp_message(stdin: &Arc<AsyncMutex<ChildStdin>>, msg: &Value) -> Result<(), String> {
    let payload = serde_json::to_string(msg).map_err(|e| format!("LSP serialize error: {e}"))?;
    let frame = format!("Content-Length: {}\r\n\r\n{}", payload.len(), payload);
    let mut guard = stdin.lock().await;
    guard
        .write_all(frame.as_bytes())
        .await
        .map_err(|e| format!("LSP write error: {e}"))?;
    guard
        .flush()
        .await
        .map_err(|e| format!("LSP flush error: {e}"))?;
    Ok(())
}

async fn read_lsp_message(reader: &mut BufReader<ChildStdout>) -> Result<Option<Value>, String> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("LSP header read error: {e}"))?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            // Ignore stray leading blank lines before headers.
            continue;
        }
        if let Some((name, val)) = trimmed.split_once(':') {
            if name.trim().eq_ignore_ascii_case("Content-Length") {
                let parsed = val
                    .trim()
                    .parse::<usize>()
                    .map_err(|e| format!("Invalid Content-Length: {e}"))?;
                if parsed > MAX_LSP_FRAME_BYTES {
                    return Err(format!("LSP frame too large ({parsed} bytes)"));
                }
                content_length = Some(parsed);
            }
        }
    }

    let len = content_length.ok_or_else(|| "Missing Content-Length header".to_string())?;
    let mut body = vec![0u8; len];
    reader
        .read_exact(&mut body)
        .await
        .map_err(|e| format!("LSP body read error: {e}"))?;
    let value = serde_json::from_slice::<Value>(&body)
        .map_err(|e| format!("LSP JSON parse error: {e}"))?;
    Ok(Some(value))
}

impl LspSession {
    async fn spawn_and_initialize(spec: &LspServerSpec, workspace_root: &Path) -> Result<Self, String> {
        let mut cmd = Command::new(&spec.binary);
        cmd.args(&spec.args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn LSP server '{}': {e}", spec.server_id))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to capture LSP stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture LSP stdout".to_string())?;

        let stdin_arc = Arc::new(AsyncMutex::new(stdin));
        let pending: Arc<StdMutex<HashMap<u64, oneshot::Sender<Value>>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let diagnostics: Arc<StdMutex<HashMap<String, CachedDiagnostics>>> =
            Arc::new(StdMutex::new(HashMap::new()));
        let diag_seq = Arc::new(AtomicU64::new(0));
        let diag_notify = Arc::new(Notify::new());
        let alive = Arc::new(AtomicBool::new(true));

        let reader_stdin = Arc::clone(&stdin_arc);
        let reader_pending = Arc::clone(&pending);
        let reader_diags = Arc::clone(&diagnostics);
        let reader_diag_seq = diag_seq;
        let reader_notify = Arc::clone(&diag_notify);
        let reader_alive = Arc::clone(&alive);

        let reader_task = tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            while let Ok(Some(msg)) = read_lsp_message(&mut reader).await {
                let has_id = msg.get("id").is_some();
                let method = msg.get("method").and_then(|m| m.as_str());

                if has_id && method.is_none() {
                    // Response to one of our requests
                    if let Some(id_val) = msg.get("id").and_then(|v| v.as_u64()) {
                        let tx = {
                            reader_pending
                                .lock()
                                .ok()
                                .and_then(|mut map| map.remove(&id_val))
                        };
                        if let Some(tx) = tx {
                            let _ = tx.send(msg);
                        }
                    }
                } else if let Some(method_name) = method {
                    if has_id {
                        // Server -> client request: respond immediately so server never stalls
                        let id_val = msg.get("id").cloned().unwrap_or(Value::Null);
                        let result_val = if method_name == "workspace/configuration" {
                            let count = msg
                                .pointer("/params/items")
                                .and_then(|v| v.as_array())
                                .map(|a| a.len())
                                .unwrap_or(0);
                            Value::Array(vec![Value::Null; count])
                        } else {
                            Value::Null
                        };
                        let reply = json!({
                            "jsonrpc": "2.0",
                            "id": id_val,
                            "result": result_val,
                        });
                        let _ = write_lsp_message(&reader_stdin, &reply).await;
                    } else if method_name == "textDocument/publishDiagnostics" {
                        if let Some(params) = msg.get("params") {
                            if let Some(uri) = params.get("uri").and_then(|v| v.as_str()) {
                                let items = parse_publish_diagnostics(params);
                                let key = uri_to_canonical_key(uri);
                                let seq = reader_diag_seq.fetch_add(1, Ordering::SeqCst) + 1;
                                if let Ok(mut map) = reader_diags.lock() {
                                    map.insert(key, CachedDiagnostics { seq, items });
                                }
                                reader_notify.notify_waiters();
                            }
                        }
                    }
                }
            }

            reader_alive.store(false, Ordering::SeqCst);
            if let Ok(mut map) = reader_pending.lock() {
                map.clear();
            }
            reader_notify.notify_waiters();
        });

        let session = Self {
            server_id: spec.server_id.clone(),
            child,
            stdin: stdin_arc,
            next_id: AtomicU64::new(1),
            pending,
            diagnostics,
            diag_notify,
            alive,
            reader_task,
            opened_docs: HashMap::new(),
        };

        let root_uri = path_to_file_uri(workspace_root);
        let root_name = workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace");

        let init_params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "clankers",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootPath": workspace_root.to_string_lossy(),
            "rootUri": root_uri,
            "workspaceFolders": [{
                "uri": root_uri,
                "name": root_name,
            }],
            "capabilities": {
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "didSave": false,
                        "willSave": false,
                        "willSaveWaitUntil": false
                    },
                    "documentSymbol": {
                        "dynamicRegistration": false,
                        "hierarchicalDocumentSymbolSupport": true,
                        "symbolKind": {
                            "valueSet": (1..=26).collect::<Vec<u32>>()
                        }
                    },
                    "hover": {
                        "dynamicRegistration": false,
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "definition": {
                        "dynamicRegistration": false,
                        "linkSupport": true
                    },
                    "publishDiagnostics": {
                        "relatedInformation": true,
                        "versionSupport": true
                    }
                },
                "workspace": {
                    "workspaceFolders": true
                }
            }
        });

        session
            .send_request("initialize", init_params, LSP_INIT_TIMEOUT)
            .await?;
        session.send_notification("initialized", json!({})).await?;

        Ok(session)
    }

    fn is_alive(&mut self) -> bool {
        if !self.alive.load(Ordering::SeqCst) {
            return false;
        }
        match self.child.try_wait() {
            Ok(Some(_)) => {
                self.alive.store(false, Ordering::SeqCst);
                false
            }
            Ok(None) => true,
            Err(_) => {
                self.alive.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    async fn send_notification(&self, method: &str, params: Value) -> Result<(), String> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err("LSP server is not running".into());
        }
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        write_lsp_message(&self.stdin, &msg).await
    }

    async fn send_request(
        &self,
        method: &str,
        params: Value,
        req_timeout: Duration,
    ) -> Result<Value, String> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err("LSP server is not running".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut map = self
                .pending
                .lock()
                .map_err(|_| "LSP pending lock poisoned".to_string())?;
            map.insert(id, tx);
        }

        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });

        if let Err(e) = write_lsp_message(&self.stdin, &msg).await {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            self.alive.store(false, Ordering::SeqCst);
            return Err(e);
        }

        match timeout(req_timeout, rx).await {
            Ok(Ok(resp)) => {
                if let Some(err) = resp.get("error") {
                    Err(format!("LSP '{}' error: {}", method, err))
                } else {
                    Ok(resp.get("result").cloned().unwrap_or(Value::Null))
                }
            }
            Ok(Err(_)) => {
                self.alive.store(false, Ordering::SeqCst);
                Err(format!("LSP '{}' closed while awaiting response", method))
            }
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                Err(format!("LSP '{}' timed out", method))
            }
        }
    }

    /// Ensures the document is opened (or updated via didChange if mtime/hash changed).
    /// Returns `true` if a `didOpen` or `didChange` notification was sent.
    async fn sync_document(
        &mut self,
        file_path: &Path,
        language: &str,
        content: &str,
    ) -> Result<(String, bool), String> {
        let uri = path_to_file_uri(file_path);
        let content_hash = fnv1a_64(content.as_bytes());
        let mtime_nanos = file_mtime_nanos(file_path);

        if let Some(existing) = self.opened_docs.get_mut(&uri) {
            if existing.content_hash != content_hash || existing.mtime_nanos != mtime_nanos {
                existing.version += 1;
                existing.content_hash = content_hash;
                existing.mtime_nanos = mtime_nanos;
                let ver = existing.version;
                self.send_notification(
                    "textDocument/didChange",
                    json!({
                        "textDocument": {
                            "uri": uri,
                            "version": ver,
                        },
                        "contentChanges": [{
                            "text": content,
                        }]
                    }),
                )
                .await?;
                return Ok((uri, true));
            }
            return Ok((uri, false));
        }

        let lang_id = lsp_language_id(language, file_path);
        self.send_notification(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": lang_id,
                    "version": 1,
                    "text": content,
                }
            }),
        )
        .await?;
        self.opened_docs.insert(
            uri.clone(),
            OpenedDoc {
                version: 1,
                content_hash,
                mtime_nanos,
            },
        );
        Ok((uri, true))
    }

    fn cached_diagnostics_for(&self, file_path: &Path) -> Option<(u64, Vec<LspDiagnosticItem>)> {
        let key = canonical_path_key(file_path);
        self.diagnostics
            .lock()
            .ok()
            .and_then(|map| map.get(&key).map(|c| (c.seq, c.items.clone())))
    }
}

struct PoolEntry {
    session: Arc<AsyncMutex<LspSession>>,
    last_used: Instant,
}

pub struct LspPool {
    entries: HashMap<(String, String), PoolEntry>,
}

impl LspPool {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    async fn get_or_spawn(
        pool_lock: &AsyncMutex<LspPool>,
        spec: &LspServerSpec,
        workspace_root: &Path,
    ) -> Result<Arc<AsyncMutex<LspSession>>, String> {
        let root_key = canonical_path_key(workspace_root);
        let key = (spec.server_id.clone(), root_key.clone());

        // Fast path: check if an existing session is alive
        let existing_arc = {
            let mut pool = pool_lock.lock().await;
            if let Some(entry) = pool.entries.get_mut(&key) {
                entry.last_used = Instant::now();
                Some(Arc::clone(&entry.session))
            } else {
                None
            }
        };

        if let Some(arc) = existing_arc {
            let still_alive = {
                let mut sess = arc.lock().await;
                sess.is_alive()
            };
            if still_alive {
                return Ok(arc);
            }
            // Remove dead session before respawning
            let mut pool = pool_lock.lock().await;
            pool.entries.remove(&key);
        }

        // Spawn & initialize outside the global pool lock
        let session = LspSession::spawn_and_initialize(spec, workspace_root).await?;
        let arc = Arc::new(AsyncMutex::new(session));

        let mut pool = pool_lock.lock().await;
        // If another caller raced and inserted a live session, prefer the existing one
        if let Some(existing) = pool.entries.get_mut(&key) {
            existing.last_used = Instant::now();
            return Ok(Arc::clone(&existing.session));
        }

        // Evict oldest idle server(s) if at capacity
        while pool.entries.len() >= MAX_POOL_SERVERS {
            let oldest_key = pool
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest_key {
                pool.entries.remove(&k);
            } else {
                break;
            }
        }

        pool.entries.insert(
            key,
            PoolEntry {
                session: Arc::clone(&arc),
                last_used: Instant::now(),
            },
        );
        Ok(arc)
    }

    #[cfg(test)]
    fn active_count(&self) -> usize {
        self.entries.len()
    }
}

static GLOBAL_LSP_POOL: OnceLock<AsyncMutex<LspPool>> = OnceLock::new();

fn global_pool() -> &'static AsyncMutex<LspPool> {
    GLOBAL_LSP_POOL.get_or_init(|| AsyncMutex::new(LspPool::new()))
}

// ---------------------------------------------------------------------------
// Public High-Level Operations (used by HTTP routes)
// ---------------------------------------------------------------------------

pub fn get_status(file_path: &Path, boundary_root: Option<&Path>) -> LspStatusResponse {
    let language = detect_language(file_path).to_string();
    let lsp_root = resolve_lsp_workspace_root(file_path, boundary_root, &language);
    let root_str = lsp_root.to_string_lossy().to_string();

    if let Some(spec) = detect_lsp_server(&language, &lsp_root, boundary_root) {
        let bin_str = spec.binary.to_string_lossy().to_string();
        return LspStatusResponse {
            available: true,
            server_name: Some(spec.server_id.clone()),
            binary_path: Some(bin_str.clone()),
            language,
            root: Some(root_str),
            detail: format!("{} ready ({})", spec.server_id, bin_str),
        };
    }

    let detail = match expected_server_hint(&language) {
        Some(hint) => format!(
            "No language server found for {} (install {}); using built-in outline fallback",
            language, hint
        ),
        None => format!("Using built-in outline for {}", language),
    };

    LspStatusResponse {
        available: false,
        server_name: None,
        binary_path: None,
        language,
        root: Some(root_str),
        detail,
    }
}

pub async fn get_symbols(file_path: &Path, boundary_root: Option<&Path>) -> LspSymbolsResponse {
    let language = detect_language(file_path);
    let content = fs::read_to_string(file_path).unwrap_or_default();
    let lsp_root = resolve_lsp_workspace_root(file_path, boundary_root, language);
    let spec = detect_lsp_server(language, &lsp_root, boundary_root);
    get_symbols_with_pool(global_pool(), file_path, &lsp_root, language, &content, spec.as_ref()).await
}

async fn get_symbols_with_pool(
    pool_lock: &AsyncMutex<LspPool>,
    file_path: &Path,
    lsp_root: &Path,
    language: &str,
    content: &str,
    spec: Option<&LspServerSpec>,
) -> LspSymbolsResponse {
    if let Some(spec) = spec {
        if let Ok(session_arc) = LspPool::get_or_spawn(pool_lock, spec, lsp_root).await {
            let mut session = session_arc.lock().await;
            if let Ok((uri, _)) = session.sync_document(file_path, language, content).await {
                let res = session
                    .send_request(
                        "textDocument/documentSymbol",
                        json!({
                            "textDocument": { "uri": uri }
                        }),
                        LSP_REQUEST_TIMEOUT,
                    )
                    .await;
                if let Ok(val) = res {
                    let parsed = parse_document_symbols(&val);
                    if !parsed.is_empty() {
                        return LspSymbolsResponse {
                            symbols: parsed,
                            source: "lsp".to_string(),
                            server_name: Some(session.server_id.clone()),
                        };
                    }
                }
            }
        }
    }

    let fallback = extract_fallback_symbols(content, language);
    LspSymbolsResponse {
        symbols: fallback,
        source: "fallback".to_string(),
        server_name: spec.map(|s| s.server_id.clone()),
    }
}

pub async fn get_hover(
    file_path: &Path,
    line: u32,
    character: u32,
    boundary_root: Option<&Path>,
) -> LspHoverResponse {
    let language = detect_language(file_path);
    let content = fs::read_to_string(file_path).unwrap_or_default();
    let lsp_root = resolve_lsp_workspace_root(file_path, boundary_root, language);
    let spec = detect_lsp_server(language, &lsp_root, boundary_root);
    get_hover_with_pool(
        global_pool(),
        file_path,
        &lsp_root,
        language,
        &content,
        line,
        character,
        spec.as_ref(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn get_hover_with_pool(
    pool_lock: &AsyncMutex<LspPool>,
    file_path: &Path,
    lsp_root: &Path,
    language: &str,
    content: &str,
    line: u32,
    character: u32,
    spec: Option<&LspServerSpec>,
) -> LspHoverResponse {
    let Some(spec) = spec else {
        return LspHoverResponse {
            contents: None,
            range: None,
            server_name: None,
        };
    };

    let Ok(session_arc) = LspPool::get_or_spawn(pool_lock, spec, lsp_root).await else {
        return LspHoverResponse {
            contents: None,
            range: None,
            server_name: Some(spec.server_id.clone()),
        };
    };

    let mut session = session_arc.lock().await;
    let Ok((uri, _)) = session.sync_document(file_path, language, content).await else {
        return LspHoverResponse {
            contents: None,
            range: None,
            server_name: Some(session.server_id.clone()),
        };
    };

    let lsp_line = line.saturating_sub(1);
    let res = session
        .send_request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": lsp_line, "character": character }
            }),
            LSP_REQUEST_TIMEOUT,
        )
        .await;

    match res {
        Ok(val) => {
            let (contents, range) = parse_hover_result(&val);
            LspHoverResponse {
                contents,
                range,
                server_name: Some(session.server_id.clone()),
            }
        }
        Err(_) => LspHoverResponse {
            contents: None,
            range: None,
            server_name: Some(session.server_id.clone()),
        },
    }
}

pub async fn get_definition(
    file_path: &Path,
    line: u32,
    character: u32,
    boundary_root: Option<&Path>,
) -> LspDefinitionResponse {
    let language = detect_language(file_path);
    let content = fs::read_to_string(file_path).unwrap_or_default();
    let lsp_root = resolve_lsp_workspace_root(file_path, boundary_root, language);
    let spec = detect_lsp_server(language, &lsp_root, boundary_root);
    get_definition_with_pool(
        global_pool(),
        file_path,
        &lsp_root,
        language,
        &content,
        line,
        character,
        spec.as_ref(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn get_definition_with_pool(
    pool_lock: &AsyncMutex<LspPool>,
    file_path: &Path,
    lsp_root: &Path,
    language: &str,
    content: &str,
    line: u32,
    character: u32,
    spec: Option<&LspServerSpec>,
) -> LspDefinitionResponse {
    let Some(spec) = spec else {
        return LspDefinitionResponse {
            locations: Vec::new(),
            server_name: None,
        };
    };

    let Ok(session_arc) = LspPool::get_or_spawn(pool_lock, spec, lsp_root).await else {
        return LspDefinitionResponse {
            locations: Vec::new(),
            server_name: Some(spec.server_id.clone()),
        };
    };

    let mut session = session_arc.lock().await;
    let Ok((uri, _)) = session.sync_document(file_path, language, content).await else {
        return LspDefinitionResponse {
            locations: Vec::new(),
            server_name: Some(session.server_id.clone()),
        };
    };

    let lsp_line = line.saturating_sub(1);
    let res = session
        .send_request(
            "textDocument/definition",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": lsp_line, "character": character }
            }),
            LSP_REQUEST_TIMEOUT,
        )
        .await;

    match res {
        Ok(val) => LspDefinitionResponse {
            locations: parse_definition_result(&val),
            server_name: Some(session.server_id.clone()),
        },
        Err(_) => LspDefinitionResponse {
            locations: Vec::new(),
            server_name: Some(session.server_id.clone()),
        },
    }
}

pub async fn get_diagnostics(
    file_path: &Path,
    boundary_root: Option<&Path>,
) -> LspDiagnosticsResponse {
    let language = detect_language(file_path);
    let content = fs::read_to_string(file_path).unwrap_or_default();
    let lsp_root = resolve_lsp_workspace_root(file_path, boundary_root, language);
    let spec = detect_lsp_server(language, &lsp_root, boundary_root);
    get_diagnostics_with_pool(
        global_pool(),
        file_path,
        &lsp_root,
        language,
        &content,
        spec.as_ref(),
    )
    .await
}

async fn get_diagnostics_with_pool(
    pool_lock: &AsyncMutex<LspPool>,
    file_path: &Path,
    lsp_root: &Path,
    language: &str,
    content: &str,
    spec: Option<&LspServerSpec>,
) -> LspDiagnosticsResponse {
    let Some(spec) = spec else {
        return LspDiagnosticsResponse {
            diagnostics: Vec::new(),
            server_name: None,
        };
    };

    let Ok(session_arc) = LspPool::get_or_spawn(pool_lock, spec, lsp_root).await else {
        return LspDiagnosticsResponse {
            diagnostics: Vec::new(),
            server_name: Some(spec.server_id.clone()),
        };
    };

    let (server_name, notify, just_synced, prev_seq, cached) = {
        let mut session = session_arc.lock().await;
        let prev_seq = session
            .cached_diagnostics_for(file_path)
            .map(|(seq, _)| seq)
            .unwrap_or(0);
        let synced = match session.sync_document(file_path, language, content).await {
            Ok((_, changed)) => changed,
            Err(_) => {
                return LspDiagnosticsResponse {
                    diagnostics: Vec::new(),
                    server_name: Some(session.server_id.clone()),
                };
            }
        };
        let cached = session.cached_diagnostics_for(file_path);
        (
            session.server_id.clone(),
            Arc::clone(&session.diag_notify),
            synced,
            prev_seq,
            cached,
        )
    };

    if !just_synced {
        if let Some((_, items)) = cached {
            return LspDiagnosticsResponse {
                diagnostics: items,
                server_name: Some(server_name),
            };
        }
    }

    if just_synced {
        // Give the server a short window to push fresh publishDiagnostics after didOpen/didChange.
        let deadline = Instant::now() + LSP_DIAGNOSTICS_SETTLE_WAIT;
        loop {
            let notified = notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let session = session_arc.lock().await;
                if let Some((seq, items)) = session.cached_diagnostics_for(file_path) {
                    if seq > prev_seq {
                        return LspDiagnosticsResponse {
                            diagnostics: items,
                            server_name: Some(server_name),
                        };
                    }
                }
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            if timeout(deadline - now, notified).await.is_err() {
                break;
            }
        }
    }

    let diagnostics = {
        let session = session_arc.lock().await;
        session
            .cached_diagnostics_for(file_path)
            .map(|(_, items)| items)
            .unwrap_or_default()
    };

    LspDiagnosticsResponse {
        diagnostics,
        server_name: Some(server_name),
    }
}

// ---------------------------------------------------------------------------
// LSP Payload Parsers
// ---------------------------------------------------------------------------

fn symbol_kind_name(kind: u64) -> &'static str {
    match kind {
        1 => "file",
        2 => "module",
        3 => "namespace",
        4 => "package",
        5 => "class",
        6 => "method",
        7 => "property",
        8 => "field",
        9 => "constructor",
        10 => "enum",
        11 => "interface",
        12 => "function",
        13 => "variable",
        14 => "constant",
        15 => "string",
        16 => "number",
        17 => "boolean",
        18 => "array",
        19 => "object",
        20 => "key",
        21 => "null",
        22 => "enum_member",
        23 => "struct",
        24 => "event",
        25 => "operator",
        26 => "type_parameter",
        _ => "symbol",
    }
}

fn parse_lsp_range(val: &Value) -> Option<LspRange> {
    let start_line = val.pointer("/start/line")?.as_u64()? as u32 + 1;
    let start_char = val.pointer("/start/character")?.as_u64()? as u32;
    let end_line = (val.pointer("/end/line")?.as_u64()? as u32 + 1).max(start_line);
    let end_char = val.pointer("/end/character")?.as_u64()? as u32;
    Some(LspRange {
        start_line,
        start_char,
        end_line,
        end_char,
    })
}

fn parse_document_symbol_item(val: &Value) -> Option<LspSymbolItem> {
    let name = val.get("name")?.as_str()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let kind = symbol_kind_name(val.get("kind").and_then(|v| v.as_u64()).unwrap_or(0)).to_string();

    // Hierarchical DocumentSymbol (has range / selectionRange)
    if let Some(range) = val.get("range") {
        let full = parse_lsp_range(range)?;
        let sel = val.get("selectionRange").and_then(parse_lsp_range);
        let line = sel.as_ref().map(|r| r.start_line).unwrap_or(full.start_line);
        let end_line = full.end_line.max(line);
        let detail = val
            .get("detail")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let children = val
            .get("children")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(parse_document_symbol_item).collect())
            .unwrap_or_default();
        return Some(LspSymbolItem {
            name,
            kind,
            detail,
            line,
            end_line,
            children,
        });
    }

    // Flat SymbolInformation (has location.range)
    if let Some(loc_range) = val.pointer("/location/range") {
        let range = parse_lsp_range(loc_range)?;
        let detail = val
            .get("containerName")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        return Some(LspSymbolItem {
            name,
            kind,
            detail,
            line: range.start_line,
            end_line: range.end_line,
            children: Vec::new(),
        });
    }

    None
}

fn parse_document_symbols(val: &Value) -> Vec<LspSymbolItem> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter().filter_map(parse_document_symbol_item).collect()
}

fn parse_marked_string(val: &Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    if let Some(obj) = val.as_object() {
        if let Some(value) = obj.get("value").and_then(|v| v.as_str()) {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Some(lang) = obj.get("language").and_then(|v| v.as_str()) {
                return Some(format!("```{}\n{}\n```", lang.trim(), trimmed));
            }
            return Some(trimmed.to_string());
        }
    }
    None
}

fn parse_hover_result(val: &Value) -> (Option<String>, Option<LspRange>) {
    if val.is_null() {
        return (None, None);
    }
    let range = val.get("range").and_then(parse_lsp_range);
    let contents = match val.get("contents") {
        None | Some(Value::Null) => None,
        Some(Value::Array(arr)) => {
            let parts: Vec<String> = arr.iter().filter_map(parse_marked_string).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n\n"))
            }
        }
        Some(other) => parse_marked_string(other),
    };
    (contents, range)
}

fn parse_single_location(val: &Value) -> Option<LspDefinitionLocation> {
    // LocationLink: { targetUri, targetSelectionRange?, targetRange }
    if let Some(target_uri) = val.get("targetUri").and_then(|v| v.as_str()) {
        let range_val = val
            .get("targetSelectionRange")
            .or_else(|| val.get("targetRange"))?;
        let range = parse_lsp_range(range_val)?;
        let raw_path = file_uri_to_path(target_uri)?;
        let path_str = fs::canonicalize(&raw_path)
            .unwrap_or(raw_path)
            .to_string_lossy()
            .to_string();
        return Some(LspDefinitionLocation {
            path: path_str,
            line: range.start_line,
            character: range.start_char,
            end_line: range.end_line,
        });
    }

    // Location: { uri, range }
    if let Some(uri) = val.get("uri").and_then(|v| v.as_str()) {
        let range = parse_lsp_range(val.get("range")?)?;
        let raw_path = file_uri_to_path(uri)?;
        let path_str = fs::canonicalize(&raw_path)
            .unwrap_or(raw_path)
            .to_string_lossy()
            .to_string();
        return Some(LspDefinitionLocation {
            path: path_str,
            line: range.start_line,
            character: range.start_char,
            end_line: range.end_line,
        });
    }

    None
}

fn parse_definition_result(val: &Value) -> Vec<LspDefinitionLocation> {
    let mut out = Vec::new();
    let mut seen: HashSet<(String, u32, u32)> = HashSet::new();
    let mut push_loc = |loc: LspDefinitionLocation| {
        if seen.insert((loc.path.clone(), loc.line, loc.character)) {
            out.push(loc);
        }
    };

    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(loc) = parse_single_location(item) {
                push_loc(loc);
            }
        }
    } else if val.is_object() {
        if let Some(loc) = parse_single_location(val) {
            push_loc(loc);
        }
    }
    out
}

fn parse_publish_diagnostics(params: &Value) -> Vec<LspDiagnosticItem> {
    let Some(arr) = params.get("diagnostics").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for diag in arr {
        let Some(range) = diag.get("range").and_then(parse_lsp_range) else {
            continue;
        };
        let message = diag
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if message.is_empty() {
            continue;
        }
        let severity = match diag.get("severity").and_then(|v| v.as_u64()).unwrap_or(3) {
            1 => "error",
            2 => "warning",
            3 => "info",
            4 => "hint",
            _ => "info",
        }
        .to_string();
        let source = diag
            .get("source")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(LspDiagnosticItem {
            line: range.start_line,
            character: range.start_char,
            end_line: range.end_line,
            severity,
            message,
            source,
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Fast Built-In Fallback Symbol Extractor
// ---------------------------------------------------------------------------

pub fn extract_fallback_symbols(content: &str, language: &str) -> Vec<LspSymbolItem> {
    match language {
        "rust" => extract_rust_symbols(content),
        "typescript" | "javascript" => extract_ts_js_symbols(content, 1),
        "svelte" => extract_svelte_symbols(content),
        "python" => extract_python_symbols(content),
        "go" => extract_go_symbols(content),
        "c" | "cpp" => extract_c_cpp_symbols(content),
        "markdown" => extract_markdown_symbols(content),
        _ => Vec::new(),
    }
}

fn take_identifier(s: &str) -> Option<String> {
    let trimmed = s.trim_start();
    let mut end = 0;
    for (idx, ch) in trimmed.char_indices() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_' || ch == '$'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
        };
        if valid {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        None
    } else {
        Some(trimmed[..end].to_string())
    }
}

fn find_brace_block_end(lines: &[&str], start_idx: usize) -> u32 {
    let mut depth: i32 = 0;
    let mut saw_open = false;
    for (idx, line) in lines.iter().enumerate().skip(start_idx) {
        let code = strip_line_comment(line);
        for ch in code.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    saw_open = true;
                }
                '}' => {
                    depth -= 1;
                    if saw_open && depth <= 0 {
                        return (idx + 1) as u32;
                    }
                }
                ';' if !saw_open => {
                    return (idx + 1) as u32;
                }
                _ => {}
            }
        }
        // Don't scan past 30 lines just looking for an opening brace
        if !saw_open && idx > start_idx + 20 {
            break;
        }
    }
    (start_idx + 1) as u32
}

fn strip_line_comment(line: &str) -> &str {
    if let Some(pos) = line.find("//") {
        &line[..pos]
    } else {
        line
    }
}

fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if let Some(rest) = s.strip_prefix("pub") {
            let after_pub = rest.trim_start();
            if let Some(paren_rest) = after_pub.strip_prefix('(') {
                if let Some(close) = paren_rest.find(')') {
                    s = &paren_rest[close + 1..];
                    continue;
                }
            } else if rest.starts_with(char::is_whitespace) {
                s = after_pub;
                continue;
            }
        }
        let mut matched = false;
        for kw in ["default", "async", "const", "unsafe"] {
            if let Some(rest) = s.strip_prefix(kw) {
                if rest.starts_with(char::is_whitespace) {
                    s = rest.trim_start();
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }
        if let Some(rest) = s.strip_prefix("extern") {
            if rest.starts_with(char::is_whitespace) {
                let mut r = rest.trim_start();
                if let Some(after_q) = r.strip_prefix('"') {
                    if let Some(end_q) = after_q.find('"') {
                        r = &after_q[end_q + 1..];
                    }
                }
                s = r.trim_start();
                continue;
            }
        }
        break;
    }
    s
}

fn extract_rust_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }

        let s = strip_rust_modifiers(trimmed);
        let line_no = (idx + 1) as u32;

        let parsed: Option<(String, &str, Option<String>)> = if let Some(rest) = strip_kw(s, "fn") {
            take_identifier(rest).map(|name| (name, "function", None))
        } else if let Some(rest) = strip_kw(s, "struct") {
            take_identifier(rest).map(|name| (name, "struct", None))
        } else if let Some(rest) = strip_kw(s, "enum") {
            take_identifier(rest).map(|name| (name, "enum", None))
        } else if let Some(rest) = strip_kw(s, "trait") {
            take_identifier(rest).map(|name| (name, "interface", None))
        } else if let Some(rest) = strip_kw(s, "mod") {
            take_identifier(rest).map(|name| (name, "module", None))
        } else if let Some(rest) = strip_kw(s, "impl") {
            let header = rest
                .split(['{', ';'])
                .next()
                .unwrap_or("")
                .split(" where ")
                .next()
                .unwrap_or("")
                .trim();
            let clean = skip_generics(header).trim();
            if !clean.is_empty() {
                Some((format!("impl {}", clean), "class", None))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((name, kind, detail)) = parsed {
            let end_line = find_brace_block_end(&lines, idx);
            symbols.push(LspSymbolItem {
                name,
                kind: kind.to_string(),
                detail,
                line: line_no,
                end_line,
                children: Vec::new(),
            });
        }
    }

    symbols
}

fn strip_kw<'a>(s: &'a str, kw: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(kw)?;
    let first = rest.chars().next()?;
    if first.is_whitespace() || first == '<' {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn skip_generics(s: &str) -> &str {
    let trimmed = s.trim_start();
    if !trimmed.starts_with('<') {
        return trimmed;
    }
    let mut depth = 0i32;
    for (idx, ch) in trimmed.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth -= 1;
                if depth == 0 {
                    return &trimmed[idx + 1..];
                }
            }
            _ => {}
        }
    }
    trimmed
}

fn extract_ts_js_symbols(content: &str, base_line: u32) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }

        let mut s = trimmed;
        let mut is_exported = false;
        if let Some(rest) = strip_kw(s, "export") {
            is_exported = true;
            s = rest;
            if let Some(after_default) = strip_kw(s, "default") {
                s = after_default;
            }
        }
        if let Some(rest) = strip_kw(s, "declare") {
            s = rest;
        }
        if let Some(rest) = strip_kw(s, "abstract") {
            s = rest;
        }
        if let Some(rest) = strip_kw(s, "async") {
            s = rest;
        }

        let line_no = base_line + idx as u32;
        let parsed: Option<(String, &str)> = if let Some(rest) = strip_kw(s, "function") {
            let rest = rest.trim_start_matches('*').trim_start();
            take_identifier(rest).map(|name| (name, "function"))
        } else if let Some(rest) = strip_kw(s, "class") {
            take_identifier(rest).map(|name| (name, "class"))
        } else if let Some(rest) = strip_kw(s, "interface") {
            take_identifier(rest).map(|name| (name, "interface"))
        } else if let Some(rest) = strip_kw(s, "type") {
            take_identifier(rest).map(|name| (name, "type"))
        } else if let Some(rest) = strip_kw(s, "enum") {
            take_identifier(rest).map(|name| (name, "enum"))
        } else if let Some(rest) = strip_kw(s, "const") {
            let is_arrow = rest.contains("=>");
            if is_exported || is_arrow {
                take_identifier(rest).map(|name| {
                    let kind = if is_arrow { "function" } else { "constant" };
                    (name, kind)
                })
            } else {
                None
            }
        } else if is_exported {
            if let Some(rest) = strip_kw(s, "let") {
                take_identifier(rest).map(|name| (name, "variable"))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((name, kind)) = parsed {
            let local_end = find_brace_block_end(&lines, idx);
            let end_line = base_line + local_end - 1;
            symbols.push(LspSymbolItem {
                name,
                kind: kind.to_string(),
                detail: None,
                line: line_no,
                end_line,
                children: Vec::new(),
            });
        }
    }

    symbols
}

fn extract_svelte_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols = Vec::new();
    let mut in_script = false;
    let mut script_buf = String::new();
    let mut script_start_line: u32 = 1;

    for (idx, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if !in_script {
            if let Some(open_pos) = lower.find("<script") {
                if let Some(gt_rel) = lower[open_pos..].find('>') {
                    let after_open = &line[open_pos + gt_rel + 1..];
                    let after_lower = after_open.to_ascii_lowercase();
                    if let Some(close_pos) = after_lower.find("</script>") {
                        let inline_code = &after_open[..close_pos];
                        symbols.extend(extract_ts_js_symbols(inline_code, (idx + 1) as u32));
                    } else {
                        in_script = true;
                        script_start_line = (idx + 1) as u32;
                        script_buf.clear();
                        script_buf.push_str(after_open);
                        script_buf.push('\n');
                    }
                }
            }
        } else if let Some(close_pos) = lower.find("</script>") {
            script_buf.push_str(&line[..close_pos]);
            symbols.extend(extract_ts_js_symbols(&script_buf, script_start_line));
            script_buf.clear();
            in_script = false;
        } else {
            script_buf.push_str(line);
            script_buf.push('\n');
        }
    }

    if in_script && !script_buf.is_empty() {
        symbols.extend(extract_ts_js_symbols(&script_buf, script_start_line));
    }

    symbols
}

fn extract_python_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols: Vec<LspSymbolItem> = Vec::new();

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - trimmed.len();
        let line_no = (idx + 1) as u32;

        let parsed = if let Some(rest) = strip_kw(trimmed, "class") {
            take_identifier(rest).map(|name| (name, "class"))
        } else if let Some(rest) = strip_kw(trimmed, "async")
            .and_then(|r| strip_kw(r, "def"))
            .or_else(|| strip_kw(trimmed, "def"))
        {
            take_identifier(rest).map(|name| {
                let kind = if indent > 0 { "method" } else { "function" };
                (name, kind)
            })
        } else {
            None
        };

        if let Some((name, kind)) = parsed {
            // Find end line by indentation
            let mut end_line = line_no;
            for (j, next_line) in lines.iter().enumerate().skip(idx + 1) {
                let nt = next_line.trim();
                if nt.is_empty() || nt.starts_with('#') {
                    continue;
                }
                let next_indent = next_line.len() - next_line.trim_start().len();
                if next_indent <= indent {
                    break;
                }
                end_line = (j + 1) as u32;
            }
            symbols.push(LspSymbolItem {
                name,
                kind: kind.to_string(),
                detail: None,
                line: line_no,
                end_line,
                children: Vec::new(),
            });
        }
    }

    symbols
}

fn extract_go_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols = Vec::new();

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let line_no = (idx + 1) as u32;

        if let Some(rest) = strip_kw(trimmed, "func") {
            let (name, kind, detail) = if let Some(after_paren) = rest.strip_prefix('(') {
                if let Some(close) = after_paren.find(')') {
                    let receiver = after_paren[..close].trim();
                    let after_recv = after_paren[close + 1..].trim_start();
                    if let Some(fn_name) = take_identifier(after_recv) {
                        (fn_name, "method", Some(format!("({})", receiver)))
                    } else {
                        continue;
                    }
                } else {
                    continue;
                }
            } else if let Some(fn_name) = take_identifier(rest) {
                (fn_name, "function", None)
            } else {
                continue;
            };
            let end_line = find_brace_block_end(&lines, idx);
            symbols.push(LspSymbolItem {
                name,
                kind: kind.to_string(),
                detail,
                line: line_no,
                end_line,
                children: Vec::new(),
            });
        } else if let Some(rest) = strip_kw(trimmed, "type") {
            if let Some(type_name) = take_identifier(rest) {
                let after_name = rest[type_name.len()..].trim_start();
                let kind = if after_name.starts_with("struct") {
                    "struct"
                } else if after_name.starts_with("interface") {
                    "interface"
                } else {
                    "type"
                };
                let end_line = find_brace_block_end(&lines, idx);
                symbols.push(LspSymbolItem {
                    name: type_name,
                    kind: kind.to_string(),
                    detail: None,
                    line: line_no,
                    end_line,
                    children: Vec::new(),
                });
            }
        }
    }

    symbols
}

fn extract_c_cpp_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut symbols = Vec::new();
    let mut in_block_comment = false;
    let control_keywords = [
        "if", "for", "while", "switch", "catch", "else", "return", "sizeof", "alignof",
    ];

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim();
        if in_block_comment {
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("/*") {
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }

        let line_no = (idx + 1) as u32;
        if let Some((kw, kind)) = [
            ("struct", "struct"),
            ("class", "class"),
            ("enum", "enum"),
            ("namespace", "namespace"),
        ]
        .iter()
        .find_map(|&(kw, kind)| strip_kw(trimmed, kw).map(|rest| (rest, kind)))
        {
            let rest = strip_kw(kw, "class").unwrap_or(kw);
            if let Some(name) = take_identifier(rest) {
                let end_line = find_brace_block_end(&lines, idx);
                symbols.push(LspSymbolItem {
                    name,
                    kind: kind.to_string(),
                    detail: None,
                    line: line_no,
                    end_line,
                    children: Vec::new(),
                });
                continue;
            }
        }

        // Top-level C/C++ function definition heuristic (unindented, contains '(' and '{' without trailing ';')
        if !raw_line.starts_with(char::is_whitespace)
            && trimmed.contains('(')
            && !trimmed.ends_with(';')
        {
            let code = strip_line_comment(trimmed);
            let has_brace_here_or_next = code.contains('{')
                || lines
                    .get(idx + 1)
                    .map(|l| l.trim().starts_with('{'))
                    .unwrap_or(false);
            if has_brace_here_or_next {
                if let Some(paren_pos) = code.find('(') {
                    let before = code[..paren_pos].trim_end();
                    let name_part = before
                        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':' && c != '~')
                        .next()
                        .unwrap_or("");
                    if !name_part.is_empty()
                        && !control_keywords.contains(&name_part)
                        && name_part.chars().any(|c| c.is_ascii_alphabetic())
                    {
                        let end_line = find_brace_block_end(&lines, idx);
                        symbols.push(LspSymbolItem {
                            name: name_part.to_string(),
                            kind: "function".to_string(),
                            detail: None,
                            line: line_no,
                            end_line,
                            children: Vec::new(),
                        });
                    }
                }
            }
        }
    }

    symbols
}

fn extract_markdown_symbols(content: &str) -> Vec<LspSymbolItem> {
    let lines: Vec<&str> = content.lines().collect();
    let mut flat: Vec<(usize, LspSymbolItem)> = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let ch = trimmed.chars().next().unwrap_or('`');
            if !in_fence {
                in_fence = true;
                fence_char = ch;
            } else if ch == fence_char {
                in_fence = false;
            }
            continue;
        }
        if in_fence {
            continue;
        }

        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=4).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.starts_with(' ') || rest.starts_with('\t') {
                let title = rest.trim().trim_end_matches('#').trim();
                if !title.is_empty() {
                    let line_no = (idx + 1) as u32;
                    flat.push((
                        hashes,
                        LspSymbolItem {
                            name: title.to_string(),
                            kind: "heading".to_string(),
                            detail: Some(format!("H{}", hashes)),
                            line: line_no,
                            end_line: line_no,
                            children: Vec::new(),
                        },
                    ));
                }
            }
        }
    }

    // Compute section end lines & build clean hierarchical tree
    let total_lines = lines.len().max(1) as u32;
    for i in 0..flat.len() {
        let level = flat[i].0;
        let mut end = total_lines;
        for j in (i + 1)..flat.len() {
            if flat[j].0 <= level {
                end = flat[j].1.line.saturating_sub(1).max(flat[i].1.line);
                break;
            }
        }
        flat[i].1.end_line = end;
    }

    let mut roots: Vec<LspSymbolItem> = Vec::new();
    let mut stack: Vec<(usize, LspSymbolItem)> = Vec::new();

    for (level, item) in flat {
        while let Some((top_level, _)) = stack.last() {
            if *top_level >= level {
                let (_, finished) = stack.pop().unwrap();
                if let Some((_, parent)) = stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    roots.push(finished);
                }
            } else {
                break;
            }
        }
        stack.push((level, item));
    }

    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    roots
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn write_mock_lsp_script(dir: &Path, pid_log: &Path) -> PathBuf {
        let script_path = dir.join("mock-lsp.py");
        let script = format!(
            r#"#!/usr/bin/env python3
import json
import os
import sys

PID_LOG = {pid_log:?}
with open(PID_LOG, "a") as f:
    f.write(f"{{os.getpid()}}\n")

def send(obj):
    raw = json.dumps(obj).encode("utf-8")
    header = f"Content-Length: {{len(raw)}}\r\n\r\n".encode("ascii")
    sys.stdout.buffer.write(header + raw)
    sys.stdout.buffer.flush()

def read_msg():
    headers = {{}}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        if line in (b"\r\n", b"\n"):
            if headers:
                break
            continue
        decoded = line.decode("ascii", errors="ignore").strip()
        if ":" in decoded:
            k, v = decoded.split(":", 1)
            headers[k.strip().lower()] = v.strip()
    length = int(headers.get("content-length", "0"))
    body = sys.stdin.buffer.read(length)
    if not body:
        return None
    return json.loads(body.decode("utf-8"))

opened_versions = {{}}

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method")
    req_id = msg.get("id")
    params = msg.get("params") or {{}}

    if method == "initialize":
        # Send a server->client request to verify the client responds cleanly
        send({{"jsonrpc": "2.0", "id": 999, "method": "window/workDoneProgress/create", "params": {{"token": "init"}}}})
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "capabilities": {{
                    "documentSymbolProvider": True,
                    "hoverProvider": True,
                    "definitionProvider": True
                }}
            }}
        }})
    elif method == "initialized":
        continue
    elif method == "textDocument/didOpen":
        td = params.get("textDocument", {{}})
        uri = td.get("uri", "")
        opened_versions[uri] = td.get("version", 1)
        send({{
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {{
                "uri": uri,
                "diagnostics": [
                    {{
                        "range": {{"start": {{"line": 2, "character": 4}}, "end": {{"line": 2, "character": 12}}}},
                        "severity": 1,
                        "source": "mock-lsp",
                        "message": "unused variable `x`"
                    }},
                    {{
                        "range": {{"start": {{"line": 4, "character": 0}}, "end": {{"line": 4, "character": 6}}}},
                        "severity": 2,
                        "source": "mock-lsp",
                        "message": "dead code warning"
                    }}
                ]
            }}
        }})
    elif method == "textDocument/didChange":
        td = params.get("textDocument", {{}})
        uri = td.get("uri", "")
        ver = td.get("version", 2)
        opened_versions[uri] = ver
        send({{
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {{
                "uri": uri,
                "diagnostics": [
                    {{
                        "range": {{"start": {{"line": 0, "character": 0}}, "end": {{"line": 0, "character": 5}}}},
                        "severity": 3,
                        "source": "mock-lsp",
                        "message": f"updated to version {{ver}}"
                    }}
                ]
            }}
        }})
    elif method == "textDocument/documentSymbol":
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": [
                {{
                    "name": "compute_total",
                    "kind": 12,
                    "detail": "fn(i32) -> i32",
                    "range": {{"start": {{"line": 0, "character": 0}}, "end": {{"line": 3, "character": 1}}}},
                    "selectionRange": {{"start": {{"line": 0, "character": 3}}, "end": {{"line": 0, "character": 16}}}},
                    "children": [
                        {{
                            "name": "inner_helper",
                            "kind": 12,
                            "range": {{"start": {{"line": 1, "character": 4}}, "end": {{"line": 2, "character": 5}}}},
                            "selectionRange": {{"start": {{"line": 1, "character": 7}}, "end": {{"line": 1, "character": 19}}}}
                        }}
                    ]
                }}
            ]
        }})
    elif method == "textDocument/hover":
        pos = params.get("position", {{}})
        line = pos.get("line", 0)
        ch = pos.get("character", 0)
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "contents": {{
                    "kind": "markdown",
                    "value": f"```rust\nfn compute_total(n: i32) -> i32 // lsp_pos={{line}}:{{ch}}\n```"
                }},
                "range": {{
                    "start": {{"line": line, "character": ch}},
                    "end": {{"line": line, "character": ch + 13}}
                }}
            }}
        }})
    elif method == "textDocument/definition":
        uri = params.get("textDocument", {{}}).get("uri", "")
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": [
                {{
                    "targetUri": uri,
                    "targetRange": {{"start": {{"line": 0, "character": 0}}, "end": {{"line": 3, "character": 1}}}},
                    "targetSelectionRange": {{"start": {{"line": 0, "character": 3}}, "end": {{"line": 0, "character": 16}}}}
                }}
            ]
        }})
"#,
            pid_log = pid_log.to_string_lossy()
        );
        fs::write(&script_path, script).unwrap();
        let mut perms = fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script_path, perms).unwrap();
        script_path
    }

    #[tokio::test]
    async fn test_mock_lsp_full_lifecycle_and_warm_reuse() {
        let tmp_dir = std::env::temp_dir().join(format!("clankers-lsp-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let canon_dir = fs::canonicalize(&tmp_dir).unwrap();

        let sample_file = canon_dir.join("sample code.rs");
        let content_v1 = "fn compute_total(n: i32) -> i32 {\n    let x = n + 1;\n    x\n}\n";
        fs::write(&sample_file, content_v1).unwrap();

        let pid_log = canon_dir.join("pids.log");
        let mock_bin = write_mock_lsp_script(&canon_dir, &pid_log);
        let spec = LspServerSpec {
            server_id: "mock-lsp".to_string(),
            binary: mock_bin,
            args: Vec::new(),
        };

        let pool = AsyncMutex::new(LspPool::new());

        // 1. documentSymbol (spawns server, initializes, sends didOpen, receives hierarchical symbols)
        let sym_resp = get_symbols_with_pool(
            &pool,
            &sample_file,
            &canon_dir,
            "rust",
            content_v1,
            Some(&spec),
        )
        .await;
        assert_eq!(sym_resp.source, "lsp");
        assert_eq!(sym_resp.server_name.as_deref(), Some("mock-lsp"));
        assert_eq!(sym_resp.symbols.len(), 1);
        assert_eq!(sym_resp.symbols[0].name, "compute_total");
        assert_eq!(sym_resp.symbols[0].kind, "function");
        assert_eq!(sym_resp.symbols[0].line, 1);
        assert_eq!(sym_resp.symbols[0].end_line, 4);
        assert_eq!(sym_resp.symbols[0].children.len(), 1);
        assert_eq!(sym_resp.symbols[0].children[0].name, "inner_helper");
        assert_eq!(sym_resp.symbols[0].children[0].line, 2);

        // 2. hover (verifies 1-indexed line -> 0-indexed LSP conversion and warm reuse)
        let hover_resp = get_hover_with_pool(
            &pool,
            &sample_file,
            &canon_dir,
            "rust",
            content_v1,
            1, // 1-indexed line 1 -> 0-indexed line 0
            3,
            Some(&spec),
        )
        .await;
        let hover_text = hover_resp.contents.expect("hover contents");
        assert!(hover_text.contains("lsp_pos=0:3"), "got: {hover_text}");
        let hover_range = hover_resp.range.expect("hover range");
        assert_eq!(hover_range.start_line, 1);
        assert_eq!(hover_range.start_char, 3);
        assert_eq!(hover_range.end_char, 16);

        // 3. definition (verifies LocationLink + percent-decoded file:// URI with space!)
        let def_resp = get_definition_with_pool(
            &pool,
            &sample_file,
            &canon_dir,
            "rust",
            content_v1,
            1,
            3,
            Some(&spec),
        )
        .await;
        assert_eq!(def_resp.locations.len(), 1);
        assert_eq!(def_resp.locations[0].path, sample_file.to_string_lossy());
        assert_eq!(def_resp.locations[0].line, 1);
        assert_eq!(def_resp.locations[0].character, 3);
        assert_eq!(def_resp.locations[0].end_line, 1);

        // 4. diagnostics (cached from publishDiagnostics emitted on didOpen)
        let diag_resp = get_diagnostics_with_pool(
            &pool,
            &sample_file,
            &canon_dir,
            "rust",
            content_v1,
            Some(&spec),
        )
        .await;
        assert_eq!(diag_resp.server_name.as_deref(), Some("mock-lsp"));
        assert_eq!(diag_resp.diagnostics.len(), 2);
        assert_eq!(diag_resp.diagnostics[0].line, 3);
        assert_eq!(diag_resp.diagnostics[0].character, 4);
        assert_eq!(diag_resp.diagnostics[0].severity, "error");
        assert!(diag_resp.diagnostics[0].message.contains("unused variable"));
        assert_eq!(diag_resp.diagnostics[0].source.as_deref(), Some("mock-lsp"));
        assert_eq!(diag_resp.diagnostics[1].severity, "warning");

        // 5. Modify file -> triggers didChange and updates cached diagnostics
        let content_v2 = "fn compute_total(n: i32) -> i32 { n + 2 }\n";
        fs::write(&sample_file, content_v2).unwrap();
        let diag_resp_v2 = get_diagnostics_with_pool(
            &pool,
            &sample_file,
            &canon_dir,
            "rust",
            content_v2,
            Some(&spec),
        )
        .await;
        assert_eq!(diag_resp_v2.diagnostics.len(), 1);
        assert_eq!(diag_resp_v2.diagnostics[0].severity, "info");
        assert!(diag_resp_v2.diagnostics[0].message.contains("version 2"));

        // 6. Verify warm server reuse: only ONE mock-lsp process was ever spawned!
        assert_eq!(pool.lock().await.active_count(), 1);
        let pids: Vec<String> = fs::read_to_string(&pid_log)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(pids.len(), 1, "expected 1 warm server spawn, got {:?}", pids);

        let _ = fs::remove_dir_all(&canon_dir);
    }

    #[test]
    fn test_uri_roundtrip_with_spaces_and_special_chars() {
        let p = PathBuf::from("/Users/test user/my project/file #1.rs");
        let uri = path_to_file_uri(&p);
        assert_eq!(uri, "file:///Users/test%20user/my%20project/file%20%231.rs");
        let decoded = file_uri_to_path(&uri).expect("decode uri");
        assert_eq!(decoded, p);
    }

    #[test]
    fn test_fallback_symbols_rust() {
        let src = r#"
pub mod engine;

pub struct ServerConfig {
    pub port: u16,
}

pub enum RunState {
    Idle,
    Active,
}

pub trait Executor {
    fn execute(&self);
}

impl Executor for ServerConfig {
    pub(crate) async fn execute(&self) {
        println!("hi");
    }
}
"#;
        let syms = extract_fallback_symbols(src, "rust");
        let names: Vec<(&str, &str, u32)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str(), s.line))
            .collect();
        assert!(names.contains(&("engine", "module", 2)), "got {names:?}");
        assert!(names.contains(&("ServerConfig", "struct", 4)), "got {names:?}");
        assert!(names.contains(&("RunState", "enum", 8)), "got {names:?}");
        assert!(names.contains(&("Executor", "interface", 13)), "got {names:?}");
        assert!(
            names.iter().any(|(n, k, _)| *n == "impl Executor for ServerConfig" && *k == "class"),
            "got {names:?}"
        );
        assert!(
            names.iter().filter(|(n, k, _)| *n == "execute" && *k == "function").count() == 2,
            "got {names:?}"
        );
    }

    #[test]
    fn test_fallback_symbols_typescript() {
        let src = r#"
export interface FileViewerProps {
  path: string;
}

export type ViewerMode = 'browser' | 'files';

export class LspClient {
  connect() {}
}

export async function loadFile(path: string) {
  return path;
}

export const API_BASE = '/api';
const formatLine = (n: number) => `L${n}`;
"#;
        let syms = extract_fallback_symbols(src, "typescript");
        let pairs: Vec<(&str, &str)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str()))
            .collect();
        assert!(pairs.contains(&("FileViewerProps", "interface")), "got {pairs:?}");
        assert!(pairs.contains(&("ViewerMode", "type")), "got {pairs:?}");
        assert!(pairs.contains(&("LspClient", "class")), "got {pairs:?}");
        assert!(pairs.contains(&("loadFile", "function")), "got {pairs:?}");
        assert!(pairs.contains(&("API_BASE", "constant")), "got {pairs:?}");
        assert!(pairs.contains(&("formatLine", "function")), "got {pairs:?}");
    }

    #[test]
    fn test_fallback_symbols_svelte() {
        let src = r#"<script lang="ts">
  interface Props {
    filePath: string;
  }

  export const MAX_LINES = 500;

  async function openSymbol(line: number) {
    console.log(line);
  }
</script>

<div class="viewer">
  <!-- function notASymbol() {} -->
</div>
"#;
        let syms = extract_fallback_symbols(src, "svelte");
        let items: Vec<(&str, &str, u32)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str(), s.line))
            .collect();
        assert!(items.contains(&("Props", "interface", 2)), "got {items:?}");
        assert!(items.contains(&("MAX_LINES", "constant", 6)), "got {items:?}");
        assert!(items.contains(&("openSymbol", "function", 8)), "got {items:?}");
        assert!(!items.iter().any(|(n, _, _)| *n == "notASymbol"));
    }

    #[test]
    fn test_fallback_symbols_python() {
        let src = r#"
class WorkspaceIndex:
    def __init__(self, root: str):
        self.root = root

    async def refresh(self):
        return True

def build_index(root: str):
    return WorkspaceIndex(root)
"#;
        let syms = extract_fallback_symbols(src, "python");
        let items: Vec<(&str, &str, u32)> = syms
            .iter()
            .map(|s| (s.name.as_str(), s.kind.as_str(), s.line))
            .collect();
        assert!(items.contains(&("WorkspaceIndex", "class", 2)), "got {items:?}");
        assert!(items.contains(&("__init__", "method", 3)), "got {items:?}");
        assert!(items.contains(&("refresh", "method", 6)), "got {items:?}");
        assert!(items.contains(&("build_index", "function", 9)), "got {items:?}");
    }

    #[test]
    fn test_fallback_symbols_markdown() {
        let src = r#"# Clankers Architecture

Intro paragraph.

## Backend API

```bash
# Not a heading inside fenced code
```

### LSP Endpoints

#### Hover

## Frontend UI
"#;
        let syms = extract_fallback_symbols(src, "markdown");
        assert_eq!(syms.len(), 1);
        assert_eq!(syms[0].name, "Clankers Architecture");
        assert_eq!(syms[0].line, 1);
        assert_eq!(syms[0].children.len(), 2);
        assert_eq!(syms[0].children[0].name, "Backend API");
        assert_eq!(syms[0].children[0].line, 5);
        assert_eq!(syms[0].children[0].children.len(), 1);
        assert_eq!(syms[0].children[0].children[0].name, "LSP Endpoints");
        assert_eq!(syms[0].children[0].children[0].children.len(), 1);
        assert_eq!(syms[0].children[0].children[0].children[0].name, "Hover");
        assert_eq!(syms[0].children[1].name, "Frontend UI");
        assert_eq!(syms[0].children[1].line, 15);
    }

    #[test]
    fn test_definition_and_hover_payload_variants() {
        // Single Location
        let single_loc = json!({
            "uri": "file:///tmp/demo.rs",
            "range": { "start": { "line": 9, "character": 2 }, "end": { "line": 12, "character": 1 } }
        });
        let locs = parse_definition_result(&single_loc);
        assert_eq!(locs.len(), 1);
        assert_eq!(locs[0].line, 10);
        assert_eq!(locs[0].character, 2);
        assert_eq!(locs[0].end_line, 13);

        // Vec<Location>
        let vec_loc = json!([
            { "uri": "file:///tmp/a.rs", "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 5 } } },
            { "uri": "file:///tmp/b.rs", "range": { "start": { "line": 4, "character": 1 }, "end": { "line": 6, "character": 0 } } }
        ]);
        let locs2 = parse_definition_result(&vec_loc);
        assert_eq!(locs2.len(), 2);
        assert_eq!(locs2[1].line, 5);
        assert_eq!(locs2[1].end_line, 7);

        // Hover MarkedString array
        let hover_arr = json!({
            "contents": [
                { "language": "rust", "value": "fn hello()" },
                "Greets the caller."
            ]
        });
        let (text, range) = parse_hover_result(&hover_arr);
        assert!(range.is_none());
        let text = text.unwrap();
        assert!(text.contains("```rust\nfn hello()\n```"));
        assert!(text.contains("Greets the caller."));
    }

    #[tokio::test]
    async fn test_lsp_pool_respawns_after_server_exit() {
        let tmp_dir =
            std::env::temp_dir().join(format!("clankers-lsp-respawn-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).unwrap();
        let canon_dir = fs::canonicalize(&tmp_dir).unwrap();

        let sample_file = canon_dir.join("main.rs");
        let content = "fn main() {}\n";
        fs::write(&sample_file, content).unwrap();

        let pid_log = canon_dir.join("respawn-pids.log");
        let mock_bin = write_mock_lsp_script(&canon_dir, &pid_log);
        let spec = LspServerSpec {
            server_id: "mock-respawn".to_string(),
            binary: mock_bin,
            args: Vec::new(),
        };

        let pool = AsyncMutex::new(LspPool::new());
        let first = get_symbols_with_pool(&pool, &sample_file, &canon_dir, "rust", content, Some(&spec)).await;
        assert_eq!(first.source, "lsp");

        // Kill the pooled child process directly to simulate an unexpected LSP crash
        {
            let guard = pool.lock().await;
            let entry = guard.entries.values().next().unwrap();
            let mut sess = entry.session.lock().await;
            let _ = sess.child.kill().await;
            let _ = sess.child.wait().await;
        }

        // Next call should detect the dead process and respawn transparently
        let second = get_symbols_with_pool(&pool, &sample_file, &canon_dir, "rust", content, Some(&spec)).await;
        assert_eq!(second.source, "lsp");
        assert_eq!(second.symbols[0].name, "compute_total");

        let pids: Vec<String> = fs::read_to_string(&pid_log)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        assert_eq!(pids.len(), 2, "expected respawn with 2 distinct spawns, got {pids:?}");
        assert_ne!(pids[0], pids[1]);

        let _ = fs::remove_dir_all(&canon_dir);
    }
}
