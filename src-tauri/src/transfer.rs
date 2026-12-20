use crate::{
    bundle::Image,
    discovery::{Inventory, metadata},
    profiles::{Delta, Plan, Request},
    store::{Store, error, location},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

fn target(store: &Store, scope: &str, agent: &str) -> Result<(PathBuf, Vec<String>), String> {
    let project = !scope.is_empty();
    let dir = if project {
        Path::new(scope)
    } else {
        &store.roots.home
    };
    let p = match agent {
        "Claude Code" if !project => store.roots.claude.join("skills"),
        "Claude Code" => dir.join(".claude/skills"),
        "Antigravity" if !project => dir.join(".gemini/config/skills"),
        "Codex" | "Antigravity" => dir.join(".agents/skills"),
        "Copilot" => dir.join(if project {
            ".github/skills"
        } else {
            ".copilot/skills"
        }),
        _ => return Err("Choose a harness".into()),
    };
    let ids = if p.ends_with(".agents/skills") {
        vec!["Codex".into(), "Antigravity".into(), "Copilot".into()]
    } else if project && agent == "Claude Code" {
        vec![agent.into(), "Copilot".into()]
    } else {
        vec![agent.into()]
    };
    Ok((p, ids))
}

pub fn missing(text: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || "()[]\"'\x60<>,".contains(c))
        .map(|s| s.trim_start_matches("./").trim_end_matches('.'))
        .find(|s| {
            ["scripts/", "references/", "assets/"]
                .iter()
                .any(|prefix| s.starts_with(prefix))
                && !s.ends_with('/')
                && !s.contains(['$', '*', '{'])
                && !s.contains("..")
                && !exists(s)
        })
        .map(|p| format!("Missing resource · {p}"))
}

pub fn prepare(
    store: &Store,
    r: &Request,
    inv: &Inventory,
    plan: &mut Plan,
    current: &impl Fn(&Path) -> Result<Image, String>,
    origin: Option<&BTreeMap<PathBuf, Image>>,
) -> Result<(), String> {
    if r.paths.is_empty() || (r.paths.len() > 1 && !r.name.is_empty()) {
        return Err("Rename one skill at a time".into());
    }

    for path in &r.paths {
        let item = inv
            .files
            .get(path)
            .filter(|i| i.kind == "skill")
            .ok_or("Select a discovered skill")?;
        let source = path.parent().ok_or("Missing source")?;
        if item.path != *path && !item.aliases.contains(path) {
            return Err("Externally maintained link · inspect its source outside Relay".into());
        }
        let mut bundle = origin
            .and_then(|m| m.get(source))
            .cloned()
            .unwrap_or_default();
        if bundle == Image::Missing {
            bundle = Image::load(source)?;
        }
        let text = bundle.text().ok_or("Missing UTF-8 SKILL.md")?.to_owned();
        if item.text.as_ref() != Some(&text) {
            return Err("Source changed. Refresh first.".into());
        }
        let (old, _, warning) = metadata(&text, "skill", false);
        if let Some(w) = warning {
            return Err(w);
        }
        let name = if r.name.is_empty() { &old } else { &r.name };
        if name.len() > 64
            || !name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || name.starts_with('-')
            || name.ends_with('-')
            || name.contains("--")
        {
            return Err("Use a lowercase, hyphenated skill name (up to 64 characters)".into());
        }
        let header = text
            .lines()
            .skip(1)
            .take_while(|line| !matches!(*line, "---" | "..."))
            .collect::<Vec<_>>()
            .join("\n");
        let fields: yaml_serde::Value = yaml_serde::from_str(&header).map_err(error)?;
        let manual = fields
            .get("disable-model-invocation")
            .map(|v| v.as_bool().ok_or("Invalid invocation policy"))
            .transpose()?
            .unwrap_or(false);
        let policy = bundle.get(Path::new("agents/openai.yaml")).is_some();
        let (root, readers) = if (manual || policy) && r.agent == "Codex" && r.scope.is_empty() {
            plan.notes.push(
                "Codex-only destination · keep invocation policy out of shared skill folders."
                    .into(),
            );
            (store.roots.codex.join("skills"), vec!["Codex".to_owned()])
        } else {
            target(store, &r.scope, &r.agent)?
        };
        if (manual || policy) && readers.len() > 1 {
            plan.notes
                .push("Blocked · shared readers may ignore invocation restrictions".into());
        }
        let dest = root.join(name);
        if (dest == source && current(source)? == bundle)
            || (item.readers.contains(&r.agent.as_str())
                && origin.is_none()
                && !dest.exists()
                && r.name.is_empty()
                && plan.draft == 0
                && !r.replace)
        {
            plan.notes
                .push(format!("Already available · {}", item.path.display()));
            continue;
        }
        let disk = Image::load(&dest)?;
        if let Image::Link(_) = disk {
            if dest.canonicalize().is_ok_and(|p| p == source) {
                plan.notes
                    .push(format!("Already available by link · {}", dest.display()));
                continue;
            }
            return Err("Destination is a link. Choose a new name.".into());
        }
        let mut before = current(&dest)?;
        if plan.draft != 0 && before == Image::Missing {
            before = disk.clone()
        }
        if before != Image::Missing && before.text().is_none() {
            return Err("Refusing to replace a non-skill folder".into());
        }
        plan.sources.insert(source.into(), bundle.clone());
        for k in fields.as_mapping().ok_or("Invalid skill header")?.keys() {
            let key = k.as_str().ok_or("Invalid metadata key")?;
            match key {
                "name" | "description" | "license" | "metadata" | "disable-model-invocation" => (),
                "compatibility" | "argument-hint" => plan
                    .notes
                    .push(format!("Unresolved · verify {key} for {name}")),
                _ => plan.notes.push(format!(
                    "Blocked · verify unsupported {key} in {name} before copying"
                )),
            }
        }
        if let Some(problem) = missing(&text, |p| bundle.get(Path::new(p)).is_some()) {
            plan.notes.push(format!("Blocked · {name} · {problem}"))
        }
        if text.contains("!\x60")
            || text.contains("!\n\x60\x60\x60")
            || text.contains("!\x60\x60\x60")
        {
            plan.notes
                .push("Blocked · shell preprocessing cannot be transferred safely".into())
        }
        if text.contains('$') || text.contains("~/") {
            plan.notes.push(format!(
                "Unresolved · check variables and local paths in {name}"
            ))
        }
        if bundle.get(Path::new("agents/openai.yaml")).is_some() && r.agent != "Codex" {
            plan.notes
                .push("Blocked · target may ignore Codex policy or tool dependencies".into())
        }
        let Image::Folder(files, _) = &mut bundle else {
            return Err("Select an owned skill folder".into());
        };
        let mut body = text.clone();
        if manual {
            if r.agent != "Codex" || r.link {
                plan.notes
                    .push("Blocked · manual invocation cannot be guaranteed here".into())
            } else {
                let Image::Folder(agents, _) = files
                    .entry("agents".into())
                    .or_insert_with(|| Image::Folder(BTreeMap::new(), 0o755))
                else {
                    return Err("Invalid agents directory".into());
                };
                if agents.contains_key("openai.yaml") {
                    return Err("Existing Codex policy requires manual review".into());
                }
                agents.insert(
                    "openai.yaml".into(),
                    Image::File(
                        b"policy:\n  allow_implicit_invocation: false\n".to_vec(),
                        0o644,
                    ),
                );
                plan.notes.push("Converted · agents/openai.yaml disables implicit invocation for Codex. Kept in the private Codex folder.".into());
            }
        }
        if name != &old {
            let line = header
                .lines()
                .find(|l| l.starts_with("name:"))
                .ok_or("Rename requires a standalone name field")?;
            body = body.replacen(line, &format!("name: {name}"), 1);
            plan.notes.push(format!("Converted · {old} → {name}"));
        }
        let prefix = format!("{}/", location(source)?);
        if body.contains(&prefix) {
            let mut output = String::new();
            for (i, part) in body.split(&prefix).enumerate() {
                if i > 0 {
                    let rel = part
                        .split(|c: char| c.is_whitespace() || "()[]\"'\x60<>,".contains(c))
                        .next()
                        .unwrap_or("");
                    if !rel.is_empty()
                        && !rel.contains("..")
                        && plan.sources[source].get(Path::new(rel)).is_some()
                    {
                        output.push_str(&format!("{}/", location(&dest)?));
                        plan.notes.push(format!(
                            "Converted · {prefix}{rel} → {}/{rel}",
                            dest.display()
                        ));
                    } else {
                        output.push_str(&prefix);
                        plan.notes.push(format!("Unresolved · {prefix}{rel}"))
                    }
                }
                output.push_str(part)
            }
            body = output;
        }
        if let Some(Image::File(data, _)) = files.get_mut("SKILL.md") {
            *data = body.as_bytes().to_vec()
        }
        if r.link {
            if r.agent != "Codex"
                || origin.is_some()
                || plan.draft != 0
                || body != text
                || source.starts_with(&dest)
                || dest.starts_with(source)
                || source.canonicalize().map_err(error)? != source
                || item.path != *path
                || !item.aliases.is_empty()
                || !store.stable_link(source)?
            {
                return Err("Link requires a stable, private source, unchanged metadata and a live Codex destination".into());
            }
            bundle = Image::Link(source.into());
            plan.notes.push(format!(
                "Shared link · edits to {} reach all readers. Undo removes only the link.",
                source.display()
            ));
        }
        if before == bundle {
            plan.notes
                .push(format!("Already available · {}", dest.display()));
            continue;
        }
        if inv
            .files
            .get(&dest.join("SKILL.md"))
            .is_some_and(|v| !v.aliases.is_empty() || v.path != dest.join("SKILL.md"))
        {
            return Err("Shared destination. Choose a new name for a private copy.".into());
        }
        if before != Image::Missing && !r.replace {
            plan.notes.push(format!(
                "Blocked · {} exists. Rename or explicitly replace.",
                dest.display()
            ))
        }
        if readers.len() > 1 {
            plan.notes
                .push(format!("Shared destination · {}", readers.join(", ")))
        }
        plan.notes.push(format!(
            "Preserved · {name} resources and permissions. Verify external tools before use."
        ));
        if plan
            .changes
            .insert(
                dest,
                Delta {
                    before,
                    after: bundle,
                    base: None,
                    readers: readers.clone(),
                },
            )
            .is_some()
        {
            return Err("Two sources target the same folder".into());
        }
    }
    Ok(())
}
