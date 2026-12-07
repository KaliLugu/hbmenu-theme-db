//! GitHub API and git, as used inside GitHub Actions.

use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

pub type Res<T> = Result<T, String>;

pub fn var(name: &str) -> Res<String> {
    env::var(name).map_err(|_| format!("{name} is not set"))
}

pub struct GitHub {
    agent: ureq::Agent,
    api: String,
    pub server: String,
    pub repo: String,
    pub branch: String,
    token: String,
}

impl GitHub {
    pub fn from_env() -> Res<GitHub> {
        // The bot resets the working tree: never do that on someone's machine.
        if var("GITHUB_ACTIONS")? != "true" {
            return Err("this command only runs in GitHub Actions".into());
        }
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent("hbmenu-theme-db")
            .timeout_global(Some(std::time::Duration::from_secs(60)))
            .build()
            .into();
        Ok(GitHub {
            agent,
            api: var("GITHUB_API_URL")?,
            server: var("GITHUB_SERVER_URL")?,
            repo: var("GITHUB_REPOSITORY")?,
            branch: var("DEFAULT_BRANCH")?,
            token: var("GITHUB_TOKEN")?,
        })
    }

    /// Returns the HTTP status and the JSON body (`null` if empty).
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Res<(u16, Value)> {
        let req = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.api))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        let err = |e: String| format!("{method} {path}: {e}");
        let res = match body {
            Some(b) => self.agent.run(
                req.header("Content-Type", "application/json")
                    .body(b.to_string())
                    .map_err(|e| err(e.to_string()))?,
            ),
            None => self
                .agent
                .run(req.body(()).map_err(|e| err(e.to_string()))?),
        };
        let mut res = res.map_err(|e| err(e.to_string()))?;
        let text = res
            .body_mut()
            .read_to_string()
            .map_err(|e| err(e.to_string()))?;
        Ok((
            res.status().as_u16(),
            serde_json::from_str(&text).unwrap_or(Value::Null),
        ))
    }

    fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Res<Value> {
        match self.call(method, path, body)? {
            (200..=299, v) => Ok(v),
            (s, v) => Err(format!("{method} {path}: HTTP {s} {}", v["message"])),
        }
    }

    pub fn get(&self, path: &str) -> Res<Value> {
        self.ok("GET", path, None)
    }

    pub fn repo_get(&self, path: &str) -> Res<Value> {
        self.get(&format!("/repos/{}{path}", self.repo))
    }

    pub fn comment(&self, issue: u64, body: &str) -> Res<()> {
        let path = format!("/repos/{}/issues/{issue}/comments", self.repo);
        self.ok("POST", &path, Some(json!({ "body": body })))?;
        Ok(())
    }

    pub fn close(&self, issue: u64, reason: &str) -> Res<()> {
        let path = format!("/repos/{}/issues/{issue}", self.repo);
        let body = json!({ "state": "closed", "state_reason": reason });
        self.ok("PATCH", &path, Some(body))?;
        Ok(())
    }

    /// Creates a label unless it exists.
    pub fn ensure_label(&self, name: &str, color: &str, description: &str) -> Res<()> {
        let path = format!("/repos/{}/labels", self.repo);
        let body = json!({ "name": name, "color": color, "description": description });
        match self.call("POST", &path, Some(body))? {
            (200..=299 | 422, _) => Ok(()),
            (s, v) => Err(format!("POST {path}: HTTP {s} {}", v["message"])),
        }
    }

    /// Opens a pull request; an already open one is fine.
    pub fn pull_request(&self, head: &str, title: &str, body: &str) -> Res<()> {
        let owner = self.repo.split('/').next().unwrap_or("");
        let open = self.repo_get(&format!("/pulls?state=open&head={owner}:{head}"))?;
        if open.as_array().is_some_and(|a| !a.is_empty()) {
            return Ok(());
        }
        let path = format!("/repos/{}/pulls", self.repo);
        let pr = json!({ "title": title, "body": body, "head": head, "base": self.branch });
        self.ok("POST", &path, Some(pr))?;
        Ok(())
    }

    /// Downloads an attachment, without sending the token. `None`: missing or too big.
    pub fn download(&self, url: &str, max: usize) -> Res<Option<Vec<u8>>> {
        let mut res = self
            .agent
            .get(url)
            .call()
            .map_err(|e| format!("{url}: {e}"))?;
        if res.status() == 404 {
            return Ok(None);
        }
        if res.status() != 200 {
            return Err(format!("{url}: HTTP {}", res.status()));
        }
        match res
            .body_mut()
            .with_config()
            .limit(max as u64 + 1)
            .read_to_vec()
        {
            Ok(v) => Ok(Some(v)),
            Err(ureq::Error::BodyExceedsLimit(_)) => Ok(None),
            Err(e) => Err(format!("{url}: {e}")),
        }
    }

    pub fn git(&self, args: &[&str]) -> Res<()> {
        print!("{}", self.git_out(args, "")?);
        Ok(())
    }

    /// Runs git and returns its output. The token goes through the environment,
    /// so it is neither on disk nor in the process list.
    pub fn git_out(&self, args: &[&str], stdin: &str) -> Res<String> {
        let auth = base64(format!("x-access-token:{}", self.token).as_bytes());
        let bot = "github-actions[bot]";
        let mail = "41898282+github-actions[bot]@users.noreply.github.com";
        let fail = |e: std::io::Error| format!("git: {e}");
        let mut child = Command::new("git")
            .args(args)
            .env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!("http.{}/.extraheader", self.server),
            )
            .env("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {auth}"))
            .env("GIT_AUTHOR_NAME", bot)
            .env("GIT_AUTHOR_EMAIL", mail)
            .env("GIT_COMMITTER_NAME", bot)
            .env("GIT_COMMITTER_EMAIL", mail)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(fail)?;
        // Closed right away. Git may not read it at all: ignore that.
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes());
        }
        let out = child.wait_with_output().map_err(fail)?;
        if !out.status.success() {
            return Err(format!("git {} failed", args.join(" ")));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        for (a, b) in [("a", "YQ=="), ("ab", "YWI="), ("abc", "YWJj"), ("", "")] {
            assert_eq!(super::base64(a.as_bytes()), b);
        }
    }
}
