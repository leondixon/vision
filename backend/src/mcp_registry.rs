use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

fn default_true() -> bool {
    true
}

fn default_stdio() -> String {
    "stdio".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServerConfig {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_stdio")]
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertMcpServerReq {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_stdio")]
    pub transport: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredMcpServer {
    pub source: String,
    pub source_label: String,
    pub config: McpServerConfig,
    pub already_configured: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AcpMcpCapabilities {
    pub http: bool,
    pub sse: bool,
}

impl AcpMcpCapabilities {
    pub fn from_initialize_response(init_resp: &Value) -> Self {
        let caps = init_resp.pointer("/result/agentCapabilities");
        let mcp = caps.and_then(|c| {
            c.get("mcpCapabilities")
                .or_else(|| c.get("mcp_capabilities"))
        });
        let http = mcp
            .and_then(|m| m.get("http"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let sse = mcp
            .and_then(|m| m.get("sse"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Self { http, sse }
    }
}

pub fn normalize_mcp_transport(raw: &str, url: &str) -> Result<String, String> {
    let t = raw.trim().to_ascii_lowercase();
    match t.as_str() {
        "" => {
            if !url.trim().is_empty() {
                Ok("http".to_string())
            } else {
                Ok("stdio".to_string())
            }
        }
        "stdio" => Ok("stdio".to_string()),
        "http" | "streamable-http" | "streamable_http" => Ok("http".to_string()),
        "sse" => Ok("sse".to_string()),
        other => Err(format!(
            "Unsupported MCP transport '{other}' (expected 'stdio', 'http', or 'sse')"
        )),
    }
}

fn sanitize_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else if ch.is_whitespace() || ch == '/' || ch == ':' {
            if !out.ends_with('-') && !out.is_empty() {
                out.push('-');
            }
        }
    }
    out.trim_matches('-').to_string()
}

fn validate_and_normalize(req: UpsertMcpServerReq) -> Result<McpServerConfig, String> {
    let id = req.id.trim().to_string();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(
            "MCP server id must be non-empty alphanumeric, '-', '_', or '.'".to_string(),
        );
    }

    let name = if req.name.trim().is_empty() {
        id.clone()
    } else {
        req.name.trim().to_string()
    };
    let url = req.url.trim().to_string();
    let command = req.command.trim().to_string();
    let transport = normalize_mcp_transport(&req.transport, &url)?;

    match transport.as_str() {
        "stdio" => {
            if command.is_empty() {
                return Err("Command is required for stdio MCP servers".to_string());
            }
        }
        "http" | "sse" => {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("URL must start with http:// or https:// for HTTP/SSE MCP servers".to_string());
            }
        }
        _ => {}
    }

    let mut env_clean = HashMap::new();
    for (k, v) in req.env {
        let key = k.trim().to_string();
        if !key.is_empty() {
            env_clean.insert(key, v);
        }
    }

    let mut headers_clean = HashMap::new();
    for (k, v) in req.headers {
        let key = k.trim().to_string();
        if !key.is_empty() {
            headers_clean.insert(key, v);
        }
    }

    let is_stdio = transport == "stdio";
    Ok(McpServerConfig {
        id,
        name,
        description: req.description.trim().to_string(),
        transport,
        command: if is_stdio { command } else { String::new() },
        args: if is_stdio { req.args } else { Vec::new() },
        env: if is_stdio { env_clean } else { HashMap::new() },
        url: if is_stdio { String::new() } else { url },
        headers: if is_stdio {
            HashMap::new()
        } else {
            headers_clean
        },
        enabled: req.enabled,
    })
}

/// Expand `${VAR}` and `${env:VAR}` placeholders from the current process environment.
/// Unset variables are preserved verbatim so literals aren't silently mangled.
pub fn expand_env_placeholders(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(rel_end) = input[i + 2..].find('}') {
                let expr = &input[i + 2..i + 2 + rel_end];
                let var_name = expr.strip_prefix("env:").unwrap_or(expr).trim();
                if !var_name.is_empty()
                    && var_name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    if let Ok(val) = env::var(var_name) {
                        out.push_str(&val);
                        i = i + 2 + rel_end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_string_map(val: Option<&Value>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(v) = val else { return out };
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let s = match val {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            if !k.trim().is_empty() {
                out.insert(k.trim().to_string(), s);
            }
        }
    } else if let Some(arr) = v.as_array() {
        for item in arr {
            if let (Some(k), Some(val)) = (
                item.get("name").and_then(Value::as_str),
                item.get("value").and_then(Value::as_str),
            ) {
                if !k.trim().is_empty() {
                    out.insert(k.trim().to_string(), val.to_string());
                }
            }
        }
    }
    out
}

fn parse_single_mcp_entry(raw_id: &str, obj: &serde_json::Map<String, Value>) -> Option<UpsertMcpServerReq> {
    let id = sanitize_id(
        obj.get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(raw_id),
    );
    if id.is_empty() {
        return None;
    }
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(raw_id)
        .to_string();
    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let url = obj
        .get("url")
        .or_else(|| obj.get("serverUrl"))
        .or_else(|| obj.get("httpUrl"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let command = obj
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let transport = obj
        .get("transport")
        .or_else(|| obj.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let args = obj
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let env = parse_string_map(obj.get("env"));
    let headers = parse_string_map(obj.get("headers"));
    let disabled = obj
        .get("disabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = obj
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(!disabled);

    if command.is_empty() && url.is_empty() {
        return None;
    }

    Some(UpsertMcpServerReq {
        id,
        name,
        description,
        transport,
        command,
        args,
        env,
        url,
        headers,
        enabled,
    })
}

pub fn parse_mcp_json_payload(payload: &Value) -> Result<Vec<UpsertMcpServerReq>, String> {
    let mut reqs = Vec::new();
    let source = payload
        .get("mcpServers")
        .or_else(|| payload.get("mcp_servers"))
        .or_else(|| payload.get("servers"))
        .unwrap_or(payload);

    if let Some(arr) = source.as_array() {
        for (idx, item) in arr.iter().enumerate() {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let fallback_id = obj
                .get("id")
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("mcp-{}", idx + 1));
            if let Some(req) = parse_single_mcp_entry(&fallback_id, obj) {
                reqs.push(req);
            }
        }
    } else if let Some(obj) = source.as_object() {
        // Support pasting a single server object directly if it has command/url
        if obj.contains_key("command") || obj.contains_key("url") || obj.contains_key("serverUrl") {
            let fallback_id = obj
                .get("id")
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("mcp-server");
            if let Some(req) = parse_single_mcp_entry(fallback_id, obj) {
                reqs.push(req);
            }
        } else {
            let mut keys: Vec<&String> = obj.keys().collect();
            keys.sort();
            for key in keys {
                if let Some(entry_obj) = obj.get(key).and_then(Value::as_object) {
                    if let Some(req) = parse_single_mcp_entry(key, entry_obj) {
                        reqs.push(req);
                    }
                }
            }
        }
    } else {
        return Err("Expected a JSON object with an 'mcpServers' map or server list".to_string());
    }

    if reqs.is_empty() {
        return Err("No valid MCP server definitions found in JSON".to_string());
    }
    Ok(reqs)
}

#[derive(Clone)]
pub struct McpRegistry {
    path: PathBuf,
    servers: Arc<RwLock<Vec<McpServerConfig>>>,
    version: Arc<AtomicU64>,
}

impl McpRegistry {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create data dir: {e}"))?;
        let path = data_dir.join("mcp_servers.json");
        let servers: Vec<McpServerConfig> = if path.is_file() {
            fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<Vec<McpServerConfig>>(&s).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(Self {
            path,
            servers: Arc::new(RwLock::new(servers)),
            version: Arc::new(AtomicU64::new(1)),
        })
    }

    #[cfg(test)]
    pub fn open_in_temp() -> Result<Self, String> {
        let dir = env::temp_dir().join(format!("clankers-mcp-test-{}", uuid::Uuid::new_v4()));
        Self::open(&dir)
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    fn persist(&self) -> Result<(), String> {
        let list = self.servers.read().map_err(|e| e.to_string())?.clone();
        let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&self.path, json).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list(&self) -> Vec<McpServerConfig> {
        self.servers
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn get(&self, id: &str) -> Option<McpServerConfig> {
        let trimmed = id.trim();
        self.servers
            .read()
            .ok()?
            .iter()
            .find(|s| s.id == trimmed)
            .cloned()
    }

    pub fn upsert(&self, req: UpsertMcpServerReq) -> Result<McpServerConfig, String> {
        let cfg = validate_and_normalize(req)?;
        {
            let mut guard = self.servers.write().map_err(|e| e.to_string())?;
            if let Some(slot) = guard.iter_mut().find(|s| s.id == cfg.id) {
                *slot = cfg.clone();
            } else {
                guard.push(cfg.clone());
            }
        }
        self.persist()?;
        self.version.fetch_add(1, Ordering::SeqCst);
        Ok(cfg)
    }

    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let removed = {
            let mut guard = self.servers.write().map_err(|e| e.to_string())?;
            let before = guard.len();
            guard.retain(|s| s.id != id);
            guard.len() < before
        };
        if removed {
            self.persist()?;
            self.version.fetch_add(1, Ordering::SeqCst);
        }
        Ok(removed)
    }

    pub fn import_json(&self, payload: &Value) -> Result<Vec<McpServerConfig>, String> {
        let reqs = parse_mcp_json_payload(payload)?;
        let mut normalized = Vec::with_capacity(reqs.len());
        for req in reqs {
            normalized.push(validate_and_normalize(req)?);
        }
        {
            let mut guard = self.servers.write().map_err(|e| e.to_string())?;
            for cfg in &normalized {
                if let Some(slot) = guard.iter_mut().find(|s| s.id == cfg.id) {
                    *slot = cfg.clone();
                } else {
                    guard.push(cfg.clone());
                }
            }
        }
        self.persist()?;
        self.version.fetch_add(1, Ordering::SeqCst);
        Ok(normalized)
    }

    /// Build the ACP `mcpServers` wire array for `session/new`, `session/resume`,
    /// `session/load`, and `session/fork`, filtered by the agent's advertised `mcpCapabilities`.
    pub fn to_acp_mcp_servers(&self, caps: &AcpMcpCapabilities) -> Vec<Value> {
        let list = self.list();
        let mut out = Vec::new();
        for server in list {
            if !server.enabled {
                continue;
            }
            match server.transport.as_str() {
                "stdio" => {
                    if server.command.trim().is_empty() {
                        continue;
                    }
                    let mut env_pairs: Vec<(&String, &String)> = server.env.iter().collect();
                    env_pairs.sort_by(|a, b| a.0.cmp(b.0));
                    let env_arr: Vec<Value> = env_pairs
                        .into_iter()
                        .map(|(k, v)| {
                            json!({
                                "name": k,
                                "value": expand_env_placeholders(v),
                            })
                        })
                        .collect();
                    let args: Vec<String> = server
                        .args
                        .iter()
                        .map(|a| expand_env_placeholders(a))
                        .collect();
                    out.push(json!({
                        "name": server.id,
                        "command": expand_env_placeholders(&server.command),
                        "args": args,
                        "env": env_arr,
                    }));
                }
                "http" => {
                    if !caps.http || server.url.trim().is_empty() {
                        continue;
                    }
                    let mut header_pairs: Vec<(&String, &String)> = server.headers.iter().collect();
                    header_pairs.sort_by(|a, b| a.0.cmp(b.0));
                    let headers_arr: Vec<Value> = header_pairs
                        .into_iter()
                        .map(|(k, v)| {
                            json!({
                                "name": k,
                                "value": expand_env_placeholders(v),
                            })
                        })
                        .collect();
                    out.push(json!({
                        "type": "http",
                        "name": server.id,
                        "url": expand_env_placeholders(&server.url),
                        "headers": headers_arr,
                    }));
                }
                "sse" => {
                    if !caps.sse || server.url.trim().is_empty() {
                        continue;
                    }
                    let mut header_pairs: Vec<(&String, &String)> = server.headers.iter().collect();
                    header_pairs.sort_by(|a, b| a.0.cmp(b.0));
                    let headers_arr: Vec<Value> = header_pairs
                        .into_iter()
                        .map(|(k, v)| {
                            json!({
                                "name": k,
                                "value": expand_env_placeholders(v),
                            })
                        })
                        .collect();
                    out.push(json!({
                        "type": "sse",
                        "name": server.id,
                        "url": expand_env_placeholders(&server.url),
                        "headers": headers_arr,
                    }));
                }
                _ => {}
            }
        }
        out
    }

    /// Read-only scan of standard local harness MCP config files (`~/.claude.json` and
    /// `~/.gemini/config/mcp_config.json`) so users can import existing servers in one click.
    pub fn discover_local(&self) -> Vec<DiscoveredMcpServer> {
        let Some(home) = dirs::home_dir() else {
            return Vec::new();
        };
        let sources = [
            (
                "claude",
                "Claude Code (~/.claude.json)",
                home.join(".claude.json"),
            ),
            (
                "antigravity",
                "Antigravity (~/.gemini/config/mcp_config.json)",
                home.join(".gemini/config/mcp_config.json"),
            ),
            (
                "antigravity-cli",
                "Antigravity CLI (~/.gemini/antigravity-cli/mcp_config.json)",
                home.join(".gemini/antigravity-cli/mcp_config.json"),
            ),
        ];
        self.discover_from_paths(&sources)
    }

    fn discover_from_paths(&self, sources: &[(&str, &str, PathBuf)]) -> Vec<DiscoveredMcpServer> {
        let configured_ids: std::collections::HashSet<String> =
            self.list().into_iter().map(|s| s.id).collect();
        let mut results = Vec::new();

        for (source, label, path) in sources {
            if !path.is_file() {
                continue;
            }
            let Ok(text) = fs::read_to_string(path) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(mcp_map) = val
                .get("mcpServers")
                .or_else(|| val.get("mcp_servers"))
                .and_then(Value::as_object)
            else {
                continue;
            };
            let mut keys: Vec<&String> = mcp_map.keys().collect();
            keys.sort();
            for key in keys {
                let Some(entry_obj) = mcp_map.get(key).and_then(Value::as_object) else {
                    continue;
                };
                let Some(req) = parse_single_mcp_entry(key, entry_obj) else {
                    continue;
                };
                if let Ok(cfg) = validate_and_normalize(req) {
                    let already_configured = configured_ids.contains(&cfg.id);
                    results.push(DiscoveredMcpServer {
                        source: (*source).to_string(),
                        source_label: (*label).to_string(),
                        config: cfg,
                        already_configured,
                    });
                }
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_registry_crud_and_acp_wire_format() {
        let reg = McpRegistry::open_in_temp().unwrap();
        let v0 = reg.version();

        // Add stdio server
        let mut env_map = HashMap::new();
        env_map.insert("API_KEY".to_string(), "secret123".to_string());
        let stdio = reg
            .upsert(UpsertMcpServerReq {
                id: "fs".into(),
                name: "Filesystem".into(),
                description: "Local files".into(),
                transport: "stdio".into(),
                command: "npx".into(),
                args: vec!["-y".into(), "@modelcontextprotocol/server-filesystem".into()],
                env: env_map,
                url: String::new(),
                headers: HashMap::new(),
                enabled: true,
            })
            .unwrap();
        assert_eq!(stdio.id, "fs");
        assert!(reg.version() > v0);

        // Add http server
        let mut hdrs = HashMap::new();
        hdrs.insert("Authorization".to_string(), "Bearer tok".to_string());
        reg.upsert(UpsertMcpServerReq {
            id: "remote-http".into(),
            name: "Remote HTTP".into(),
            description: String::new(),
            transport: "http".into(),
            command: String::new(),
            args: vec![],
            env: HashMap::new(),
            url: "https://example.com/mcp".into(),
            headers: hdrs,
            enabled: true,
        })
        .unwrap();

        // Add sse server
        reg.upsert(UpsertMcpServerReq {
            id: "legacy-sse".into(),
            name: "Legacy SSE".into(),
            description: String::new(),
            transport: "sse".into(),
            command: String::new(),
            args: vec![],
            env: HashMap::new(),
            url: "https://example.com/sse".into(),
            headers: HashMap::new(),
            enabled: true,
        })
        .unwrap();

        // Disabled server should be omitted
        reg.upsert(UpsertMcpServerReq {
            id: "off".into(),
            name: "Disabled".into(),
            description: String::new(),
            transport: "stdio".into(),
            command: "echo".into(),
            args: vec![],
            env: HashMap::new(),
            url: String::new(),
            headers: HashMap::new(),
            enabled: false,
        })
        .unwrap();

        // Antigravity caps: http=true, sse=false
        let agy_servers = reg.to_acp_mcp_servers(&AcpMcpCapabilities {
            http: true,
            sse: false,
        });
        assert_eq!(agy_servers.len(), 2);
        assert_eq!(agy_servers[0]["name"], "fs");
        assert_eq!(agy_servers[0]["command"], "npx");
        assert_eq!(agy_servers[0]["env"][0]["name"], "API_KEY");
        assert_eq!(agy_servers[0]["env"][0]["value"], "secret123");
        assert!(agy_servers[0].get("type").is_none());

        assert_eq!(agy_servers[1]["type"], "http");
        assert_eq!(agy_servers[1]["name"], "remote-http");
        assert_eq!(agy_servers[1]["headers"][0]["name"], "Authorization");

        // Claude caps: http=true, sse=true
        let claude_servers = reg.to_acp_mcp_servers(&AcpMcpCapabilities {
            http: true,
            sse: true,
        });
        assert_eq!(claude_servers.len(), 3);
        assert_eq!(claude_servers[2]["type"], "sse");
        assert_eq!(claude_servers[2]["name"], "legacy-sse");

        // Delete
        assert!(reg.delete("legacy-sse").unwrap());
        assert!(reg.get("legacy-sse").is_none());
    }

    #[test]
    fn test_import_standard_mcp_json_and_discovery() {
        let dir = env::temp_dir().join(format!("clankers-mcp-imp-{}", uuid::Uuid::new_v4()));
        let reg = McpRegistry::open(&dir).unwrap();

        let payload = json!({
            "mcpServers": {
                "playwright": {
                    "command": "npx",
                    "args": ["@playwright/mcp@latest"]
                },
                "linear": {
                    "type": "http",
                    "url": "https://mcp.linear.app/mcp",
                    "headers": { "Authorization": "Bearer abc" }
                }
            }
        });
        let imported = reg.import_json(&payload).unwrap();
        assert_eq!(imported.len(), 2);

        // Re-open from disk to verify persistence
        let reg2 = McpRegistry::open(&dir).unwrap();
        assert_eq!(reg2.list().len(), 2);
        assert_eq!(reg2.get("linear").unwrap().transport, "http");

        // Test discovery from a synthetic file
        let fake_claude = dir.join("fake_claude.json");
        fs::write(
            &fake_claude,
            serde_json::to_string(&json!({
                "mcpServers": {
                    "playwright": { "command": "npx", "args": ["@playwright/mcp"] },
                    "github": { "url": "https://api.githubcopilot.com/mcp/" }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let discovered = reg2.discover_from_paths(&[("claude", "Claude", fake_claude)]);
        assert_eq!(discovered.len(), 2);
        let gh = discovered.iter().find(|d| d.config.id == "github").unwrap();
        assert!(!gh.already_configured);
        assert_eq!(gh.config.transport, "http");
        let pw = discovered
            .iter()
            .find(|d| d.config.id == "playwright")
            .unwrap();
        assert!(pw.already_configured);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_expand_env_placeholders() {
        env::set_var("CLANKERS_TEST_MCP_TOK", "tok_999");
        assert_eq!(
            expand_env_placeholders("Bearer ${CLANKERS_TEST_MCP_TOK}"),
            "Bearer tok_999"
        );
        assert_eq!(
            expand_env_placeholders("Bearer ${env:CLANKERS_TEST_MCP_TOK}"),
            "Bearer tok_999"
        );
        assert_eq!(
            expand_env_placeholders("${CLANKERS_DEFINITELY_UNSET_VAR_XYZ}"),
            "${CLANKERS_DEFINITELY_UNSET_VAR_XYZ}"
        );
        env::remove_var("CLANKERS_TEST_MCP_TOK");
    }

    #[test]
    fn test_parse_acp_mcp_capabilities() {
        let agy = json!({
            "result": {
                "agentCapabilities": {
                    "mcpCapabilities": { "http": true }
                }
            }
        });
        assert_eq!(
            AcpMcpCapabilities::from_initialize_response(&agy),
            AcpMcpCapabilities {
                http: true,
                sse: false
            }
        );

        let claude = json!({
            "result": {
                "agentCapabilities": {
                    "mcpCapabilities": { "http": true, "sse": true, "acp": true }
                }
            }
        });
        assert_eq!(
            AcpMcpCapabilities::from_initialize_response(&claude),
            AcpMcpCapabilities {
                http: true,
                sse: true
            }
        );
    }
}
