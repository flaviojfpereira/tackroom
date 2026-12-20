use crate::discovery::{Inventory, MAX_BYTES, Roots, metadata, modular};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::profiles::{Pending, Workspace};
pub struct Store {
    pub pending: RefCell<Option<Pending>>,
    pub roots: Roots,
    pub db: Connection,
    pub shortcut: bool,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub workspace: Workspace,
    pub inventory: Inventory,
    /// Personal files that also apply inside the open project.
    pub personal: Vec<Personal>,
    pub home: PathBuf,
    pub recent: Vec<Project>,
    pub history: Vec<Revision>,
    pub shortcut: bool,
    pub enabled_tools: Vec<String>,
    pub hidden_tools: Vec<String>,
}

#[derive(Serialize)]
pub struct Project {
    pub path: String,
    /// The folder was moved or deleted.
    pub gone: bool,
    /// Discovered automatically from Claude Code or Codex history.
    pub auto: bool,
}

#[derive(Serialize)]
pub struct Personal {
    path: PathBuf,
    name: String,
    kind: &'static str,
    readers: Vec<&'static str>,
    lines: usize,
    tokens: usize,
}

#[derive(Serialize)]
pub struct Revision {
    pub id: i64,
    pub path: String,
    pub source: String,
    pub time: i64,
    pub deleted: bool,
    pub profile: Option<String>,
}

#[derive(Deserialize, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
    pub restore: Option<i64>,
}

pub(crate) fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn location(p: &Path) -> Result<&str, String> {
    p.to_str()
        .ok_or_else(|| "The file name is not valid UTF-8".into())
}

pub(crate) fn check_parents(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("Invalid file path".into());
    }
    for p in path.ancestors() {
        if p.is_symlink() {
            return Err(format!("Refusing to replace a link · {}", p.display()));
        }
        if p.exists() {
            if p.canonicalize().map_err(error)? != p {
                return Err("The file location changed".into());
            }
            break;
        }
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.permissions().readonly() {
            return Err(format!("Read-only file · {}", path.display()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.is_file() && meta.nlink() > 1 {
                return Err(format!(
                    "Refusing to break a hard link · {}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

impl Store {
    pub fn new(roots: Roots, db: Connection, shortcut: bool) -> Result<Self, String> {
        crate::profiles::migrate(&db)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS projects(path TEXT PRIMARY KEY);
          CREATE TABLE IF NOT EXISTS hidden_projects(path TEXT PRIMARY KEY);
          CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
          CREATE INDEX IF NOT EXISTS by_file ON revisions(scope,path,id);",
        )
        .map_err(error)?;
        let store = Self {
            pending: RefCell::default(),
            roots,
            db,
            shortcut,
        };
        let _ = store.recover(false);
        Ok(store)
    }

    pub fn remember(&self, path: &Path) -> Result<(), String> {
        let loc = location(path)?;
        self.db
            .execute("DELETE FROM hidden_projects WHERE path=?1", [loc])
            .map_err(error)?;
        self.db
            .execute("INSERT OR REPLACE INTO projects(path) VALUES(?1)", [loc])
            .map_err(error)?;
        Ok(())
    }

    pub fn setting_list(&self, key: &str) -> Result<Vec<String>, String> {
        let raw: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .map_err(error)?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    pub fn set_setting_list(&self, key: &str, values: &[String]) -> Result<(), String> {
        let json = serde_json::to_string(values).map_err(error)?;
        self.db
            .execute(
                "INSERT OR REPLACE INTO settings(key, value) VALUES(?1, ?2)",
                params![key, json],
            )
            .map_err(error)?;
        Ok(())
    }

    pub(crate) fn discover(&self, scope: &str) -> Result<Inventory, String> {
        if scope.is_empty() {
            return Ok(self.roots.scan(None));
        }
        let dir = Path::new(scope);
        let remembered = self
            .db
            .prepare("SELECT 1 FROM projects WHERE path=?1")
            .map_err(error)?
            .exists([scope])
            .map_err(error)?;
        let auto_ok = !remembered && self.roots.discover_projects().iter().any(|p| p == dir);
        if (!remembered && !auto_ok)
            || !dir.is_dir()
            || dir.canonicalize().map_err(error)? != dir
        {
            return Err("Project unavailable. Choose its folder again.".into());
        }
        if auto_ok {
            let _ = self.remember(dir);
        }
        Ok(self.roots.scan(Some(dir)))
    }

    pub(crate) fn record(
        &self,
        scope: &str,
        path: &str,
        body: &Option<String>,
        profile: Option<i64>,
        source: &str,
    ) -> Result<(), String> {
        self.db
            .execute(
                "INSERT INTO revisions(scope,path,body,source,profile) VALUES(?1,?2,?3,?4,CASE WHEN ?1='' THEN COALESCE(?5,(SELECT active FROM workspace)) END)",
                params![scope, path, body, source,profile],
            )
            .map_err(error)?;
        Ok(())
    }

    pub(crate) fn observe(
        &self,
        scope: &str,
        path: &str,
        text: &Option<String>,
        initial: bool,
    ) -> Result<(), String> {
        let old: Option<Option<String>> = self
            .db
            .query_row(
                "SELECT body FROM revisions WHERE scope=?1 AND path=?2 ORDER BY id DESC LIMIT 1",
                [scope, path],
                |row| row.get(0),
            )
            .optional()
            .map_err(error)?;
        if old.as_ref() != Some(text) && (initial || old.is_some() || text.is_some()) {
            self.record(
                scope,
                path,
                text,
                None,
                if old.is_none() { "Initial" } else { "External" },
            )?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn snapshot(&self, scope: &str) -> Result<Snapshot, String> {
        self.view(scope, 0)
    }
    pub fn view(&self, scope: &str, profile: i64) -> Result<Snapshot, String> {
        let mut inventory = self.discover(scope)?;
        let personal = if scope.is_empty() {
            vec![]
        } else {
            self.roots
                .scan(None)
                .files
                .into_iter()
                .filter(|(_, i)| i.text.is_some())
                .map(|(path, i)| {
                    let body = i.text.as_deref().unwrap_or_default();
                    let lines = body.lines().count();
                    let trimmed = body.trim().len();
                    let tokens = if trimmed == 0 {
                        0
                    } else {
                        ((trimmed + 2) / 4).max(1)
                    };
                    Personal {
                        path,
                        name: i.name,
                        kind: i.kind,
                        readers: i.readers,
                        lines,
                        tokens,
                    }
                })
                .collect()
        };
        let workspace = self.workspace(scope, profile, &mut inventory)?;
        let key = workspace.history_key(scope);
        let scope = key.as_str();
        let mut recent = self
            .db
            .prepare("SELECT path FROM projects ORDER BY rowid DESC")
            .map_err(error)?
            .query_map([], |r| {
                let path: String = r.get(0)?;
                let gone = !Path::new(&path).is_dir();
                Ok(Project {
                    path,
                    gone,
                    auto: false,
                })
            })
            .map_err(error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(error)?;
        let hidden_projects: HashSet<String> = self
            .db
            .prepare("SELECT path FROM hidden_projects")
            .map_err(error)?
            .query_map([], |r| r.get(0))
            .map_err(error)?
            .collect::<Result<Vec<String>, _>>()
            .map_err(error)?
            .into_iter()
            .collect();
        let listed: HashSet<String> = recent.iter().map(|p| p.path.clone()).collect();
        for p in self.roots.discover_projects() {
            if let Ok(s) = location(&p)
                && !listed.contains(s)
                && !hidden_projects.contains(s)
            {
                recent.push(Project {
                    path: s.to_owned(),
                    gone: false,
                    auto: true,
                });
            }
        }
        let tx = self.db.unchecked_transaction().map_err(error)?;
        for item in inventory
            .files
            .values()
            .filter(|i| i.locked.is_none() && workspace.recovery.is_none())
        {
            self.observe(scope, location(&item.path)?, &item.text, false)?;
        }
        let known = tx
            .prepare(
                "SELECT path FROM revisions WHERE body IS NOT NULL AND id IN
             (SELECT max(id) FROM revisions WHERE scope=?1 GROUP BY path)",
            )
            .map_err(error)?
            .query_map([scope], |r| r.get(0))
            .map_err(error)?
            .collect::<Result<Vec<String>, _>>()
            .map_err(error)?;
        for path in known {
            if !workspace.draft
                && workspace.recovery.is_none()
                && matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
            {
                self.observe(scope, &path, &None, false)?;
            }
        }
        tx.commit().map_err(error)?;
        let history = self.db.prepare(
            "SELECT id,path,source,time,body IS NULL,(SELECT name FROM profiles WHERE id=revisions.profile) FROM revisions WHERE scope=?1 ORDER BY id DESC"
        ).map_err(error)?
            .query_map([scope], |r| {
                Ok(Revision {
                    id:r.get(0)?, path:r.get(1)?, source:r.get(2)?, time:r.get(3)?, deleted:r.get(4)?,profile:r.get(5)?
                })
            }).map_err(error)?.collect::<Result<Vec<_>,_>>().map_err(error)?;
        let enabled_tools = self.setting_list("enabled_tools")?;
        let hidden_tools = self.setting_list("hidden_tools")?;
        Ok(Snapshot {
            workspace,
            inventory,
            personal,
            home: self.roots.home.clone(),
            recent,
            history,
            shortcut: self.shortcut,
            enabled_tools,
            hidden_tools,
        })
    }

    pub fn revision(&self, scope: &str, id: i64, path: &str) -> Result<Option<String>, String> {
        self.db
            .query_row(
                "SELECT body FROM revisions WHERE scope=?1 AND id=?2 AND path=?3",
                params![scope, id, path],
                |r| r.get(0),
            )
            .map_err(error)
    }

    #[cfg(test)]
    pub fn apply(&self, scope: &str, edits: &[Edit]) -> Result<(), String> {
        let req = crate::profiles::Request {
            scope: scope.into(),
            kind: "edit".into(),
            edits: edits.to_vec(),
            generation: self.generation()?,
            ..Default::default()
        };
        let preview = self.preview(req)?;
        self.confirm(preview.token).map(|_| ())
    }
    pub fn validate(
        &self,
        scope: &str,
        inventory: &Inventory,
        edits: &[Edit],
    ) -> Result<(), String> {
        if edits.is_empty() || edits.len() > 8 {
            return Err("Select one to eight files".into());
        }

        let mut seen = HashSet::new();
        for edit in edits {
            let path = &edit.path;
            let name = location(path)?;
            if !seen.insert(name) {
                return Err("Duplicate destination".into());
            }
            check_parents(path)?;
            let item = inventory.files.get(path);
            let style = path.parent() == Some(inventory.styles.as_path())
                && path.extension().is_some_and(|e| e == "md")
                && path
                    .file_name()
                    .is_some_and(|n| !n.to_string_lossy().starts_with('.'));
            if let Some(id) = edit.restore {
                if self.revision(scope, id, name)? != edit.after {
                    return Err("Revision does not match preview".into());
                }
                if edit.after.is_none() && item.is_some_and(|f| f.kind == "skill") {
                    return Err("Delete a skill in Finder, so its other files go too".into());
                }
            } else {
                if item.is_none_or(|f| f.locked.is_some()) && !style {
                    return Err(format!("Read-only here · {name}"));
                }
                let text = edit
                    .after
                    .as_deref()
                    .ok_or("Only a recorded restore can remove a file")?;
                if text.trim().is_empty() {
                    return Err("Enter some text before saving".into());
                }
                let kind = item.map_or("style", |f| f.kind);
                let modular = modular(path, &inventory.readers(path));
                if (kind != "instruction" || modular)
                    && let (_, _, Some(problem)) = metadata(text, kind, modular)
                {
                    return Err(problem);
                }
            }
            if edit
                .after
                .as_ref()
                .is_some_and(|s| s.len() as u64 > MAX_BYTES)
            {
                return Err("File exceeds 1 MiB".into());
            }
            if item.and_then(|i| i.text.as_ref()) != edit.before.as_ref() {
                return Err(format!("Changed on disk · {name}. Reload before saving."));
            }
        }
        Ok(())
    }
}
