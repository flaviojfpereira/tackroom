use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub const MAX_BYTES: u64 = 1024 * 1024;
const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";
const ANTI: &str = "Antigravity";
const COPILOT: &str = "Copilot";

#[derive(Clone, Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct Roots {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
}

#[derive(Serialize, Default)]
pub struct Inventory {
    pub routes: BTreeMap<PathBuf, Vec<&'static str>>,
    pub files: BTreeMap<PathBuf, Item>,
    pub destinations: BTreeMap<&'static str, PathBuf>,
    pub styles: PathBuf,
    pub alerts: Vec<String>,
}

#[derive(Serialize)]
pub struct Item {
    pub path: PathBuf,
    pub aliases: Vec<PathBuf>,
    pub readers: Vec<&'static str>,
    pub kind: &'static str,
    pub name: String,
    pub description: String,
    pub text: Option<String>,
    pub warning: Option<String>,
    pub locked: bool,
    pub modified: u64,
}

pub fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() || meta.len() > MAX_BYTES => {
            Err("Expected a text file of 1 MiB or less".into())
        }
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn metadata(text: &str, kind: &str, modular_rule: bool) -> (String, String, Option<String>) {
    let parse = || -> Result<(String, String), String> {
        let mut lines = text.lines();
        if lines.next() != Some("---") {
            if kind == "skill" || modular_rule {
                return Err("Missing YAML header".into());
            }
            return Ok((String::new(), String::new()));
        }
        let mut header = String::new();
        loop {
            match lines.next() {
                Some("---" | "...") => break,
                Some(line) => {
                    header.push_str(line);
                    header.push('\n');
                }
                None => return Err("Missing closing --- in YAML header".into()),
            }
        }
        let fields: yaml_serde::Value =
            yaml_serde::from_str(&header).map_err(|e| format!("Invalid YAML header · {e}"))?;
        let get = |key: &str| {
            fields
                .get(key)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let name = get("name");
        let desc = get("description");
        if kind == "skill" && (name.is_empty() || desc.is_empty()) {
            return Err("Check skill name and description".into());
        }
        if modular_rule {
            match get("trigger").as_str() {
                "glob" if get("globs").is_empty() && get("glob").is_empty() => {
                    return Err("Specify a glob pattern".into());
                }
                "model_decision" if desc.is_empty() => {
                    return Err("Add a description for model selection".into());
                }
                "always_on" | "manual" | "glob" | "model_decision" => (),
                _ => return Err("Antigravity needs a valid trigger".into()),
            }
        }
        Ok((name, desc))
    };
    match parse() {
        Ok((n, d)) => (n, d, None),
        Err(e) => (String::new(), String::new(), Some(e)),
    }
}

impl Inventory {
    fn add(
        &mut self,
        path: PathBuf,
        kind: &'static str,
        readers: &[&'static str],
        destination: Option<&'static str>,
    ) {
        if let Some(id) = destination {
            self.destinations.insert(id, path.clone());
        }
        if !path.exists() && !path.is_symlink() && destination.is_none() {
            return;
        }
        let resolved = path.canonicalize().unwrap_or_else(|_| path.clone());
        if resolved != path && kind != "skill" {
            self.alerts.push(format!(
                "Linked instructions or styles are read-protected · {}",
                path.display()
            ));
            return;
        }
        self.routes.insert(path.clone(), readers.to_vec());
        if let Some(existing) = self.files.get_mut(&resolved) {
            for id in readers {
                if !existing.readers.contains(id) {
                    existing.readers.push(id);
                }
            }
            if existing.path != path && !existing.aliases.contains(&path) {
                existing.aliases.push(path);
            }
            return;
        }
        let text = match read(&path) {
            Ok(t) => t,
            Err(e) => {
                self.alerts.push(format!("{} · {e}", path.display()));
                return;
            }
        };
        let (mut name, description, mut warning) = metadata(
            text.as_deref().unwrap_or_default(),
            kind,
            readers.contains(&ANTI) && path.parent().is_some_and(|p| p.ends_with("rules")),
        );
        if kind == "skill" && warning.is_none() {
            warning = crate::transfer::missing(text.as_deref().unwrap_or_default(), |rel| {
                resolved.parent().is_some_and(|p| p.join(rel).is_file())
            });
        }
        if name.is_empty() {
            let file = if kind == "skill" {
                path.parent().and_then(Path::file_name)
            } else if kind == "style" {
                path.file_stem()
            } else {
                path.file_name()
            };
            name = file.unwrap_or_default().to_string_lossy().into_owned();
        }
        let modified = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        self.files.insert(
            resolved,
            Item {
                path,
                aliases: vec![],
                readers: readers.to_vec(),
                kind,
                name,
                description,
                text,
                warning,
                locked: kind == "skill",
                modified,
            },
        );
    }

    fn folder(
        &mut self,
        dir: PathBuf,
        kind: &'static str,
        readers: &[&'static str],
        depth: usize,
        project: Option<&Path>,
    ) {
        if !dir.exists() && !dir.is_symlink() {
            return;
        }
        if !dir.canonicalize().is_ok_and(|p| p == dir) {
            self.alerts.push(format!(
                "Skipped linked or unavailable folder · {}",
                dir.display()
            ));
            return;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            self.alerts.push(format!("Cannot read {}", dir.display()));
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if kind == "skill" {
                let file = path.join("SKILL.md");
                if path.is_symlink() && !path.exists() {
                    self.alerts
                        .push(format!("Broken skill link · {}", path.display()));
                    continue;
                }
                if !file.exists() {
                    continue;
                }
                if file.is_symlink()
                    || project
                        .is_some_and(|root| !file.canonicalize().is_ok_and(|p| p.starts_with(root)))
                {
                    self.alerts
                        .push(format!("Check skill link · {}", file.display()));
                    continue;
                }
                self.add(file, kind, readers, None);
            } else if depth > 0 && path.is_dir() {
                self.folder(path, kind, readers, depth - 1, project);
            } else if path.extension().is_some_and(|e| e == "md")
                && (readers != [COPILOT] || path.to_string_lossy().ends_with(".instructions.md"))
            {
                self.add(path, kind, readers, None);
            }
        }
    }

    fn codex(&mut self, dir: &Path, active: bool, extra: &[&'static str]) {
        let base = dir.join("AGENTS.md");
        let alt = dir.join("AGENTS.override.md");
        let overridden = !alt.is_symlink()
            && read(&alt)
                .ok()
                .flatten()
                .is_some_and(|s| !s.trim().is_empty());
        self.add(
            alt,
            "instruction",
            &[CODEX],
            (active && overridden).then_some(CODEX),
        );
        let mut readers = extra.to_vec();
        if !overridden {
            readers.push(CODEX);
        }
        self.add(
            base.clone(),
            "instruction",
            &readers,
            (active && !overridden).then_some(CODEX),
        );
        if overridden && let Some(file) = self.files.get_mut(&base) {
            file.warning = Some("Codex reads AGENTS.override.md instead in this folder".into());
        }
    }
}

impl Roots {
    pub fn scan(&self, project: Option<&Path>) -> Inventory {
        let mut inv = Inventory::default();
        if let Some(dir) = project {
            let root = dir
                .ancestors()
                .find(|p| p.join(".git").exists())
                .unwrap_or(dir);
            let ancestors: Vec<_> = dir
                .ancestors()
                .take_while(|p| p.starts_with(root))
                .collect();
            let claude_native = ancestors.iter().any(|d| {
                ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"]
                    .iter()
                    .any(|n| d.join(n).exists())
            });
            for d in ancestors {
                let here = d == dir;
                let edge = here || d == root;
                let mut shared = vec![ANTI];
                if edge {
                    shared.push(COPILOT);
                }
                if !claude_native {
                    shared.push(CLAUDE);
                }
                inv.codex(d, here, &shared);
                let mut claude = vec![CLAUDE];
                if edge {
                    claude.push(COPILOT);
                }
                let hidden = !d.join("CLAUDE.md").exists() && d.join(".claude/CLAUDE.md").exists();
                let fallback = !claude_native && d.join("AGENTS.md").exists();
                inv.add(
                    d.join("CLAUDE.md"),
                    "instruction",
                    &claude,
                    (here && !hidden && !fallback).then_some(CLAUDE),
                );
                inv.add(
                    d.join(".claude/CLAUDE.md"),
                    "instruction",
                    &[CLAUDE],
                    (here && hidden).then_some(CLAUDE),
                );
                if here && fallback {
                    inv.destinations.insert(CLAUDE, d.join("AGENTS.md"));
                }
                inv.add(d.join("CLAUDE.local.md"), "instruction", &[CLAUDE], None);
                let mut gemini = vec![ANTI];
                if edge {
                    gemini.push(COPILOT);
                }
                inv.add(
                    d.join("GEMINI.md"),
                    "instruction",
                    &gemini,
                    here.then_some(ANTI),
                );
                for file in [".agents/GEMINI.md", ".agents/AGENTS.md"] {
                    inv.add(d.join(file), "instruction", &[ANTI], None);
                }
                inv.folder(
                    d.join(".claude/rules"),
                    "instruction",
                    &claude,
                    8,
                    Some(root),
                );
                inv.folder(
                    d.join(".claude/output-styles"),
                    "style",
                    &[CLAUDE],
                    0,
                    Some(root),
                );
                for folder in [".agents/rules", ".agent/rules"] {
                    inv.folder(d.join(folder), "instruction", &[ANTI], 0, Some(root));
                }
                if edge {
                    inv.add(
                        d.join(".github/copilot-instructions.md"),
                        "instruction",
                        &[COPILOT],
                        here.then_some(COPILOT),
                    );
                    inv.folder(
                        d.join(".github/instructions"),
                        "instruction",
                        &[COPILOT],
                        8,
                        Some(root),
                    );
                }
                inv.folder(
                    d.join(".agents/skills"),
                    "skill",
                    &[CODEX, ANTI, COPILOT],
                    0,
                    Some(root),
                );
                inv.folder(d.join(".claude/skills"), "skill", &claude, 0, Some(root));
                inv.folder(d.join(".github/skills"), "skill", &[COPILOT], 0, Some(root));
                inv.folder(d.join(".agent/skills"), "skill", &[ANTI], 0, Some(root));
            }
            inv.styles = dir.join(".claude/output-styles");
        } else {
            let g = self.home.join(".gemini");
            let cop = self.home.join(".copilot");
            inv.codex(&self.codex, true, &[]);
            inv.add(
                self.claude.join("CLAUDE.md"),
                "instruction",
                &[CLAUDE],
                Some(CLAUDE),
            );
            inv.add(
                cop.join("copilot-instructions.md"),
                "instruction",
                &[COPILOT],
                Some(COPILOT),
            );
            inv.add(g.join("GEMINI.md"), "instruction", &[ANTI], Some(ANTI));
            for file in ["AGENTS.md", "config/AGENTS.md", "config/GEMINI.md"] {
                inv.add(g.join(file), "instruction", &[ANTI], None);
            }
            inv.styles = self.claude.join("output-styles");
            inv.folder(inv.styles.clone(), "style", &[CLAUDE], 0, None);
            inv.folder(self.claude.join("rules"), "instruction", &[CLAUDE], 8, None);
            inv.folder(cop.join("instructions"), "instruction", &[COPILOT], 8, None);
            inv.folder(g.join("config/rules"), "instruction", &[ANTI], 0, None);
            inv.folder(
                self.home.join(".agents/skills"),
                "skill",
                &[CODEX, ANTI, COPILOT],
                0,
                None,
            );
            inv.folder(self.codex.join("skills"), "skill", &[CODEX], 0, None);
            inv.folder(self.claude.join("skills"), "skill", &[CLAUDE], 0, None);
            inv.folder(cop.join("skills"), "skill", &[COPILOT], 0, None);
            for folder in ["config/skills", "antigravity-cli/skills", "skills"] {
                inv.folder(g.join(folder), "skill", &[ANTI], 0, None);
            }
        }
        let mut names = BTreeMap::new();
        for (path, item) in &inv.files {
            if item.kind == "skill" {
                names
                    .entry(item.name.clone())
                    .or_insert_with(Vec::new)
                    .push((path.clone(), item.text.clone()));
            }
        }
        for group in names.values().filter(|v| v.len() > 1) {
            for (p, body) in group {
                if let Some((other, _)) = group.iter().find(|(q, t)| q != p && body != t) {
                    let item = inv.files.get_mut(p).unwrap();
                    item.warning.get_or_insert_with(|| {
                        format!(
                            "Different SKILL.md with the same name · {}",
                            other.display()
                        )
                    });
                }
            }
        }
        inv
    }
}
