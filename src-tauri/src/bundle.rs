use crate::store::{check_parents, error, location};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash, Clone, Default, Debug)]
pub enum Image {
    #[default]
    Missing,
    File(Vec<u8>, u32),
    Folder(BTreeMap<String, Image>, u32),
    Link(PathBuf),
}

impl Image {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut budget = (16 * 1024 * 1024, 2048);
        check_parents(path.parent().ok_or("Missing parent")?)?;
        Self::scan(path, &mut budget, 0).map_err(|e| format!("{} · {e}", path.display()))
    }
    fn scan(path: &Path, left: &mut (u64, usize), depth: usize) -> Result<Self, String> {
        let m = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && depth == 0 => {
                return Ok(Self::Missing);
            }
            Err(e) => return Err(error(e)),
        };
        if depth > 20 || left.1 == 0 {
            return Err("Bundle exceeds 20 levels or 2048 entries".into());
        }
        left.1 -= 1;
        if m.is_symlink() && depth == 0 {
            return Ok(Self::Link(fs::read_link(path).map_err(error)?));
        }
        let mode = m.mode() & 0o777;
        if m.is_file() && m.nlink() == 1 {
            left.0 = left.0.checked_sub(m.len()).ok_or("Bundle exceeds 16 MiB")?;
            Ok(Self::File(fs::read(path).map_err(error)?, mode))
        } else if m.is_dir() {
            let mut children = BTreeMap::new();
            for entry in fs::read_dir(path).map_err(error)? {
                let p = entry.map_err(error)?.path();
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("Unsupported filename")?;
                let lower = name.to_ascii_lowercase();
                if lower == ".git"
                    || lower.starts_with(".env")
                    || matches!(
                        lower.as_str(),
                        "credentials.json" | "auth.json" | ".mcp.json" | "id_rsa" | "id_ed25519"
                    )
                    || lower.ends_with(".pem")
                    || lower.ends_with(".key")
                    || lower.ends_with(".p12")
                    || matches!(
                        lower.as_str(),
                        "credentials" | "hooks.json" | "mcp.json" | ".npmrc" | ".netrc"
                    )
                {
                    return Err(format!("Excluded private resource · {name}"));
                }
                children.insert(name.into(), Self::scan(&p, left, depth + 1)?);
            }
            Ok(Self::Folder(children, mode))
        } else {
            Err(format!(
                "Unsupported link or special file · {}",
                path.display()
            ))
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::File(data, _) => std::str::from_utf8(data).ok(),
            Self::Folder(files, _) => files.get("SKILL.md")?.text(),
            _ => None,
        }
    }
    pub fn with_text(&self, text: &str) -> Self {
        match self {
            Self::File(_, mode) => Self::File(text.into(), *mode),
            Self::Folder(files, mode) => {
                let mut files = files.clone();
                if let Some(main) = files.get_mut("SKILL.md") {
                    *main = main.with_text(text);
                }
                Self::Folder(files, *mode)
            }
            _ => Self::File(text.into(), 0o600),
        }
    }
    pub fn size(&self) -> u64 {
        match self {
            Self::File(b, _) => b.len() as u64,
            Self::Folder(c, _) => c.values().map(Self::size).sum(),
            _ => 0,
        }
    }
    pub fn listing(&self, base: &Path, out: &mut BTreeMap<PathBuf, String>) {
        let s = match self {
            Self::Missing => return,
            Self::Link(p) => format!("Link → {}", p.display()),
            Self::Folder(entries, m) => {
                for (k, v) in entries {
                    v.listing(&base.join(k), out)
                }
                format!("Folder · {m:o}")
            }
            Self::File(b, m) => format!(
                "{} · {} B · {m:o}",
                if self.text().is_none() || b.contains(&0) {
                    "Binary"
                } else {
                    "Text"
                },
                b.len()
            ),
        };
        out.insert(base.into(), s);
    }
    pub fn get(&self, relative: &Path) -> Option<&Self> {
        let mut image = self;
        for name in relative.iter() {
            let Self::Folder(files, _) = image else {
                return None;
            };
            image = files.get(name.to_str()?)?;
        }
        Some(image)
    }
    fn stage(&self, path: &Path) -> Result<(), String> {
        match self {
            Self::File(data, mode) => {
                let mut out = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(path)
                    .map_err(error)?;
                out.write_all(data).map_err(error)?;
                out.set_permissions(fs::Permissions::from_mode(*mode))
                    .map_err(error)?;
                out.sync_all().map_err(error)
            }
            Self::Folder(entries, mode) => {
                fs::create_dir(path).map_err(error)?;
                for (name, img) in entries {
                    img.stage(&path.join(name))?;
                }
                fs::set_permissions(path, fs::Permissions::from_mode(*mode)).map_err(error)
            }
            Self::Link(dest) => symlink(dest, path).map_err(error),
            Self::Missing => Ok(()),
        }
    }
}

fn cpath(path: &Path) -> Result<CString, String> {
    CString::new(location(path)?).map_err(error)
}
pub fn space(path: &Path, bytes: u64) -> Result<(), String> {
    let p = path
        .ancestors()
        .find(|p| p.exists())
        .ok_or("Missing volume")?;
    let name = cpath(p)?;
    let mut info = std::mem::MaybeUninit::uninit();
    // statvfs initializes the full structure only on success.
    if unsafe { libc::statvfs(name.as_ptr(), info.as_mut_ptr()) } != 0 {
        return Err(error(std::io::Error::last_os_error()));
    }
    let info = unsafe { info.assume_init() };
    if info.f_bavail as u64 * info.f_frsize < bytes + 1024 * 1024 {
        return Err(format!("Insufficient disk space · {}", p.display()));
    }
    Ok(())
}

pub fn replace(path: &Path, before: &Image, after: &Image) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing destination folder")?;
    check_parents(parent)?;
    fs::create_dir_all(parent).map_err(error)?;
    let tmp = parent.join(format!(
        ".tackroom-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(error)?
            .as_nanos()
    ));
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&tmp)
        .map_err(error)?;
    let staged = tmp.join("payload");
    let result = (|| {
        after.stage(&staged)?;
        if Image::load(path)? != *before {
            return Err(format!("Changed before replacement · {}", path.display()));
        }
        let (from, to, flags) = match (before, after) {
            (_, Image::Missing) => (path, staged.as_path(), libc::RENAME_EXCL),
            (Image::Missing, _) => (staged.as_path(), path, libc::RENAME_EXCL),
            _ => (staged.as_path(), path, libc::RENAME_SWAP),
        };
        let (a, b) = (cpath(from)?, cpath(to)?);
        // Keep a populated folder atomic and never replace an unexpected new destination.
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), flags) } != 0 {
            return Err(error(std::io::Error::last_os_error()));
        }
        if Image::load(&staged)? != *before {
            return Err(format!("Concurrent edit preserved in {}", staged.display()));
        }
        if Image::load(path)? != *after {
            return Err(format!("Verification failed · {}", path.display()));
        }
        Ok(())
    })();
    if result.is_ok() || Image::load(&staged).is_ok_and(|i| i == *after) {
        let _ = fs::remove_dir_all(tmp);
    }
    result
}
