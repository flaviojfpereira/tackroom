use crate::mcp::{self, McpEntry};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const MAX_BYTES: u64 = 1024 * 1024;
const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";
const CURSOR: &str = "Cursor";
const ANTI: &str = "Antigravity";
const COPILOT: &str = "Copilot";
const ELSEWHERE: &str = "It lives outside the folders shown here. Change it in its own place.";

#[derive(Clone, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(from = "SavedRoots")]
pub struct Roots {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub copilot: PathBuf,
}
/// Data saved before Copilot's folder could move does not name it.
#[derive(serde::Deserialize)]
struct SavedRoots {
    home: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    copilot: Option<PathBuf>,
}
impl From<SavedRoots> for Roots {
    fn from(s: SavedRoots) -> Self {
        Self {
            copilot: s.copilot.unwrap_or_else(|| s.home.join(".copilot")),
            home: s.home,
            claude: s.claude,
            codex: s.codex,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct DotfilesRepo {
    pub root: PathBuf,
    pub name: String,
    pub branch: String,
    pub dirty: bool,
    pub tools: Vec<&'static str>,
}

#[derive(Serialize, Default)]
pub struct Inventory {
    pub routes: BTreeMap<PathBuf, Vec<&'static str>>,
    pub files: BTreeMap<PathBuf, Item>,
    pub destinations: BTreeMap<&'static str, PathBuf>,
    pub styles: PathBuf,
    pub alerts: Vec<String>,
    pub active_style: Option<String>,
    pub detected: Vec<&'static str>,
    pub mcps: Vec<McpEntry>,
    pub dotfiles: Vec<DotfilesRepo>,
    /// Every file and folder a tool looks at, also when nothing is there yet.
    #[serde(skip)]
    places: BTreeMap<PathBuf, Vec<&'static str>>,
    #[serde(skip)]
    editable: Vec<PathBuf>,
}

#[derive(Serialize)]
pub struct Item {
    pub path: PathBuf,
    pub aliases: Vec<PathBuf>,
    pub imported_by: Vec<PathBuf>,
    pub readers: Vec<&'static str>,
    pub kind: &'static str,
    pub name: String,
    pub description: String,
    pub text: Option<String>,
    pub warning: Option<String>,
    /// Why the file can only be read here.
    pub locked: Option<&'static str>,
    pub modified: u64,
}
impl Item {
    /// Profiles start with a copy of the text files. A skill follows the live one until it is changed.
    pub fn in_profiles(&self) -> bool {
        self.locked.is_none() && self.kind != "skill"
    }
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

/// The `@path` imports Claude Code follows, skipping code spans and fenced blocks.
fn imports(text: &str) -> Vec<String> {
    let mut found = vec![];
    let mut fence = None;
    for line in text.lines() {
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|m| line.trim_start().starts_with(m));
        if mark.is_some() && (fence.is_none() || fence == mark) {
            fence = if fence.is_none() { mark } else { None };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let pieces: Vec<_> = line.split('`').collect();
        for (i, piece) in pieces.iter().enumerate() {
            if i % 2 == 1 && i + 1 < pieces.len() {
                continue;
            }
            for (at, _) in piece.match_indices('@') {
                let starts = if at == 0 {
                    i == 0
                } else {
                    piece[..at].ends_with(char::is_whitespace)
                };
                if !starts {
                    continue;
                }
                let mut path = String::new();
                let mut chars = piece[at + 1..].chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '\\' && chars.next_if_eq(&' ').is_some() {
                        path.push(' ');
                    } else if c.is_whitespace() {
                        break;
                    } else {
                        path.push(c);
                    }
                }
                found.push(path);
            }
        }
    }
    found
}

fn describe(
    path: &Path,
    kind: &'static str,
    readers: &[&'static str],
    text: Option<String>,
) -> Item {
    let (mut name, description, warning) = metadata(
        text.as_deref().unwrap_or_default(),
        kind,
        modular(path, readers),
    );
    if name.is_empty() {
        let file = match kind {
            "skill" => path.parent().and_then(Path::file_name),
            "style" => path.file_stem(),
            _ => path.file_name(),
        };
        name = file.unwrap_or_default().to_string_lossy().into_owned();
    }
    let modified = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Item {
        path: path.into(),
        aliases: vec![],
        imported_by: vec![],
        readers: readers.to_vec(),
        kind,
        name,
        description,
        text,
        warning,
        locked: None,
        modified,
    }
}

/// Two tools can come to the same place, one of them through a linked folder.
fn merge(map: &mut BTreeMap<PathBuf, Vec<&'static str>>, path: &Path, readers: &[&'static str]) {
    let known = map.entry(path.into()).or_default();
    for id in readers {
        if !known.contains(id) {
            known.push(id);
        }
    }
}

/// Antigravity rules need a header that says when they apply.
pub fn modular(path: &Path, readers: &[&str]) -> bool {
    readers.contains(&ANTI) && path.parent().is_some_and(|p| p.ends_with("rules"))
}

impl Inventory {
    /// The one answer to "who reads this path", also for files that do not exist yet.
    pub fn readers(&self, path: &Path) -> Vec<&'static str> {
        self.files
            .get(path)
            .or_else(|| self.files.get(&path.join("SKILL.md")))
            .map(|item| &item.readers)
            .or_else(|| path.ancestors().find_map(|p| self.places.get(p)))
            .cloned()
            .unwrap_or_default()
    }

    /// A profile without this skill folder: tools that came through it lose the skill.
    pub fn drop_skill(&mut self, path: &Path) {
        self.routes.remove(path);
        let Some(key) = self
            .files
            .iter()
            .find(|(key, i)| *key == path || i.path == path || i.aliases.iter().any(|a| a == path))
            .map(|(key, _)| key.clone())
        else {
            return;
        };
        let item = self.files.get_mut(&key).unwrap();
        item.aliases.retain(|a| a != path);
        if key == path || (item.path == path && item.aliases.is_empty()) {
            self.files.remove(&key);
            return;
        }
        if item.path == path {
            item.path = item.aliases.remove(0);
        }
        let ways: Vec<_> = [&item.path]
            .into_iter()
            .chain(&item.aliases)
            .filter_map(|p| self.routes.get(p))
            .collect();
        item.readers
            .retain(|r| ways.iter().any(|ids| ids.contains(r)));
    }

    /// A profile with a link at `path` that leads to the skill file `target`.
    pub fn link_skill(&mut self, path: &Path, target: &Path) {
        let readers = self.readers(path.parent().unwrap_or(path));
        self.routes.insert(path.into(), readers.clone());
        if let Some(item) = self.files.get_mut(target) {
            if item.path != path && !item.aliases.iter().any(|a| a == path) {
                item.aliases.push(path.into());
            }
            for id in readers {
                if !item.readers.contains(&id) {
                    item.readers.push(id);
                }
            }
        } else if let Ok(text @ Some(_)) = read(target) {
            let mut item = describe(path, "skill", &readers, text);
            item.locked = Some(ELSEWHERE);
            self.files.insert(target.into(), item);
        }
    }

    fn add(
        &mut self,
        path: PathBuf,
        kind: &'static str,
        readers: &[&'static str],
        destination: Option<&'static str>,
    ) {
        merge(&mut self.places, &path, readers);
        let resolved = path.canonicalize().unwrap_or_else(|_| path.clone());
        if let Some(id) = destination {
            self.destinations.insert(id, resolved.clone());
        }
        if !path.exists() {
            if path.is_symlink() {
                self.alerts
                    .push(format!("Broken link · {}", path.display()));
                return;
            }
            if destination.is_none() {
                return;
            }
        }
        merge(&mut self.routes, &path, readers);
        if let Some(existing) = self.files.get_mut(&resolved) {
            for id in readers {
                if !existing.readers.contains(id) {
                    existing.readers.push(id);
                }
            }
            if path == resolved && existing.path != path {
                existing
                    .aliases
                    .push(std::mem::replace(&mut existing.path, path));
                existing.locked = None;
            } else if existing.path != path && !existing.aliases.contains(&path) {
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
        let mut item = describe(&path, kind, readers, text);
        if kind == "skill" && item.warning.is_none() {
            item.warning =
                crate::transfer::missing(item.text.as_deref().unwrap_or_default(), |rel| {
                    resolved.parent().is_some_and(|p| p.join(rel).is_file())
                });
        }
        if path != resolved {
            if kind != "skill" && self.editable.iter().any(|root| resolved.starts_with(root)) {
                item.path = resolved.clone();
                item.aliases.push(path);
            } else {
                item.locked = Some(ELSEWHERE);
            }
        }
        self.files.insert(resolved, item);
    }

    /// Claude Code also reads what its files import, up to four files deep.
    fn follow_imports(&mut self, home: &Path) {
        let mut queue: VecDeque<_> = self
            .files
            .iter()
            .filter(|(_, i)| i.kind == "instruction" && i.readers.contains(&CLAUDE))
            .map(|(p, _)| (p.clone(), 0))
            .collect();
        while let Some((from, depth)) = queue.pop_front() {
            let Some(item) = self.files.get(&from).filter(|_| depth < 4) else {
                continue;
            };
            let folders: Vec<_> = item
                .aliases
                .iter()
                .chain([&item.path, &from])
                .filter_map(|p| p.parent())
                .collect();
            let locate = |raw: &str| {
                raw.strip_prefix("~/")
                    .map(|rel| home.join(rel))
                    .into_iter()
                    .chain(folders.iter().map(|dir| dir.join(raw)))
                    .find(|p| p.is_file())
            };
            let mut targets = vec![];
            let mut lost = vec![];
            for raw in imports(item.text.as_deref().unwrap_or_default()) {
                let plain = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
                match locate(&raw).or_else(|| locate(plain)) {
                    Some(p) => targets.extend(p.canonicalize()),
                    None if plain.ends_with(".md") || plain.ends_with(".txt") => {
                        lost.push(plain.to_owned())
                    }
                    None => (),
                }
            }
            if !lost.is_empty() {
                self.files
                    .get_mut(&from)
                    .unwrap()
                    .warning
                    .get_or_insert(format!(
                        "Imports {}, but there is no such file",
                        lost.join(" and ")
                    ));
            }
            for target in targets {
                if target == from {
                    continue;
                }
                if !self.files.contains_key(&target) {
                    let Ok(text) = read(&target) else { continue };
                    let mut item = describe(&target, "instruction", &[], text);
                    if target.extension().is_none_or(|e| e != "md")
                        || !self.editable.iter().any(|root| target.starts_with(root))
                    {
                        item.locked = Some(ELSEWHERE);
                    }
                    self.files.insert(target.clone(), item);
                }
                let item = self.files.get_mut(&target).unwrap();
                if item.imported_by.contains(&from) {
                    continue;
                }
                item.imported_by.push(from.clone());
                if !item.readers.contains(&CLAUDE) {
                    item.readers.push(CLAUDE);
                }
                queue.push_back((target, depth + 1));
            }
        }
    }

    fn folder(
        &mut self,
        dir: PathBuf,
        kind: &'static str,
        readers: &[&'static str],
        depth: usize,
        project: Option<&Path>,
    ) {
        merge(&mut self.places, &dir, readers);
        if !dir.exists() && !dir.is_symlink() {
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
                        .push(format!("Broken link · {}", path.display()));
                    continue;
                }
                if !file.exists() {
                    continue;
                }
                if file.is_symlink()
                    || project
                        .is_some_and(|root| !file.canonicalize().is_ok_and(|p| p.starts_with(root)))
                {
                    self.alerts.push(format!(
                        "Skipped a skill that links out of this folder · {}",
                        file.display()
                    ));
                    continue;
                }
                self.add(file, kind, readers, None);
            } else if depth > 0 && path.is_dir() {
                self.folder(path, kind, readers, depth - 1, project);
            } else if path
                .extension()
                .is_some_and(|e| e == "md" || (readers.contains(&CURSOR) && e == "mdc"))
                && (readers != [COPILOT] || path.to_string_lossy().ends_with(".instructions.md"))
            {
                self.add(path, kind, readers, None);
            }
        }
    }

    fn codex(&mut self, dir: &Path, active: bool, extra: &[&'static str]) {
        let base = dir.join("AGENTS.md");
        let alt = dir.join("AGENTS.override.md");
        let overridden = read(&alt)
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
        let base = base.canonicalize().unwrap_or(base);
        if overridden && let Some(file) = self.files.get_mut(&base) {
            file.warning = Some("Codex reads AGENTS.override.md instead in this folder".into());
        }
    }
}

impl Roots {
    fn editable(&self) -> Vec<PathBuf> {
        [&self.home, &self.claude, &self.codex, &self.copilot]
            .map(PathBuf::clone)
            .to_vec()
    }
    /// Where a personal folder really is, such as a dotfiles repository. A place out of reach keeps
    /// its link, so nothing there can be changed.
    pub fn real(&self, dir: PathBuf) -> PathBuf {
        dir.canonicalize()
            .ok()
            .filter(|p| self.editable().iter().any(|root| p.starts_with(root)))
            .unwrap_or(dir)
    }
    /// Tools detected on this Mac by config folder, app bundle, or login PATH.
    pub fn detect_tools(&self) -> Vec<&'static str> {
        let live_mac = !cfg!(test) && std::env::var_os("TACKROOM_TEST_HOME").is_none();
        let has_app = |name: &str| {
            live_mac
                && (Path::new("/Applications").join(name).exists()
                    || self.home.join("Applications").join(name).exists())
        };
        let has_bin = |cmd: &str| {
            live_mac
                && std::env::var_os("PATH").is_some_and(|paths| {
                    std::env::split_paths(&paths).any(|dir| dir.join(cmd).is_file())
                })
        };
        let mut out = vec![];
        if self.claude.exists()
            || self.home.join(".claude.json").exists()
            || has_bin("claude")
        {
            out.push(CLAUDE);
        }
        if self.codex.exists() || has_bin("codex") || has_app("Codex.app") {
            out.push(CODEX);
        }
        if self.home.join(".cursor").exists() || has_app("Cursor.app") || has_bin("cursor") {
            out.push(CURSOR);
        }
        if self.home.join(".gemini").exists()
            || has_app("Antigravity.app")
            || has_bin("agy")
            || has_bin("gemini")
        {
            out.push(ANTI);
        }
        if self.copilot.exists() || has_bin("copilot") {
            out.push(COPILOT);
        }
        out
    }
    /// Recent Git repositories seen in Claude Code or Codex configuration.
    pub fn discover_projects(&self) -> Vec<PathBuf> {
        let mut seen = BTreeSet::new();
        let mut found = vec![];
        let mut consider = |raw: &str| {
            if found.len() >= 12 || raw.is_empty() {
                return;
            }
            let p = Path::new(raw);
            if !p.is_absolute() || p == self.home || !p.is_dir() {
                return;
            }
            if !p.join(".git").exists() {
                return;
            }
            let Ok(canon) = p.canonicalize() else {
                return;
            };
            if canon != self.home && seen.insert(canon.clone()) {
                found.push(canon);
            }
        };
        if let Ok(Some(raw)) = read(&self.home.join(".claude.json"))
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(projects) = val.get("projects").and_then(|v| v.as_object())
        {
            for path in projects.keys() {
                consider(path);
            }
        }
        if let Ok(Some(raw)) = read(&self.codex.join("config.toml"))
            && let Ok(doc) = raw.parse::<toml_edit::DocumentMut>()
            && let Some(projects) = doc.get("projects").and_then(|i| i.as_table())
        {
            for (path, _) in projects.iter() {
                consider(path);
            }
        }
        found
    }
    /// Detects Git / dotfiles repositories backing any personal tool folder.
    fn detect_dotfiles(&self) -> Vec<DotfilesRepo> {
        let candidates: [(&'static str, PathBuf); 6] = [
            (CLAUDE, self.claude.clone()),
            (CODEX, self.codex.clone()),
            (CURSOR, self.home.join(".cursor")),
            (ANTI, self.home.join(".gemini")),
            (COPILOT, self.copilot.clone()),
            (CODEX, self.home.join(".agents")),
        ];
        let mut by_repo: BTreeMap<PathBuf, Vec<&'static str>> = BTreeMap::new();
        for (tool, dir) in candidates {
            if !dir.exists() {
                continue;
            }
            let resolved = dir.canonicalize().unwrap_or(dir);
            if let Some(repo) = resolved.ancestors().find(|a| a.join(".git").exists()) {
                let tools = by_repo.entry(repo.to_path_buf()).or_default();
                if !tools.contains(&tool) {
                    tools.push(tool);
                }
            }
        }
        by_repo
            .into_iter()
            .map(|(root, tools)| {
                let name = root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let branch = fs::read_to_string(root.join(".git/HEAD"))
                    .ok()
                    .and_then(|s| {
                        s.trim()
                            .strip_prefix("ref: refs/heads/")
                            .map(String::from)
                            .or_else(|| Some(s.trim().chars().take(7).collect()))
                    })
                    .unwrap_or_default();
                let dirty = Command::new("/usr/bin/git")
                    .args(["-C", root.to_str().unwrap_or_default(), "status", "--porcelain"])
                    .output()
                    .ok()
                    .is_some_and(|o| o.status.success() && !o.stdout.is_empty());
                DotfilesRepo {
                    root,
                    name,
                    branch,
                    dirty,
                    tools,
                }
            })
            .collect()
    }
    pub fn scan(&self, project: Option<&Path>) -> Inventory {
        let mut inv = Inventory {
            detected: self.detect_tools(),
            ..Default::default()
        };
        if let Some(dir) = project {
            let root = dir
                .ancestors()
                .find(|p| p.join(".git").exists())
                .unwrap_or(dir);
            let ancestors: Vec<_> = dir
                .ancestors()
                .take_while(|p| p.starts_with(root))
                .collect();
            inv.editable = vec![root.into()];
            let claude_native = ancestors.iter().any(|d| {
                ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"]
                    .iter()
                    .any(|n| d.join(n).exists())
            });
            for d in ancestors {
                let here = d == dir;
                let edge = here || d == root;
                let mut shared = vec![CURSOR, ANTI];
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
                    let shared = d.join("AGENTS.md");
                    inv.destinations
                        .insert(CLAUDE, shared.canonicalize().unwrap_or(shared));
                }
                inv.add(d.join("CLAUDE.local.md"), "instruction", &[CLAUDE], None);
                let cursor_fallback = here
                    && d.join("AGENTS.md").exists()
                    && !d.join(".cursor/rules/general.md").exists();
                inv.add(
                    d.join(".cursor/rules/general.md"),
                    "instruction",
                    &[CURSOR],
                    (here && !cursor_fallback).then_some(CURSOR),
                );
                if cursor_fallback {
                    let shared = d.join("AGENTS.md");
                    inv.destinations
                        .insert(CURSOR, shared.canonicalize().unwrap_or(shared));
                }
                inv.add(d.join(".cursorrules"), "instruction", &[CURSOR], None);
                inv.folder(d.join(".cursor/rules"), "instruction", &[CURSOR], 4, Some(root));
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
                    &[CODEX, CURSOR, ANTI, COPILOT],
                    0,
                    Some(root),
                );
                inv.folder(d.join(".claude/skills"), "skill", &claude, 0, Some(root));
                inv.folder(d.join(".cursor/skills"), "skill", &[CURSOR], 0, Some(root));
                inv.folder(d.join(".github/skills"), "skill", &[COPILOT], 0, Some(root));
                inv.folder(d.join(".agent/skills"), "skill", &[ANTI], 0, Some(root));
            }
            inv.styles = dir.join(".claude/output-styles");
        } else {
            inv.editable = self.editable();
            let g = self.real(self.home.join(".gemini"));
            let cur = self.real(self.home.join(".cursor"));
            let cop = &self.copilot;
            inv.codex(&self.codex, true, &[]);
            inv.add(
                self.claude.join("CLAUDE.md"),
                "instruction",
                &[CLAUDE],
                Some(CLAUDE),
            );
            inv.add(
                cur.join("rules/general.md"),
                "instruction",
                &[CURSOR],
                Some(CURSOR),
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
            inv.styles = self.real(self.claude.join("output-styles"));
            inv.folder(inv.styles.clone(), "style", &[CLAUDE], 0, None);
            inv.folder(self.claude.join("rules"), "instruction", &[CLAUDE], 8, None);
            inv.folder(cur.join("rules"), "instruction", &[CURSOR], 4, None);
            inv.folder(cop.join("instructions"), "instruction", &[COPILOT], 8, None);
            inv.folder(g.join("config/rules"), "instruction", &[ANTI], 0, None);
            let mut skills = |dir: PathBuf, readers: &[&'static str]| {
                inv.folder(self.real(dir), "skill", readers, 0, None)
            };
            skills(
                self.home.join(".agents/skills"),
                &[CODEX, CURSOR, ANTI, COPILOT],
            );
            skills(self.codex.join("skills"), &[CODEX]);
            skills(self.claude.join("skills"), &[CLAUDE]);
            skills(cur.join("skills"), &[CURSOR]);
            skills(cop.join("skills"), &[COPILOT]);
            for folder in ["config/skills", "antigravity-cli/skills", "skills"] {
                skills(g.join(folder), &[ANTI]);
            }
            inv.dotfiles = self.detect_dotfiles();
        }
        inv.mcps = mcp::scan(self, project, &mut inv.alerts);
        inv.follow_imports(&self.home);
        inv.active_style = project
            .iter()
            .flat_map(|dir| {
                ["settings.local.json", "settings.json"].map(|f| dir.join(".claude").join(f))
            })
            .chain([self.claude.join("settings.json")])
            .find_map(|p| {
                let settings: serde_json::Value = serde_json::from_str(&read(&p).ok()??).ok()?;
                Some(settings.get("outputStyle")?.as_str()?.to_owned())
            });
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
