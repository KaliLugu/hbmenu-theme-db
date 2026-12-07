//! Minimal libconfig parser, copied from hbmenu-plus (`src/logic/libconfig.rs`).
//!
//! Hardened for untrusted input: limited nesting, no integer overflow.

/// Deepest nesting accepted (a theme needs 2).
const MAX_DEPTH: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    List(Vec<Value>),
    Group(Vec<(String, Value)>),
}

impl Value {
    /// Member of a group.
    pub fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Group(items) => items.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub msg: &'static str,
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

type R<T> = Result<T, ParseError>;

impl<'a> Parser<'a> {
    fn err<T>(&self, msg: &'static str) -> R<T> {
        let line = self.s[..self.i.min(self.s.len())]
            .iter()
            .filter(|&&c| c == b'\n')
            .count()
            + 1;
        Err(ParseError { line, msg })
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_whitespace() => self.i += 1,
                Some(b'#') => self.skip_line(),
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'/') => self.skip_line(),
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'*') => {
                    self.i += 2;
                    while self.i < self.s.len() && !self.s[self.i..].starts_with(b"*/") {
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.s.len());
                }
                _ => break,
            }
        }
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek() {
            self.i += 1;
            if c == b'\n' {
                break;
            }
        }
    }

    fn name(&mut self) -> R<String> {
        let start = self.i;
        match self.peek() {
            Some(c) if c.is_ascii_alphabetic() || c == b'*' => self.i += 1,
            _ => return self.err("setting name expected"),
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'*') {
                self.i += 1;
            } else {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn settings(&mut self, close: Option<u8>) -> R<Vec<(String, Value)>> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            match (self.peek(), close) {
                (None, None) => return Ok(out),
                (None, Some(_)) => return self.err("unexpected end of file"),
                (Some(c), Some(cl)) if c == cl => {
                    self.i += 1;
                    return Ok(out);
                }
                _ => {}
            }
            let name = self.name()?;
            self.skip_ws();
            match self.peek() {
                Some(b'=') | Some(b':') => self.i += 1,
                _ => return self.err("`=` or `:` expected"),
            }
            let v = self.value()?;
            self.skip_ws();
            if matches!(self.peek(), Some(b';') | Some(b',')) {
                self.i += 1;
            }
            out.push((name, v));
        }
    }

    fn values(&mut self, close: u8) -> R<Vec<Value>> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(close) {
                self.i += 1;
                return Ok(out);
            }
            out.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(c) if c == close => {}
                _ => return self.err("`,` expected"),
            }
        }
    }

    fn string(&mut self) -> R<String> {
        let mut out = Vec::new();
        loop {
            // one literal
            self.i += 1; // "
            loop {
                match self.peek() {
                    None => return self.err("unterminated string"),
                    Some(b'"') => {
                        self.i += 1;
                        break;
                    }
                    Some(b'\\') => {
                        self.i += 1;
                        let c = self.peek().ok_or(ParseError {
                            line: 0,
                            msg: "bad escape",
                        })?;
                        self.i += 1;
                        match c {
                            b'n' => out.push(b'\n'),
                            b't' => out.push(b'\t'),
                            b'r' => out.push(b'\r'),
                            b'f' => out.push(0x0C),
                            b'x' => {
                                let h = self.s.get(self.i..self.i + 2).unwrap_or(b"");
                                let v = std::str::from_utf8(h)
                                    .ok()
                                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                                match v {
                                    Some(v) => {
                                        out.push(v);
                                        self.i += 2;
                                    }
                                    None => return self.err("invalid \\x escape"),
                                }
                            }
                            other => out.push(other),
                        }
                    }
                    Some(c) => {
                        out.push(c);
                        self.i += 1;
                    }
                }
            }
            // adjacent literals are concatenated
            self.skip_ws();
            if self.peek() != Some(b'"') {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn scalar(&mut self) -> R<Value> {
        let start = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+') {
                self.i += 1;
            } else {
                break;
            }
        }
        let tok = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
        let lower = tok.to_ascii_lowercase();
        if lower == "true" {
            return Ok(Value::Bool(true));
        }
        if lower == "false" {
            return Ok(Value::Bool(false));
        }
        let num = lower.trim_end_matches('l');
        let (neg, body) = match num.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, num.strip_prefix('+').unwrap_or(num)),
        };
        let int = if let Some(h) = body.strip_prefix("0x") {
            i64::from_str_radix(h, 16).ok()
        } else {
            body.parse::<i64>().ok()
        };
        if let Some(v) = int {
            return Ok(Value::Int(if neg { v.saturating_neg() } else { v }));
        }
        if let Ok(f) = num.parse::<f64>() {
            return Ok(Value::Float(f));
        }
        self.err("invalid value")
    }

    fn value(&mut self) -> R<Value> {
        if self.depth >= MAX_DEPTH {
            return self.err("too many nested groups");
        }
        self.depth += 1;
        let v = self.value_inner();
        self.depth -= 1;
        v
    }

    fn value_inner(&mut self) -> R<Value> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => self.string().map(Value::Str),
            Some(b'{') => {
                self.i += 1;
                self.settings(Some(b'}')).map(Value::Group)
            }
            Some(b'[') => {
                self.i += 1;
                self.values(b']').map(Value::Array)
            }
            Some(b'(') => {
                self.i += 1;
                self.values(b')').map(Value::List)
            }
            Some(_) => self.scalar(),
            None => self.err("value expected"),
        }
    }
}

/// Parses a whole file and returns the root group.
pub fn parse(src: &str) -> Result<Value, ParseError> {
    let mut p = Parser {
        s: src.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.settings(None).map(Value::Group)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let cfg = parse("a = { s = \"x\" \"y\"; n = 0x10; b = TRUE; }; // end").unwrap();
        let a = cfg.get("a").unwrap();
        assert_eq!(a.get("s").and_then(Value::as_str), Some("xy"));
        assert_eq!(a.get("n"), Some(&Value::Int(16)));
        assert_eq!(a.get("b"), Some(&Value::Bool(true)));
    }

    #[test]
    fn hostile_input() {
        assert!(parse("a = ;").is_err());
        assert!(parse("a = \"x").is_err());
        assert!(parse("a = \"\\").is_err());
        assert!(parse(&format!("a = {}", "(".repeat(100_000))).is_err());
        assert!(parse("a = --9223372036854775808;").is_ok());
    }
}
