use super::*;
use crate::store::Edit;
use std::path::Path;

struct Fixture(Store);

impl Fixture {
    fn new() -> Self {
        let home = std::env::temp_dir().join(format!(
            "relay-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap().replace(':', "-")
        ));
        fs::create_dir(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let roots = Roots {
            codex: home.join("codex-user"),
            claude: home.join(".claude"),
            home,
        };
        Self(
            Store::new(
                roots,
                rusqlite::Connection::open_in_memory().unwrap(),
                false,
            )
            .unwrap(),
        )
    }
    fn put(&self, file: &str, data: &str) -> PathBuf {
        let p = self.0.roots.home.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0.roots.home).unwrap();
    }
}
fn edit(path: &Path, before: Option<&str>, after: &str) -> Edit {
    Edit {
        path: path.to_owned(),
        before: before.map(String::from),
        after: Some(after.to_owned()),
        restore: None,
    }
}

#[test]
fn discovery_never_creates_harness_files() {
    let f = Fixture::new();
    let inv = f.0.snapshot("").unwrap().inventory;
    assert_eq!(inv.destinations.len(), 4);
    assert_eq!(fs::read_dir(&f.0.roots.home).unwrap().count(), 0);
    assert!(f.0.snapshot("/").is_err());
}

#[test]
fn overrides_and_empty_fallback() {
    let f = Fixture::new();
    let base = f.put("codex-user/AGENTS.md", "base");
    let alt = f.put("codex-user/AGENTS.override.md", "override");
    let inv = f.0.snapshot("").unwrap().inventory;
    assert!(inv.files[&base].warning.is_some());
    assert_eq!(inv.destinations["Codex"], alt);
    fs::write(alt, " \n").unwrap();
    assert_eq!(
        f.0.snapshot("").unwrap().inventory.destinations["Codex"],
        base
    );
}

#[test]
fn project_uses_selected_folder_and_ancestors_only() {
    let f = Fixture::new();
    f.put("repo/.git/HEAD", "ref");
    let unknown = f.put("repo/sibling/AGENTS.md", "skip");
    let parent = f.put("repo/AGENTS.md", "parent");
    let child = f.put("repo/sub/AGENTS.md", "child");
    let dir = child.parent().unwrap();
    f.0.remember(dir).unwrap();
    let inv = f.0.snapshot(dir.to_str().unwrap()).unwrap().inventory;
    assert!(inv.files.contains_key(&parent));
    assert!(!inv.files.contains_key(&unknown));
    assert_eq!(inv.files[&child].readers.len(), 4);
    assert_eq!(inv.destinations["Codex"], inv.destinations["Claude Code"]);
}

#[cfg(unix)]
#[test]
fn grouped_skill_links_are_read_only_and_independent_copies_stay_separate() {
    let f = Fixture::new();
    let doc = "---\nname: build\ndescription: Run checks\n---\nhi";
    let p = f.put(".agents/skills/build/SKILL.md", doc);
    f.put(".claude/skills/build/SKILL.md", doc);
    let links = f.0.roots.home.join(".copilot/skills");
    fs::create_dir_all(&links).unwrap();
    std::os::unix::fs::symlink(p.parent().unwrap(), links.join("build")).unwrap();
    std::os::unix::fs::symlink("gone", links.join("lost")).unwrap();
    let inv = f.0.snapshot("").unwrap().inventory;
    assert_eq!(inv.files.values().filter(|v| v.kind == "skill").count(), 2);
    assert_eq!(inv.files[&p].aliases.len(), 1);
    assert_eq!(inv.alerts.len(), 1);
    assert!(f.0.apply("", &[edit(&p, Some(doc), "bad")]).is_err());
}

#[test]
fn batch_conflict_rejects_all_before_writing() {
    let f = Fixture::new();
    let a = f.put(".claude/CLAUDE.md", "one");
    let b = f.put("codex-user/AGENTS.md", "two");
    let changes = [edit(&a, Some("one"), "a"), edit(&b, Some("two"), "b")];
    fs::write(&b, "external").unwrap();
    assert!(f.0.apply("", &changes).is_err());
    assert_eq!(fs::read_to_string(&a).unwrap(), "one");
    assert_eq!(fs::read_to_string(&b).unwrap(), "external");
    fs::write(&b, "two").unwrap();
    f.0.apply("", &changes).unwrap();
    assert_eq!(fs::read_to_string(a).unwrap(), "a");
    assert_eq!(fs::read_to_string(b).unwrap(), "b");
}

#[test]
fn history_tracks_external_changes_and_guarded_restores() {
    let f = Fixture::new();
    let original = "hello\r\nworld\r\n";
    let p = f.put("codex-user/AGENTS.md", original);
    let first = f.0.snapshot("").unwrap().history[0].id;
    f.0.apply("", &[edit(&p, Some(original), "two")]).unwrap();
    fs::write(&p, "other").unwrap();
    let history = f.0.snapshot("").unwrap().history;
    assert_eq!(history[0].source, "External");
    assert_eq!(history.len(), 3);
    let mut restore = edit(&p, Some("two"), original);
    restore.restore = Some(first);
    assert!(f.0.apply("", &[restore.clone()]).is_err());
    restore.before = Some("other".into());
    f.0.apply("", &[restore]).unwrap();
    assert_eq!(fs::read_to_string(p).unwrap(), original);
    assert_eq!(f.0.snapshot("").unwrap().history[0].source, "Restored");
}

#[test]
fn style_creation_undo_and_external_deletion() {
    let f = Fixture::new();
    let p = f.0.roots.claude.join("output-styles/short.md");
    f.0.apply("", &[edit(&p, None, "brief")]).unwrap();
    let h = f.0.snapshot("").unwrap().history;
    assert!(h[1].deleted);
    let undo = Edit {
        path: p.clone(),
        before: Some("brief".into()),
        after: None,
        restore: Some(h[1].id),
    };
    f.0.apply("", &[undo]).unwrap();
    assert!(!p.exists());
    fs::write(&p, "new").unwrap();
    f.0.snapshot("").unwrap();
    fs::remove_file(p).unwrap();
    let deleted = f.0.snapshot("").unwrap();
    assert!(deleted.history[0].deleted);
    assert_eq!(deleted.history[0].source, "External");
}

#[cfg(unix)]
#[test]
fn stale_parent_link_arbitrary_path_and_forged_restore_are_blocked() {
    let f = Fixture::new();
    let p = f.put(".claude/CLAUDE.md", "original");
    let id = f.0.snapshot("").unwrap().history[0].id;
    let private = f.put("outside/CLAUDE.md", "original");
    let mut bad = edit(&private, Some("original"), "bad");
    assert!(f.0.apply("", &[bad.clone()]).is_err());
    bad.restore = Some(id);
    assert!(f.0.apply("", &[bad]).is_err());
    fs::rename(&f.0.roots.claude, f.0.roots.home.join("backup")).unwrap();
    std::os::unix::fs::symlink(private.parent().unwrap(), &f.0.roots.claude).unwrap();
    assert!(f.0.apply("", &[edit(&p, Some("original"), "bad")]).is_err());
    assert_eq!(fs::read_to_string(private).unwrap(), "original");
}

#[test]
fn invalid_rule_header_is_flagged() {
    let f = Fixture::new();
    let p = f.put(
        ".gemini/config/rules/sql.md",
        "---\ntrigger: glob\n---\nUse bindings",
    );
    let inv = f.0.snapshot("").unwrap().inventory;
    assert!(inv.files[&p].warning.is_some());
    assert!(
        f.0.apply("", &[edit(&p, inv.files[&p].text.as_deref(), "no trigger")])
            .is_err()
    );
}

#[test]
fn existing_and_new_destinations_have_independent_history() {
    let f = Fixture::new();
    let a = f.put("codex-user/AGENTS.md", "original");
    let b = f.0.roots.home.join(".copilot/copilot-instructions.md");
    f.0.apply(
        "",
        &[
            edit(&a, Some("original"), "original\nrule"),
            edit(&b, None, "rule"),
        ],
    )
    .unwrap();
    let h = f.0.snapshot("").unwrap().history;
    assert_eq!(h.len(), 4);
    assert_eq!(h.iter().filter(|v| v.deleted).count(), 1);
    assert_eq!(fs::read_to_string(b).unwrap(), "rule");
}

#[cfg(unix)]
#[test]
fn hard_link_in_batch_blocks_all_writes() {
    let f = Fixture::new();
    let p = f.put("codex-user/AGENTS.md", "base");
    fs::hard_link(&p, f.0.roots.home.join("backup")).unwrap();
    let new = f.0.roots.claude.join("CLAUDE.md");
    assert!(
        f.0.apply(
            "",
            &[edit(&new, None, "first"), edit(&p, Some("base"), "second")]
        )
        .is_err()
    );
    assert!(!new.exists());
    assert_eq!(fs::read_to_string(p).unwrap(), "base");
}

fn request(s: &Store, kind: &str, profile: i64) -> Request {
    Request {
        kind: kind.into(),
        generation: s.generation().unwrap(),
        profile,
        ..Default::default()
    }
}
fn commit(s: &Store, r: Request) {
    let preview = s.preview(r).unwrap();
    assert!(!preview.blocked, "{:?}", preview.notes);
    s.confirm(preview.token).unwrap()
}
fn duplicate(s: &Store) {
    commit(
        s,
        Request {
            name: "Experimental".into(),
            ..request(s, "duplicate", 1)
        },
    )
}
#[test]
fn upgrade_restart_and_restore_v1_revision() {
    let f = Fixture::new();
    let path = f.put("codex-user/AGENTS.md", "after");
    let file = f.0.roots.home.join("test.sqlite3");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE projects(path TEXT PRIMARY KEY); CREATE TABLE revisions(id INTEGER PRIMARY KEY,scope TEXT,path TEXT,body TEXT,source TEXT,time INTEGER DEFAULT(unixepoch()));").unwrap();
    db.execute(
        "INSERT INTO revisions(id,scope,path,body,source) VALUES(42,'',?,'before','Initial')",
        [path.to_str().unwrap()],
    )
    .unwrap();
    drop(db);
    for _ in 0..2 {
        let s = Store::new(
            f.0.roots.clone(),
            rusqlite::Connection::open(&file).unwrap(),
            false,
        )
        .unwrap();
        assert_eq!(s.snapshot("").unwrap().workspace.profiles.len(), 1);
        assert_eq!(
            s.revision("", 42, path.to_str().unwrap()).unwrap().unwrap(),
            "before"
        );
    }
    assert_eq!(
        fs::read_dir(&f.0.roots.home)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".v1-"))
            .count(),
        1
    );
    let s = Store::new(
        f.0.roots.clone(),
        rusqlite::Connection::open(file).unwrap(),
        false,
    )
    .unwrap();
    let mut revision = edit(&path, Some("after"), "before");
    revision.restore = Some(42);
    s.apply("", &[revision]).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "before");
}

#[test]
fn independent_profiles_conflicts_promotion_and_undo() {
    let f = Fixture::new();
    let s = &f.0;
    let a = f.put("codex-user/AGENTS.md", "base");
    let b = f.put(".claude/CLAUDE.md", "original");
    duplicate(s);
    commit(
        s,
        Request {
            edits: vec![
                edit(&a, Some("base"), "experiment"),
                edit(&b, Some("original"), "trial"),
            ],
            ..request(s, "edit", 2)
        },
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), "base");
    fs::write(&a, "external").unwrap();
    let check = s.preview(request(s, "switch", 2)).unwrap();
    assert!(check.blocked && check.changes.iter().any(|c| c.conflict));
    assert!(s.confirm(check.token).is_err());
    commit(
        s,
        Request {
            paths: vec![b.clone()],
            ..request(s, "promote", 2)
        },
    );
    assert_eq!(fs::read_to_string(&b).unwrap(), "trial");
    assert_eq!(fs::read_to_string(&a).unwrap(), "external");
    let stale = s
        .preview(Request {
            replace: true,
            ..request(s, "switch", 2)
        })
        .unwrap();
    fs::write(&a, "changed again").unwrap();
    assert!(s.confirm(stale.token).is_err());
    commit(
        s,
        Request {
            replace: true,
            ..request(s, "switch", 2)
        },
    );
    assert_eq!(s.snapshot("").unwrap().workspace.active, 2);
    assert_eq!(fs::read_to_string(&a).unwrap(), "experiment");
    assert!(s.manage(&request(s, "archive", 2)).is_err());
    commit(
        s,
        Request {
            id: 3,
            ..request(s, "undo", 2)
        },
    );
    assert_eq!(s.snapshot("").unwrap().workspace.active, 1);
    assert_eq!(fs::read_to_string(&a).unwrap(), "changed again");
    s.manage(&request(s, "archive", 2)).unwrap();
    assert!(s.view("", 2).is_err());
    s.manage(&request(s, "restore profile", 2)).unwrap();
    assert_eq!(
        s.view("", 2).unwrap().inventory.files[&a].text.as_deref(),
        Some("experiment")
    );
}

#[test]
fn interruption_at_every_boundary_and_external_recovery() {
    let f = Fixture::new();
    let db = f.0.roots.home.join("profile.db");
    let reopen = || {
        Store::new(
            f.0.roots.clone(),
            rusqlite::Connection::open(&db).unwrap(),
            false,
        )
        .unwrap()
    };
    let files: Vec<_> = (0..6)
        .map(|i| f.put(&format!(".claude/rules/{i}.md"), "original"))
        .collect();
    let s = reopen();
    duplicate(&s);
    for paths in files.chunks(3) {
        commit(
            &s,
            Request {
                edits: paths
                    .iter()
                    .map(|p| edit(p, Some("original"), "next"))
                    .collect(),
                ..request(&s, "edit", 2)
            },
        );
    }
    drop(s);
    for stop in 0..=6 {
        let s = reopen();
        let check = s.preview(request(&s, "switch", 2)).unwrap();
        assert_eq!(check.changes.len(), 6);
        let plan = s.pending.take().unwrap().plan;
        let id = s.journal(&plan).unwrap();
        s.start_replacement(id, stop).unwrap();
        for (p, d) in plan.changes.iter().take(stop) {
            crate::bundle::replace(p, &d.before, &d.after).unwrap();
        }
        drop(s);
        for _ in 0..2 {
            let s = reopen();
            assert_eq!(s.snapshot("").unwrap().workspace.active, 1);
            for p in &files {
                assert_eq!(fs::read_to_string(p).unwrap(), "original")
            }
        }
    }
    let s = reopen();
    s.preview(request(&s, "switch", 2)).unwrap();
    let plan = s.pending.take().unwrap().plan;
    let id = s.journal(&plan).unwrap();
    s.start_replacement(id, 2).unwrap();
    fs::write(&files[1], "external").unwrap();
    drop(s);
    let s = reopen();
    assert!(s.snapshot("").unwrap().workspace.recovery.is_some());
    assert!(s.preview(request(&s, "switch", 2)).is_err());
    s.recover(true).unwrap();
    assert_eq!(fs::read_to_string(&files[1]).unwrap(), "external");
    assert!(s.snapshot("").unwrap().workspace.recovery.is_none());
}

const DOC: &str = "---\nname: build\ndescription: Run checks\n---\nUse scripts/go";
#[test]
fn all_harness_pairs_in_personal_and_project() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let s = &f.0;
    let names = ["Claude Code", "Codex", "Antigravity", "Copilot"];
    let mut count = 0;
    for project in [false, true] {
        let dirs = if project {
            [
                ".claude/skills",
                ".agents/skills",
                ".agent/skills",
                ".github/skills",
            ]
        } else {
            [
                ".claude/skills",
                "codex-user/skills",
                ".gemini/skills",
                ".copilot/skills",
            ]
        };
        for (i, src) in dirs.iter().enumerate() {
            for (j, agent) in names.iter().enumerate() {
                if i == j {
                    continue;
                }
                let name = format!("build-{count}");
                let prefix = if project { "repo/" } else { "" };
                let parent = format!("{prefix}{src}/{name}");
                let p = f.put(&format!("{parent}/SKILL.md"), &DOC.replace("build", &name));
                let script = f.put(&format!("{parent}/scripts/go"), "#!/bin/sh\nexit 1");
                fs::set_permissions(&script, fs::Permissions::from_mode(0o751)).unwrap();
                let binary = f.put(&format!("{parent}/image"), "");
                fs::write(&binary, [255, 0, 42]).unwrap();
                let scope = if project {
                    let repo = s.roots.home.join("repo");
                    s.remember(&repo).unwrap();
                    repo.to_str().unwrap().to_string()
                } else {
                    String::new()
                };
                let check = s
                    .preview(Request {
                        scope: scope.clone(),
                        agent: agent.to_string(),
                        paths: vec![p.clone()],
                        ..request(s, "copy", 0)
                    })
                    .unwrap();
                if check.changes.is_empty() {
                    assert!(
                        check
                            .notes
                            .iter()
                            .any(|n| n.starts_with("Already available"))
                    )
                } else {
                    let dest = s
                        .pending
                        .borrow()
                        .as_ref()
                        .unwrap()
                        .plan
                        .changes
                        .keys()
                        .next()
                        .unwrap()
                        .clone();
                    assert!(!dest.exists());
                    s.confirm(check.token).unwrap();
                    assert_eq!(
                        fs::metadata(dest.join("scripts/go"))
                            .unwrap()
                            .permissions()
                            .mode()
                            & 0o777,
                        0o751
                    );
                    assert_eq!(fs::read(dest.join("image")).unwrap(), [255, 0, 42]);
                    let id =
                        s.db.query_row("SELECT max(id) FROM operations", [], |row| row.get(0))
                            .unwrap();
                    commit(
                        s,
                        Request {
                            scope,
                            id,
                            ..request(s, "undo", 0)
                        },
                    );
                    assert!(!dest.exists());
                }
                assert!(p.exists());
                count += 1;
            }
        }
    }
    assert_eq!(count, 24);
}

#[test]
fn transfer_safety_conversion_link_and_undo() {
    let f = Fixture::new();
    let s = &f.0;
    let path = f.put(".claude/skills/build/SKILL.md", DOC);
    let req = || Request {
        paths: vec![path.clone()],
        agent: "Codex".into(),
        ..request(s, "copy", 1)
    };
    assert!(s.preview(req()).unwrap().blocked);
    let helper = f.put(".claude/skills/build/scripts/go", "not executable");
    std::os::unix::fs::symlink(&helper, path.parent().unwrap().join("escape")).unwrap();
    assert!(s.preview(req()).is_err());
    fs::remove_file(path.parent().unwrap().join("escape")).unwrap();
    commit(
        s,
        Request {
            link: true,
            ..req()
        },
    );
    let dest = s.roots.home.join(".agents/skills/build");
    assert!(dest.is_symlink());
    assert!(s.preview(req()).unwrap().blocked);
    commit(
        s,
        Request {
            id: 1,
            ..request(s, "undo", 1)
        },
    );
    assert!(!dest.is_symlink() && helper.exists());
    fs::write(
        &path,
        DOC.replace("description:", "allowed-tools: Bash\ndescription:"),
    )
    .unwrap();
    assert!(s.preview(req()).unwrap().blocked);
    fs::write(
        &path,
        DOC.replace(
            "description:",
            "disable-model-invocation: true\ndescription:",
        ),
    )
    .unwrap();
    commit(s, req());
    assert!(
        fs::read_to_string(s.roots.codex.join("skills/build/agents/openai.yaml"))
            .unwrap()
            .contains("allow_implicit_invocation: false")
    );
}

#[test]
fn project_snapshot_never_switches_personal_files() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put("repo/AGENTS.md", "base");
    let dir = p.parent().unwrap();
    s.remember(dir).unwrap();
    let scope = dir.to_str().unwrap().to_owned();
    commit(
        s,
        Request {
            name: "Test".into(),
            scope: scope.clone(),
            ..request(s, "duplicate", 0)
        },
    );
    fs::write(&p, "changed").unwrap();
    assert!(
        s.preview(Request {
            scope: scope.clone(),
            ..request(s, "switch", 2)
        })
        .is_err()
    );
    commit(
        s,
        Request {
            scope,
            paths: vec![p.clone()],
            ..request(s, "promote", 2)
        },
    );
    assert_eq!(fs::read_to_string(p).unwrap(), "base");
    assert_eq!(s.snapshot("").unwrap().workspace.active, 1);
}

#[test]
fn collision_rename_and_stale_bundle_are_guarded() {
    let f = Fixture::new();
    let s = &f.0;
    let a = f.put(".claude/skills/build/SKILL.md", DOC);
    let helper = f.put(".claude/skills/build/scripts/go", "executable");
    let b = f.put(
        ".agents/skills/build/SKILL.md",
        "---\nname: build\ndescription: Other\n---\n",
    );
    let req = || Request {
        paths: vec![a.clone()],
        agent: "Codex".into(),
        ..request(s, "copy", 1)
    };
    let collision = s.preview(req()).unwrap();
    assert!(collision.blocked);
    assert!(s.confirm(collision.token).is_err());
    let check = s
        .preview(Request {
            replace: true,
            ..req()
        })
        .unwrap();
    fs::write(&helper, "edited").unwrap();
    assert!(s.confirm(check.token).is_err());
    assert!(fs::read_to_string(&b).unwrap().contains("Other"));
    commit(
        s,
        Request {
            name: "build-copy".into(),
            ..req()
        },
    );
    let copy = s.roots.home.join(".agents/skills/build-copy/SKILL.md");
    assert!(
        fs::read_to_string(&copy)
            .unwrap()
            .contains("name: build-copy")
    );
    assert_eq!(fs::read_to_string(&a).unwrap(), DOC);
    commit(
        s,
        Request {
            replace: true,
            ..req()
        },
    );
    assert_eq!(fs::read_to_string(&b).unwrap(), DOC);
    assert!(
        s.snapshot("").unwrap().inventory.files[&a]
            .warning
            .is_none()
    );
}

#[test]
fn draft_skill_is_portable_and_does_not_touch_disk() {
    let f = Fixture::new();
    let s = &f.0;
    let a = f.put(".claude/skills/build/SKILL.md", DOC);
    f.put(".claude/skills/build/scripts/go", "bytes");
    duplicate(s);
    commit(
        s,
        Request {
            paths: vec![a],
            source: 1,
            agent: "Codex".into(),
            ..request(s, "copy", 2)
        },
    );
    let target = s.roots.home.join(".agents/skills/build");
    assert!(!target.exists());
    assert!(
        s.view("", 2)
            .unwrap()
            .inventory
            .files
            .contains_key(&target.join("SKILL.md"))
    );
    let req = request(s, "switch", 2);
    let stale = s.preview(req).unwrap();
    s.manage(&Request {
        name: "Try".into(),
        ..request(s, "rename", 2)
    })
    .unwrap();
    assert!(s.confirm(stale.token).is_err());
    commit(s, request(s, "switch", 2));
    assert!(target.exists());
    commit(s, request(s, "switch", 1));
    assert!(!target.exists());
    commit(
        s,
        Request {
            paths: vec![target.join("SKILL.md")],
            source: 2,
            agent: "Copilot".into(),
            ..request(s, "copy", 1)
        },
    );
    assert!(
        s.roots
            .home
            .join(".copilot/skills/build/scripts/go")
            .exists()
    );
    assert!(!target.exists());
}

#[test]
fn recovery_never_touches_unstarted_destinations() {
    let f = Fixture::new();
    let s = &f.0;
    let a = f.put(".claude/CLAUDE.md", "old");
    let b = f.put("codex-user/AGENTS.md", "old");
    let req = Request {
        edits: vec![edit(&a, Some("old"), "next"), edit(&b, Some("old"), "next")],
        ..request(s, "edit", 1)
    };
    s.preview(req).unwrap();
    let plan = s.pending.take().unwrap().plan;
    let id = s.journal(&plan).unwrap();
    s.start_replacement(id, 1).unwrap();
    fs::write(&a, "next").unwrap();
    fs::write(&b, "next").unwrap();
    s.recover(false).unwrap();
    assert_eq!(fs::read_to_string(a).unwrap(), "old");
    assert_eq!(fs::read_to_string(b).unwrap(), "next");
}
#[test]
fn changed_root_and_directory_substitution_are_rejected() {
    let mut f = Fixture::new();
    let p = f.put("codex-user/AGENTS.md", "base");
    duplicate(&f.0);
    let old = f.0.roots.codex.clone();
    f.0.roots.codex = f.0.roots.home.join("different");
    assert!(f.0.preview(request(&f.0, "switch", 2)).is_err());
    f.0.roots.codex = old;
    fs::remove_file(&p).unwrap();
    fs::create_dir(&p).unwrap();
    let untouched = f.put("codex-user/AGENTS.md/important", "keep");
    assert!(f.0.preview(request(&f.0, "switch", 2)).is_err());
    assert_eq!(fs::read_to_string(untouched).unwrap(), "keep");
}
