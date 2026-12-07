//! What happens on GitHub: submissions and moderation.

use std::thread::sleep;
use std::time::Duration;

use serde_json::Value;

use crate::db::{Change, Db, Error, Submission, User};
use crate::github::{var, GitHub, Res};
use crate::package::{self, Files, Package};
use crate::theme::{self, Theme, IMAGES};
use crate::{catalog, preview};

const MIN_ACCOUNT_DAYS: i64 = 30;
const MAX_ISSUES_PER_DAY: usize = 10;
/// Size of each image dropped in the issue.
const MAX_IMAGE: usize = 5 * 1024 * 1024;
const RAW: &str = "https://raw.githubusercontent.com";
/// Form fields, in the order of `IMAGES`.
const IMAGE_FIELDS: [&str; 3] = ["Top background", "Bottom background", "Logo"];

const LABELS: [(&str, &str, &str); 4] = [
    ("theme", "1d76db", "Theme submission"),
    ("report", "d93f0b", "Problem with a published theme"),
    ("remove", "b60205", "Maintainers: take this theme down"),
    (
        "ban",
        "000000",
        "Maintainers: take this theme down and block its author",
    ),
];
const TAGS: [&str; 10] = [
    "dark",
    "light",
    "colorful",
    "minimal",
    "retro",
    "pixel-art",
    "anime",
    "game",
    "nature",
    "seasonal",
];
const LICENSES: [&str; 5] = [
    "db-only",
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
    "CC-BY-NC-4.0",
];

#[derive(Debug, PartialEq)]
enum Content {
    Zip(String),
    /// Theme described in the issue, with a link for each image.
    Fields(Box<Theme>, [Option<String>; 3]),
}

#[derive(Debug, PartialEq)]
struct Form {
    id: String,
    content: Content,
    tags: Vec<String>,
    license: String,
    preview_only: bool,
}

/// Answer below a `### title` heading of an issue form.
fn section<'a>(body: &'a str, title: &str) -> &'a str {
    let mut start = None;
    let mut pos = 0;
    for line in body.split_inclusive('\n') {
        if let Some(h) = line.strip_prefix("### ") {
            if let Some(s) = start {
                return body[s..pos].trim();
            }
            if h.trim() == title {
                start = Some(pos + line.len());
            }
        }
        pos += line.len();
    }
    start.map_or("", |s| body[s..].trim())
}

/// Same as `section`, empty if the field was left blank.
fn answer<'a>(body: &'a str, title: &str) -> &'a str {
    Some(section(body, title))
        .filter(|s| *s != "_No response_")
        .unwrap_or("")
}

/// Links to files attached to the issue, the only ones ever downloaded.
/// `kind` is `files` (zip) or `assets` (image).
fn attachments(text: &str, server: &str, kind: &str) -> Vec<String> {
    let prefix = format!("{server}/user-attachments/{kind}/");
    let mut out: Vec<String> = text
        .match_indices(&prefix)
        .filter_map(|(i, _)| {
            let rest = &text[i + prefix.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || "/._%-".contains(c)))
                .unwrap_or(rest.len());
            let path = &rest[..end];
            let ok = match path.split_once('/') {
                Some((num, name)) => {
                    kind == "files"
                        && !num.is_empty()
                        && num.bytes().all(|c| c.is_ascii_digit())
                        && !name.contains('/')
                        && name.to_lowercase().ends_with(".zip")
                }
                None => {
                    kind == "assets"
                        && path.len() == 36
                        && path.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                }
            };
            ok.then(|| format!("{prefix}{path}"))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn parse_form(body: &str, server: &str, login: &str) -> Result<Form, String> {
    let body = &body.replace("\r\n", "\n");
    let agreement = section(body, "Agreement");
    if !agreement.to_lowercase().contains("- [x]") || agreement.contains("- [ ]") {
        return Err("the agreement box must be checked".into());
    }
    let id = section(body, "Theme ID").to_string();
    crate::db::check_id(&id)?;

    let content = if body.lines().any(|l| l.trim_end() == "### Theme archive") {
        let mut urls = attachments(section(body, "Theme archive"), server, "files");
        Content::Zip(match urls.len() {
            1 => urls.remove(0),
            0 => return Err("no `.zip` file attached under “Theme archive”".into()),
            _ => return Err("attach a single `.zip` file: one issue per theme".into()),
        })
    } else {
        let mut t = Theme {
            name: answer(body, "Name").into(),
            author: login.into(),
            description: answer(body, "Description").into(),
            title: answer(body, "Title").into(),
            ..Default::default()
        };
        theme::parse_settings(answer(body, "Colors and effects"), &mut t)?;
        let mut links = [None, None, None];
        for (i, field) in IMAGE_FIELDS.iter().enumerate() {
            let text = answer(body, field);
            let mut urls = attachments(text, server, "assets");
            links[i] = match urls.len() {
                0 if text.is_empty() => None,
                1 => Some(urls.remove(0)),
                _ => return Err(format!("“{field}” must contain one PNG image, or nothing")),
            };
            t.images[i] = links[i].as_ref().map(|_| IMAGES[i].1.to_string());
        }
        Content::Fields(Box::new(t), links)
    };

    let tags = section(body, "Tags")
        .split(',')
        .filter_map(|t| TAGS.iter().find(|k| **k == t.trim()))
        .map(|t| t.to_string())
        .collect();
    let license = section(body, "License");
    let license = LICENSES
        .iter()
        .find(|l| license.split_whitespace().next() == Some(**l))
        .ok_or("choose a license from the list")?
        .to_string();
    Ok(Form {
        id,
        content,
        tags,
        license,
        preview_only: section(body, "Preview").to_lowercase().contains("- [x]"),
    })
}

/// Days since 1970-01-01 of a `YYYY-MM-DD…` date.
fn days(date: &str) -> Option<i64> {
    let mut it = date.get(..10)?.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468)
}

fn text<'a>(v: &'a Value, key: &str) -> Res<&'a str> {
    v[key].as_str().ok_or(format!("`{key}` missing"))
}

fn has_label(issue: &Value, name: &str) -> bool {
    issue["labels"]
        .as_array()
        .is_some_and(|a| a.iter().any(|l| l["name"] == name))
}

fn user(issue: &Value) -> Res<User> {
    Ok(User {
        login: text(&issue["user"], "login")?.to_string(),
        id: issue["user"]["id"].as_u64().ok_or("user id missing")?,
    })
}

fn issue_number() -> Res<u64> {
    var("ISSUE_NUMBER")?
        .parse()
        .map_err(|_| "bad ISSUE_NUMBER".into())
}

/// Applies `change` on top of the latest commit and pushes it, starting over if
/// someone else pushed meanwhile. `change` returns the commit message, or
/// `None` if there is nothing to do.
fn commit<T>(
    gh: &GitHub,
    target: &str,
    mut change: impl FnMut() -> Result<(Option<String>, T), Error>,
) -> Result<T, Error> {
    let git = |args: &[&str]| gh.git(args).map_err(Error::Internal);
    let mut tries = 0;
    loop {
        git(&["fetch", "--depth=1", "origin", &gh.branch])?;
        git(&["reset", "--hard", "FETCH_HEAD"])?;
        let (message, out) = change()?;
        let Some(message) = message else {
            return Ok(out);
        };
        git(&["add", "-A"])?;
        if git(&["diff", "--cached", "--quiet"]).is_ok() {
            return Ok(out);
        }
        git(&["commit", "-q", "-m", &message])?;
        let refspec = format!("HEAD:refs/heads/{target}");
        let pushed = if target == gh.branch {
            git(&["push", "origin", &refspec])
        } else {
            git(&["push", "--force", "origin", &refspec])
        };
        tries += 1;
        match pushed {
            Ok(()) => return Ok(out),
            Err(e) if tries == 6 => return Err(e),
            Err(_) => sleep(Duration::from_secs(tries * 2)),
        }
    }
}

fn message(change: &Change, id: &str, issue: u64) -> Option<String> {
    match change {
        Change::Added => Some(format!("Add theme {id} (#{issue})")),
        Change::Updated(v) => Some(format!("Update theme {id} to v{v} (#{issue})")),
        Change::Unchanged => None,
    }
}

/// Puts the preview of an unpublished theme on the `drafts` branch and returns
/// its address. The working tree is left alone.
fn draft(gh: &GitHub, issue: u64, p: &Package) -> Result<String, Error> {
    let file = std::env::temp_dir().join(format!("themedb-draft-{issue}.png"));
    std::fs::write(&file, preview::render(p).0)?;
    let path = file.to_string_lossy();
    let push = || -> Res<String> {
        let blob = gh.git_out(&["hash-object", "-w", "--no-filters", &path], "")?;
        let entry = format!("100644 blob {}\tissue-{issue}.png\n", blob.trim());
        let tree = gh.git_out(&["mktree"], &entry)?;
        let text = format!("Preview for #{issue}");
        let mut args = vec!["commit-tree", tree.trim(), "-m", &text];
        // The branch does not exist the first time.
        if gh.git(&["fetch", "--depth=1", "origin", "drafts"]).is_ok() {
            args.extend(["-p", "FETCH_HEAD"]);
        }
        let sha = gh.git_out(&args, "")?.trim().to_string();
        gh.git(&["push", "origin", &format!("{sha}:refs/heads/drafts")])?;
        Ok(format!("{RAW}/{}/{sha}/issue-{issue}.png", gh.repo))
    };
    let mut tries = 0;
    loop {
        tries += 1;
        match push() {
            Ok(url) => return Ok(url),
            Err(e) if tries == 6 => return Err(Error::Internal(e)),
            Err(_) => sleep(Duration::from_secs(tries * 2)),
        }
    }
}

/// Returns the submission, its files and whether only a preview is wanted.
fn prepare(gh: &GitHub, issue: &Value) -> Result<(Submission, Package, bool), Error> {
    let internal = Error::Internal;
    let reject = |m: String| Error::Rejected(m);
    let owner = user(issue).map_err(internal)?;
    // GitHub's clock, no need for ours.
    let date = text(issue, "updated_at").map_err(internal)?[..10].to_string();
    let trusted = matches!(
        issue["author_association"].as_str(),
        Some("OWNER" | "MEMBER" | "COLLABORATOR")
    );
    if !trusted {
        let account = gh
            .get(&format!("/users/{}", owner.login))
            .map_err(internal)?;
        let created = text(&account, "created_at").map_err(internal)?;
        let age = days(&date).zip(days(created)).map_or(0, |(a, b)| a - b);
        if age < MIN_ACCOUNT_DAYS {
            return Err(reject(format!(
                "your GitHub account must be at least {MIN_ACCOUNT_DAYS} days old: \
                 edit this issue once it is"
            )));
        }
        let recent = gh
            .repo_get(&format!(
                "/issues?state=all&labels=theme&creator={}&per_page=50",
                owner.login
            ))
            .map_err(internal)?;
        let today = recent.as_array().map_or(0, |a| {
            a.iter()
                .filter(|i| {
                    i["created_at"]
                        .as_str()
                        .is_some_and(|c| c.starts_with(&date))
                })
                .count()
        });
        if today > MAX_ISSUES_PER_DAY {
            return Err(reject(format!(
                "limit of {MAX_ISSUES_PER_DAY} submissions per day reached: \
                 edit this issue tomorrow to try again"
            )));
        }
    }

    let body = issue["body"].as_str().unwrap_or("");
    let form = parse_form(body, &gh.server, &owner.login).map_err(reject)?;
    let download = |url: &str, what: &str, max: usize| {
        gh.download(url, max).map_err(internal)?.ok_or_else(|| {
            let mb = max / (1024 * 1024);
            reject(format!("{what} can't be found or is too big ({mb} MB max)"))
        })
    };
    let files = match &form.content {
        Content::Zip(url) => {
            package::unzip(&download(url, "the archive", package::MAX_ZIP)?).map_err(reject)?
        }
        Content::Fields(theme, links) => {
            let mut files = Files::from([("theme.cfg".into(), theme.to_cfg().into_bytes())]);
            for (i, url) in links.iter().enumerate() {
                if let Some(url) = url {
                    let what = format!("“{}”", IMAGE_FIELDS[i]);
                    files.insert(IMAGES[i].1.into(), download(url, &what, MAX_IMAGE)?);
                }
            }
            files
        }
    };
    let package = package::rebuild(files).map_err(reject)?;
    let submission = Submission {
        id: form.id,
        owner,
        tags: form.tags,
        license: form.license,
        issue: issue["number"].as_u64(),
        date,
        trusted,
    };
    Ok((submission, package, form.preview_only))
}

/// `themedb submit`: a submission issue was opened or edited.
pub fn submit(db: &Db) -> Res<()> {
    let gh = GitHub::from_env()?;
    let n = issue_number()?;
    // Read again: the event may be older than the last edit.
    let issue = gh.repo_get(&format!("/issues/{n}"))?;
    if issue["state"] != "open" || !has_label(&issue, "theme") || issue["user"]["type"] != "User" {
        println!("nothing to do for issue {n}");
        return Ok(());
    }
    let auto = std::env::var("AUTO_PUBLISH").unwrap_or_default() != "false";

    let result = prepare(&gh, &issue).and_then(|(s, p, preview_only)| {
        let id = &s.id;
        if preview_only {
            commit(&gh, &gh.branch, || {
                db.submit(&s, &p, true)?;
                Ok((None, ()))
            })?;
            let image = draft(&gh, n, &p)?;
            let text = format!(
                "👀 Preview of `{id}` (texts are drawn as bars):\n\n![preview]({image})\n\n\
                 Edit the issue to change it. When you like it, untick “Preview only” to publish."
            );
            return gh.comment(n, &text).map_err(Error::Internal);
        }
        if !auto {
            let branch = format!("submission/issue-{n}");
            let changed = commit(&gh, &branch, || {
                let change = db.submit(&s, &p, false)?;
                let message = message(&change, id, n);
                Ok((message, change != Change::Unchanged))
            })?;
            if !changed {
                return Ok(());
            }
            let image = draft(&gh, n, &p)?;
            let body = format!("Submitted by {} in #{n}.\n\nCloses #{n}", s.owner.login);
            gh.pull_request(&branch, &format!("Theme: {id}"), &body)
                .map_err(Error::Internal)?;
            let text = format!(
                "✅ Your theme is valid. A maintainer will review it before it goes online.\n\n\
                 ![preview]({image})"
            );
            return gh.comment(n, &text).map_err(Error::Internal);
        }
        commit(&gh, &gh.branch, || {
            let change = db.submit(&s, &p, false)?;
            if change != Change::Unchanged {
                catalog::generate(db, &gh.repo, Some(id))?;
            }
            Ok((message(&change, id, n), ()))
        })?;
        let answer = || -> Res<()> {
            let sha = gh.git_out(&["rev-parse", "HEAD"], "")?;
            let (sha, page) = (sha.trim(), format!("{}/{}", gh.server, gh.repo));
            gh.comment(
                n,
                &format!(
                    "🎉 `{id}` is published: [download]({page}/raw/HEAD/zips/{id}.zip) · \
                     [all themes]({page}#themes)\n\n\
                     ![preview]({RAW}/{}/{sha}/previews/{id}.png)\n\n\
                     To update it, open a new submission with the same theme ID.",
                    gh.repo
                ),
            )?;
            gh.close(n, "completed")
        };
        answer().map_err(Error::Internal)
    });

    match result {
        Ok(()) => Ok(()),
        Err(Error::Rejected(why)) => gh.comment(
            n,
            &format!(
                "❌ This theme can't be published yet: {why}.\n\n\
                 Edit the issue to fix it (new files go in place of the old ones), \
                 it will be checked again automatically."
            ),
        ),
        Err(Error::Internal(e)) => {
            gh.comment(
                n,
                "⚠️ Something went wrong on our side. Edit the issue to try again; \
                 if it keeps happening, a maintainer will have a look.",
            )?;
            Err(e)
        }
    }
}

/// `themedb moderate`: a maintainer added the `remove` or `ban` label.
pub fn moderate(db: &Db) -> Res<()> {
    let gh = GitHub::from_env()?;
    let n = issue_number()?;
    let issue = gh.repo_get(&format!("/issues/{n}"))?;
    let ban = match var("LABEL")?.as_str() {
        "ban" => Some(user(&issue)?),
        "remove" => None,
        l => return Err(format!("unexpected label {l}")),
    };
    let result = commit(&gh, &gh.branch, || {
        let removed = db.remove(n, ban.clone())?;
        if !removed.is_empty() {
            catalog::generate(db, &gh.repo, Some(""))?;
        }
        let what = match (removed.is_empty(), &ban) {
            (true, None) => None,
            (true, Some(u)) => Some(format!("Ban user {} (#{n})", u.id)),
            (false, None) => Some(format!("Remove {} (#{n})", removed.join(", "))),
            (false, Some(u)) => Some(format!(
                "Remove {}, ban user {} (#{n})",
                removed.join(", "),
                u.id
            )),
        };
        Ok((what, removed))
    });
    let removed = match result {
        Ok(r) => r,
        Err(Error::Rejected(e) | Error::Internal(e)) => return Err(e),
    };
    let body = match (removed.is_empty(), &ban) {
        (false, _) => format!("🗑️ Removed by a maintainer: `{}`.", removed.join("`, `")),
        (true, Some(_)) => "🚫 Closed by a maintainer.".into(),
        (true, None) => "No published theme comes from this issue, nothing was removed. \
                         Put the label on the issue that published the theme \
                         (linked from the README)."
            .into(),
    };
    gh.comment(n, &body)?;
    if !removed.is_empty() || ban.is_some() {
        gh.close(n, "not_planned")?;
    }
    Ok(())
}

/// `themedb sync`: a person pushed to the repository. Brings the generated files
/// up to date, and creates the labels: issue forms ignore the missing ones.
pub fn sync(db: &Db) -> Res<()> {
    let gh = GitHub::from_env()?;
    for (name, color, text) in LABELS {
        gh.ensure_label(name, color, text)?;
    }
    commit(&gh, &gh.branch, || {
        catalog::generate(db, &gh.repo, None)?;
        Ok((Some("Update catalog".into()), ()))
    })
    .map_err(|e| match e {
        Error::Rejected(e) | Error::Internal(e) => e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GH: &str = "https://github.com";

    fn body(id: &str, zip: &str, license: &str, check: &str) -> String {
        format!(
            "### Theme ID\r\n\r\n{id}\r\n\r\n### Theme archive\r\n\r\n{zip}\r\n\r\n### Tags\r\n\r\n\
             dark, hacked, anime\r\n\r\n### License\r\n\r\n{license}\r\n\r\n\
             ### Agreement\r\n\r\n- [{check}] I agree"
        )
    }

    #[test]
    fn form() {
        let zip = "[a.zip](https://github.com/user-attachments/files/12/a.zip)";
        let f = parse_form(&body("nuit", zip, "CC-BY-4.0 (credit)", "X"), GH, "me").unwrap();
        assert_eq!(
            f,
            Form {
                id: "nuit".into(),
                content: Content::Zip("https://github.com/user-attachments/files/12/a.zip".into()),
                tags: vec!["dark".into(), "anime".into()],
                license: "CC-BY-4.0".into(),
                preview_only: false,
            }
        );
        assert!(parse_form(&body("nuit", zip, "CC-BY-4.0", " "), GH, "me").is_err());
        assert!(parse_form(&body("../x", zip, "CC-BY-4.0", "x"), GH, "me").is_err());
        assert!(parse_form(&body("nuit", zip, "WTF", "x"), GH, "me").is_err());
        assert!(parse_form("", GH, "me").is_err());
    }

    #[test]
    fn only_github_attachments() {
        for bad in [
            "https://evil.com/user-attachments/files/1/a.zip",
            "https://github.com.evil.com/user-attachments/files/1/a.zip",
            "https://github.com/user-attachments/files/1/../../x/a.zip",
            "https://github.com/user-attachments/files/x/a.zip",
            "https://github.com/user-attachments/files/1/a.exe",
            "https://github.com/someone/repo/files/1/a.zip",
        ] {
            assert!(
                attachments(bad, GH, "files").is_empty()
                    && attachments(bad, GH, "assets").is_empty(),
                "{bad}"
            );
        }
    }

    #[test]
    fn dates() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2000-03-01T00:00:00Z"), Some(11017));
        assert_eq!(days("2024-03-01").unwrap() - days("2024-02-28").unwrap(), 2);
        assert_eq!(days("nope"), None);
    }

    const CREATE: &str = include_str!("../../.github/ISSUE_TEMPLATE/1-create-theme.yml");
    const UPLOAD: &str = include_str!("../../.github/ISSUE_TEMPLATE/2-upload-zip.yml");

    /// The forms and the bot must agree on every field and choice.
    #[test]
    fn matches_issue_forms() {
        let common = ["Theme ID", "Tags", "License", "Preview", "Agreement"];
        let create = ["Name", "Description", "Title", "Colors and effects"];
        let has = |form: &str, s: &str| assert!(form.contains(&format!("label: {s}\n")), "{s}");
        for form in [CREATE, UPLOAD] {
            common.iter().for_each(|s| has(form, s));
            for s in TAGS.iter().chain(&LICENSES) {
                assert!(form.contains(&format!("        - {s}")), "{s}");
            }
        }
        create
            .iter()
            .chain(&IMAGE_FIELDS)
            .for_each(|s| has(CREATE, s));
        has(UPLOAD, "Theme archive");
    }

    /// The prefilled block lists every setting, with the launcher's defaults.
    #[test]
    fn prefilled_settings() {
        let start = CREATE.find("value: |\n        # Colors").unwrap();
        let block = &CREATE[start + 9..];
        let block = &block[..block.find("  - type:").unwrap()];
        let mut t = Theme::default();
        theme::parse_settings(block, &mut t).unwrap();
        assert_eq!(t, Theme::default());
        for k in theme::COLORS.iter().chain(&theme::EFFECTS) {
            assert!(block.contains(&format!("        {k} = ")), "{k}");
        }
    }

    #[test]
    fn created_in_the_issue() {
        let uuid = "01234567-89ab-cdef-0123-456789abcdef";
        let body = format!(
            "### Theme ID\n\nnuit\n\n### Name\n\nNuit\n\n### Description\n\n_No response_\n\n\
             ### Colors and effects\n\n```text\n# Colors\ntext = #000000\n```\n\n\
             ### Top background\n\n<img src=\"{GH}/user-attachments/assets/{uuid}\" />\n\n\
             ### Logo\n\n_No response_\n\n### License\n\nCC0-1.0 (x)\n\n\
             ### Preview\n\n- [x] Preview only\n\n### Agreement\n\n- [x] ok"
        );
        let f = parse_form(&body, GH, "me").unwrap();
        assert!(f.preview_only);
        let Content::Fields(t, links) = f.content else {
            panic!()
        };
        assert_eq!((t.name.as_str(), t.author.as_str()), ("Nuit", "me"));
        assert_eq!(t.description, "");
        assert!(links[0].as_ref().unwrap().ends_with(uuid) && links[2].is_none());
        assert!(t.to_cfg().contains("background_top = \"top.png\""));
        let bad = body.replace(uuid, "../../evil");
        assert!(parse_form(&bad, GH, "me").is_err());
    }
}
