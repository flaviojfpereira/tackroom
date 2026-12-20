//! Portable setup export and import (.tackroom.json).
//! Exports personal instructions, styles, skills and MCP server definitions (secrets redacted by default).
//! Imports always create a separate draft profile so live files stay untouched.

use crate::{
    bundle::Image,
    mcp::{self, McpSpec},
    profiles::McpOverrides,
    store::{Store, error},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub struct SetupBundle {
    pub version: u32,
    pub profile: String,
    pub secrets_included: bool,
    #[serde(default)]
    pub instructions: BTreeMap<String, String>,
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    #[serde(default)]
    pub skills: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub mcps: BTreeMap<String, BTreeMap<String, McpSpec>>,
}

pub fn export_json(store: &Store, profile: i64, include_secrets: bool) -> Result<String, String> {
    let snap = store.view("", profile)?;
    let selected = snap
        .workspace
        .profiles
        .iter()
        .find(|p| p.id == snap.workspace.selected)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Daily".into());

    let mut instructions = BTreeMap::new();
    for (&agent, dest) in &snap.inventory.destinations {
        if let Some(item) = snap.inventory.files.get(dest)
            && let Some(text) = &item.text
            && !text.trim().is_empty()
        {
            instructions.insert(agent.to_owned(), text.clone());
        }
    }

    let mut styles = BTreeMap::new();
    for (p, item) in &snap.inventory.files {
        if item.kind == "style"
            && let Some(text) = &item.text
            && let Some(file) = p.file_name().and_then(|s| s.to_str())
        {
            styles.insert(file.to_owned(), text.clone());
        }
    }

    let mut skills: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (p, item) in &snap.inventory.files {
        if item.kind != "skill" || item.text.is_none() {
            continue;
        }
        let Some(dir) = p.parent() else { continue };
        let Some(slug) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if skills.contains_key(slug) {
            continue;
        }
        let mut files_map = BTreeMap::new();
        if let Ok(Image::Folder(entries, _)) = Image::load(dir) {
            collect_text_files("", &entries, &mut files_map);
        } else if let Some(text) = &item.text {
            files_map.insert("SKILL.md".into(), text.clone());
        }
        if !files_map.is_empty() {
            skills.insert(slug.to_owned(), files_map);
        }
    }

    let mut mcps: BTreeMap<String, BTreeMap<String, McpSpec>> = BTreeMap::new();
    let draft_overrides = store.profile_mcp_overrides(snap.workspace.selected)?;
    for agent in mcp::all_agents() {
        let Ok((path, format)) = mcp::config_path(&store.roots, None, agent) else {
            continue;
        };
        let mut servers = mcp::read_servers(&path, format).unwrap_or_default();
        if snap.workspace.draft
            && let Some(agent_ovr) = draft_overrides.get(agent)
        {
            for (name, spec) in agent_ovr {
                match spec {
                    Some(s) => {
                        servers.insert(name.clone(), s.clone());
                    }
                    None => {
                        servers.remove(name);
                    }
                }
            }
        }
        if !servers.is_empty() {
            let clean = servers
                .into_iter()
                .map(|(k, mut s)| {
                    if !include_secrets {
                        for val in s.env.values_mut() {
                            *val = String::new();
                        }
                    }
                    (k, s)
                })
                .collect();
            mcps.insert(agent.to_owned(), clean);
        }
    }

    let bundle = SetupBundle {
        version: 1,
        profile: selected,
        secrets_included: include_secrets,
        instructions,
        styles,
        skills,
        mcps,
    };
    let mut out = serde_json::to_string_pretty(&bundle).map_err(error)?;
    out.push('\n');
    Ok(out)
}

fn collect_text_files(
    prefix: &str,
    entries: &BTreeMap<String, Image>,
    out: &mut BTreeMap<String, String>,
) {
    for (name, img) in entries {
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        match img {
            Image::File(_, _) => {
                if let Some(text) = img.text() {
                    out.insert(rel, text.to_owned());
                }
            }
            Image::Folder(sub, _) => collect_text_files(&rel, sub, out),
            _ => (),
        }
    }
}

pub fn import_json(store: &Store, raw: &str, profile_name: &str) -> Result<i64, String> {
    let bundle: SetupBundle =
        serde_json::from_str(raw).map_err(|e| format!("Invalid setup file · {e}"))?;
    if bundle.version != 1 {
        return Err(format!("Unsupported setup bundle version {}", bundle.version));
    }
    let name = if profile_name.trim().is_empty() {
        format!("{} (imported)", bundle.profile)
    } else {
        profile_name.trim().to_owned()
    };
    let mut mcp_overrides: McpOverrides = BTreeMap::new();
    for (agent, servers) in bundle.mcps {
        let map = mcp_overrides.entry(agent).or_default();
        for (srv, spec) in servers {
            mcp::validate_name(&srv)?;
            map.insert(srv, Some(spec.normalized()?));
        }
    }
    store.import_draft(&name, bundle.instructions, bundle.styles, bundle.skills, mcp_overrides)
}
