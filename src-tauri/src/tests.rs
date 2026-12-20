use super::*;
use crate::store::Edit;
use std::path::Path;

struct Fixture(Store);

impl Fixture {
    fn new() -> Self {
        let home = std::env::temp_dir().join(format!(
            "tackroom-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap().replace(':', "-")
        ));
        fs::create_dir(&home).unwrap();
        let home = home.canonicalize().unwrap();
        let roots = Roots {
            codex: home.join("codex-user"),
            claude: home.join(".claude"),
            copilot: home.join(".copilot"),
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
/// A second folder that is not below the home folder.
fn outside(f: &Fixture) -> Fixture {
    let roots = Roots {
        home: f.0.roots.home.with_extension("other"),
        ..f.0.roots.clone()
    };
    Fixture(
        Store::new(
            roots,
            rusqlite::Connection::open_in_memory().unwrap(),
            false,
        )
        .unwrap(),
    )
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
    assert_eq!(inv.destinations.len(), 5);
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
    assert_eq!(inv.files[&child].readers.len(), 5);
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
    assert!(!preview.blocked, "{:?}", preview.blocks);
    s.confirm(preview.token).unwrap();
}
fn duplicate(s: &Store) {
    commit(
        s,
        Request {
            name: format!("Experimental {}", s.generation().unwrap()),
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

#[test]
fn links_and_imports_count_as_reading() {
    let f = Fixture::new();
    let s = &f.0;
    for mode in ["link", "import"] {
        f.put(&format!("{mode}/.git/HEAD"), "ref");
        let agents = f.put(&format!("{mode}/AGENTS.md"), "shared");
        let repo = agents.parent().unwrap();
        let claude = repo.join("CLAUDE.md");
        if mode == "link" {
            std::os::unix::fs::symlink("AGENTS.md", &claude).unwrap();
        } else {
            fs::write(&claude, "@AGENTS.md\n").unwrap();
        }
        s.remember(repo).unwrap();
        let inv = s.snapshot(repo.to_str().unwrap()).unwrap().inventory;
        assert_eq!(inv.files[&agents].readers.len(), 5, "{mode}");
        assert!(inv.alerts.is_empty(), "{:?}", inv.alerts);
        assert!(inv.files[&inv.destinations["Claude Code"]].locked.is_none());
        if mode == "link" {
            assert_eq!(inv.files[&agents].aliases, std::slice::from_ref(&claude));
            let mut r = edit(&agents, Some("shared"), "shared\nrule");
            r.path = inv.destinations["Claude Code"].clone();
            s.apply(repo.to_str().unwrap(), &[r]).unwrap();
            assert!(claude.is_symlink());
            assert_eq!(fs::read_to_string(&agents).unwrap(), "shared\nrule");
        }
    }
}

#[test]
fn imports_follow_the_documented_rules() {
    let f = Fixture::new();
    let main = f.put(
        ".claude/CLAUDE.md",
        "@RTK.md\nSee @sub/deep.md, and `@quoted.md`.\n```\n@fenced.md\n```\nMail me@example.md or @someone\n@gone.md\n@My\\ Notes.md\n",
    );
    let rtk = f.put(".claude/RTK.md", "one");
    let deep = f.put(".claude/sub/deep.md", "@~/else.md");
    let other = f.put("else.md", "two");
    let notes = f.put(".claude/My Notes.md", "three");
    let inv = f.0.snapshot("").unwrap().inventory;
    for p in [&rtk, &deep, &other, &notes] {
        assert_eq!(inv.files[p].readers, ["Claude Code"], "{}", p.display());
    }
    assert_eq!(inv.files[&other].imported_by, [deep]);
    let warning = inv.files[&main].warning.as_deref().unwrap();
    assert!(warning.contains("gone.md") && !warning.contains("quoted"));
    assert!(!warning.contains("fenced") && !warning.contains("someone"));
}

#[test]
fn a_link_out_of_the_project_is_shown_but_not_editable() {
    let f = Fixture::new();
    let outside = f.put("private/notes.md", "mine");
    let head = f.put("repo/.git/HEAD", "ref");
    let repo = head.parent().unwrap().parent().unwrap();
    std::os::unix::fs::symlink(&outside, repo.join("CLAUDE.md")).unwrap();
    f.0.remember(repo).unwrap();
    let scope = repo.to_str().unwrap();
    let inv = f.0.snapshot(scope).unwrap().inventory;
    assert!(inv.files[&outside].locked.is_some());
    assert!(
        f.0.apply(scope, &[edit(&outside, Some("mine"), "bad")])
            .is_err()
    );
}

#[test]
fn readers_of_files_that_only_exist_in_a_profile() {
    let f = Fixture::new();
    let inv = f.0.snapshot("").unwrap().inventory;
    for (path, who) in [
        (".gemini/AGENTS.md", "Antigravity"),
        (".gemini/config/AGENTS.md", "Antigravity"),
        (".copilot/instructions/team/x.instructions.md", "Copilot"),
        (".gemini/skills/build", "Antigravity"),
        ("codex-user/skills/build", "Codex"),
        (".claude/output-styles/x.md", "Claude Code"),
    ] {
        assert_eq!(inv.readers(&f.0.roots.home.join(path)), [who], "{path}");
    }
}

#[test]
fn active_style_prefers_the_project() {
    let f = Fixture::new();
    f.put(".claude/settings.json", r#"{"outputStyle":"Short"}"#);
    f.put("repo/.git/HEAD", "ref");
    let p = f.put("repo/.claude/settings.json", r#"{"outputStyle":"Long"}"#);
    let repo = p.parent().unwrap().parent().unwrap();
    f.0.remember(repo).unwrap();
    let style = |scope: &str| f.0.snapshot(scope).unwrap().inventory.active_style;
    assert_eq!(style("").as_deref(), Some("Short"));
    assert_eq!(style(repo.to_str().unwrap()).as_deref(), Some("Long"));
    fs::write(&p, "{}").unwrap();
    assert_eq!(style(repo.to_str().unwrap()).as_deref(), Some("Short"));
}

#[test]
fn skills_can_be_edited_undone_and_restored() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put(".claude/skills/build/SKILL.md", DOC);
    let helper = f.put(".claude/skills/build/scripts/go", "x");
    let links = s.roots.home.join(".agents/skills");
    fs::create_dir_all(&links).unwrap();
    std::os::unix::fs::symlink(p.parent().unwrap(), links.join("build")).unwrap();
    let next = DOC.replace("Run checks", "Run all checks");
    assert!(s.apply("", &[edit(&p, Some(DOC), "no header")]).is_err());
    s.apply("", &[edit(&p, Some(DOC), &next)]).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), next);
    assert!(helper.exists() && links.join("build").is_symlink());
    let snap = s.snapshot("").unwrap();
    assert_eq!(snap.history.len(), 2);
    let group = &snap.workspace.groups[0];
    assert!(group.undo && group.detail.contains("Run all checks"));
    let id = group.id;
    commit(
        s,
        Request {
            id,
            ..request(s, "undo", 1)
        },
    );
    assert_eq!(fs::read_to_string(&p).unwrap(), DOC);
    assert!(!s.snapshot("").unwrap().workspace.groups[1].undo);
}

#[test]
fn skills_in_a_profile_are_edited_there_and_others_follow_the_live_ones() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put(".claude/skills/build/SKILL.md", DOC);
    f.put(".claude/skills/build/scripts/go", "x");
    let other = f.put(
        ".claude/skills/other/SKILL.md",
        "---\nname: other\ndescription: Other\n---\n",
    );
    commit(
        s,
        Request {
            name: "Experimental".into(),
            paths: vec![p.clone()],
            ..request(s, "duplicate", 1)
        },
    );
    let next = DOC.replace("Run checks", "Try this");
    commit(
        s,
        Request {
            edits: vec![edit(&p, Some(DOC), &next)],
            ..request(s, "edit", 2)
        },
    );
    assert_eq!(fs::read_to_string(&p).unwrap(), DOC);
    let inv = s.view("", 2).unwrap().inventory;
    assert_eq!(inv.files[&p].text.as_deref(), Some(next.as_str()));
    assert!(inv.files[&p].locked.is_none() && inv.files[&other].locked.is_none());
    commit(s, request(s, "switch", 2));
    assert_eq!(fs::read_to_string(&p).unwrap(), next);
    let changed = "---\nname: other\ndescription: Edited\n---\n";
    let before = fs::read_to_string(&other).unwrap();
    s.apply("", &[edit(&other, Some(&before), changed)])
        .unwrap();
    let text = |profile| {
        let inv = s.view("", profile).unwrap().inventory;
        inv.files[&other].text.clone().unwrap()
    };
    assert_eq!(text(1), changed);
    commit(s, request(s, "switch", 1));
    assert_eq!(fs::read_to_string(&p).unwrap(), DOC);
    assert_eq!(fs::read_to_string(&other).unwrap(), changed);

    commit(
        s,
        Request {
            edits: vec![edit(&other, Some(changed), &before)],
            ..request(s, "edit", 2)
        },
    );
    assert_eq!(fs::read_to_string(&other).unwrap(), changed);
    assert_eq!((text(1), text(2)), (changed.into(), before.clone()));
    commit(s, request(s, "switch", 2));
    assert_eq!(fs::read_to_string(&other).unwrap(), before);
}

#[test]
fn history_names_the_change_and_offers_only_working_undo() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put(".claude/CLAUDE.md", "a\n");
    let mut text = "a\n".to_owned();
    for i in 1..=3 {
        let next = format!("{text}Rule {i}\n");
        s.apply("", &[edit(&p, Some(&text), &next)]).unwrap();
        text = next;
    }
    let groups = s.snapshot("").unwrap().workspace.groups;
    assert_eq!(groups[0].label, "CLAUDE.md");
    assert_eq!(groups[0].detail, "+ Rule 3");
    assert_eq!(
        groups.iter().map(|g| g.undo).collect::<Vec<_>>(),
        [true, false, false]
    );
    fs::write(&p, "changed elsewhere").unwrap();
    assert!(!s.snapshot("").unwrap().workspace.groups[0].undo);
}

#[test]
fn one_unreadable_file_does_not_hide_the_profile() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put("codex-user/AGENTS.md", "base");
    f.put(".claude/CLAUDE.md", "other");
    duplicate(s);
    fs::hard_link(&p, s.roots.home.join("second-name")).unwrap();
    let inv = s.view("", 2).unwrap().inventory;
    assert!(inv.alerts.iter().any(|a| a.contains("AGENTS.md")));
    assert!(s.preview(request(s, "switch", 2)).is_err());
}

#[test]
fn projects_can_be_forgotten_and_history_cleared() {
    let f = Fixture::new();
    let s = &f.0;
    let p = f.put(".claude/CLAUDE.md", "secret one");
    s.apply("", &[edit(&p, Some("secret one"), "two")]).unwrap();
    let repo = f.put("repo/AGENTS.md", "x").parent().unwrap().to_owned();
    s.remember(&repo).unwrap();
    s.manage(&Request {
        paths: vec![repo.clone()],
        ..request(s, "forget", 0)
    })
    .unwrap();
    assert!(s.snapshot("").unwrap().recent.is_empty() && repo.exists());
    s.manage(&request(s, "clear history", 0)).unwrap();
    let snap = s.snapshot("").unwrap();
    assert!(snap.workspace.groups.is_empty());
    assert_eq!(snap.history.len(), 1);
    assert_eq!(fs::read_to_string(p).unwrap(), "two");
}

#[test]
fn relay_data_moves_over_once_and_stays_behind() {
    let f = Fixture::new();
    let p = f.put(".claude/CLAUDE.md", "one");
    let old = f.0.roots.home.join("app.relay.harnesses");
    let new = f.0.roots.home.join("app.tackroom.harnesses");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();
    let open = |p: PathBuf| {
        Store::new(
            f.0.roots.clone(),
            rusqlite::Connection::open(p).unwrap(),
            false,
        )
        .unwrap()
    };
    let relay = open(old.join("relay.sqlite3"));
    relay.apply("", &[edit(&p, Some("one"), "two")]).unwrap();
    relay
        .db
        .execute_batch(
            "ALTER TABLE operations DROP COLUMN detail; ALTER TABLE operations DROP COLUMN marks;
             UPDATE operations SET label='edit · 1 destination'; PRAGMA user_version=2;",
        )
        .unwrap();
    adopt_relay_data(&new).unwrap();
    let s = open(new.join("tackroom.sqlite3"));
    let group = &s.snapshot("").unwrap().workspace.groups[0];
    assert!(group.undo && group.label == "CLAUDE.md" && group.detail == "+ two");
    assert_eq!(s.snapshot("").unwrap().history.len(), 2);
    s.apply("", &[edit(&p, Some("two"), "three")]).unwrap();
    adopt_relay_data(&new).unwrap();
    assert_eq!(s.snapshot("").unwrap().history.len(), 3);
    assert!(old.join("relay.sqlite3").exists());
}

#[test]
fn a_linked_skills_folder_is_read_by_both_tools() {
    let f = Fixture::new();
    let p = f.put(".agents/skills/build/SKILL.md", DOC);
    f.put(".agents/skills/build/scripts/go", "x");
    fs::create_dir_all(&f.0.roots.claude).unwrap();
    std::os::unix::fs::symlink(
        f.0.roots.home.join(".agents/skills"),
        f.0.roots.claude.join("skills"),
    )
    .unwrap();
    let inv = f.0.snapshot("").unwrap().inventory;
    assert_eq!(inv.files[&p].readers.len(), 5);
    assert!(inv.files[&p].locked.is_none() && inv.alerts.is_empty());
}

#[test]
fn folders_linked_to_a_dotfiles_repo_work_like_real_ones() {
    let f = Fixture::new();
    let s = &f.0;
    let home = &s.roots.home;
    let build = f.put("dotfiles/my tools/build/SKILL.md", DOC);
    let old = f.put("dotfiles/styles/old.md", "Old");
    f.put("dotfiles/gemini/other", "x");
    f.put("codex-user/skills/ship/SKILL.md", DOC);
    f.put("codex-user/skills/ship/scripts/go", "x");
    fs::create_dir_all(&s.roots.claude).unwrap();
    for (link, to) in [
        (".claude/skills", "my tools"),
        (".claude/output-styles", "styles"),
        (".gemini", "gemini"),
    ] {
        std::os::unix::fs::symlink(home.join("dotfiles").join(to), home.join(link)).unwrap();
    }
    let inv = s.snapshot("").unwrap().inventory;
    assert!(inv.files[&build].locked.is_none() && inv.files[&old].locked.is_none());
    assert_eq!(inv.files[&build].readers, ["Claude Code"]);

    let before = tree(&home.join("dotfiles"));
    turn(s, "skill off", 0, std::slice::from_ref(&build));
    assert!(!build.exists());
    let id = s.snapshot("").unwrap().workspace.off[0].id.clone();
    turn(s, "skill on", 0, &[id]);
    assert_eq!(tree(&home.join("dotfiles")), before);

    s.apply("", &[edit(&build, Some(DOC), &(DOC.to_owned() + "More"))])
        .unwrap();
    s.apply("", &[edit(&inv.styles.join("new.md"), None, "New")])
        .unwrap();
    s.apply("", &[edit(&inv.destinations["Antigravity"], None, "Rule")])
        .unwrap();
    commit(
        s,
        Request {
            paths: vec![s.roots.codex.join("skills/ship/SKILL.md")],
            agent: "Claude Code".into(),
            name: "ship".into(),
            ..request(s, "copy", 0)
        },
    );
    for p in [
        "styles/new.md",
        "gemini/GEMINI.md",
        "my tools/ship/SKILL.md",
    ] {
        assert!(home.join("dotfiles").join(p).is_file(), "{p}");
    }
}

#[test]
fn a_moved_copilot_folder_is_used_and_older_data_still_opens() {
    let mut f = Fixture::new();
    let other = outside(&f);
    let p = other.put("copilot-instructions.md", "Rule");
    let skill = other.put("skills/build/SKILL.md", DOC);
    f.0.roots.copilot = other.0.roots.home.clone();
    let s = &f.0;
    let inv = s.snapshot("").unwrap().inventory;
    assert_eq!(inv.destinations["Copilot"], p);
    assert_eq!(inv.files[&skill].readers, ["Copilot"]);
    duplicate(s);
    turn(s, "skill off", 2, std::slice::from_ref(&skill));
    commit(s, request(s, "switch", 2));
    assert!(!skill.exists() && p.exists());

    let mut saved = serde_json::to_value(&s.roots).unwrap();
    saved.as_object_mut().unwrap().remove("copilot");
    let roots: Roots = serde_json::from_value(saved).unwrap();
    assert!(roots.copilot == s.roots.home.join(".copilot"));
}

#[test]
fn folders_moved_in_the_shell_settings_are_found() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let shell = |name: &str, text: &str| {
        let p = f.put(name, text);
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let wait = std::time::Duration::from_millis(1500);
    let noisy = shell(
        "noisy",
        "#!/bin/sh\nexport CODEX_HOME='/a b/é' SECRET=1\nCOPILOT_HOME=/not/exported\nprintf 'Welcome! '\nsleep 9 &\n/bin/sh \"$@\" 2>&1\n",
    );
    let start = std::time::Instant::now();
    let found = shell_folders(noisy.as_os_str(), wait);
    assert!(
        start.elapsed() < wait,
        "does not wait for what the shell left running"
    );
    assert_eq!(found.get("CODEX_HOME"), Some(&PathBuf::from("/a b/é")));
    assert!(!found.contains_key("COPILOT_HOME") && !found.contains_key("SECRET"));

    let stuck = shell("stuck", "#!/bin/sh\nexec sleep 9\n");
    assert!(shell_folders(stuck.as_os_str(), wait).is_empty());
    assert!(start.elapsed() < wait * 3);
    assert!(shell_folders("/no/such/shell".as_ref(), wait).is_empty());
    for real in ["/bin/zsh", "/bin/bash"] {
        assert!(shell_folders(real.as_ref(), wait * 4).len() < 4, "{real}");
    }
}

/// One skill shared by link, one that links out of the scanned folders, and one plain skill.
fn linked_skills(f: &Fixture) -> Vec<PathBuf> {
    let home = &f.0.roots.home;
    let doc = |name: &str| format!("---\nname: {name}\ndescription: About {name}\n---\nText\n");
    f.put(".claude/skills/build/SKILL.md", &doc("build"));
    f.put(".claude/skills/build/scripts/go", "x");
    f.put(".claude/skills/synced/1/talk/SKILL.md", &doc("talk"));
    f.put(".claude/skills/plain/SKILL.md", &doc("plain"));
    let links = home.join(".agents/skills");
    fs::create_dir_all(&links).unwrap();
    for (name, to) in [("build", "build"), ("talk", "synced/1/talk")] {
        std::os::unix::fs::symlink(home.join(".claude/skills").join(to), links.join(name)).unwrap();
    }
    [
        ".claude/skills/build/SKILL.md",
        ".claude/skills/synced/1/talk/SKILL.md",
        ".claude/skills/plain/SKILL.md",
    ]
    .map(|p| home.join(p))
    .to_vec()
}
/// Every file and link below a folder, to prove that nothing was lost or left behind.
fn tree(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_symlink() {
            out.push(format!("{p:?} -> {:?}", fs::read_link(&p).unwrap()));
        } else if p.is_dir() {
            out.extend(tree(&p));
        } else {
            out.push(format!("{p:?} {:?}", fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}
fn skills(f: &Fixture) -> Vec<String> {
    [".claude/skills", ".agents/skills"]
        .iter()
        .flat_map(|d| tree(&f.0.roots.home.join(d)))
        .collect()
}
fn turn(s: &Store, kind: &str, profile: i64, paths: &[PathBuf]) {
    commit(
        s,
        Request {
            paths: paths.to_vec(),
            ..request(s, kind, profile)
        },
    )
}

#[test]
fn a_profile_turns_skills_off_and_gives_them_back() {
    let f = Fixture::new();
    let s = &f.0;
    let [build, talk, plain] = &linked_skills(&f)[..] else {
        unreachable!()
    };
    let all = skills(&f);
    duplicate(s);
    turn(s, "skill off", 2, &[build.clone(), talk.clone()]);
    assert_eq!(
        skills(&f),
        all,
        "a profile that is not in use stays off disk"
    );
    let seen = s.view("", 2).unwrap();
    assert!(!seen.inventory.files.contains_key(build) && !seen.inventory.files.contains_key(talk));
    assert!(seen.inventory.files[plain].locked.is_none());
    let off = seen.workspace.off;
    assert_eq!(
        off.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        ["build", "talk"]
    );
    assert_eq!(off[0].readers.len(), 5);
    assert!(s.snapshot("").unwrap().workspace.off.is_empty());

    commit(s, request(s, "switch", 2));
    let home = &s.roots.home;
    assert!(!home.join(".claude/skills/build").exists());
    assert!(
        fs::read_dir(home.join(".agents/skills"))
            .unwrap()
            .next()
            .is_none()
    );
    assert!(talk.exists(), "only the link goes, not what it points to");
    let daily = s.view("", 1).unwrap().inventory;
    assert_eq!(daily.files[build].readers.len(), 5);
    assert_eq!(daily.files[build].aliases.len(), 1);
    assert_eq!(
        daily.files[talk].readers,
        ["Codex", "Cursor", "Antigravity", "Copilot"]
    );

    let off = s.snapshot("").unwrap().workspace.off;
    assert_eq!(off.len(), 2);
    turn(s, "skill on", 2, &[off[0].id.clone()]);
    assert!(build.exists() && home.join(".agents/skills/build/scripts/go").exists());
    assert_eq!(s.snapshot("").unwrap().workspace.off.len(), 1);

    commit(s, request(s, "switch", 1));
    assert_eq!(skills(&f), all);
    assert!(s.snapshot("").unwrap().workspace.off.is_empty());
}

#[test]
fn turning_a_skill_off_leaves_other_profiles_alone() {
    let f = Fixture::new();
    let s = &f.0;
    let [build, talk, _] = &linked_skills(&f)[..] else {
        unreachable!()
    };
    let all = skills(&f);
    duplicate(s);
    duplicate(s);
    turn(s, "skill off", 2, std::slice::from_ref(build));
    commit(s, request(s, "switch", 2));
    assert!(!build.exists());
    let other = s.view("", 3).unwrap();
    assert_eq!(other.inventory.files[build].readers.len(), 5);
    assert!(other.workspace.off.is_empty());

    commit(
        s,
        Request {
            name: "From the second".into(),
            ..request(s, "duplicate", 2)
        },
    );
    assert_eq!(s.view("", 4).unwrap().workspace.off[0].name, "build");
    commit(s, request(s, "switch", 3));
    assert_eq!(skills(&f), all);

    turn(s, "skill off", 3, std::slice::from_ref(talk));
    assert!(!s.roots.home.join(".agents/skills/talk").is_symlink());
    assert!(s.view("", 1).unwrap().inventory.files.contains_key(talk));
    let group = &s.snapshot("").unwrap().workspace.groups[0];
    assert!(group.undo);
    assert_eq!(group.label, "Turned off talk");
    let id = group.id;
    commit(
        s,
        Request {
            id,
            ..request(s, "undo", 3)
        },
    );
    assert_eq!(skills(&f), all);
}

#[test]
fn a_skill_turned_off_in_the_profile_in_use_is_kept_and_comes_back() {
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
    let paths = linked_skills(&f);
    let all = skills(&f);
    for stop in 0..=4 {
        let s = reopen();
        let req = Request {
            paths: paths.clone(),
            ..request(&s, "skill off", 0)
        };
        assert_eq!(s.preview(req).unwrap().changes.len(), 4);
        let plan = s.pending.take().unwrap().plan;
        let id = s.journal(&plan).unwrap();
        s.start_replacement(id, stop).unwrap();
        for (p, d) in plan.changes.iter().take(stop) {
            crate::bundle::replace(p, &d.before, &d.after).unwrap();
        }
        drop(s);
        let s = reopen();
        assert_eq!(skills(&f), all, "stopped after {stop}");
        assert!(s.snapshot("").unwrap().workspace.off.is_empty());
    }
    turn(&reopen(), "skill off", 0, &paths);
    assert!(paths.iter().filter(|p| p.exists()).count() == 1);
    let s = reopen();
    let ids: Vec<_> = s
        .snapshot("")
        .unwrap()
        .workspace
        .off
        .into_iter()
        .map(|o| o.id)
        .collect();
    assert_eq!(ids.len(), 3);
    turn(&s, "skill on", 0, &ids);
    assert_eq!(skills(&f), all);
    assert!(s.snapshot("").unwrap().workspace.off.is_empty());
}

#[test]
fn a_skill_changed_before_the_switch_comes_back_changed() {
    let f = Fixture::new();
    let s = &f.0;
    let build = &linked_skills(&f)[0];
    duplicate(s);
    turn(s, "skill off", 2, std::slice::from_ref(build));
    let old = fs::read_to_string(build).unwrap();
    let new = old.replace("Text", "Newer text");
    s.apply("", &[edit(build, Some(&old), &new)]).unwrap();
    commit(s, request(s, "switch", 2));
    let id = s.snapshot("").unwrap().workspace.off[0].id.clone();
    turn(s, "skill on", 2, &[id]);
    assert_eq!(fs::read_to_string(build).unwrap(), new);
}

#[test]
fn a_crash_while_skills_go_away_puts_everything_back() {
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
    let paths = linked_skills(&f);
    let all = skills(&f);
    let s = reopen();
    duplicate(&s);
    turn(&s, "skill off", 2, &paths);
    drop(s);
    for stop in 0..=4 {
        let s = reopen();
        assert_eq!(
            s.preview(request(&s, "switch", 2)).unwrap().changes.len(),
            4
        );
        let plan = s.pending.take().unwrap().plan;
        let id = s.journal(&plan).unwrap();
        s.start_replacement(id, stop).unwrap();
        for (p, d) in plan.changes.iter().take(stop) {
            crate::bundle::replace(p, &d.before, &d.after).unwrap();
        }
        assert_eq!(skills(&f) == all, stop == 0);
        drop(s);
        drop(reopen());
        assert_eq!(skills(&f), all, "stopped after {stop}");
    }
}

#[test]
fn skills_outside_reach_and_in_projects_cannot_be_turned_off() {
    let f = Fixture::new();
    let s = &f.0;
    let home = &s.roots.home;
    let other = outside(&f);
    let far = other.put("far/SKILL.md", DOC);
    fs::create_dir_all(home.join(".gemini")).unwrap();
    std::os::unix::fs::symlink(&other.0.roots.home, home.join(".gemini/skills")).unwrap();
    let off = |scope: &str, p: &Path| {
        s.preview(Request {
            scope: scope.into(),
            paths: vec![p.into()],
            ..request(s, "skill off", 0)
        })
        .is_err()
    };
    assert!(s.snapshot("").unwrap().inventory.files.contains_key(&far));
    assert!(off("", &far));
    let p = f.put("repo/.claude/skills/build/SKILL.md", DOC);
    let repo = home.join("repo");
    s.remember(&repo).unwrap();
    assert!(off(repo.to_str().unwrap(), &p));
    assert!(far.exists() && p.exists());
}

#[test]
fn profiles_saved_before_skills_could_be_off_still_open() {
    let f = Fixture::new();
    let s = &f.0;
    f.put(".claude/CLAUDE.md", "a");
    duplicate(s);
    let data: Vec<u8> =
        s.db.query_row("SELECT data FROM profiles WHERE id=2", [], |r| r.get(0))
            .unwrap();
    let mut old: serde_json::Value = serde_json::from_slice(&data).unwrap();
    assert!(old.as_object_mut().unwrap().remove("off").is_some());
    s.db.execute(
        "UPDATE profiles SET data=? WHERE id=2",
        [serde_json::to_vec(&old).unwrap()],
    )
    .unwrap();
    assert!(s.view("", 2).unwrap().workspace.draft);
}

#[test]
fn every_project_stays_listed_and_missing_ones_are_marked() {
    let f = Fixture::new();
    let s = &f.0;
    for i in 0..12 {
        let p = f.put(&format!("code/{i}/AGENTS.md"), "x");
        s.remember(p.parent().unwrap()).unwrap();
    }
    let gone = s.roots.home.join("code/3");
    fs::remove_dir_all(&gone).unwrap();
    let list = s.snapshot("").unwrap().recent;
    assert_eq!(list.len(), 12);
    for p in &list {
        assert_eq!(p.gone, Path::new(&p.path) == gone, "{}", p.path);
    }
}

#[test]
fn only_an_archived_profile_can_be_deleted() {
    let f = Fixture::new();
    let s = &f.0;
    f.put(".claude/CLAUDE.md", "a");
    duplicate(s);
    assert!(s.manage(&request(s, "delete profile", 2)).is_err());
    assert!(s.manage(&request(s, "delete profile", 1)).is_err());
    s.manage(&request(s, "archive", 2)).unwrap();
    s.manage(&request(s, "delete profile", 2)).unwrap();
    assert!(s.manage(&request(s, "restore profile", 2)).is_err());
    let left = s.snapshot("").unwrap().workspace;
    assert_eq!((left.profiles.len(), left.personal.len()), (1, 1));
    duplicate(s);
    assert!(
        s.view("", 3).unwrap().workspace.draft,
        "ids are never reused"
    );
}

#[test]
fn starters_are_drafts_and_switching_back_restores_the_original() {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../src/starters.json")).unwrap();
    let mut names = std::collections::HashSet::new();
    for template in catalog["profiles"].as_array().unwrap() {
        let name = template["name"].as_str().unwrap();
        assert!(names.insert(name));
        let expected = template["skills"].as_array().unwrap();
        assert!(expected.len() >= 2);
        let f = Fixture::new();
        let file = f.put("codex-user/AGENTS.md", "# Original\r\n");
        let s = &f.0;
        commit(
            s,
            Request {
                starter: name.into(),
                name: name.into(),
                ..request(s, "duplicate", 1)
            },
        );
        let draft = s.view("", 2).unwrap();
        assert_eq!(draft.workspace.active, 1);
        assert!(draft.workspace.draft);
        assert_eq!(fs::read_to_string(&file).unwrap(), "# Original\r\n");
        let skills: Vec<_> = draft
            .inventory
            .files
            .values()
            .filter(|v| v.kind == "skill")
            .collect();
        assert_eq!(skills.len(), expected.len() * 2);
        for id in expected {
            let id = id.as_str().unwrap();
            let definition = &catalog["skills"][id];
            let slug = format!("tackroom-{id}");
            let mut readers = std::collections::HashSet::new();
            for skill in skills.iter().filter(|s| s.name == slug) {
                assert!(skill.warning.is_none() && !skill.path.exists());
                assert_eq!(skill.description, definition["trigger"]);
                assert_eq!(
                    skill
                        .path
                        .parent()
                        .unwrap()
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap(),
                    slug
                );
                for step in definition["steps"].as_array().unwrap() {
                    assert!(
                        skill
                            .text
                            .as_ref()
                            .unwrap()
                            .contains(step.as_str().unwrap())
                    );
                }
                readers.extend(skill.readers.iter().copied());
            }
            assert_eq!(readers.len(), 5, "{slug}");
        }
        let style = draft
            .inventory
            .files
            .values()
            .find(|item| item.kind == "style")
            .unwrap();
        assert!(!style.path.exists());
        assert_eq!(style.readers, ["Claude Code"]);
        assert!(
            style
                .text
                .as_ref()
                .unwrap()
                .contains("keep-coding-instructions: true")
        );
        for path in draft.inventory.destinations.values() {
            assert!(
                draft.inventory.files[path]
                    .text
                    .as_ref()
                    .unwrap()
                    .contains(name)
            );
        }
        commit(s, request(s, "switch", 2));
        assert!(fs::read_to_string(&file).unwrap().contains(name));
        assert!(skills.iter().all(|v| v.path.exists()));
        assert!(
            fs::read_to_string(&style.path)
                .unwrap()
                .contains(template["style"]["text"].as_str().unwrap())
        );
        assert!(!s.roots.claude.join("settings.json").exists());
        commit(s, request(s, "switch", 1));
        assert!(!style.path.exists());
        assert_eq!(fs::read_to_string(file).unwrap(), "# Original\r\n");
        assert!(skills.iter().all(|v| !v.path.exists()));
    }
}

#[test]
fn starter_respects_shared_roots_and_never_replaces_a_skill() {
    let f = Fixture::new();
    let s = &f.0;
    let root = s.roots.home.join(".agents/skills");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&s.roots.claude).unwrap();
    std::os::unix::fs::symlink(&root, s.roots.claude.join("skills")).unwrap();
    let starter = || Request {
        starter: "Debugging".into(),
        name: "Trial".into(),
        ..request(s, "duplicate", 1)
    };
    let preview = s.preview(starter()).unwrap();
    let changes = serde_json::to_value(&preview.changes).unwrap();
    let entry = changes
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["path"] == root.join("tackroom-trace-failure").to_str().unwrap())
        .unwrap();
    assert_eq!(entry["readers"].as_array().unwrap().len(), 5);
    let skill = f.put(".agents/skills/tackroom-trace-failure/SKILL.md", DOC);
    assert!(s.confirm(preview.token).is_err());
    assert!(s.preview(starter()).is_err());
    assert_eq!(fs::read_to_string(skill).unwrap(), DOC);
    assert_eq!(s.snapshot("").unwrap().workspace.profiles.len(), 1);
}

#[test]
fn starter_writes_the_imported_destination_once() {
    let f = Fixture::new();
    let claude = f.put(".claude/CLAUDE.md", "@~/codex-user/AGENTS.md\n");
    let codex = f.put("codex-user/AGENTS.md", "Shared\n");
    let s = &f.0;
    commit(
        s,
        Request {
            starter: "Test first".into(),
            name: "Trial".into(),
            ..request(s, "duplicate", 1)
        },
    );
    let draft = s.view("", 2).unwrap();
    let files = draft.inventory.files;
    assert_eq!(
        files[&claude].text.as_deref(),
        Some("@~/codex-user/AGENTS.md\n")
    );
    assert!(
        files[&codex]
            .text
            .as_ref()
            .unwrap()
            .contains("## Test first")
    );
    assert_eq!(files[&codex].readers.len(), 2);
}

#[test]
fn template_selection_preserves_a_conflicting_style_and_rejects_empty_sets() {
    let f = Fixture::new();
    let s = &f.0;
    let style = f.put(
        ".claude/output-styles/tackroom-plain-explanation.md",
        "My version",
    );
    let starter = |omit: &[&str]| Request {
        starter: "Grug".into(),
        name: "Trace".into(),
        omit: omit.iter().map(|s| s.to_string()).collect(),
        ..request(s, "duplicate", 1)
    };
    assert!(
        s.preview(starter(&[]))
            .is_err_and(|e| e.contains("Already exists"))
    );
    let all = [
        "style",
        "instructions",
        "test-the-abstraction",
        "trace-the-path",
    ];
    assert!(s.preview(starter(&all)).is_err());
    commit(s, starter(&all[..3]));
    let draft = s.view("", 2).unwrap();
    assert_eq!(
        draft.inventory.files[&style].text.as_deref(),
        Some("My version")
    );
    let changes = serde_json::to_value(&draft.workspace.changes).unwrap();
    let entries = changes.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| {
        entry["path"]
            .as_str()
            .unwrap()
            .ends_with("tackroom-trace-the-path")
    }));
    assert_eq!(fs::read_to_string(style).unwrap(), "My version");
}

#[test]
fn mcp_save_copy_toggle_and_profile_switch_preserves_other_settings() {
    let f = Fixture::new();
    let s = &f.0;
    let claude_json = f.put(
        ".claude.json",
        "{\n  \"numStartups\": 42,\n  \"mcpServers\": {\n    \"docs\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"docs-mcp\"],\n      \"env\": { \"API_KEY\": \"secret-123\" }\n    }\n  }\n}\n",
    );
    let codex_toml = f.put(
        "codex-user/config.toml",
        "# Keep my comment\nmodel = \"gpt-5\"\n",
    );
    let inv = s.snapshot("").unwrap().inventory;
    assert_eq!(inv.mcps.len(), 1);
    assert_eq!(inv.mcps[0].name, "docs");
    assert_eq!(inv.mcps[0].env_keys, ["API_KEY"]);

    // Copy docs from Claude Code (JSON) -> Codex (TOML) preserving comment + env secret
    commit(
        s,
        Request {
            name: "docs".into(),
            source_agent: "Claude Code".into(),
            agent: "Codex".into(),
            ..request(s, "mcp copy", 0)
        },
    );
    let toml_text = fs::read_to_string(&codex_toml).unwrap();
    assert!(toml_text.contains("# Keep my comment"));
    assert!(toml_text.contains("model = \"gpt-5\""));
    assert!(toml_text.contains("secret-123"));

    // Duplicate into a Focus draft and turn off docs for Claude Code there
    duplicate(s);
    commit(
        s,
        Request {
            name: "docs".into(),
            agent: "Claude Code".into(),
            ..request(s, "mcp off", 2)
        },
    );
    // Live file stays untouched while Focus is a draft
    assert!(fs::read_to_string(&claude_json).unwrap().contains("docs-mcp"));
    let draft = s.view("", 2).unwrap();
    assert!(draft.inventory.mcps.iter().all(|m| m.agent != "Claude Code"));
    assert_eq!(draft.workspace.off_mcps.len(), 1);

    // Claude Code updates unrelated session state externally before switching
    let updated = fs::read_to_string(&claude_json)
        .unwrap()
        .replace("42", "99");
    fs::write(&claude_json, updated).unwrap();

    // Switch to Focus: removes docs while preserving numStartups: 99!
    commit(s, request(s, "switch", 2));
    let live_after = fs::read_to_string(&claude_json).unwrap();
    assert!(live_after.contains("\"numStartups\": 99"));
    assert!(!live_after.contains("docs-mcp"));

    // Switch back to Daily: restores docs with its exact env secret while keeping numStartups: 99!
    commit(s, request(s, "switch", 1));
    let restored = fs::read_to_string(&claude_json).unwrap();
    assert!(restored.contains("\"numStartups\": 99"));
    assert!(restored.contains("secret-123"));
}

#[cfg(unix)]
#[test]
fn shared_instruction_linking_via_import_and_symlink() {
    let f = Fixture::new();
    let s = &f.0;
    let codex = f.put("codex-user/AGENTS.md", "# Shared\n\n- Be concise.\n");

    // Link Claude Code via @import
    commit(
        s,
        Request {
            paths: vec![codex.clone()],
            agent: "Claude Code".into(),
            ..request(s, "link instruction", 0)
        },
    );
    let claude = s.roots.claude.join("CLAUDE.md");
    assert!(fs::read_to_string(&claude).unwrap().contains("@~/codex-user/AGENTS.md"));
    let inv = s.snapshot("").unwrap().inventory;
    assert!(inv.files[&codex].readers.contains(&"Claude Code"));

    // Link Antigravity via symlink
    commit(
        s,
        Request {
            paths: vec![codex.clone()],
            agent: "Antigravity".into(),
            ..request(s, "link instruction", 0)
        },
    );
    let gemini = s.roots.home.join(".gemini/GEMINI.md");
    assert!(gemini.is_symlink());
    let inv2 = s.snapshot("").unwrap().inventory;
    assert!(inv2.files[&codex].readers.contains(&"Antigravity"));

    // Undo removes only the symlink, preserving AGENTS.md
    let op = s.snapshot("").unwrap().workspace.groups[0].id;
    commit(
        s,
        Request {
            id: op,
            ..request(s, "undo", 0)
        },
    );
    assert!(!gemini.exists() && !gemini.is_symlink());
    assert!(codex.is_file());
}

#[test]
fn cursor_discovery_dotfiles_and_auto_projects() {
    let f = Fixture::new();
    let s = &f.0;
    let repo = f.put("work/app/.git/HEAD", "ref: refs/heads/main\n");
    let app_dir = repo.parent().unwrap().parent().unwrap().to_path_buf();
    f.put(".cursor/rules/style.mdc", "---\nalwaysApply: true\n---\nUse strict types.\n");
    f.put(".cursor/skills/lint/SKILL.md", DOC);
    f.put("dotfiles/.git/HEAD", "ref: refs/heads/main\n");
    f.put("dotfiles/claude/CLAUDE.md", "# Dotfiles\n");
    std::os::unix::fs::symlink(
        s.roots.home.join("dotfiles/claude"),
        &s.roots.claude,
    )
    .unwrap();
    f.put(
        ".claude.json",
        &serde_json::json!({
            "projects": { app_dir.to_str().unwrap(): {} }
        })
        .to_string(),
    );
    let snap = s.snapshot("").unwrap();
    assert!(snap.inventory.detected.contains(&"Cursor"));
    assert!(snap.inventory.detected.contains(&"Claude Code"));
    assert_eq!(snap.inventory.dotfiles.len(), 1);
    assert_eq!(snap.inventory.dotfiles[0].name, "dotfiles");
    assert_eq!(snap.inventory.dotfiles[0].branch, "main");
    assert!(snap.recent.iter().any(|p| p.path == app_dir.to_str().unwrap() && p.auto));

    // Forgetting an auto-discovered project hides it permanently
    s.manage(&Request {
        paths: vec![app_dir.clone()],
        ..request(s, "forget", 0)
    })
    .unwrap();
    assert!(!s.snapshot("").unwrap().recent.iter().any(|p| p.path == app_dir.to_str().unwrap()));
}

#[test]
fn portable_export_redacts_secrets_and_imports_as_draft() {
    let f = Fixture::new();
    let s = &f.0;
    let claude = f.put(".claude/CLAUDE.md", "# Live\n");
    f.put(
        ".claude.json",
        r#"{"mcpServers":{"db":{"command":"db-mcp","env":{"DB_PASS":"top-secret"}}}}"#,
    );
    let raw = crate::export::export_json(s, 0, false).unwrap();
    assert!(!raw.contains("top-secret"));
    assert!(raw.contains("DB_PASS"));

    let modified = raw.replace("# Live", "# Imported");
    let draft_id = crate::export::import_json(s, &modified, "New Mac").unwrap();
    assert_eq!(fs::read_to_string(&claude).unwrap(), "# Live\n");
    let draft = s.view("", draft_id).unwrap();
    assert_eq!(draft.inventory.files[&claude].text.as_deref(), Some("# Imported\n"));
}
