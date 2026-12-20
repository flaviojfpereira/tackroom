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

fn target(store: &Store, scope: &str, agent: &str) -> Result<PathBuf, String> {
    let project = !scope.is_empty();
    let dir = if project {
        Path::new(scope)
    } else {
        &store.roots.home
    };
    let folder = match agent {
        "Claude Code" if !project => store.roots.claude.join("skills"),
        "Claude Code" => dir.join(".claude/skills"),
        "Cursor" => dir.join(".cursor/skills"),
        "Antigravity" if !project => dir.join(".gemini/config/skills"),
        "Codex" | "Antigravity" => dir.join(".agents/skills"),
        "Copilot" if !project => store.roots.copilot.join("skills"),
        "Copilot" => dir.join(".github/skills"),
        _ => return Err("Choose a tool".into()),
    };
    Ok(if project {
        folder
    } else {
        store.roots.real(folder)
    })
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
            return Err("This skill is a link to another folder. Copy it from there.".into());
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
        let root = if (manual || policy) && r.agent == "Codex" && r.scope.is_empty() {
            plan.notes.push(
                "Goes to Codex's own folder, because only Codex follows its start rules.".into(),
            );
            store.roots.real(store.roots.codex.join("skills"))
        } else {
            target(store, &r.scope, &r.agent)?
        };
        let readers: Vec<String> = inv.readers(&root).iter().map(|s| s.to_string()).collect();
        if (manual || policy) && readers.len() > 1 {
            plan.blocks.push(format!(
                "{name} may only start when you ask for it. {} share this folder and may ignore that.",
                readers.join(", ")
            ));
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
                    .push(format!("Already available · {}", dest.display()));
                continue;
            }
            return Err("There is already a link with this name. Choose a new name.".into());
        }
        let before = current(&dest)?;
        if before != Image::Missing && before.text().is_none() {
            return Err("Refusing to replace a non-skill folder".into());
        }
        plan.sources.insert(source.into(), bundle.clone());
        for k in fields.as_mapping().ok_or("Invalid skill header")?.keys() {
            let key = k.as_str().ok_or("Invalid metadata key")?;
            match key {
                "name" | "description" | "license" | "metadata" | "disable-model-invocation" => (),
                "compatibility" | "argument-hint" => plan.notes.push(format!(
                    "Check · other tools may read \"{key}\" differently"
                )),
                _ => plan.blocks.push(format!(
                    "{name} uses the setting \"{key}\", which {} may not know. Remove it first.",
                    r.agent
                )),
            }
        }
        if let Some(problem) = missing(&text, |p| bundle.get(Path::new(p)).is_some()) {
            plan.blocks.push(format!("{name} · {problem}"))
        }
        if text.contains("!\x60")
            || text.contains("!\n\x60\x60\x60")
            || text.contains("!\x60\x60\x60")
        {
            plan.blocks.push(format!(
                "{name} runs shell commands while it loads. Other tools can't do that."
            ))
        }
        if text.contains('$') || text.contains("~/") {
            plan.notes.push(format!(
                "Check · {name} mentions variables or paths in your home folder"
            ))
        }
        if bundle.get(Path::new("agents/openai.yaml")).is_some() && r.agent != "Codex" {
            plan.blocks.push(format!(
                "{name} has Codex settings (agents/openai.yaml) that {} ignores.",
                r.agent
            ))
        }
        let Image::Folder(files, _) = &mut bundle else {
            return Err("Select an owned skill folder".into());
        };
        let mut body = text.clone();
        if manual {
            if r.agent != "Codex" || r.link {
                plan.blocks.push(format!(
                    "{name} may only start when you ask for it. {} can't promise that here.",
                    r.agent
                ))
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
                plan.notes.push(
                    "Changed · agents/openai.yaml tells Codex to start it only when you ask."
                        .into(),
                );
            }
        }
        if name != &old {
            let line = header
                .lines()
                .find(|l| l.starts_with("name:"))
                .ok_or("Rename requires a standalone name field")?;
            body = body.replacen(line, &format!("name: {name}"), 1);
            plan.notes.push(format!("Changed · {old} → {name}"));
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
                            "Changed · {prefix}{rel} → {}/{rel}",
                            dest.display()
                        ));
                    } else {
                        output.push_str(&prefix);
                        plan.notes
                            .push(format!("Check · still points to {prefix}{rel}"))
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
                return Err("This skill can't be shared by link. Copy it instead.".into());
            }
            bundle = Image::Link(source.into());
            plan.notes.push(format!(
                "One shared copy · edits to {} reach every tool. Undo removes only the link.",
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
            return Err("Other tools share that skill. Choose a new name for your copy.".into());
        }
        if before != Image::Missing && !r.replace {
            plan.blocks.push(format!(
                "A different {name} is already there. Replace it or give this one a new name."
            ))
        }
        if readers.len() > 1 {
            plan.notes.push(format!(
                "Shared folder · {} all read it",
                readers.join(", ")
            ))
        }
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
