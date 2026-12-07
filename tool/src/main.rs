mod bot;
mod catalog;
mod db;
mod github;
mod image;
mod libconfig;
mod package;
mod preview;
mod theme;

use std::process::ExitCode;

use db::{Db, Error, Submission, User};

const USAGE: &str = "usage (from the root of the repository):
  themedb check                  check every stored theme
  themedb generate               update index.json, zips, previews and the gallery
  themedb import <zip> <id> <login> <user-id> <license> <YYYY-MM-DD> [tag…]
                                 add a theme by hand
In GitHub Actions: submit, moderate, sync";

fn run(args: &[&str]) -> Result<(), String> {
    let db = Db::new(".");
    let show = |e| match e {
        Error::Rejected(e) | Error::Internal(e) => e,
    };
    match args {
        ["check"] => {
            let metas = db.metas().map_err(show)?;
            for id in metas.keys() {
                db.load(id).map_err(show)?;
            }
            db.moderation().map_err(show)?;
            println!("{} themes OK", metas.len());
            Ok(())
        }
        ["generate"] => {
            let repo = std::env::var("GITHUB_REPOSITORY")
                .unwrap_or_else(|_| "KaliLugu/hbmenu-theme-db".into());
            let n = catalog::generate(&db, &repo, None).map_err(show)?;
            println!("{n} themes in the catalog");
            Ok(())
        }
        ["import", zip, id, login, user, license, date, tags @ ..] => {
            let bytes = std::fs::read(zip).map_err(|e| format!("{zip}: {e}"))?;
            let p = package::unzip(&bytes).and_then(package::rebuild)?;
            let s = Submission {
                id: id.to_string(),
                owner: User {
                    login: login.to_string(),
                    id: user.parse().map_err(|_| "bad user id")?,
                },
                tags: tags.iter().map(|t| t.to_string()).collect(),
                license: license.to_string(),
                issue: None,
                date: date.to_string(),
                trusted: true,
            };
            println!("{id}: {:?}", db.submit(&s, &p, false).map_err(show)?);
            Ok(())
        }
        ["submit"] => bot::submit(&db),
        ["moderate"] => bot::moderate(&db),
        ["sync"] => bot::sync(&db),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
