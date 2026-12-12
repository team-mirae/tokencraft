//! Diagnostics are printed as tokencraft forms on standard output.

#[derive(Debug, Clone)]
pub struct Diag {
    pub code: &'static str,
    pub path: String,
    pub line: usize,
    pub msg: String,
}

impl Diag {
    pub fn new(code: &'static str, path: impl Into<String>, line: usize, msg: impl Into<String>) -> Diag {
        Diag { code, path: path.into(), line, msg: msg.into() }
    }
    pub fn render(&self, file: &str) -> String {
        format!(
            "(diag error {} (at {}) (file {}) (line {}) (msg {}))",
            self.code,
            if self.path.is_empty() { "@" } else { &self.path },
            quote(file.as_bytes()),
            self.line,
            quote(self.msg.as_bytes())
        )
    }
}

/// Print bytes as a tokencraft string literal.
pub fn quote(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        match c {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            b'\n' => s.push_str("\\n"),
            b'\t' => s.push_str("\\t"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{:02x}", c)),
        }
    }
    s.push('"');
    s
}
