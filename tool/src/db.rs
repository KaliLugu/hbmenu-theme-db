//! The database: `themes/<id>/` and `moderation.json`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::image;
use crate::package::{self, Files, Package};
use crate::theme::IMAGES;

pub const MAX_NEW_PER_DAY: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub login: String,
    /// Logins can change hands, ids cannot.
    pub id: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub owner: User,
    pub version: u32,
    pub tags: Vec<String>,
    pub license: String,
    /// Issues that published this theme, oldest first.
    pub issues: Vec<u64>,
    pub created: String,
    pub updated: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Moderation {
    pub blocked_ids: Vec<String>,
    pub banned_users: Vec<User>,
}

pub struct Submission {
    pub id: String,
    pub owner: User,
    pub tags: Vec<String>,
    pub license: String,
    pub issue: Option<u64>,
    /// `YYYY-MM-DD`
    pub date: String,
    /// Maintainers skip the daily limit.
    pub trusted: bool,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    Added,
    Updated(u32),
    Unchanged,
}

pub enum Error {
    /// Shown to the submitter.
    Rejected(String),
    /// Our problem, not theirs.
    Internal(String),
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Internal(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Internal(e.to_string())
    }
}

pub struct Db {
    pub root: PathBuf,
}

/// The id is a folder name in git, on Windows and on a FAT SD card.
pub fn check_id(id: &str) -> Result<(), String> {
    let ok = (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_'))
        && id.as_bytes()[0].is_ascii_alphanumeric();
    if !ok {
        return Err(
            "the theme ID must be 1 to 32 characters among `a-z`, `0-9`, `-` and `_`, \
             and start with a letter or a digit"
                .into(),
        );
    }
    let device = id.len() == 4
        && (id.starts_with("com") || id.starts_with("lpt"))
        && id.as_bytes()[3].is_ascii_digit();
    if device || matches!(id, "con" | "prn" | "aux" | "nul") {
        return Err(format!("the theme ID `{id}` is reserved"));
    }
    Ok(())
}

impl Db {
    pub fn new(root: impl Into<PathBuf>) -> Db {
        Db { root: root.into() }
    }

    fn dir(&self, id: &str) -> PathBuf {
        self.root.join("themes").join(id)
    }

    pub fn metas(&self) -> Result<BTreeMap<String, Meta>, Error> {
        let mut out = BTreeMap::new();
        for e in fs::read_dir(self.root.join("themes"))? {
            let e = e?;
            if e.file_type()?.is_dir() {
                let id = e.file_name().to_string_lossy().into_owned();
                let meta = fs::read(e.path().join("meta.json"))
                    .map_err(|e| Error::Internal(format!("{id}/meta.json: {e}")))?;
                out.insert(id, serde_json::from_slice(&meta)?);
            }
        }
        Ok(out)
    }

    /// Theme files, without `meta.json`.
    fn files(&self, id: &str) -> Result<Files, Error> {
        let mut out = Files::new();
        for e in fs::read_dir(self.dir(id))? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if !e.file_type()?.is_file() {
                return Err(Error::Internal(format!("{id}/{name} is not a file")));
            }
            if name != "meta.json" {
                out.insert(name, fs::read(e.path())?);
            }
        }
        Ok(out)
    }

    /// Loads a stored theme and checks that it is exactly what the tool writes.
    pub fn load(&self, id: &str) -> Result<Package, Error> {
        let bad = |e: &str| Error::Internal(format!("themes/{id}: {e}"));
        check_id(id).map_err(|e| bad(&e))?;
        let files = self.files(id)?;
        let (theme, images) = package::open(files.clone()).map_err(|e| bad(&e))?;
        if files["theme.cfg"] != theme.to_cfg().as_bytes() {
            return Err(bad(
                "theme.cfg is not in canonical form, use `themedb import`",
            ));
        }
        for ((_, name), img) in IMAGES.iter().zip(&images) {
            let Some(img) = img else { continue };
            let png = files.get(*name).ok_or_else(|| bad("misnamed image"))?;
            if !image::is_bare(png) || image::size(png) != Some((img.width, img.height)) {
                return Err(bad(&format!("{name} has metadata or the wrong size")));
            }
        }
        Ok(Package {
            theme,
            files,
            images,
        })
    }

    pub fn moderation(&self) -> Result<Moderation, Error> {
        Ok(serde_json::from_slice(&fs::read(
            self.root.join("moderation.json"),
        )?)?)
    }

    /// Adds or updates a theme, if its submitter is allowed to.
    /// With `dry_run`, only checks that it would work.
    pub fn submit(&self, s: &Submission, p: &Package, dry_run: bool) -> Result<Change, Error> {
        let reject = |m: String| Err(Error::Rejected(m));
        if let Err(e) = check_id(&s.id) {
            return reject(e);
        }
        let moderation = self.moderation()?;
        if moderation.banned_users.iter().any(|u| u.id == s.owner.id) {
            return reject("this account can no longer publish themes".into());
        }
        if moderation.blocked_ids.contains(&s.id) {
            return reject(format!("the theme ID `{}` is not available", s.id));
        }

        let metas = self.metas()?;
        let (mut meta, change) = match metas.get(&s.id) {
            Some(m) if m.owner.id != s.owner.id => {
                return reject(format!(
                    "the theme ID `{}` is already used by another author, choose another one",
                    s.id
                ));
            }
            Some(m) => {
                let mut new = m.clone();
                let same_files = self.files(&s.id)? == p.files;
                if same_files && m.tags == s.tags && m.license == s.license {
                    // Remember a new issue anyway: `remove` must work from it.
                    if s.issue.is_none_or(|n| m.issues.contains(&n)) {
                        return Ok(Change::Unchanged);
                    }
                } else {
                    new.version += 1;
                }
                let version = new.version;
                (new, Change::Updated(version))
            }
            None => {
                let today = metas
                    .values()
                    .filter(|m| m.owner.id == s.owner.id && m.created == s.date)
                    .count();
                if !s.trusted && today >= MAX_NEW_PER_DAY {
                    return reject(format!(
                        "limit of {MAX_NEW_PER_DAY} new themes per day reached: \
                         edit this issue tomorrow to try again"
                    ));
                }
                let new = Meta {
                    owner: s.owner.clone(),
                    version: 1,
                    tags: vec![],
                    license: String::new(),
                    issues: vec![],
                    created: s.date.clone(),
                    updated: String::new(),
                };
                (new, Change::Added)
            }
        };
        if dry_run {
            return Ok(change);
        }
        meta.owner = s.owner.clone();
        meta.tags = s.tags.clone();
        meta.license = s.license.clone();
        meta.updated = s.date.clone();
        if let Some(n) = s.issue.filter(|n| !meta.issues.contains(n)) {
            meta.issues.push(n);
        }

        let dir = self.dir(&s.id);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        for (name, data) in &p.files {
            fs::write(dir.join(name), data)?;
        }
        write_json(&dir.join("meta.json"), &meta)?;
        Ok(change)
    }

    /// Removes the themes published by an issue and blocks their ids.
    pub fn remove(&self, issue: u64, ban: Option<User>) -> Result<Vec<String>, Error> {
        let mut moderation = self.moderation()?;
        let mut removed = Vec::new();
        for (id, meta) in self.metas()? {
            if meta.issues.contains(&issue) {
                fs::remove_dir_all(self.dir(&id))?;
                if !moderation.blocked_ids.contains(&id) {
                    moderation.blocked_ids.push(id.clone());
                }
                removed.push(id);
            }
        }
        if let Some(u) = ban {
            if !moderation.banned_users.iter().any(|b| b.id == u.id) {
                moderation.banned_users.push(u);
            }
        }
        write_json(&self.root.join("moderation.json"), &moderation)?;
        // Git does not keep empty folders.
        fs::create_dir_all(self.root.join("themes"))?;
        Ok(removed)
    }
}

fn write_json(path: &Path, v: &impl Serialize) -> Result<(), Error> {
    Ok(fs::write(path, serde_json::to_string_pretty(v)? + "\n")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{rebuild, Files};

    fn pkg(name: &str) -> Package {
        let cfg = format!("theme = {{ name = \"{name}\"; title = \"x\"; }};");
        rebuild(Files::from([("theme.cfg".into(), cfg.into_bytes())]))
            .ok()
            .unwrap()
    }

    fn sub(id: &str, user: u64, issue: u64) -> Submission {
        Submission {
            id: id.into(),
            owner: User {
                login: format!("u{user}"),
                id: user,
            },
            tags: vec![],
            license: "CC0-1.0".into(),
            issue: Some(issue),
            date: "2026-01-01".into(),
            trusted: false,
        }
    }

    fn rejected(r: Result<Change, Error>) -> bool {
        matches!(r, Err(Error::Rejected(_)))
    }

    #[test]
    fn life_of_a_theme() {
        let root = std::env::temp_dir().join(format!("themedb-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("themes")).unwrap();
        write_json(&root.join("moderation.json"), &Moderation::default())
            .ok()
            .unwrap();
        let db = Db::new(&root);
        let go = |s: &Submission, p: &Package| db.submit(s, p, false);

        assert!(db.submit(&sub("a", 1, 1), &pkg("A"), true).ok() == Some(Change::Added));
        assert!(db.metas().ok().unwrap().is_empty());
        assert!(go(&sub("a", 1, 1), &pkg("A")).ok() == Some(Change::Added));
        assert!(go(&sub("a", 1, 1), &pkg("A")).ok() == Some(Change::Unchanged));
        assert!(go(&sub("a", 1, 2), &pkg("A")).ok() == Some(Change::Updated(1)));
        assert!(go(&sub("a", 1, 3), &pkg("A2")).ok() == Some(Change::Updated(2)));
        assert!(db.load("a").is_ok());
        // Catalog
        fs::write(
            root.join("README.md"),
            "top\n<!-- catalog:start -->\n<!-- catalog:end -->\nend",
        )
        .unwrap();
        fs::create_dir_all(root.join("zips")).unwrap();
        fs::write(root.join("zips/gone.zip"), "x").unwrap();
        crate::catalog::generate(&db, "o/r", None).ok().unwrap();
        let readme = fs::read_to_string(root.join("README.md")).unwrap();
        assert!(readme.starts_with("top\n") && readme.ends_with("\nend"));
        assert!(readme.contains("<b>A2</b>"));
        assert!(root.join("zips/a.zip").exists() && root.join("previews/a.png").exists());
        assert!(!root.join("zips/gone.zip").exists());
        // Someone else's theme
        assert!(rejected(go(&sub("a", 2, 4), &pkg("B"))));
        // Daily limit
        assert!(go(&sub("b", 1, 5), &pkg("B")).is_ok());
        assert!(go(&sub("c", 1, 6), &pkg("C")).is_ok());
        assert!(rejected(go(&sub("d", 1, 7), &pkg("D"))));
        // Removal through any of its issues, the id stays blocked
        assert_eq!(db.remove(2, None).ok().unwrap(), ["a"]);
        assert!(rejected(go(&sub("a", 1, 8), &pkg("A"))));
        // Ban, even from an issue that published nothing
        assert!(db
            .remove(99, Some(sub("", 1, 0).owner))
            .ok()
            .unwrap()
            .is_empty());
        assert!(rejected(go(&sub("b", 1, 9), &pkg("B2"))));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ids() {
        for ok in ["a", "nuit-2", "my_theme", "com10"] {
            assert!(check_id(ok).is_ok(), "{ok}");
        }
        for bad in ["", "A", "../x", "-a", "é", "con", "lpt1", &"a".repeat(33)] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }
}
