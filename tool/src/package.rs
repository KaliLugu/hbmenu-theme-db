//! From an untrusted zip to a clean set of files.
//!
//! Nothing received is ever published as is: `theme.cfg` is rewritten and every
//! image is re-encoded from its pixels.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::image::{self, Image};
use crate::theme::{self, Theme, IMAGES};

pub const MAX_ZIP: usize = 1024 * 1024 + 64 * 1024;
/// Total size of a theme's files, in the zip and once rebuilt.
pub const MAX_THEME: usize = 1024 * 1024;
const MAX_CFG: usize = 16 * 1024;
const MAX_ENTRIES: usize = 32;
/// Bigger images are refused, the others are resized.
const MAX_SIDE: u32 = 4096;

pub type Files = BTreeMap<String, Vec<u8>>;
/// Decoded images, in `IMAGES` order.
pub type Images = [Option<Image>; 3];

pub struct Package {
    pub theme: Theme,
    /// `theme.cfg` and the published images.
    pub files: Files,
    pub images: Images,
}

/// File names come from the submitter and end up in a Markdown comment.
pub fn code(s: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| !c.is_control() && *c != '`')
        .take(80)
        .collect();
    format!("`{clean}`")
}

/// Extracts a zip in memory. Every file must sit in the same folder.
pub fn unzip(bytes: &[u8]) -> Result<Files, String> {
    let unreadable = "the archive is not a readable zip (or is password-protected)";
    if bytes.len() > MAX_ZIP {
        return Err("the archive is too big (1 MB max)".into());
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| unreadable)?;
    if zip.len() > MAX_ENTRIES {
        return Err("the archive contains too many files".into());
    }
    let mut folder: Option<String> = None;
    let mut files = Files::new();
    let mut left = MAX_THEME;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|_| unreadable)?;
        let path = entry.name().replace('\\', "/");
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let junk = path.starts_with("__MACOSX/")
            || matches!(name, ".DS_Store" | "Thumbs.db" | "desktop.ini");
        if entry.is_dir() || name.is_empty() || junk {
            continue;
        }
        if entry.is_symlink() || path.starts_with('/') || path.split('/').any(|p| p == "..") {
            return Err(format!("forbidden path in the archive: {}", code(&path)));
        }
        if *folder.get_or_insert_with(|| dir.to_string()) != dir {
            return Err("the archive must contain a single theme, in a single folder".into());
        }
        let (name, mut data) = (name.to_string(), Vec::new());
        // Sizes announced by the zip are not trusted.
        entry
            .take(left as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| unreadable)?;
        if data.len() > left {
            return Err("the theme is too big once extracted (1 MB max)".into());
        }
        left -= data.len();
        // The SD card is case-insensitive.
        if files.insert(name.to_lowercase(), data).is_some() {
            return Err(format!("{} is there twice", code(&name)));
        }
    }
    Ok(files)
}

/// Checks that `files` is a theme and nothing else. Images come out at the size
/// of the screens.
pub fn open(mut files: Files) -> Result<(Theme, Images), String> {
    let cfg = files
        .remove("theme.cfg")
        .ok_or("no `theme.cfg` found: this is not a theme")?;
    if cfg.len() > MAX_CFG {
        return Err("`theme.cfg` is too big (16 KB max)".into());
    }
    let cfg = String::from_utf8(cfg).map_err(|_| "`theme.cfg` is not UTF-8 text")?;
    let theme = theme::parse(&cfg)?;

    let mut images = [None, None, None];
    let mut used = Vec::new();
    for (i, (key, _)) in IMAGES.iter().enumerate() {
        let Some(src) = &theme.images[i] else {
            continue;
        };
        let lower = src.to_lowercase();
        let bytes = files
            .get(&lower)
            .ok_or_else(|| format!("{} ({key}) is not in the archive", code(src)))?;
        let img = image::decode(bytes, |w, h| {
            if w > MAX_SIDE || h > MAX_SIDE {
                return Err(format!("must be {MAX_SIDE}×{MAX_SIDE} at most"));
            }
            Ok(())
        })
        .map_err(|e| format!("{} {e}", code(src)))?;
        images[i] = Some(match *key {
            "background_top" => image::cover(img, 400, 240),
            "background_bottom" => image::cover(img, 320, 240),
            _ => image::fit(img, 400, 240),
        });
        used.push(lower);
    }
    if let Some(extra) = files.keys().find(|k| !used.contains(k)) {
        return Err(format!(
            "{} is not used by `theme.cfg`: only the theme's own images are accepted",
            code(extra)
        ));
    }
    Ok((theme, images))
}

/// `open`, then writes brand new files.
pub fn rebuild(files: Files) -> Result<Package, String> {
    let (theme, images) = open(files)?;
    let mut out = Files::from([("theme.cfg".to_string(), theme.to_cfg().into_bytes())]);
    for ((_, file), img) in IMAGES.iter().zip(&images) {
        if let Some(img) = img {
            out.insert(file.to_string(), image::encode(img));
        }
    }
    if out.values().map(Vec::len).sum::<usize>() > MAX_THEME {
        return Err("the theme is too big (1 MB max)".into());
    }
    Ok(Package {
        theme,
        files: out,
        images,
    })
}

/// Reproducible zip, to extract in `sdmc:/config/3ds-hbmenu/themes/`.
pub fn zip(id: &str, files: &Files) -> Vec<u8> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        let method = if name.ends_with(".png") {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let opts = SimpleFileOptions::default()
            .compression_method(method)
            .last_modified_time(zip::DateTime::default());
        w.start_file(format!("{id}/{name}"), opts)
            .expect("in-memory write");
        w.write_all(data).expect("in-memory write");
    }
    w.finish().expect("in-memory write").into_inner()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn raw_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    pub const CFG: &[u8] = b"theme = { name = \"T\"; background_top = \"Bg.png\"; };";

    fn top() -> Vec<u8> {
        image::encode(&Image::filled(400, 240, [9, 9, 9, 255]))
    }

    fn run(files: &[(&str, &[u8])]) -> Result<Package, String> {
        unzip(&raw_zip(files)).and_then(rebuild)
    }

    #[test]
    fn payloads_do_not_survive() {
        let img = [top(), b"MZ evil".to_vec()].concat();
        let p = run(&[
            ("x/theme.cfg", CFG),
            ("x/bg.PNG", &img),
            ("__MACOSX/x/._bg", b""),
        ])
        .unwrap();
        assert_eq!(p.files.keys().collect::<Vec<_>>(), ["theme.cfg", "top.png"]);
        assert!(image::is_bare(&p.files["top.png"]));
        // Same result from our own zip.
        let again = unzip(&zip("x", &p.files)).and_then(rebuild).unwrap();
        assert_eq!(again.files, p.files);
    }

    #[test]
    fn rejects_everything_else() {
        let t = top();
        let wide = image::encode(&Image::filled(MAX_SIDE + 1, 1, [0; 4]));
        let bomb = vec![0u8; MAX_THEME + 1];
        type Case<'a> = (&'a str, &'a [(&'a str, &'a [u8])]);
        let cases: [Case; 9] = [
            ("no cfg", &[("bg.png", &t)]),
            ("missing image", &[("theme.cfg", CFG)]),
            ("huge image", &[("theme.cfg", CFG), ("bg.png", &wide)]),
            ("not a png", &[("theme.cfg", CFG), ("bg.png", b"MZ")]),
            (
                "extra",
                &[("theme.cfg", CFG), ("bg.png", &t), ("a.3dsx", b"x")],
            ),
            ("two folders", &[("a/theme.cfg", CFG), ("b/bg.png", &t)]),
            ("traversal", &[("../theme.cfg", CFG), ("../bg.png", &t)]),
            ("case twice", &[("theme.cfg", CFG), ("THEME.cfg", CFG)]),
            ("bomb", &[("theme.cfg", CFG), ("bg.png", &bomb)]),
        ];
        for (what, files) in cases {
            assert!(run(files).is_err(), "{what}");
        }
        assert!(unzip(b"hello").is_err());
    }
}
