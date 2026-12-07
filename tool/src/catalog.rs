//! Files generated next to the themes: `index.json`, `zips/`, `previews/`,
//! `thumbs/` and the gallery in `README.md`.

use std::fs;

use serde_json::json;
use sha2::{Digest, Sha256};

use crate::db::{Db, Error};
use crate::{package, preview};

const START: &str = "<!-- catalog:start -->\n";
const END: &str = "<!-- catalog:end -->";
const COLUMNS: usize = 3;

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Regenerates everything. With `changed`, only that preview is drawn again
/// (and the missing ones).
pub fn generate(db: &Db, repo: &str, changed: Option<&str>) -> Result<usize, Error> {
    let root = &db.root;
    let metas = db.metas()?;
    for (dir, ext) in [("zips", ".zip"), ("previews", ".png"), ("thumbs", ".png")] {
        fs::create_dir_all(root.join(dir))?;
        for e in fs::read_dir(root.join(dir))? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if !name
                .strip_suffix(ext)
                .is_some_and(|id| metas.contains_key(id))
            {
                fs::remove_file(e.path())?;
            }
        }
    }

    let mut list = Vec::new();
    let mut cells = Vec::new();
    for (id, meta) in &metas {
        let p = db.load(id)?;
        let t = &p.theme;
        let zip = package::zip(id, &p.files);
        fs::write(root.join(format!("zips/{id}.zip")), &zip)?;
        let png = root.join(format!("previews/{id}.png"));
        let thumb = root.join(format!("thumbs/{id}.png"));
        if changed.is_none_or(|c| c == id) || !png.exists() || !thumb.exists() {
            let (full, small) = preview::render(&p);
            fs::write(&png, full)?;
            fs::write(&thumb, small)?;
        }
        let files: Vec<_> = p
            .files
            .iter()
            .map(|(name, d)| json!({ "name": name, "size": d.len(), "sha256": sha256(d) }))
            .collect();
        list.push(json!({
            "id": id,
            "name": t.name,
            "author": t.author,
            "owner": meta.owner.login,
            "description": t.description,
            "version": meta.version,
            "tags": meta.tags,
            "license": meta.license,
            "created": meta.created,
            "updated": meta.updated,
            "preview": format!("previews/{id}.png"),
            "thumb": format!("thumbs/{id}.png"),
            "zip": format!("zips/{id}.zip"),
            "size": zip.len(),
            "sha256": sha256(&zip),
            "path": format!("themes/{id}/"),
            "files": files,
        }));

        let github = format!("https://github.com/{repo}");
        let source = meta.issues.last().map_or(String::new(), |n| {
            format!(" · <a href=\"{github}/issues/{n}\">issue</a>")
        });
        // One line of HTML: Markdown is not interpreted inside.
        cells.push(format!(
            "<td align=\"center\" valign=\"top\" width=\"33%\">\
             <img src=\"previews/{id}.png\" width=\"240\" alt=\"{id}\"><br>\
             <b>{name}</b><br>{desc}<br>\
             <sub><code>{id}</code> v{v} · by <a href=\"https://github.com/{login}\">{login}</a>\
             {tags} · {license}</sub><br>\
             <a href=\"{github}/raw/HEAD/zips/{id}.zip\">Download</a>{source} · \
             <a href=\"{github}/issues/new?template=3-report-theme.yml&amp;theme-id={id}\">report\
             </a></td>\n",
            name = esc(&t.name),
            desc = esc(&t.description),
            v = meta.version,
            login = esc(&meta.owner.login),
            license = esc(&meta.license),
            tags = meta
                .tags
                .iter()
                .map(|t| format!(" · {}", esc(t)))
                .collect::<String>(),
        ));
    }

    let index = json!({ "schema": 1, "themes": list });
    fs::write(
        root.join("index.json"),
        serde_json::to_string_pretty(&index)? + "\n",
    )?;

    let path = root.join("README.md");
    let readme = fs::read_to_string(&path)?;
    let (Some(a), Some(b)) = (readme.find(START), readme.find(END)) else {
        return Err(Error::Internal("README.md: catalog markers missing".into()));
    };
    let rows: String = cells
        .chunks(COLUMNS)
        .map(|r| format!("<tr>\n{}</tr>\n", r.concat()))
        .collect();
    let table = format!("<table>\n{rows}</table>\n");
    let head = &readme[..a + START.len()];
    fs::write(&path, format!("{head}{table}{}", &readme[b..]))?;
    Ok(metas.len())
}
