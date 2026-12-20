use crate::discovery::Roots;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, value};

pub const CLAUDE: &str = "Claude Code";
pub const CODEX: &str = "Codex";
pub const CURSOR: &str = "Cursor";
pub const ANTI: &str = "Antigravity";
pub const COPILOT: &str = "Copilot";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct McpSpec {
    pub transport: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub env: BTreeMap<String, String>,
    pub enabled: bool,
}

impl McpSpec {
    pub fn normalized(mut self) -> Result<Self, String> {
        let cmd = self
            .command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let url = self
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if cmd.is_none() && url.is_none() {
            return Err("Enter a command or a server URL".into());
        }
        self.command = cmd;
        self.url = url;
        self.transport = if self.url.is_some() && self.command.is_none() {
            "http".into()
        } else {
            "stdio".into()
        };
        Ok(self)
    }

    pub fn env_keys(&self) -> Vec<String> {
        self.env.keys().cloned().collect()
    }
}

/// Public view sent to the frontend (omits raw env secret values).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct McpEntry {
    pub name: String,
    pub agent: &'static str,
    pub path: PathBuf,
    pub transport: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub env_keys: Vec<String>,
    pub enabled: bool,
    pub warning: Option<String>,
}

impl McpEntry {
    pub fn from_spec(
        name: String,
        agent: &'static str,
        path: PathBuf,
        spec: &McpSpec,
        warning: Option<String>,
    ) -> Self {
        Self {
            name,
            agent,
            path,
            transport: spec.transport.clone(),
            command: spec.command.clone(),
            args: spec.args.clone(),
            url: spec.url.clone(),
            env_keys: spec.env_keys(),
            enabled: spec.enabled,
            warning,
        }
    }
}

/// Turned-off MCP stored in a profile so it can be restored cleanly.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OffMcp {
    pub name: String,
    pub agent: String,
    pub transport: String,
    pub command: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json(&'static str),
    Toml,
}

pub fn config_path(roots: &Roots, project: Option<&Path>, agent: &str) -> Result<(PathBuf, Format), String> {
    if let Some(dir) = project {
        return Ok(match agent {
            CLAUDE => (dir.join(".mcp.json"), Format::Json("mcpServers")),
            CODEX => (dir.join(".codex/config.toml"), Format::Toml),
            CURSOR => (dir.join(".cursor/mcp.json"), Format::Json("mcpServers")),
            ANTI => (dir.join(".gemini/settings.json"), Format::Json("mcpServers")),
            COPILOT => (dir.join(".vscode/mcp.json"), Format::Json("servers")),
            _ => return Err("Choose a tool".into()),
        });
    }
    let g = roots.real(roots.home.join(".gemini"));
    let cur = roots.real(roots.home.join(".cursor"));
    Ok(match agent {
        CLAUDE => (roots.home.join(".claude.json"), Format::Json("mcpServers")),
        CODEX => (roots.codex.join("config.toml"), Format::Toml),
        CURSOR => (cur.join("mcp.json"), Format::Json("mcpServers")),
        ANTI => {
            let primary = g.join("config/mcp_config.json");
            let alt = g.join("antigravity/mcp_config.json");
            let settings = g.join("settings.json");
            let chosen = if primary.is_file() && fs::metadata(&primary).is_ok_and(|m| m.len() > 2) {
                primary
            } else if alt.is_file() && fs::metadata(&alt).is_ok_and(|m| m.len() > 2) {
                alt
            } else if settings.is_file() && fs::metadata(&settings).is_ok_and(|m| m.len() > 2) {
                settings
            } else {
                primary
            };
            (chosen, Format::Json("mcpServers"))
        }
        COPILOT => (
            roots.copilot.join("mcp-config.json"),
            Format::Json("mcpServers"),
        ),
        _ => return Err("Choose a tool".into()),
    })
}

pub fn all_agents() -> [&'static str; 5] {
    [CLAUDE, CODEX, CURSOR, ANTI, COPILOT]
}

fn parse_json_servers(text: &str, key: &str) -> Result<BTreeMap<String, McpSpec>, String> {
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let root: Value = serde_json::from_str(text).map_err(|e| format!("Invalid JSON · {e}"))?;
    let Some(map) = root.get(key).and_then(Value::as_object) else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for (name, val) in map {
        let Some(obj) = val.as_object() else {
            continue;
        };
        let command = obj
            .get("command")
            .and_then(Value::as_str)
            .map(String::from);
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let url = obj
            .get("url")
            .or_else(|| obj.get("serverUrl"))
            .or_else(|| obj.get("httpUrl"))
            .and_then(Value::as_str)
            .map(String::from);
        let env = obj
            .get("env")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let disabled = obj.get("disabled").and_then(Value::as_bool).unwrap_or(false);
        let enabled = !disabled && obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let transport = if url.is_some() && command.is_none() {
            "http".into()
        } else {
            "stdio".into()
        };
        out.insert(
            name.clone(),
            McpSpec {
                transport,
                command,
                args,
                url,
                env,
                enabled,
            },
        );
    }
    Ok(out)
}

fn parse_toml_servers(text: &str) -> Result<BTreeMap<String, McpSpec>, String> {
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let doc: DocumentMut = text.parse().map_err(|e| format!("Invalid TOML · {e}"))?;
    let Some(table) = doc.get("mcp_servers").and_then(Item::as_table) else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for (name, item) in table.iter() {
        let Some(t) = item.as_table() else {
            continue;
        };
        let command = t.get("command").and_then(Item::as_str).map(String::from);
        let args = t
            .get("args")
            .and_then(Item::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str()).map(String::from).collect())
            .unwrap_or_default();
        let url = t
            .get("url")
            .or_else(|| t.get("http_url"))
            .and_then(Item::as_str)
            .map(String::from);
        let mut env = BTreeMap::new();
        if let Some(env_table) = t.get("env").and_then(Item::as_table_like) {
            for (k, v) in env_table.iter() {
                if let Some(s) = v.as_str() {
                    env.insert(k.to_owned(), s.to_owned());
                }
            }
        }
        let enabled = t.get("enabled").and_then(Item::as_bool).unwrap_or(true);
        let transport = if url.is_some() && command.is_none() {
            "http".into()
        } else {
            "stdio".into()
        };
        out.insert(
            name.to_owned(),
            McpSpec {
                transport,
                command,
                args,
                url,
                env,
                enabled,
            },
        );
    }
    Ok(out)
}

pub fn parse_file(text: &str, format: Format) -> Result<BTreeMap<String, McpSpec>, String> {
    match format {
        Format::Json(key) => parse_json_servers(text, key),
        Format::Toml => parse_toml_servers(text),
    }
}

pub fn read_servers(path: &Path, format: Format) -> Result<BTreeMap<String, McpSpec>, String> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_file(&text, format)
}

/// Surgically updates or removes one MCP server entry while preserving every unrelated key & comment.
pub fn patch_text(
    before: Option<&str>,
    format: Format,
    name: &str,
    spec: Option<&McpSpec>,
) -> Result<String, String> {
    validate_name(name)?;
    match format {
        Format::Json(key) => {
            let mut root = match before.map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => serde_json::from_str::<Value>(raw)
                    .map_err(|e| format!("Invalid JSON · {e}"))?,
                None => Value::Object(Map::new()),
            };
            let obj = root
                .as_object_mut()
                .ok_or("MCP configuration root must be a JSON object")?;
            if !obj.contains_key(key) {
                obj.insert(key.into(), Value::Object(Map::new()));
            }
            let servers = obj
                .get_mut(key)
                .and_then(Value::as_object_mut)
                .ok_or_else(|| format!("\"{key}\" must be a JSON object"))?;
            if let Some(s) = spec {
                let mut entry = servers
                    .get(name)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                if let Some(cmd) = &s.command {
                    entry.insert("command".into(), Value::String(cmd.clone()));
                    if !s.args.is_empty() {
                        entry.insert(
                            "args".into(),
                            Value::Array(s.args.iter().cloned().map(Value::String).collect()),
                        );
                    } else {
                        entry.remove("args");
                    }
                    entry.remove("url");
                    entry.remove("serverUrl");
                } else if let Some(u) = &s.url {
                    entry.insert("url".into(), Value::String(u.clone()));
                    entry.remove("command");
                    entry.remove("args");
                }
                if !s.env.is_empty() {
                    let mut env_map = Map::new();
                    for (k, v) in &s.env {
                        env_map.insert(k.clone(), Value::String(v.clone()));
                    }
                    entry.insert("env".into(), Value::Object(env_map));
                } else {
                    entry.remove("env");
                }
                if s.enabled {
                    entry.remove("disabled");
                } else {
                    entry.insert("disabled".into(), Value::Bool(true));
                }
                servers.insert(name.into(), Value::Object(entry));
            } else {
                servers.remove(name);
            }
            let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            out.push('\n');
            Ok(out)
        }
        Format::Toml => {
            let mut doc: DocumentMut = match before.filter(|s| !s.trim().is_empty()) {
                Some(raw) => raw.parse().map_err(|e| format!("Invalid TOML · {e}"))?,
                None => DocumentMut::new(),
            };
            if let Some(s) = spec {
                if !doc.contains_key("mcp_servers") {
                    let mut t = Table::new();
                    t.set_implicit(true);
                    doc["mcp_servers"] = Item::Table(t);
                }
                let servers = doc["mcp_servers"]
                    .as_table_mut()
                    .ok_or("mcp_servers must be a TOML table")?;
                let mut entry = servers
                    .get(name)
                    .and_then(Item::as_table)
                    .cloned()
                    .unwrap_or_default();
                if let Some(cmd) = &s.command {
                    entry["command"] = value(cmd.clone());
                    if !s.args.is_empty() {
                        let mut arr = Array::new();
                        for arg in &s.args {
                            arr.push(arg.as_str());
                        }
                        entry["args"] = value(arr);
                    } else {
                        entry.remove("args");
                    }
                    entry.remove("url");
                } else if let Some(u) = &s.url {
                    entry["url"] = value(u.clone());
                    entry.remove("command");
                    entry.remove("args");
                }
                if !s.env.is_empty() {
                    let mut env_tbl = InlineTable::new();
                    for (k, v) in &s.env {
                        env_tbl.insert(k, value(v.clone()).into_value().unwrap());
                    }
                    entry["env"] = value(env_tbl);
                } else {
                    entry.remove("env");
                }
                if s.enabled {
                    entry.remove("enabled");
                } else {
                    entry["enabled"] = value(false);
                }
                servers.insert(name, Item::Table(entry));
            } else if let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_mut) {
                servers.remove(name);
            }
            let mut out = doc.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            Ok(out)
        }
    }
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return Err("Use letters, numbers, hyphens, underscores or dots for server names".into());
    }
    Ok(())
}

pub fn scan(roots: &Roots, project: Option<&Path>, alerts: &mut Vec<String>) -> Vec<McpEntry> {
    let mut entries = vec![];
    for agent in all_agents() {
        let Ok((path, format)) = config_path(roots, project, agent) else {
            continue;
        };
        if !path.exists() {
            continue;
        }
        match read_servers(&path, format) {
            Ok(map) => {
                for (name, spec) in map {
                    let warning = if spec.command.is_none() && spec.url.is_none() {
                        Some("Missing command or server URL".into())
                    } else {
                        None
                    };
                    entries.push(McpEntry::from_spec(name, agent, path.clone(), &spec, warning));
                }
            }
            Err(e) => alerts.push(format!("{} · {e}", path.display())),
        }
    }
    entries
}
