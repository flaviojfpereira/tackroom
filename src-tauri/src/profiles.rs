use crate::{
    bundle::{Image, replace, space},
    discovery::{Inventory, Item, Roots, metadata, modular, read},
    mcp::{self, McpEntry, McpSpec, OffMcp},
    store::{Edit, Store, check_parents, error, location},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};
type Result<T> = std::result::Result<T, String>;
type Files = BTreeMap<PathBuf, Image>;
pub type McpOverrides = BTreeMap<String, BTreeMap<String, Option<McpSpec>>>;

pub fn migrate(db: &Connection) -> Result<()> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(error)?;
    match version {
        0 => create(db)?,
        2 => (),
        3 => return Ok(()),
        _ => return Err("This data was saved by a newer Tackroom. Update the app.".into()),
    }
    let tx = db.unchecked_transaction().map_err(error)?;
    tx.execute_batch(
        "ALTER TABLE operations ADD COLUMN detail TEXT DEFAULT '';
         ALTER TABLE operations ADD COLUMN marks BLOB;
         PRAGMA user_version=3;",
    )
    .map_err(error)?;
    let saved: Vec<(i64, Vec<u8>)> = tx
        .prepare("SELECT id,body FROM operations")
        .map_err(error)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(error)?
        .collect::<std::result::Result<_, _>>()
        .map_err(error)?;
    for (id, body) in saved {
        if let Ok(plan) = decode::<Plan>(&body) {
            tx.execute(
                "UPDATE operations SET label=?,detail=?,marks=? WHERE id=?",
                params![plan.label(), plan.detail(), encode(&plan.marks())?, id],
            )
            .map_err(error)?;
        }
    }
    tx.commit().map_err(error)
}
fn create(db: &Connection) -> Result<()> {
    if let Some(path) = db.path().filter(|s| !s.is_empty())
        && db.table_exists(None, "revisions").map_err(error)?
    {
        let backup = Path::new(path).with_extension(format!(
            "v1-{}.sqlite3",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(error)?
                .as_nanos()
        ));
        db.execute("VACUUM INTO ?1", [location(&backup)?])
            .map_err(error)?;
    }
    db.execute_batch("BEGIN IMMEDIATE;
    CREATE TABLE IF NOT EXISTS revisions(id INTEGER PRIMARY KEY,scope TEXT NOT NULL,path TEXT NOT NULL,body TEXT,source TEXT NOT NULL,time INTEGER DEFAULT(unixepoch()));
    ALTER TABLE revisions ADD COLUMN profile INTEGER;
    CREATE TABLE profiles(id INTEGER PRIMARY KEY,scope TEXT NOT NULL,name TEXT NOT NULL,parent INTEGER,revision INTEGER DEFAULT 1,archived INTEGER DEFAULT 0,data BLOB,UNIQUE(scope,name));
    INSERT INTO profiles(scope,name) VALUES('','Daily');
    CREATE TABLE workspace(active INTEGER,generation INTEGER);
    INSERT INTO workspace VALUES(1,1);
    CREATE TABLE operations(id INTEGER PRIMARY KEY,scope TEXT,label TEXT,body BLOB,started INTEGER DEFAULT 0,done INTEGER DEFAULT 0,time INTEGER DEFAULT(unixepoch()));
    PRAGMA user_version=2; COMMIT;").map_err(error)
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
struct State {
    roots: Roots,
    project: Option<PathBuf>,
    base: Files,
    files: Files,
    /// What a skill looked like when it was turned off here, so it can come back.
    #[serde(default)]
    off: Files,
    /// Per-agent surgical MCP server overrides for this profile (Some = add/update, None = remove).
    #[serde(default)]
    mcp_overrides: McpOverrides,
    /// Full MCP specs turned off in this profile so turning them back on restores env vars too.
    #[serde(default)]
    mcp_off: BTreeMap<String, BTreeMap<String, McpSpec>>,
}
impl State {
    fn map_paths(&mut self, storing: bool) -> Result<()> {
        let bindings = [
            ("project", self.project.as_ref()),
            ("claude", Some(&self.roots.claude)),
            ("codex", Some(&self.roots.codex)),
            ("copilot", Some(&self.roots.copilot)),
            ("home", Some(&self.roots.home)),
        ];
        for files in [&mut self.files, &mut self.base, &mut self.off] {
            let mut out = Files::new();
            for (p, img) in std::mem::take(files) {
                let mapped = bindings
                    .iter()
                    .find_map(|(name, root)| {
                        let root = root.as_ref()?;
                        if storing {
                            p.strip_prefix(root)
                                .ok()
                                .map(|rel| Path::new(name).join(rel))
                        } else {
                            p.strip_prefix(name).ok().map(|rel| root.join(rel))
                        }
                    })
                    .ok_or_else(|| {
                        format!("Outside the original profile roots · {}", p.display())
                    })?;
                if mapped
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                    || out.insert(mapped, img).is_some()
                {
                    return Err("Ambiguous stored path".into());
                }
            }
            *files = out;
        }
        Ok(())
    }
    fn stored(&self) -> Result<Vec<u8>> {
        let mut s = self.clone();
        s.map_paths(true)?;
        encode(&s)
    }
    fn load(bytes: &[u8]) -> Result<Self> {
        let mut s: Self = decode(bytes)?;
        s.map_paths(false)?;
        Ok(s)
    }
}
#[derive(Serialize)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub archived: bool,
    revision: i64,
    parent: Option<i64>,
}
/// A skill that is turned off. `id` is its own folder, which links can lead to.
#[derive(Serialize)]
pub struct Off {
    pub id: PathBuf,
    pub name: String,
    description: String,
    pub readers: Vec<&'static str>,
}
#[derive(Serialize)]
pub struct Group {
    pub id: i64,
    pub label: String,
    pub detail: String,
    pub time: i64,
    /// The files still hold what this save wrote, so taking it back is safe.
    pub undo: bool,
}
#[derive(Serialize, Deserialize)]
struct Marks {
    from: i64,
    to: i64,
    draft: i64,
    after: BTreeMap<PathBuf, u64>,
}
// shortcut: this hash can change with a new Rust release, then older saves lose their Undo button;
// store a fixed hash if that starts to matter.
fn mark(img: &Image) -> u64 {
    let mut hasher = DefaultHasher::new();
    img.hash(&mut hasher);
    hasher.finish()
}
#[derive(Serialize)]
pub struct Workspace {
    /// The profiles or snapshots of the open place.
    pub profiles: Vec<Profile>,
    pub personal: Vec<Profile>,
    pub off: Vec<Off>,
    pub off_mcps: Vec<OffMcp>,
    pub active: i64,
    pub selected: i64,
    pub draft: bool,
    pub generation: i64,
    pub changes: Vec<Change>,
    pub recovery: Option<String>,
    pub groups: Vec<Group>,
    storage: i64,
    pub active_name: String,
}
impl Workspace {
    pub fn history_key(&self, scope: &str) -> String {
        if self.draft {
            format!("draft/{}", self.selected)
        } else {
            scope.into()
        }
    }
}
#[derive(Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Request {
    pub kind: String,
    pub starter: String,
    pub omit: Vec<String>,
    pub scope: String,
    pub profile: i64,
    pub source: i64,
    pub generation: i64,
    pub name: String,
    pub agent: String,
    pub agents: Vec<String>,
    pub source_agent: String,
    pub mcp: Option<McpSpec>,
    pub remove_env: Vec<String>,
    pub paths: Vec<PathBuf>,
    pub edits: Vec<Edit>,
    pub id: i64,
    pub link: bool,
    pub replace: bool,
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
pub struct Delta {
    pub before: Image,
    pub after: Image,
    #[serde(skip)]
    pub base: Option<Image>,
    pub readers: Vec<String>,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    roots: Roots,
    pub scope: String,
    kind: String,
    from: i64,
    to: i64,
    pub draft: i64,
    pub changes: BTreeMap<PathBuf, Delta>,
    pub notes: Vec<String>,
    #[serde(skip)]
    pub blocks: Vec<String>,
    #[serde(skip)]
    pub sources: Files,
    #[serde(skip)]
    profile: Option<State>,
    #[serde(skip)]
    routes: BTreeMap<PathBuf, Vec<String>>,
    name: String,
}
impl Plan {
    fn label(&self) -> String {
        let mut names: Vec<_> = self
            .changes
            .keys()
            .map(|p| {
                if p.ends_with("SKILL.md") {
                    p.parent().unwrap_or(p)
                } else {
                    p
                }
            })
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
            .collect();
        let mut seen = HashSet::new();
        names.retain(|n| seen.insert(n.clone()));
        let what = match self.kind.as_str() {
            "restore" => "Restored ",
            "undo" => "Undid ",
            "copy" => "Copied ",
            "link instruction" => "Linked ",
            "skill off" => "Turned off ",
            "skill on" => "Turned on ",
            "mcp save" => "Saved MCP · ",
            "mcp copy" => "Copied MCP · ",
            "mcp off" => "Turned off MCP · ",
            "mcp on" => "Turned on MCP · ",
            "mcp remove" => "Removed MCP · ",
            "switch" => "Switched profile · ",
            "import" => "Updated from the live files · ",
            "promote" => "Copied from a profile · ",
            _ => "",
        };
        if self.kind.starts_with("mcp ") && !self.name.is_empty() {
            return format!("{what}{}", self.name);
        }
        let more = names.len().saturating_sub(3);
        format!(
            "{what}{}{}",
            names[..names.len() - more].join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        )
    }
    fn detail(&self) -> String {
        if self.kind.starts_with("skill ") {
            return String::new();
        }
        self.changes
            .values()
            .find_map(|d| {
                let (old, new) = (
                    d.before.text().unwrap_or_default(),
                    d.after.text().unwrap_or_default(),
                );
                let differs = |from: &str, to: &str| {
                    let known: HashSet<_> = to.lines().collect();
                    from.lines()
                        .find(|l| l.contains(char::is_alphanumeric) && !known.contains(l))
                        .map(|l| l.trim().chars().take(120).collect::<String>())
                };
                differs(new, old)
                    .map(|l| format!("+ {l}"))
                    .or_else(|| differs(old, new).map(|l| format!("− {l}")))
            })
            .unwrap_or_default()
    }
    fn marks(&self) -> Marks {
        Marks {
            from: self.from,
            to: self.to,
            draft: self.draft,
            after: self
                .changes
                .iter()
                .map(|(p, d)| (p.clone(), mark(&d.after)))
                .collect(),
        }
    }
}
pub struct Pending {
    token: u32,
    req: Request,
    pub plan: Plan,
}
#[derive(Serialize)]
pub struct Change {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
    base: Option<String>,
    pub conflict: bool,
    readers: Vec<String>,
    resources: Vec<String>,
    supporting: Vec<Edit>,
    bytes: u64,
}
impl Delta {
    /// A skill folder or link that goes away.
    fn gone(&self, path: &Path) -> bool {
        is_skill(path) && self.after == Image::Missing && self.before != Image::Missing
    }
    fn view(&self, path: &Path) -> Change {
        let mut a = BTreeMap::new();
        let mut b = BTreeMap::new();
        self.before.listing(Path::new(""), &mut a);
        self.after.listing(Path::new(""), &mut b);
        let mut resources = vec![];
        let mut supporting = vec![];
        for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
            if self.before.get(k) == self.after.get(k) {
                continue;
            }
            let old = a.get(k).map_or("Absent", String::as_str);
            let new = b.get(k).map_or("Absent", String::as_str);
            let label = if k.as_os_str().is_empty() {
                path.file_name().unwrap_or_default().to_string_lossy()
            } else {
                k.to_string_lossy()
            };
            resources.push(format!("{label} · {old} → {new}"));
            if !k.as_os_str().is_empty() && k != Path::new("SKILL.md") {
                let content = |img: &Image| match img.get(k) {
                    Some(file @ Image::File(b, _)) if b.len() <= 256 * 1024 && !b.contains(&0) => {
                        file.text().map(String::from)
                    }
                    _ => None,
                };
                let (before, after) = (content(&self.before), content(&self.after));
                if before != after {
                    supporting.push(Edit {
                        path: k.clone(),
                        before,
                        after,
                        restore: None,
                    })
                }
            }
        }
        Change {
            path: path.into(),
            before: self.before.text().map(String::from),
            after: self.after.text().map(String::from),
            base: self.base.as_ref().and_then(Image::text).map(String::from),
            conflict: self
                .base
                .as_ref()
                .is_some_and(|b| b != &self.before && b != &self.after),
            readers: self.readers.clone(),
            resources,
            supporting,
            bytes: self.after.size(),
        }
    }
}
#[derive(Serialize)]
pub struct Preview {
    pub token: u32,
    pub changes: Vec<Change>,
    pub notes: Vec<String>,
    pub blocks: Vec<String>,
    pub draft: i64,
    pub blocked: bool,
}

fn encode(v: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(error)
}
fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(error)
}

/// Text files managed by profiles end in .md, .mdc, .json or .toml; anything else is a skill folder.
fn is_skill(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_none_or(|e| !matches!(e, "md" | "mdc" | "json" | "toml"))
}
/// The folder a skill entry stands for: itself, or where its link leads.
fn own_folder(p: &Path, img: &Image) -> PathBuf {
    let Image::Link(to) = img else {
        return p.into();
    };
    let to = p.parent().unwrap_or(p).join(to);
    match (to.parent().map(Path::canonicalize), to.file_name()) {
        (Some(Ok(dir)), Some(name)) => dir.join(name),
        _ => to,
    }
}
fn managed(p: &Path) -> Result<Image> {
    let skill = is_skill(p);
    let img = Image::load(p)?;
    if !matches!(img, Image::Link(_)) {
        check_parents(p)?;
    }
    match &img {
        Image::Missing => (),
        Image::Link(_) => (),
        Image::File(bytes, _)
            if !skill
                && bytes.len() <= crate::discovery::MAX_BYTES as usize
                && img.text().is_some() => {}
        Image::Folder(_, _) if skill && img.text().is_some() => (),
        _ => {
            return Err(format!(
                "Not a readable text file or skill folder · {}",
                p.display()
            ));
        }
    }
    Ok(img)
}
fn readers(inv: &Inventory, p: &Path) -> Vec<String> {
    inv.readers(p).iter().map(|s| s.to_string()).collect()
}
fn overlay(inv: &mut Inventory, state: &State) {
    for (path, img) in &state.files {
        let skill = is_skill(path);
        let p = if skill {
            path.join("SKILL.md")
        } else {
            path.clone()
        };
        if skill && img == &Image::Missing {
            inv.drop_skill(&p);
            continue;
        }
        if matches!(img, Image::Link(_)) {
            continue;
        }
        if img == &Image::Missing && !inv.destinations.values().any(|d| *d == p) {
            inv.files.remove(&p);
            continue;
        }
        let kind = if skill {
            "skill"
        } else if p.parent() == Some(&inv.styles) {
            "style"
        } else {
            "instruction"
        };
        let text = img.text().map(String::from);
        let roles = inv.readers(path);
        let (mut name, description, mut warning) = metadata(
            text.as_deref().unwrap_or_default(),
            kind,
            modular(path, &roles),
        );
        if name.is_empty() {
            name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        let (mut aliases, mut imported_by) = Default::default();
        if let Some(live) = inv.files.remove(&p) {
            (aliases, imported_by) = (live.aliases, live.imported_by);
            if live.text == text {
                warning = live.warning;
            }
        }
        inv.routes.insert(p.clone(), roles.clone());
        inv.files.insert(
            p.clone(),
            Item {
                path: p,
                aliases,
                imported_by,
                readers: roles,
                kind,
                name,
                description,
                text,
                warning,
                locked: None,
                modified: 0,
            },
        );
    }
    for (path, img) in &state.files {
        if matches!(img, Image::Link(_)) {
            let target = own_folder(path, img).join("SKILL.md");
            inv.link_skill(&path.join("SKILL.md"), &target);
        }
    }
}
/// The skills a profile turned off, each with every folder and link that has to come back.
fn turned_off(state: &State, now: impl Fn(&Path) -> Result<Image>) -> BTreeMap<PathBuf, Files> {
    let mut out = BTreeMap::<_, Files>::new();
    for (p, img) in &state.off {
        if now(p) == Ok(Image::Missing) {
            out.entry(own_folder(p, img))
                .or_default()
                .insert(p.clone(), img.clone());
        }
    }
    out
}

#[derive(Deserialize)]
struct Catalog {
    profiles: Vec<Starter>,
    skills: BTreeMap<String, StarterSkill>,
}

#[derive(Deserialize)]
struct Starter {
    name: String,
    rule: String,
    skills: Vec<String>,
    style: StarterStyle,
}

#[derive(Deserialize)]
struct StarterStyle {
    slug: String,
    text: String,
}

#[derive(Deserialize)]
struct StarterSkill {
    trigger: String,
    steps: Vec<String>,
}

fn add_starter(store: &Store, inv: &Inventory, files: &mut Files, request: &Request) -> Result<()> {
    let catalog: Catalog = decode(include_bytes!("../../src/starters.json"))?;
    let starter = catalog
        .profiles
        .iter()
        .find(|s| s.name == request.starter)
        .ok_or("Unknown starter")?;
    let include = |key: &str| !request.omit.iter().any(|id| id == key);
    if include("instructions") {
        add_instructions(inv, files, starter)?;
    } else if !include("style") && !starter.skills.iter().any(|id| include(id)) {
        return Err("Select at least one item or choose Copy only".into());
    }
    let mut add = |path: PathBuf, image: Image| -> Result<()> {
        if files.contains_key(&path) || Image::load(&path)? != Image::Missing {
            return Err(format!(
                "Already exists · {}. Deselect it to keep your version.",
                path.display()
            ));
        }
        files.insert(path, image);
        Ok(())
    };
    if include("style") {
        let slug = format!("tackroom-{}", starter.style.slug);
        let style = format!(
            "---\nname: {slug}\nkeep-coding-instructions: true\n---\n\n{}\n",
            starter.style.text
        );
        add(
            inv.styles.join(format!("{slug}.md")),
            Image::File(style.into_bytes(), 0o600),
        )?;
    }
    // Codex, Cursor, Antigravity and Copilot share the personal .agents skill root.
    let roots = [
        store.roots.real(store.roots.claude.join("skills")),
        store.roots.real(store.roots.home.join(".agents/skills")),
    ]
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    for id in starter.skills.iter().filter(|id| include(id)) {
        let skill = catalog.skills.get(id).ok_or("Unknown template skill")?;
        let slug = format!("tackroom-{id}");
        let steps = skill
            .steps
            .iter()
            .enumerate()
            .map(|(i, step)| format!("{}. {step}\n", i + 1))
            .collect::<String>();
        let description = serde_json::to_string(&skill.trigger).map_err(error)?;
        let body = format!("---\nname: {slug}\ndescription: {description}\n---\n\n{steps}");
        let folder = Image::Folder(
            BTreeMap::from([("SKILL.md".into(), Image::File(body.into_bytes(), 0o600))]),
            0o700,
        );
        for root in &roots {
            add(root.join(&slug), folder.clone())?;
        }
    }
    Ok(())
}

fn add_instructions(inv: &Inventory, files: &mut Files, starter: &Starter) -> Result<()> {
    let paths: HashSet<_> = inv.destinations.values().collect();
    for p in &paths {
        // Claude follows imports. Other tools still need their own destination written.
        if inv.readers(p) == ["Claude Code"]
            && paths.iter().any(|other| {
                inv.files
                    .get(*other)
                    .is_some_and(|item| item.imported_by.contains(p))
            })
        {
            continue;
        }
        let img = files
            .get_mut(*p)
            .ok_or_else(|| format!("Cannot add rules to {}", p.display()))?;
        let original = img.text().unwrap_or_default();
        let gap = if original.is_empty() {
            ""
        } else if original.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let extra = format!("{gap}## {}\n\n{}\n", starter.name, starter.rule);
        let extra = if original.contains("\r\n") {
            extra.replace('\n', "\r\n")
        } else {
            extra
        };
        if (original.len() + extra.len()) as u64 > crate::discovery::MAX_BYTES {
            return Err(format!("Starter would exceed 1 MiB · {}", p.display()));
        }
        *img = img.with_text(&format!("{original}{extra}"));
    }
    Ok(())
}

impl Store {
    pub fn generation(&self) -> Result<i64> {
        self.db
            .query_row("SELECT generation FROM workspace", [], |r| r.get(0))
            .map_err(error)
    }
    fn active(&self) -> Result<i64> {
        self.db
            .query_row("SELECT active FROM workspace", [], |r| r.get(0))
            .map_err(error)
    }
    fn state(&self, scope: &str, id: i64) -> Result<State> {
        let data: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT data FROM profiles WHERE scope=? AND id=? AND archived=0",
                params![scope, id],
                |r| r.get(0),
            )
            .map_err(error)?;
        let s: State = if let Some(v) = data {
            State::load(&v)?
        } else {
            State {
                roots: self.roots.clone(),
                project: None,
                files: Files::new(),
                base: Files::new(),
                off: Files::new(),
                mcp_overrides: BTreeMap::new(),
                mcp_off: BTreeMap::new(),
            }
        };
        if s.roots != self.roots {
            return Err("Configuration roots changed. Restore the original home, CLAUDE_CONFIG_DIR, CODEX_HOME and COPILOT_HOME or make a fresh snapshot.".into());
        }
        Ok(s)
    }
    fn save_state(&self, id: i64, s: &State) -> Result<()> {
        self.db
            .execute(
                "UPDATE profiles SET data=?,revision=revision+1 WHERE id=?",
                params![s.stored()?, id],
            )
            .map_err(error)?;
        Ok(())
    }
    pub fn workspace(&self, scope: &str, id: i64, inv: &mut Inventory) -> Result<Workspace> {
        let active = self.active()?;
        let selected = if scope.is_empty() && id == 0 {
            active
        } else {
            id
        };
        let draft = selected != 0 && selected != active;
        let mut changes = vec![];
        let state = if draft {
            Some(self.state(scope, selected)?)
        } else if scope.is_empty() {
            self.state(scope, active).ok()
        } else {
            None
        };
        if let Some(state) = state.as_ref().filter(|_| draft) {
            for (p, after) in &state.files {
                let before = match managed(p) {
                    Ok(image) => image,
                    Err(e) => {
                        inv.alerts.push(e);
                        continue;
                    }
                };
                if before != *after {
                    changes.push(
                        Delta {
                            before,
                            after: after.clone(),
                            base: state.base.get(p).cloned(),
                            readers: readers(inv, p),
                        }
                        .view(p),
                    )
                }
            }
            overlay(inv, state);
            if scope.is_empty() && !state.mcp_overrides.is_empty() {
                for (agent_name, servers) in &state.mcp_overrides {
                    let Some(&agent) = mcp::all_agents().iter().find(|a| **a == agent_name.as_str()) else {
                        continue;
                    };
                    let Ok((path, format)) = mcp::config_path(&self.roots, None, agent) else {
                        continue;
                    };
                    let before_text = read(&path).ok().flatten();
                    let mut after_text = before_text.clone().unwrap_or_default();
                    let mut touched = false;
                    for (srv, spec) in servers {
                        if let Ok(next) = mcp::patch_text(Some(&after_text), format, srv, spec.as_ref())
                            && next != after_text
                        {
                            after_text = next;
                            touched = true;
                        }
                        inv.mcps.retain(|m| !(m.agent == agent && m.name == *srv));
                        if let Some(s) = spec {
                            inv.mcps.push(McpEntry::from_spec(
                                srv.clone(),
                                agent,
                                path.clone(),
                                s,
                                None,
                            ));
                        }
                    }
                    if touched && before_text.as_deref() != Some(after_text.as_str()) {
                        let before_img = before_text
                            .map(|t| Image::File(t.into_bytes(), 0o600))
                            .unwrap_or(Image::Missing);
                        let after_img = Image::File(after_text.into_bytes(), 0o600);
                        changes.push(
                            Delta {
                                before: before_img,
                                after: after_img,
                                base: None,
                                readers: vec![agent.into()],
                            }
                            .view(&path),
                        );
                    }
                }
            }
        }
        let mut off_mcps = vec![];
        if let Some(s) = state.as_ref() {
            for (agent, map) in &s.mcp_off {
                for (name, spec) in map {
                    if inv.mcps.iter().any(|m| m.agent == agent && m.name == *name) {
                        continue;
                    }
                    off_mcps.push(OffMcp {
                        name: name.clone(),
                        agent: agent.clone(),
                        transport: spec.transport.clone(),
                        command: spec.command.clone(),
                        url: spec.url.clone(),
                    });
                }
            }
        }
        let off = state
            .iter()
            .flat_map(|s| {
                turned_off(s, |p| match s.files.get(p).filter(|_| draft) {
                    Some(img) => Ok(img.clone()),
                    None => Image::load(p),
                })
            })
            .map(|(id, entries)| {
                let text = match entries.get(&id) {
                    Some(img) => img.text().map(String::from),
                    None => read(&id.join("SKILL.md")).ok().flatten(),
                };
                let (mut name, description, _) =
                    metadata(&text.unwrap_or_default(), "skill", false);
                if name.is_empty() {
                    name = id.file_name().unwrap_or_default().to_string_lossy().into();
                }
                let mut readers = vec![];
                for who in entries.keys().flat_map(|p| inv.readers(p)) {
                    if !readers.contains(&who) {
                        readers.push(who);
                    }
                }
                Off {
                    id,
                    name,
                    description,
                    readers,
                }
            })
            .collect();
        let list = |scope: &str| {
            self
            .db
            .prepare(
                "SELECT id,name,archived,revision,parent FROM profiles WHERE scope=? AND archived<2 ORDER BY id",
            )
            .map_err(error)?
            .query_map([scope], |r| {
                Ok(Profile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    archived: r.get(2)?,
                    revision: r.get(3)?,
                    parent: r.get(4)?,
                })
            })
            .map_err(error)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(error)
        };
        let groups = self.groups(scope, active, if draft { selected } else { 0 })?;
        let storage = self
            .db
            .query_row(
                "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        let active_name = self
            .db
            .query_row("SELECT name FROM profiles WHERE id=?", [active], |r| {
                r.get(0)
            })
            .map_err(error)?;
        Ok(Workspace {
            profiles: list(scope)?,
            personal: list("")?,
            off,
            off_mcps,
            active,
            selected,
            draft,
            changes,
            generation: self.generation()?,
            groups,
            storage,
            active_name,
            recovery: self.pending_operation()?.map(|(_, plan)| {
                plan.changes
                    .keys()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            }),
        })
    }
    fn groups(&self, scope: &str, active: i64, draft: i64) -> Result<Vec<Group>> {
        let rows: Vec<(Group, Option<Vec<u8>>)> = self
            .db
            .prepare(
                "SELECT id,label,detail,time,marks FROM operations WHERE scope=? AND done=1 ORDER BY id DESC LIMIT 50",
            )
            .map_err(error)?
            .query_map([scope], |r| {
                Ok((
                    Group {
                        id: r.get(0)?,
                        label: r.get(1)?,
                        detail: r.get(2)?,
                        time: r.get(3)?,
                        undo: false,
                    },
                    r.get(4)?,
                ))
            })
            .map_err(error)?
            .collect::<std::result::Result<_, _>>()
            .map_err(error)?;
        let state = if draft != 0 {
            Some(self.state(scope, draft)?)
        } else {
            None
        };
        let name = |id: i64| -> Result<String> {
            self.db
                .query_row("SELECT name FROM profiles WHERE id=?", [id], |r| r.get(0))
                .map_err(error)
        };
        let mut now = BTreeMap::new();
        Ok(rows
            .into_iter()
            .enumerate()
            .map(|(i, (mut group, marks))| {
                let marks = marks.and_then(|m| decode::<Marks>(&m).ok());
                if let Some(m) = &marks {
                    if m.from != m.to
                        && let Ok(to) = name(m.to)
                    {
                        (group.label, group.detail) = (format!("Switched to {to}"), String::new());
                    } else if m.draft != 0
                        && let Ok(only) = name(m.draft)
                    {
                        group.label = format!("{} · only in {only}", group.label);
                    }
                }
                group.undo = marks
                    .filter(|m| m.to == active && m.draft == draft)
                    .filter(|m| m.from == m.to || (i == 0 && self.state("", m.from).is_ok()))
                    .is_some_and(|m| {
                        m.after.into_iter().all(|(p, after)| {
                            *now.entry(p).or_insert_with_key(|p| match &state {
                                Some(s) => Some(mark(s.files.get(p).unwrap_or(&Image::Missing))),
                                None => Image::load(p).ok().map(|img| mark(&img)),
                            }) == Some(after)
                        })
                    });
                group
            })
            .collect())
    }
    pub fn manage(&self, req: &Request) -> Result<()> {
        if req.kind == "retry" || req.kind == "keep external" {
            return self.recover(req.kind == "keep external");
        }
        self.guard(req)?;
        if req.kind == "clear history" {
            return self
                .db
                .execute_batch("BEGIN IMMEDIATE; DELETE FROM revisions; DELETE FROM operations; COMMIT; VACUUM;")
                .map_err(error);
        }
        if req.kind == "forget" {
            let path = location(req.paths.first().ok_or("Choose a project")?)?;
            self.db
                .execute("DELETE FROM projects WHERE path=?", [path])
                .map_err(error)?;
            self.db
                .execute("INSERT OR REPLACE INTO hidden_projects(path) VALUES(?)", [path])
                .map_err(error)?;
            return Ok(());
        }
        if req.kind == "show tool" || req.kind == "hide tool" {
            let tool = req.agent.as_str();
            if !mcp::all_agents().contains(&tool) {
                return Err("Choose a tool".into());
            }
            let mut enabled = self.setting_list("enabled_tools")?;
            let mut hidden = self.setting_list("hidden_tools")?;
            if req.kind == "show tool" {
                hidden.retain(|t| t != tool);
                if !enabled.iter().any(|t| t == tool) {
                    enabled.push(tool.to_owned());
                }
            } else {
                enabled.retain(|t| t != tool);
                if !hidden.iter().any(|t| t == tool) {
                    hidden.push(tool.to_owned());
                }
            }
            self.set_setting_list("enabled_tools", &enabled)?;
            self.set_setting_list("hidden_tools", &hidden)?;
            return Ok(());
        }
        let name = req.name.trim();
        if req.kind == "rename" {
            self.check_name(&req.scope, name, req.profile)?;
        }
        let tx = self.db.unchecked_transaction().map_err(error)?;
        let sql = match req.kind.as_str() {
            "rename" => "UPDATE profiles SET name=?3 WHERE scope=?1 AND id=?2",
            "archive" if req.profile != self.active()? => {
                "UPDATE profiles SET archived=1 WHERE scope=?1 AND id=?2 AND ?3 IS NOT NULL"
            }
            "restore profile" => {
                "UPDATE profiles SET archived=0 WHERE scope=?1 AND id=?2 AND archived=1 AND ?3 IS NOT NULL"
            }
            // The row stays, so a new profile never gets the number of a deleted one.
            "delete profile" => {
                "UPDATE profiles SET archived=2,data=NULL,name='deleted '||id WHERE scope=?1 AND id=?2 AND archived=1 AND ?3 IS NOT NULL"
            }
            _ => return Err("Cannot modify the active profile this way".into()),
        };
        if tx
            .execute(sql, params![req.scope, req.profile, name])
            .map_err(error)?
            != 1
        {
            return Err("Unknown profile".into());
        }
        if req.kind == "delete profile" {
            tx.execute(
                "DELETE FROM revisions WHERE scope=?",
                [format!("draft/{}", req.profile)],
            )
            .map_err(error)?;
        }
        tx.execute("UPDATE workspace SET generation=generation+1", [])
            .map_err(error)?;
        tx.commit().map_err(error)
    }
    fn check_name(&self, scope: &str, name: &str, id: i64) -> Result<()> {
        if name.is_empty() || name.len() > 80 {
            return Err("Choose a short name".into());
        }
        let taken = self
            .db
            .prepare("SELECT 1 FROM profiles WHERE scope=? AND name=? AND id<>?")
            .map_err(error)?
            .exists(params![scope, name, id])
            .map_err(error)?;
        if taken {
            return Err(format!("There is already a {name}. Choose another name."));
        }
        Ok(())
    }
    fn guard(&self, req: &Request) -> Result<()> {
        if self.pending_operation()?.is_some() {
            return Err("Recovery required before making changes".into());
        }
        if self.generation()? != req.generation {
            return Err("The workspace changed. Review again.".into());
        }
        Ok(())
    }

    fn build(&self, r: &Request) -> Result<Plan> {
        self.guard(r)?;
        let mut inv = self.discover(&r.scope)?;
        let active = self.active()?;
        let draft = if r.profile == active && r.scope.is_empty() {
            0
        } else {
            r.profile
        };
        let state = if draft != 0 {
            let s = self.state(&r.scope, draft)?;
            overlay(&mut inv, &s);
            Some(s)
        } else {
            None
        };
        let mut plan = Plan {
            kind: r.kind.clone(),
            roots: self.roots.clone(),
            scope: r.scope.clone(),
            from: active,
            to: active,
            draft,
            changes: BTreeMap::new(),
            sources: Files::new(),
            notes: vec![],
            blocks: vec![],
            profile: None,
            name: r.name.trim().to_owned(),
            routes: inv
                .routes
                .iter()
                .map(|(p, ids)| (p.clone(), ids.iter().map(|s| s.to_string()).collect()))
                .collect(),
        };
        let current = |p: &Path| -> Result<Image> {
            match state.as_ref().and_then(|s| s.files.get(p)) {
                Some(img) => Ok(img.clone()),
                None => Image::load(p),
            }
        };
        match r.kind.as_str() {
            "duplicate" => {
                self.check_name(&r.scope, &plan.name, 0)?;
                let (mut files, mut off, mcp_overrides, mcp_off) = state
                    .as_ref()
                    .map(|s| {
                        (
                            s.files.clone(),
                            s.off.clone(),
                            s.mcp_overrides.clone(),
                            s.mcp_off.clone(),
                        )
                    })
                    .unwrap_or_default();
                if state.is_none() {
                    if r.scope.is_empty() {
                        let shelf = turned_off(&self.state("", active)?, Image::load);
                        off = shelf.into_values().flatten().collect();
                        files.extend(off.keys().map(|p| (p.clone(), Image::Missing)));
                    }
                    for (p, item) in &inv.files {
                        if item.in_profiles() {
                            if let Err(e) = check_parents(p) {
                                plan.notes.push(format!("Left out · {e}"));
                                continue;
                            }
                            files.insert(p.clone(), managed(p)?);
                        }
                    }
                }
                for p in &r.paths {
                    let item = inv.files.get(p).ok_or("Unknown skill")?;
                    if item.kind != "skill" || item.path != *p || !item.aliases.is_empty() {
                        return Err(format!(
                            "Shared skills can't go into a profile · {}",
                            p.display()
                        ));
                    }
                    let dir = p.parent().ok_or("Missing skill directory")?;
                    let bundle = Image::load(dir)?;
                    if !matches!(bundle, Image::Folder(..)) {
                        return Err("Only owned folders can be included".into());
                    }
                    files.insert(dir.into(), bundle);
                }
                let mut base = files.clone();
                if !r.starter.is_empty() {
                    if !r.scope.is_empty() || draft != 0 {
                        return Err("Choose a starter from the active personal profile".into());
                    }
                    add_starter(self, &inv, &mut files, r)?;
                    for p in files.keys() {
                        base.entry(p.clone()).or_default();
                    }
                }
                for (p, img) in &files {
                    plan.changes.insert(
                        p.clone(),
                        Delta {
                            before: Image::Missing,
                            after: img.clone(),
                            base: None,
                            readers: readers(&inv, p),
                        },
                    );
                }
                plan.profile = Some(State {
                    roots: self.roots.clone(),
                    project: if r.scope.is_empty() {
                        None
                    } else {
                        let dir = Path::new(&r.scope);
                        Some(
                            dir.ancestors()
                                .find(|p| p.join(".git").exists())
                                .unwrap_or(dir)
                                .into(),
                        )
                    },
                    base,
                    files,
                    off,
                    mcp_overrides,
                    mcp_off,
                });
                plan.notes.push("Stays on this Mac, not encrypted. Settings, passwords and hooks are never included.".into());
            }
            "edit" | "restore" => {
                let key = if draft == 0 {
                    r.scope.clone()
                } else {
                    format!("draft/{draft}")
                };
                if r.kind == "restore" {
                    if r.edits.is_empty() || r.edits.iter().any(|e| e.restore.is_none()) {
                        return Err("Choose saved revisions".into());
                    }
                    for chunk in r.edits.chunks(8) {
                        self.validate(&key, &inv, chunk)?
                    }
                } else {
                    self.validate(&key, &inv, &r.edits)?;
                }
                for edit in &r.edits {
                    // A profile keeps a skill as its whole folder.
                    let folder =
                        draft != 0 && inv.files.get(&edit.path).is_some_and(|i| i.kind == "skill");
                    let p = if folder {
                        edit.path.parent().ok_or("Missing skill directory")?
                    } else {
                        &edit.path
                    };
                    let before = current(p)?;
                    if before.text() != edit.before.as_deref()
                        || matches!(before, Image::Link(_))
                        || folder != matches!(before, Image::Folder(..))
                    {
                        return Err(format!("Changed since opening · {}", p.display()));
                    }
                    let after = edit
                        .after
                        .as_ref()
                        .map_or(Image::Missing, |text| before.with_text(text));
                    if plan
                        .changes
                        .insert(
                            p.into(),
                            Delta {
                                before,
                                after,
                                base: None,
                                readers: readers(&inv, p),
                            },
                        )
                        .is_some()
                    {
                        return Err("Select one revision per path".into());
                    }
                }
                if r.edits.iter().any(|e| e.restore.is_some()) {
                    plan.kind = "restore".into()
                }
            }
            "switch" | "promote" | "import" => {
                let s = state.as_ref().ok_or("Select an inactive profile")?;
                if r.kind == "switch" {
                    if !r.scope.is_empty() {
                        return Err("Project snapshots cannot be activated".into());
                    }
                    plan.to = draft;
                }
                if r.kind != "import" {
                    plan.draft = 0
                }
                for (p, img) in &s.files {
                    if r.kind != "switch" && !r.paths.contains(p) {
                        continue;
                    }
                    let disk = managed(p)?;
                    let (before, after) = if r.kind == "import" {
                        (img.clone(), disk)
                    } else {
                        (disk, img.clone())
                    };
                    plan.changes.insert(
                        p.clone(),
                        Delta {
                            before,
                            after,
                            base: s.base.get(p).cloned(),
                            readers: readers(&inv, p),
                        },
                    );
                }
                if r.kind == "switch" && r.scope.is_empty() {
                    let leaving_existing = self.state("", active)?;
                    let mut agents_to_patch = BTreeMap::<String, BTreeMap<String, Option<McpSpec>>>::new();
                    for (agent, servers) in &s.mcp_overrides {
                        agents_to_patch
                            .entry(agent.clone())
                            .or_default()
                            .extend(servers.iter().map(|(k, v)| (k.clone(), v.clone())));
                    }
                    for (agent, servers) in &leaving_existing.mcp_overrides {
                        let entry = agents_to_patch.entry(agent.clone()).or_default();
                        for (srv, spec) in servers {
                            if !entry.contains_key(srv) {
                                // Only revert entries that were explicitly overridden on leaving if target has no opinion
                                let _ = spec;
                            }
                        }
                    }
                    for (agent_name, servers) in agents_to_patch {
                        let Ok((path, format)) = mcp::config_path(&self.roots, None, &agent_name) else {
                            continue;
                        };
                        let before_img = Image::load(&path)?;
                        let before_text = before_img.text().map(String::from);
                        let mut after_text = before_text.clone().unwrap_or_default();
                        for (srv, spec) in &servers {
                            after_text = mcp::patch_text(Some(&after_text), format, srv, spec.as_ref())?;
                        }
                        let after_img = before_img.with_text(&after_text);
                        if before_img != after_img {
                            plan.changes.insert(
                                path,
                                Delta {
                                    before: before_img,
                                    after: after_img,
                                    base: None,
                                    readers: vec![agent_name],
                                },
                            );
                        }
                    }
                }
            }
            "link instruction" => {
                let source = r.paths.first().ok_or("Select a source instruction")?;
                let src_item = inv
                    .files
                    .get(source)
                    .filter(|i| i.kind == "instruction" && i.text.is_some())
                    .ok_or("Source instruction does not exist yet")?;
                let dest = inv
                    .destinations
                    .get(r.agent.as_str())
                    .ok_or("Choose a target tool")?
                    .clone();
                if dest == *source {
                    return Err("Both tools already read this file".into());
                }
                let before = current(&dest)?;
                if r.agent == "Claude Code" {
                    let ref_path = if !r.scope.is_empty() {
                        source
                            .strip_prefix(Path::new(&r.scope))
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|_| source.display().to_string())
                    } else if let Ok(rel) = source.strip_prefix(&self.roots.home) {
                        format!("~/{}", rel.display())
                    } else {
                        source.display().to_string()
                    };
                    let existing = before.text().unwrap_or_default();
                    let line = format!("@{ref_path}");
                    if existing.lines().any(|l| l.trim() == line) {
                        return Err("Claude Code already imports this file".into());
                    }
                    let next = if existing.trim().is_empty() {
                        format!("{line}\n")
                    } else {
                        format!("{line}\n\n{existing}")
                    };
                    plan.notes.push(format!(
                        "Claude Code imports {} directly — edits stay in sync automatically.",
                        src_item.name
                    ));
                    plan.changes.insert(
                        dest,
                        Delta {
                            before: before.clone(),
                            after: before.with_text(&next),
                            base: None,
                            readers: vec!["Claude Code".into()],
                        },
                    );
                } else {
                    if plan.draft != 0 {
                        return Err("Switch to the active profile to link instruction files, or copy instead.".into());
                    }
                    if before != Image::Missing && !r.replace {
                        plan.blocks.push(format!(
                            "{} already has instructions. Replace it with a link or keep them separate.",
                            r.agent
                        ));
                    }
                    if source.canonicalize().map_err(error)? != *source {
                        return Err("Source file is itself a link. Link from the real file instead.".into());
                    }
                    plan.notes.push(format!(
                        "One shared file · {} and {} read the same instructions. Undo removes only the link.",
                        src_item.readers.join(", "),
                        r.agent
                    ));
                    plan.changes.insert(
                        dest,
                        Delta {
                            before,
                            after: Image::Link(source.clone()),
                            base: None,
                            readers: vec![r.agent.clone()],
                        },
                    );
                }
            }
            "mcp save" | "mcp off" | "mcp on" | "mcp copy" | "mcp remove" => {
                let project_dir = (!r.scope.is_empty()).then(|| Path::new(&r.scope));
                let srv = r.name.trim();
                mcp::validate_name(srv)?;
                let mut target_agents: Vec<String> = if !r.agents.is_empty() {
                    r.agents.clone()
                } else if !r.agent.is_empty() {
                    vec![r.agent.clone()]
                } else {
                    return Err("Choose at least one tool".into());
                };
                target_agents.sort();
                target_agents.dedup();

                let mut active_state = if draft != 0 {
                    Some(state.clone().ok_or("Missing draft")?)
                } else if r.scope.is_empty() {
                    Some(self.state("", active)?)
                } else {
                    None
                };

                let resolve_current_spec = |agent: &str, path: &Path, fmt: mcp::Format, st: Option<&State>| -> Result<Option<McpSpec>> {
                    if draft != 0
                        && let Some(s) = st
                        && let Some(ovr) = s.mcp_overrides.get(agent).and_then(|m| m.get(srv))
                    {
                        return Ok(ovr.clone());
                    }
                    Ok(mcp::read_servers(path, fmt)?.remove(srv))
                };

                for agent in &target_agents {
                    let (path, fmt) = mcp::config_path(&self.roots, project_dir, agent)?;
                    let before_img = Image::load(&path)?;
                    let mut base_text = before_img.text().map(String::from).unwrap_or_default();
                    if draft != 0
                        && let Some(s) = active_state.as_ref()
                        && let Some(ovrs) = s.mcp_overrides.get(agent)
                    {
                        for (k, v) in ovrs {
                            base_text = mcp::patch_text(Some(&base_text), fmt, k, v.as_ref())?;
                        }
                    }
                    let existing_spec = resolve_current_spec(agent, &path, fmt, active_state.as_ref())?;

                    let next_spec: Option<McpSpec> = match r.kind.as_str() {
                        "mcp save" => {
                            let mut incoming = r.mcp.clone().ok_or("Missing MCP configuration")?.normalized()?;
                            if let Some(prev) = &existing_spec {
                                // Preserve existing env values for keys the user left blank or unchanged.
                                for (k, v) in &prev.env {
                                    if !r.remove_env.contains(k)
                                        && incoming.env.get(k).is_none_or(|val| val.is_empty())
                                    {
                                        incoming.env.insert(k.clone(), v.clone());
                                    }
                                }
                            }
                            incoming.env.retain(|k, _| !r.remove_env.contains(k));
                            Some(incoming)
                        }
                        "mcp copy" => {
                            let src_agent = if r.source_agent.is_empty() {
                                return Err("Choose a source tool".into());
                            } else {
                                r.source_agent.as_str()
                            };
                            let (src_path, src_fmt) = mcp::config_path(&self.roots, project_dir, src_agent)?;
                            let src_spec = resolve_current_spec(src_agent, &src_path, src_fmt, active_state.as_ref())?
                                .ok_or("Source MCP server not found")?;
                            if existing_spec.is_some() && !r.replace {
                                plan.blocks.push(format!(
                                    "{agent} already has \"{srv}\". Replace it or choose another tool."
                                ));
                            }
                            if !src_spec.env.is_empty() {
                                plan.notes.push(format!(
                                    "Copies {} environment {} from {src_agent} into {agent}.",
                                    src_spec.env.len(),
                                    if src_spec.env.len() == 1 { "variable" } else { "variables" }
                                ));
                            }
                            Some(src_spec)
                        }
                        "mcp off" => {
                            let cur = existing_spec.clone().ok_or("This MCP server is not configured here")?;
                            if let Some(s) = active_state.as_mut() {
                                s.mcp_off
                                    .entry(agent.clone())
                                    .or_default()
                                    .insert(srv.to_owned(), cur);
                            }
                            None
                        }
                        "mcp on" => {
                            if let Some(mut cur) = existing_spec.clone() {
                                cur.enabled = true;
                                Some(cur)
                            } else if let Some(saved) = active_state
                                .as_ref()
                                .and_then(|s| s.mcp_off.get(agent))
                                .and_then(|m| m.get(srv))
                                .cloned()
                            {
                                Some(McpSpec { enabled: true, ..saved })
                            } else {
                                return Err("No saved MCP server to turn back on".into());
                            }
                        }
                        "mcp remove" => {
                            if existing_spec.is_none() {
                                return Err("This MCP server is not configured here".into());
                            }
                            None
                        }
                        _ => unreachable!(),
                    };

                    let after_text = mcp::patch_text(Some(&base_text), fmt, srv, next_spec.as_ref())?;
                    let before_for_delta = if draft != 0 {
                        if base_text.is_empty() {
                            Image::Missing
                        } else {
                            Image::File(base_text.into_bytes(), 0o600)
                        }
                    } else {
                        before_img.clone()
                    };
                    let after_img = before_for_delta.with_text(&after_text);
                    if let Some(s) = active_state.as_mut() {
                        if draft != 0 {
                            s.mcp_overrides
                                .entry(agent.clone())
                                .or_default()
                                .insert(srv.to_owned(), next_spec.clone());
                        }
                        if next_spec.is_some()
                            && let Some(m) = s.mcp_off.get_mut(agent)
                        {
                            m.remove(srv);
                        }
                    }
                    if before_for_delta != after_img {
                        plan.changes.insert(
                            path,
                            Delta {
                                before: before_for_delta,
                                after: after_img,
                                base: None,
                                readers: vec![agent.clone()],
                            },
                        );
                    }
                }
                if let Some(s) = active_state {
                    plan.profile = Some(s);
                }
            }
            "skill off" => {
                if !r.scope.is_empty() {
                    return Err("Only personal skills can be turned off".into());
                }
                for p in &r.paths {
                    let item = inv
                        .files
                        .get(p)
                        .filter(|i| i.kind == "skill")
                        .ok_or("Select a discovered skill")?;
                    let before = plan.changes.len();
                    for dir in [&item.path]
                        .into_iter()
                        .chain(&item.aliases)
                        .filter_map(|p| p.parent())
                    {
                        // Seen through a linked parent folder, so it goes away with the real one.
                        if dir.parent().is_none_or(|d| check_parents(d).is_err()) {
                            continue;
                        }
                        let img = current(dir)?;
                        if img != Image::Missing {
                            plan.changes.insert(
                                dir.into(),
                                Delta {
                                    before: img,
                                    after: Image::Missing,
                                    base: None,
                                    readers: readers(&inv, dir),
                                },
                            );
                        }
                    }
                    if plan.changes.len() == before {
                        return Err(format!(
                            "{} lives outside the folders shown here",
                            item.name
                        ));
                    }
                }
            }
            "skill on" => {
                if !r.scope.is_empty() {
                    return Err("Only personal skills can be turned on".into());
                }
                let shelf = match &state {
                    Some(s) => turned_off(s, current),
                    None => turned_off(&self.state("", active)?, current),
                };
                for id in &r.paths {
                    let entries = shelf.get(id).ok_or("This skill is not turned off here")?;
                    if !entries.contains_key(id) && !id.is_dir() {
                        return Err(format!("Its folder is gone · {}", id.display()));
                    }
                    for (p, img) in entries {
                        plan.changes.insert(
                            p.clone(),
                            Delta {
                                before: Image::Missing,
                                after: img.clone(),
                                base: None,
                                readers: readers(&inv, p),
                            },
                        );
                    }
                }
            }
            "copy" => {
                let mut sources = self.discover(&r.scope)?;
                let origin = if r.source != 0 && r.source != active {
                    let snapshot = self.state(&r.scope, r.source)?;
                    overlay(&mut sources, &snapshot);
                    Some(snapshot)
                } else {
                    None
                };
                crate::transfer::prepare(
                    self,
                    r,
                    &sources,
                    &mut plan,
                    &current,
                    origin.as_ref().map(|s| &s.files),
                )?;
            }
            "undo" => {
                let data: Vec<u8> = self
                    .db
                    .query_row(
                        "SELECT body FROM operations WHERE id=? AND scope=? AND done=1",
                        params![r.id, r.scope],
                        |row| row.get(0),
                    )
                    .map_err(error)?;
                let prior: Plan = decode(&data)?;
                if prior.roots != self.roots || prior.to != active || prior.draft != draft {
                    return Err("Return to the original profile before undo".into());
                }
                plan.to = prior.from;
                if plan.from != plan.to {
                    let target = self.state("", plan.to)?;
                    for (path, img) in target.files {
                        let restored = match prior.changes.get(&path) {
                            Some(d) => d.before.clone(),
                            None => managed(&path)?,
                        };
                        if img != restored {
                            return Err(format!(
                                "Profile changed since the switch. Compare it again · {}",
                                path.display()
                            ));
                        }
                    }
                }
                for (p, d) in prior.changes {
                    if current(&p)? != d.after {
                        return Err(format!("Changed since this operation · {}", p.display()));
                    }
                    plan.changes.insert(
                        p,
                        Delta {
                            before: d.after,
                            after: d.before,
                            base: None,
                            readers: d.readers,
                        },
                    );
                }
            }
            _ => return Err("Unknown operation".into()),
        }
        if r.kind != "duplicate" {
            if plan.to != plan.from {
                let mut leaving = self.state("", active)?;
                for p in leaving
                    .files
                    .keys()
                    .chain(plan.changes.keys().filter(|p| {
                        !mcp::all_agents().iter().any(|a| {
                            mcp::config_path(&self.roots, None, a)
                                .is_ok_and(|(mp, _)| mp == **p)
                        })
                    }))
                    .chain(
                        inv.files
                            .iter()
                            .filter(|(_, v)| v.in_profiles())
                            .map(|(p, _)| p),
                    )
                    .cloned()
                    .collect::<Vec<_>>()
                {
                    let disk = managed(&p)?;
                    leaving.files.insert(p, disk);
                }
                leaving.base = leaving.files.clone();
                // Record reverse MCP overrides for any MCP servers that target profile changes
                if let Some(target_s) = state.as_ref() {
                    for (agent, servers) in &target_s.mcp_overrides {
                        let Ok((path, fmt)) = mcp::config_path(&self.roots, None, agent) else {
                            continue;
                        };
                        let live_map = mcp::read_servers(&path, fmt).unwrap_or_default();
                        let rev = leaving.mcp_overrides.entry(agent.clone()).or_default();
                        for srv in servers.keys() {
                            rev.insert(srv.clone(), live_map.get(srv).cloned());
                        }
                    }
                }
                plan.profile = Some(leaving);
            }
            plan.changes.retain(|_, d| d.before != d.after);
            let shelf: Files = plan
                .changes
                .iter()
                .filter(|(p, d)| r.kind != "undo" && d.gone(p))
                .map(|(p, d)| (p.clone(), d.before.clone()))
                .collect();
            if !r.kind.starts_with("mcp ") {
                if plan.draft != 0 {
                    let mut s = state.ok_or("Missing draft")?;
                    for (p, d) in &plan.changes {
                        if r.kind.starts_with("skill ") {
                            s.base.insert(p.clone(), d.after.clone());
                        } else if !s.files.contains_key(p) {
                            s.base.insert(p.clone(), Image::load(p)?);
                        }
                        s.files.insert(p.clone(), d.after.clone());
                    }
                    s.off.extend(shelf);
                    plan.profile = Some(s);
                } else if plan.to == plan.from && r.scope.is_empty() && !shelf.is_empty() {
                    let mut s = self.state("", active)?;
                    s.off.extend(shelf);
                    plan.profile = Some(s);
                }
            }
        }
        let bytes = plan
            .changes
            .values()
            .map(|d| d.after.size() + d.before.size())
            .sum::<u64>();
        if bytes > 64 * 1024 * 1024 {
            return Err("Review smaller groups · 64 MiB limit".into());
        }
        if let Some(path) = self.db.path().filter(|s| !s.is_empty()) {
            let stored = plan.profile.as_ref().map_or(0, |s| {
                s.files
                    .values()
                    .chain(s.base.values())
                    .map(Image::size)
                    .sum::<u64>()
            });
            space(Path::new(path), (stored + bytes) * 8)?
        }
        for (p, d) in &plan.changes {
            if r.kind == "duplicate" || plan.draft != 0 {
                continue;
            }
            space(p.parent().ok_or("Invalid location")?, bytes)?;
            if matches!(d.before, Image::Link(_)) {
                if r.kind != "undo" && d.after != Image::Missing {
                    return Err(format!("Refusing to overwrite a link · {}", p.display()));
                }
            } else {
                check_parents(p)?;
            }
            if matches!(d.after, Image::Link(_))
                && !matches!(r.kind.as_str(), "copy" | "undo" | "link instruction")
                && d.before != Image::Missing
            {
                return Err("Cannot activate an unverified link".into());
            }
            if Image::load(p)? != d.before {
                return Err(format!("Disk changed · {}", p.display()));
            }
        }
        Ok(plan)
    }
    pub fn preview(&self, req: Request) -> Result<Preview> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let plan = self.build(&req)?;
        let changes: Vec<_> = plan.changes.iter().map(|(p, d)| d.view(p)).collect();
        let blocked = (!req.replace && changes.iter().any(|c| c.conflict))
            || !plan.blocks.is_empty()
            || (changes.is_empty() && plan.from == plan.to && req.kind != "duplicate");
        let preview = Preview {
            token,
            changes,
            notes: plan.notes.clone(),
            blocks: plan.blocks.clone(),
            draft: plan.draft,
            blocked,
        };
        self.pending.replace(Some(Pending { token, req, plan }));
        Ok(preview)
    }
    /// Returns the save to undo, or 0 when nothing in a file or draft changed.
    pub fn confirm(&self, token: u32) -> Result<i64> {
        let pending = self
            .pending
            .take()
            .filter(|p| p.token == token)
            .ok_or("Preview expired. Review again.")?;
        let plan = self.build(&pending.req)?;
        if plan != pending.plan
            || !plan.blocks.is_empty()
            || (!pending.req.replace && plan.changes.iter().any(|(p, d)| d.view(p).conflict))
        {
            return Err("Preview changed or unresolved. Review again.".into());
        }
        if plan.kind == "duplicate" {
            let tx = self.db.unchecked_transaction().map_err(error)?;
            let parent = if plan.draft != 0 {
                Some(plan.draft)
            } else if plan.scope.is_empty() {
                Some(plan.from)
            } else {
                None
            };
            tx.execute(
                "INSERT INTO profiles(scope,name,parent,data) VALUES(?,?,?,?)",
                params![
                    plan.scope,
                    plan.name,
                    parent,
                    plan.profile.as_ref().ok_or("Missing snapshot")?.stored()?
                ],
            )
            .map_err(error)?;
            tx.execute("UPDATE workspace SET generation=generation+1", [])
                .map_err(error)?;
            return tx.commit().map(|_| 0).map_err(error);
        }
        if plan.changes.is_empty() && plan.from == plan.to {
            return Err("No changes to save".into());
        }
        let id = self.journal(&plan)?;
        let result = (|| {
            if plan.draft == 0 {
                for (i, (p, d)) in plan.changes.iter().enumerate() {
                    self.start_replacement(id, i + 1)?;
                    replace(p, &d.before, &d.after)?;
                }
                for (p, d) in &plan.changes {
                    if Image::load(p)? != d.after {
                        return Err(format!("Verification failed · {}", p.display()));
                    }
                }
            }
            let tx = self.db.unchecked_transaction().map_err(error)?;
            if let Some(s) = &plan.profile {
                self.save_state(
                    if plan.draft == 0 {
                        plan.from
                    } else {
                        plan.draft
                    },
                    s,
                )?;
            }
            if plan.draft == 0
                && plan.scope.is_empty()
                && (plan.to != plan.from || plan.kind.starts_with("skill "))
            {
                self.settle_others(&plan)?;
            }
            let key = if plan.draft == 0 {
                plan.scope.clone()
            } else {
                format!("draft/{}", plan.draft)
            };
            for (p, d) in &plan.changes {
                if matches!(d.before, Image::Link(_)) || matches!(d.after, Image::Link(_)) {
                    continue;
                }
                let p = if is_skill(p) { &p.join("SKILL.md") } else { p };
                let path = location(p)?;
                self.observe(&key, path, &d.before.text().map(String::from), true)?;
                self.record(
                    &key,
                    path,
                    &d.after.text().map(String::from),
                    Some(plan.to),
                    if plan.kind == "restore" {
                        "Restored"
                    } else {
                        "Tackroom"
                    },
                )?;
            }
            if plan.draft == 0 && plan.scope.is_empty() {
                tx.execute(
                    "UPDATE profiles SET revision=revision+1 WHERE id=?",
                    [plan.to],
                )
                .map_err(error)?;
            }
            tx.execute("UPDATE operations SET done=1 WHERE id=?", [id])
                .map_err(error)?;
            tx.execute(
                "UPDATE workspace SET active=?,generation=generation+1",
                [plan.to],
            )
            .map_err(error)?;
            tx.commit().map_err(error)
        })();
        if result.is_err() {
            self.recover(false)?;
        }
        result.map(|_| id)
    }
    /// A profile follows the live files it never changed. Before those change because another
    /// profile is used, it keeps what it was following.
    fn settle_others(&self, plan: &Plan) -> Result<()> {
        let rows: Vec<(i64, Vec<u8>)> = self
            .db
            .prepare("SELECT id,data FROM profiles WHERE scope='' AND data IS NOT NULL AND id<>?")
            .map_err(error)?
            .query_map([plan.from], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(error)?
            .collect::<std::result::Result<_, _>>()
            .map_err(error)?;
        for (id, data) in rows {
            let mut s = State::load(&data)?;
            if s.roots != self.roots {
                continue;
            }
            let old = s.clone();
            for (p, d) in &plan.changes {
                if id == plan.to {
                    if d.gone(p) {
                        s.off.insert(p.clone(), d.before.clone());
                    }
                } else if !s.files.contains_key(p) {
                    s.files.insert(p.clone(), d.before.clone());
                    s.base.insert(p.clone(), d.before.clone());
                }
            }
            if s != old {
                self.save_state(id, &s)?;
            }
        }
        Ok(())
    }
    pub fn journal(&self, plan: &Plan) -> Result<i64> {
        self.db
            .execute(
                "INSERT INTO operations(scope,label,detail,marks,body) VALUES(?,?,?,?,?)",
                params![
                    plan.scope,
                    plan.label(),
                    plan.detail(),
                    encode(&plan.marks())?,
                    encode(plan)?
                ],
            )
            .map_err(error)?;
        Ok(self.db.last_insert_rowid())
    }
    pub fn start_replacement(&self, id: i64, count: usize) -> Result<()> {
        self.db
            .execute(
                "UPDATE operations SET started=? WHERE id=? AND done=0",
                params![count, id],
            )
            .map_err(error)?;
        Ok(())
    }
    fn pending_operation(&self) -> Result<Option<(i64, Plan)>> {
        let row: Option<(i64, Vec<u8>, usize)> = self
            .db
            .query_row(
                "SELECT id,body,started FROM operations WHERE done=0",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(error)?;
        row.map(|(id, body, started)| {
            let mut plan: Plan = decode(&body)?;
            while plan.changes.len() > started {
                plan.changes.pop_last();
            }
            Ok((id, plan))
        })
        .transpose()
    }
    pub fn recover(&self, keep: bool) -> Result<()> {
        if let Some((id, plan)) = self.pending_operation()? {
            if plan.roots != self.roots {
                return Err("Restore original configuration roots to recover".into());
            }
            if plan.draft == 0 {
                for (p, d) in plan.changes.iter().rev() {
                    let now = Image::load(p)?;
                    if now == d.before {
                        continue;
                    }
                    if now == d.after {
                        replace(p, &now, &d.before)?;
                    } else if !keep {
                        return Err(format!("Unfamiliar contents preserved · {}", p.display()));
                    }
                }
            }
            self.db
                .execute("UPDATE operations SET done=-1 WHERE id=?", [id])
                .map_err(error)?;
        }
        Ok(())
    }
}

impl Store {
    pub fn stable_link(&self, p: &Path) -> Result<bool> {
        let mut stmt = self
            .db
            .prepare("SELECT data FROM profiles WHERE data IS NOT NULL")
            .map_err(error)?;
        for row in stmt
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .map_err(error)?
        {
            let s = State::load(&row.map_err(error)?)?;
            if s.files.contains_key(p) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn profile_mcp_overrides(&self, id: i64) -> Result<McpOverrides> {
        Ok(self.state("", id).map(|s| s.mcp_overrides).unwrap_or_default())
    }

    pub fn import_draft(
        &self,
        raw_name: &str,
        instructions: BTreeMap<String, String>,
        styles: BTreeMap<String, String>,
        skills: BTreeMap<String, BTreeMap<String, String>>,
        mcp_overrides: McpOverrides,
    ) -> Result<i64> {
        let inv = self.discover("")?;
        let active = self.active()?;
        let mut name = raw_name.trim().to_owned();
        if name.is_empty() {
            name = "Imported".into();
        }
        let base_name = name.clone();
        let mut n = 2;
        while self.check_name("", &name, 0).is_err() {
            name = format!("{base_name} {n}");
            n += 1;
        }
        let mut files = Files::new();
        for (p, item) in &inv.files {
            if item.in_profiles() && check_parents(p).is_ok() {
                files.insert(p.clone(), managed(p)?);
            }
        }
        let mut base = files.clone();
        for (agent, text) in instructions {
            if let Some(dest) = inv.destinations.get(agent.as_str()) {
                let img = files
                    .get(dest)
                    .cloned()
                    .unwrap_or(Image::Missing)
                    .with_text(&text);
                files.insert(dest.clone(), img);
                base.entry(dest.clone()).or_default();
            }
        }
        for (file, text) in styles {
            if file.ends_with(".md") && !file.contains(['/', '\\']) && !file.starts_with('.') {
                let p = inv.styles.join(file);
                files.insert(p.clone(), Image::File(text.into_bytes(), 0o600));
                base.entry(p).or_default();
            }
        }
        let skill_roots = [
            self.roots.real(self.roots.claude.join("skills")),
            self.roots.real(self.roots.home.join(".agents/skills")),
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
        for (slug, entries) in skills {
            if slug.is_empty() || slug.contains(['/', '\\']) || slug.starts_with('.') {
                continue;
            }
            let mut tree = BTreeMap::new();
            for (rel, text) in entries {
                if rel.contains("..") || rel.starts_with('/') {
                    continue;
                }
                insert_nested(&mut tree, &rel, text.into_bytes());
            }
            if !tree.contains_key("SKILL.md") {
                continue;
            }
            let folder = Image::Folder(tree, 0o700);
            for root in &skill_roots {
                let dest = root.join(&slug);
                if !files.contains_key(&dest) && Image::load(&dest)? == Image::Missing {
                    files.insert(dest.clone(), folder.clone());
                    base.entry(dest).or_default();
                }
            }
        }
        let state = State {
            roots: self.roots.clone(),
            project: None,
            base,
            files,
            off: Files::new(),
            mcp_overrides,
            mcp_off: BTreeMap::new(),
        };
        let tx = self.db.unchecked_transaction().map_err(error)?;
        tx.execute(
            "INSERT INTO profiles(scope,name,parent,data) VALUES('',?,?,?)",
            params![name, active, state.stored()?],
        )
        .map_err(error)?;
        let id = tx.last_insert_rowid();
        tx.execute("UPDATE workspace SET generation=generation+1", [])
            .map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(id)
    }
}

fn insert_nested(tree: &mut BTreeMap<String, Image>, rel: &str, bytes: Vec<u8>) {
    if let Some((head, tail)) = rel.split_once('/') {
        let entry = tree
            .entry(head.to_owned())
            .or_insert_with(|| Image::Folder(BTreeMap::new(), 0o700));
        if let Image::Folder(sub, _) = entry {
            insert_nested(sub, tail, bytes);
        }
    } else {
        tree.insert(rel.to_owned(), Image::File(bytes, 0o600));
    }
}
