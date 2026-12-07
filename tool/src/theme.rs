//! `theme.cfg`: strict reading and canonical writing.
//!
//! Reference: `themes/README.md` and `src/logic/theme.rs` in hbmenu-plus. A new
//! color or effect there must be added to the lists below.

use crate::libconfig::{self, Value};
use crate::package::code;

pub const COLORS: [&str; 12] = [
    "top_background",
    "bottom_background",
    "wave_highlight",
    "wave_color",
    "bubble",
    "text",
    "hud_text",
    "panel",
    "bar",
    "entry",
    "entry_starred",
    "selection",
];
const DEFAULT_COLORS: [[u8; 4]; 12] = [
    [0x00, 0x84, 0xFF, 0xFF],
    [0x42, 0xA3, 0xFF, 0xFF],
    [0xFF, 0xFF, 0xFF, 0xFF],
    [0x42, 0xA3, 0xFF, 0xFF],
    [0xFF, 0xFF, 0xFF, 0xFF],
    [0x54, 0x54, 0x54, 0xFF],
    [0xFF, 0xFF, 0xFF, 0xFF],
    [0xFF, 0xFF, 0xFF, 0x80],
    [0xFF, 0xFF, 0xFF, 0x60],
    [0xFF, 0xFF, 0xFF, 0xFF],
    [0xFF, 0xFF, 0xD0, 0xFF],
    [0x80, 0x80, 0x80, 0x80],
];
pub const EFFECTS: [&str; 5] = ["wave", "bubbles", "logo_motion", "clock", "version"];
/// Setting name and published file name of each image.
pub const IMAGES: [(&str, &str); 3] = [
    ("background_top", "top.png"),
    ("background_bottom", "bottom.png"),
    ("logo", "logo.png"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Theme {
    pub name: String,
    pub author: String,
    pub description: String,
    pub title: String,
    pub show_logo: Option<bool>,
    /// File names as written in `theme.cfg`, in `IMAGES` order.
    pub images: [Option<String>; 3],
    pub colors: [Option<[u8; 4]>; 12],
    pub effects: [Option<bool>; 5],
}

impl Theme {
    pub fn color(&self, key: &str) -> [u8; 4] {
        let i = COLORS.iter().position(|k| *k == key).expect("known color");
        self.colors[i].unwrap_or(DEFAULT_COLORS[i])
    }

    pub fn effect(&self, key: &str) -> bool {
        let i = EFFECTS
            .iter()
            .position(|k| *k == key)
            .expect("known effect");
        self.effects[i].unwrap_or(true)
    }

    /// Canonical `theme.cfg`, with the published image names.
    pub fn to_cfg(&self) -> String {
        let mut s = String::from("theme = {\n");
        for (k, v) in [
            ("name", &self.name),
            ("author", &self.author),
            ("description", &self.description),
        ] {
            if !v.is_empty() {
                s += &format!("  {k} = {};\n", quote(v));
            }
        }
        for ((key, file), used) in IMAGES.iter().zip(&self.images) {
            if used.is_some() {
                s += &format!("  {key} = \"{file}\";\n");
            }
        }
        if !self.title.is_empty() {
            s += &format!("  title = {};\n", quote(&self.title));
        }
        if let Some(b) = self.show_logo {
            s += &format!("  show_logo = {b};\n");
        }
        if self.colors.iter().any(Option::is_some) {
            s += "  colors = {\n";
            for (k, c) in COLORS.iter().zip(&self.colors) {
                match c {
                    Some([r, g, b, 255]) => {
                        s += &format!("    {k} = \"#{r:02X}{g:02X}{b:02X}\";\n")
                    }
                    Some([r, g, b, a]) => {
                        s += &format!("    {k} = \"#{r:02X}{g:02X}{b:02X}{a:02X}\";\n")
                    }
                    None => {}
                }
            }
            s += "  };\n";
        }
        if self.effects.iter().any(Option::is_some) {
            s += "  effects = {";
            for (k, e) in EFFECTS.iter().zip(&self.effects) {
                if let Some(b) = e {
                    s += &format!(" {k} = {b};");
                }
            }
            s += " };\n";
        }
        s + "};\n"
    }
}

/// Reads the `key = value` lines of the issue form into `t`. Values equal to the
/// launcher's defaults are left out.
pub fn parse_settings(text: &str, t: &mut Theme) -> Result<(), String> {
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with("```") {
            continue;
        }
        let (key, value) = line
            .split_once(['=', ':'])
            .ok_or_else(|| format!("{} is not a `key = value` line", code(line)))?;
        let key = key.trim();
        let value = value.trim().trim_end_matches(';').trim().trim_matches('"');
        let flag = || match value.to_lowercase().as_str() {
            "true" | "yes" => Ok(true),
            "false" | "no" => Ok(false),
            _ => Err(format!("{} must be `true` or `false`", code(key))),
        };
        if let Some(i) = COLORS.iter().position(|c| *c == key) {
            let c = parse_color(value)
                .ok_or_else(|| format!("color `{key}` must look like `#RRGGBB` or `#RRGGBBAA`"))?;
            t.colors[i] = Some(c).filter(|c| *c != DEFAULT_COLORS[i]);
        } else if let Some(i) = EFFECTS.iter().position(|e| *e == key) {
            t.effects[i] = Some(flag()?).filter(|on| !on);
        } else if key == "show_logo" {
            t.show_logo = Some(flag()?).filter(|on| !on);
        } else {
            return Err(format!("unknown setting {}", code(key)));
        }
    }
    Ok(())
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn parse_color(s: &str) -> Option<[u8; 4]> {
    let h = s.trim().strip_prefix('#')?;
    if !matches!(h.len(), 6 | 8) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(if h.len() == 6 {
        ((v << 8) | 0xFF).to_be_bytes()
    } else {
        v.to_be_bytes()
    })
}

/// One line of visible text, without links or invisible/bidi characters.
fn check_text(key: &str, s: &str, max: usize) -> Result<String, String> {
    let s = s.trim();
    let invisible = |c: char| {
        c.is_control()
            || matches!(c, '\u{AD}' | '\u{61C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFFD}' | '\u{E0000}'..='\u{E0FFF}')
    };
    if s.chars().count() > max {
        return Err(format!("`{key}` is longer than {max} characters"));
    }
    if s.chars().any(invisible) {
        return Err(format!(
            "`{key}` contains line breaks, invisible or invalid characters"
        ));
    }
    let lower = s.to_lowercase();
    if lower.contains("://") || lower.contains("www.") {
        return Err(format!("`{key}` must not contain a link"));
    }
    Ok(s.to_string())
}

fn as_bool(key: &str, v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Int(i) => Ok(*i != 0),
        _ => Err(format!("`{key}` must be `true` or `false`")),
    }
}

fn group<'a>(key: &str, v: &'a Value) -> Result<&'a [(String, Value)], String> {
    match v {
        Value::Group(items) => Ok(items),
        _ => Err(format!("`{key}` must be a group `{{ … }}`")),
    }
}

/// Reads a `theme.cfg`. Unknown settings are errors: they are either typos or
/// something that is not a theme.
pub fn parse(src: &str) -> Result<Theme, String> {
    let root = libconfig::parse(src.trim_start_matches('\u{FEFF}'))
        .map_err(|e| format!("`theme.cfg`, line {}: {}", e.line, e.msg))?;
    let items = group("theme", root.get("theme").ok_or("`theme` group missing")?)?;
    if group("root", &root)?.len() != 1 {
        return Err("`theme.cfg` must contain a single `theme` group".into());
    }

    let mut t = Theme::default();
    let mut seen = Vec::new();
    for (key, v) in items {
        let key = key.as_str();
        if seen.contains(&key) {
            return Err(format!("`{key}` is set twice"));
        }
        seen.push(key);
        let text = |max| {
            let s = v
                .as_str()
                .ok_or_else(|| format!("`{key}` must be a string"))?;
            check_text(key, s, max)
        };
        match key {
            "name" => t.name = text(40)?,
            "author" => t.author = text(40)?,
            "description" => t.description = text(120)?,
            "title" => t.title = text(40)?,
            "show_logo" => t.show_logo = Some(as_bool(key, v)?),
            "colors" => {
                for (k, v) in group(key, v)? {
                    let i = COLORS
                        .iter()
                        .position(|c| c == k)
                        .ok_or_else(|| format!("unknown color `{k}`"))?;
                    t.colors[i] = Some(v.as_str().and_then(parse_color).ok_or_else(|| {
                        format!("color `{k}` must look like \"#RRGGBB\" or \"#RRGGBBAA\"")
                    })?);
                }
            }
            "effects" => {
                for (k, v) in group(key, v)? {
                    let i = EFFECTS
                        .iter()
                        .position(|e| e == k)
                        .ok_or_else(|| format!("unknown effect `{k}`"))?;
                    t.effects[i] = Some(as_bool(k, v)?);
                }
            }
            _ => {
                let i = IMAGES
                    .iter()
                    .position(|(k, _)| *k == key)
                    .ok_or_else(|| format!("unknown setting `{key}`"))?;
                t.images[i] = Some(text(64)?).filter(|s| !s.is_empty());
            }
        }
    }
    if t.name.is_empty() {
        return Err("`name` is missing".into());
    }
    let customized = t.images.iter().any(Option::is_some)
        || t.colors.iter().any(Option::is_some)
        || t.effects.iter().any(Option::is_some)
        || !t.title.is_empty()
        || t.show_logo == Some(false);
    if !customized {
        return Err("the theme changes nothing: no image, color, effect or title".into());
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_round_trip() {
        let t = parse(
            r##"theme = { name = "A \"b\" \\"; background_top = "Fond.PNG"; show_logo = 0;
                colors = { text = "#e0e6ff"; panel = "#10142CC0"; }; effects = { wave = false; }; };"##,
        )
        .unwrap();
        assert_eq!(t.color("text"), [0xE0, 0xE6, 0xFF, 0xFF]);
        assert_eq!(t.color("panel"), [0x10, 0x14, 0x2C, 0xC0]);
        assert!(!t.effect("wave") && t.effect("clock"));
        let cfg = t.to_cfg();
        assert!(cfg.contains("background_top = \"top.png\""));
        assert_eq!(parse(&cfg).unwrap().to_cfg(), cfg);
    }

    #[test]
    fn settings() {
        let mut t = Theme::default();
        let text =
            "```text\n# note\ntext = #010203\nbar: \"#FFFFFF60\";\nwave = No\nclock=true\n```";
        parse_settings(text, &mut t).unwrap();
        assert_eq!(t.color("text"), [1, 2, 3, 255]);
        assert_eq!(t.colors.iter().flatten().count(), 1);
        assert_eq!(t.effects.iter().flatten().count(), 1);
        for bad in ["hello", "text = blue", "wave = 2", "script = x"] {
            assert!(parse_settings(bad, &mut t).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects() {
        for bad in [
            "x = 1;",
            "theme = 1;",
            "theme = { };",
            "theme = { name = \"a\"; };",
            "theme = { title = \"a\"; };",
            "theme = { name = \"a\"; title = \"b\"; }; payload = \"x\";",
            "theme = { name = \"a\"; title = \"b\"; script = \"x\"; };",
            "theme = { name = \"a\\nb\"; title = \"b\"; };",
            "theme = { name = \"a\u{202E}b\"; title = \"b\"; };",
            "theme = { name = \"https://x.y\"; title = \"b\"; };",
            "theme = { name = \"a\"; colors = { text = \"blue\"; }; };",
            "theme = { name = \"a\"; colors = { nope = \"#000000\"; }; };",
            "theme = { name = \"a\"; name = \"b\"; title = \"b\"; };",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
