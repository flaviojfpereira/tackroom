use crate::{
    bundle::{Image, replace, space},
    discovery::{Inventory, Item, Roots, metadata},
    store::{Edit, Store, check_parents, error, location},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};
type Result<T> = std::result::Result<T, String>;
type Files = BTreeMap<PathBuf, Image>;
const AGENTS: [&str; 4] = ["Claude Code", "Codex", "Antigravity", "Copilot"];

pub fn migrate(db: &Connection) -> Result<()> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(error)?;
    if version == 2 {
        return Ok(());
    }
    if version != 0 {
        return Err("Unsupported Relay database version".into());
    }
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
}
impl State {
    fn map_paths(&mut self, storing: bool) -> Result<()> {
        let bindings = [
            ("project", self.project.as_ref()),
            ("claude", Some(&self.roots.claude)),
            ("codex", Some(&self.roots.codex)),
            ("home", Some(&self.roots.home)),
        ];
        for files in [&mut self.files, &mut self.base] {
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
    name: String,
    archived: bool,
    revision: i64,
    parent: Option<i64>,
}
#[derive(Serialize)]
struct Group {
    id: i64,
    label: String,
    time: i64,
}
#[derive(Serialize)]
pub struct Workspace {
    pub profiles: Vec<Profile>,
    pub active: i64,
    pub selected: i64,
    pub draft: bool,
    pub generation: i64,
    pub changes: Vec<Change>,
    pub recovery: Option<String>,
    groups: Vec<Group>,
    storage: i64,
    active_name: String,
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
    pub scope: String,
    pub profile: i64,
    pub source: i64,
    pub generation: i64,
    pub name: String,
    pub agent: String,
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
    pub sources: Files,
    #[serde(skip)]
    profile: Option<State>,
    #[serde(skip)]
    routes: BTreeMap<PathBuf, Vec<String>>,
    name: String,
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
    pub draft: i64,
    pub blocked: bool,
}

fn encode(v: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(error)
}
fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(error)
}

fn managed(p: &Path) -> Result<Image> {
    let skill = p.parent().is_some_and(|d| d.ends_with("skills"));
    check_parents(p)?;
    let img = Image::load(p)?;
    match &img {
        Image::Missing => (),
        Image::File(bytes, _)
            if !skill
                && bytes.len() <= crate::discovery::MAX_BYTES as usize
                && img.text().is_some() => {}
        Image::Folder(_, _) if skill && img.text().is_some() => (),
        _ => {
            return Err(format!(
                "Managed destination changed type or is unreadable · {}",
                p.display()
            ));
        }
    }
    Ok(img)
}
fn readers(inv: &Inventory, p: &Path) -> Vec<String> {
    if p.parent() == Some(&inv.styles) {
        return vec![AGENTS[0].into()];
    }
    if let Some(item) = inv
        .files
        .get(p)
        .or_else(|| inv.files.get(&p.join("SKILL.md")))
    {
        return item.readers.iter().map(|s| s.to_string()).collect();
    }
    let dir = p.parent().unwrap_or(p);
    if dir == inv.styles.parent().unwrap_or(&inv.styles).join("skills")
        && inv.styles.ends_with(".claude/output-styles")
        && inv
            .destinations
            .values()
            .any(|d| d.ends_with(".github/copilot-instructions.md"))
    {
        return vec![AGENTS[0].into(), AGENTS[3].into()];
    }
    if dir.ends_with(".agents/skills") {
        return AGENTS[1..].iter().map(|s| s.to_string()).collect();
    }
    let n = if dir.ends_with(".copilot/skills")
        || dir.ends_with(".github/skills")
        || dir.ends_with(".copilot/instructions")
    {
        3
    } else if dir.ends_with("config/skills") || dir.ends_with("config/rules") {
        2
    } else if p.ends_with("AGENTS.md") || p.ends_with("AGENTS.override.md") {
        1
    } else {
        0
    };
    vec![AGENTS[n].into()]
}
fn overlay(inv: &mut Inventory, state: &State) {
    for (path, img) in &state.files {
        let skill = path.parent().is_some_and(|dir| dir.ends_with("skills"));
        let p = if skill {
            path.join("SKILL.md")
        } else {
            path.clone()
        };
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
        let (mut name, description, warning) = metadata(
            text.as_deref().unwrap_or_default(),
            kind,
            path.ends_with("config/rules")
                || path.parent().is_some_and(|d| d.ends_with("config/rules")),
        );
        if name.is_empty() {
            name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
        }
        let ids = if state.roots.codex.join("skills") == path.parent().unwrap_or(path) {
            vec![AGENTS[1].into()]
        } else {
            readers(inv, path)
        };
        let roles = AGENTS
            .into_iter()
            .filter(|r| ids.iter().any(|s| s == r))
            .collect::<Vec<_>>();
        inv.routes.insert(p.clone(), roles.clone());
        inv.files.insert(
            p.clone(),
            Item {
                path: p,
                aliases: vec![],
                readers: roles,
                kind,
                name,
                description,
                text,
                warning,
                locked: skill,
                modified: 0,
            },
        );
    }
    for (p, item) in &mut inv.files {
        if !item.locked && !state.files.contains_key(p) {
            item.locked = true;
            item.warning = Some("Outside this snapshot · promote from disk to include".into());
        }
    }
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
            }
        };
        if s.roots != self.roots {
            return Err("Configuration roots changed. Restore the original home, CLAUDE_CONFIG_DIR and CODEX_HOME or make a fresh snapshot.".into());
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
        if draft {
            let state = self.state(scope, selected)?;
            for (p, after) in &state.files {
                let before = managed(p)?;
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
            overlay(inv, &state);
        }
        let profiles = self
            .db
            .prepare(
                "SELECT id,name,archived,revision,parent FROM profiles WHERE scope=? ORDER BY id",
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
            .collect::<std::result::Result<_, _>>()
            .map_err(error)?;
        let groups = self
            .db
            .prepare(
                "SELECT id,label,time FROM operations WHERE scope=? AND done=1 ORDER BY id DESC",
            )
            .map_err(error)?
            .query_map([scope], |r| {
                Ok(Group {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    time: r.get(2)?,
                })
            })
            .map_err(error)?
            .collect::<std::result::Result<_, _>>()
            .map_err(error)?;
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
            profiles,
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
    pub fn manage(&self, req: &Request) -> Result<()> {
        if req.kind == "retry" || req.kind == "keep external" {
            return self.recover(req.kind == "keep external");
        }
        self.guard(req)?;
        let name = req.name.trim();
        if req.kind == "rename" && (name.is_empty() || name.len() > 80) {
            return Err("Choose a short profile name".into());
        }
        let tx = self.db.unchecked_transaction().map_err(error)?;
        let sql = match req.kind.as_str() {
            "rename" => "UPDATE profiles SET name=?3 WHERE scope=?1 AND id=?2",
            "archive" if req.profile != self.active()? => {
                "UPDATE profiles SET archived=1 WHERE scope=?1 AND id=?2 AND ?3 IS NOT NULL"
            }
            "restore profile" => {
                "UPDATE profiles SET archived=0 WHERE scope=?1 AND id=?2 AND ?3 IS NOT NULL"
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
        tx.execute("UPDATE workspace SET generation=generation+1", [])
            .map_err(error)?;
        tx.commit().map_err(error)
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
            profile: None,
            name: r.name.trim().to_owned(),
            routes: inv
                .routes
                .iter()
                .map(|(p, ids)| (p.clone(), ids.iter().map(|s| s.to_string()).collect()))
                .collect(),
        };
        let current = |p: &Path| -> Result<Image> {
            if let Some(s) = &state {
                return Ok(s.files.get(p).cloned().unwrap_or_default());
            }
            Image::load(p)
        };
        match r.kind.as_str() {
            "duplicate" => {
                if plan.name.is_empty() || plan.name.len() > 80 {
                    return Err("Choose a short profile name".into());
                }
                let mut files = state.as_ref().map(|s| s.files.clone()).unwrap_or_default();
                if state.is_none() {
                    for (p, item) in &inv.files {
                        if !item.locked {
                            if let Err(e) = check_parents(p) {
                                plan.notes.push(format!("Excluded · {e}"));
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
                            "Shared or external skill excluded · {}",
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
                    base: files.clone(),
                    files,
                });
                plan.notes.push("Local snapshot only. Credentials, settings, hooks, caches and unselected skills are excluded. Local storage is not encrypted.".into());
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
                    for chunk in r.edits.chunks(4) {
                        self.validate(&key, &inv, chunk)?
                    }
                } else {
                    self.validate(&key, &inv, &r.edits)?;
                }
                for edit in &r.edits {
                    let p = &edit.path;
                    let before = current(p)?;
                    if before.text() != edit.before.as_deref()
                        || !matches!(before, Image::File(..) | Image::Missing)
                    {
                        return Err(format!("Changed since opening · {}", p.display()));
                    }
                    let mode = if let Image::File(_, m) = &before {
                        *m
                    } else {
                        0o600
                    };
                    let after = edit.after.as_ref().map_or(Image::Missing, |text| {
                        Image::File(text.as_bytes().to_vec(), mode)
                    });
                    if plan
                        .changes
                        .insert(
                            p.clone(),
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
                    .chain(plan.changes.keys())
                    .chain(inv.files.iter().filter(|(_, v)| !v.locked).map(|(p, _)| p))
                    .cloned()
                    .collect::<Vec<_>>()
                {
                    let disk = managed(&p)?;
                    leaving.files.insert(p, disk);
                }
                leaving.base = leaving.files.clone();
                plan.profile = Some(leaving);
            }
            plan.changes.retain(|_, d| d.before != d.after);
            if plan.draft != 0 {
                let mut s = state.ok_or("Missing draft")?;
                for (p, d) in &plan.changes {
                    if !s.files.contains_key(p) {
                        s.base.insert(p.clone(), Image::load(p)?);
                    }
                    s.files.insert(p.clone(), d.after.clone());
                }
                plan.profile = Some(s);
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
                if r.kind != "undo" {
                    return Err(format!("Refusing to overwrite a link · {}", p.display()));
                }
            } else {
                check_parents(p)?;
            }
            if matches!(d.after, Image::Link(_)) && !matches!(r.kind.as_str(), "copy" | "undo") {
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
            || plan.notes.iter().any(|n| n.starts_with("Blocked"))
            || (changes.is_empty() && plan.from == plan.to && req.kind != "duplicate");
        let preview = Preview {
            token,
            changes,
            notes: plan.notes.clone(),
            draft: plan.draft,
            blocked,
        };
        self.pending.replace(Some(Pending { token, req, plan }));
        Ok(preview)
    }
    pub fn confirm(&self, token: u32) -> Result<()> {
        let pending = self
            .pending
            .take()
            .filter(|p| p.token == token)
            .ok_or("Preview expired. Review again.")?;
        let plan = self.build(&pending.req)?;
        if plan != pending.plan
            || plan.notes.iter().any(|n| n.starts_with("Blocked"))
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
            return tx.commit().map_err(error);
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
            let key = if plan.draft == 0 {
                plan.scope.clone()
            } else {
                format!("draft/{}", plan.draft)
            };
            for (p, d) in &plan.changes {
                if matches!(d.before, Image::Folder(..) | Image::Link(_))
                    || matches!(d.after, Image::Folder(..) | Image::Link(_))
                {
                    continue;
                }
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
                        "Relay"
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
        result
    }
    pub fn journal(&self, plan: &Plan) -> Result<i64> {
        let label = format!(
            "{} · {} destination{}{}",
            plan.kind,
            plan.changes.len(),
            if plan.changes.len() == 1 { "" } else { "s" },
            if plan.draft != 0 { " · draft" } else { "" }
        );
        self.db
            .execute(
                "INSERT INTO operations(scope,label,body) VALUES(?,?,?)",
                params![plan.scope, label, encode(plan)?],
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
}
