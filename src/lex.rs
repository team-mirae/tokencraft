//! Line-local lexer (S1, S2). Each line is lexed on its own; a token's class is fixed by its first byte.

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Head(String),
    Close,
    Word(String),
    Local(String),
    Global(String),
    Label(String),
    TName(String),
    Effect(String),
    Field(String),
    Int(String),
    Float(String),
    Str(Vec<u8>),
}

#[derive(Debug)]
pub struct LexErr {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

fn is_alnum(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

/// snake_case ident starting at i: lower {alnum} {"_" alnum {alnum}}. Returns its end.
fn ident(s: &[u8], i: usize) -> Option<usize> {
    if i >= s.len() || !s[i].is_ascii_lowercase() {
        return None;
    }
    let mut j = i + 1;
    while j < s.len() && is_alnum(s[j]) {
        j += 1;
    }
    while j < s.len() && s[j] == b'_' {
        if j + 1 < s.len() && is_alnum(s[j + 1]) {
            j += 2;
            while j < s.len() && is_alnum(s[j]) {
                j += 1;
            }
        } else {
            return None;
        }
    }
    Some(j)
}

fn dec(s: &[u8], i: usize) -> Option<usize> {
    if i >= s.len() || !s[i].is_ascii_digit() {
        return None;
    }
    if s[i] == b'0' {
        return Some(i + 1);
    }
    let mut j = i + 1;
    while j < s.len() && s[j].is_ascii_digit() {
        j += 1;
    }
    Some(j)
}

/// Returns (end, is_float).
fn number(s: &[u8], i: usize) -> Option<(usize, bool)> {
    let mut j = i;
    if s[j] == b'-' {
        j += 1;
    }
    j = dec(s, j)?;
    if j < s.len() && s[j] == b'.' {
        let start = j + 1;
        let mut k = start;
        while k < s.len() && s[k].is_ascii_digit() {
            k += 1;
        }
        if k == start {
            return None;
        }
        j = k;
        if j < s.len() && s[j] == b'e' {
            let mut k = j + 1;
            if k < s.len() && s[k] == b'-' {
                k += 1;
            }
            j = dec(s, k)?;
        }
        return Some((j, true));
    }
    Some((j, false))
}

fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn string(s: &[u8], i: usize) -> Result<(usize, Vec<u8>), (usize, &'static str)> {
    let mut j = i + 1;
    let mut out = Vec::new();
    loop {
        if j >= s.len() {
            return Err((j, "string not closed on its line"));
        }
        match s[j] {
            b'"' => return Ok((j + 1, out)),
            b'\\' => {
                let e = *s.get(j + 1).ok_or((j, "bad escape"))?;
                match e {
                    b'n' => {
                        out.push(b'\n');
                        j += 2;
                    }
                    b't' => {
                        out.push(b'\t');
                        j += 2;
                    }
                    b'\\' => {
                        out.push(b'\\');
                        j += 2;
                    }
                    b'"' => {
                        out.push(b'"');
                        j += 2;
                    }
                    b'x' => {
                        let h = s.get(j + 2).and_then(|&b| hexval(b));
                        let l = s.get(j + 3).and_then(|&b| hexval(b));
                        match (h, l) {
                            (Some(h), Some(l)) => {
                                out.push(h * 16 + l);
                                j += 4;
                            }
                            _ => return Err((j, "\\x needs two lowercase hex digits")),
                        }
                    }
                    _ => return Err((j, "escapes are \\n \\t \\\\ \\\" \\xNN")),
                }
            }
            b => {
                out.push(b);
                j += 1;
            }
        }
    }
}

pub enum Line {
    Comment,
    Toks(Vec<Tok>),
}

pub fn lex_line(line: &str, n: usize) -> Result<Line, LexErr> {
    let s = line.as_bytes();
    let err = |col: usize, msg: &str| LexErr { line: n, col: col + 1, msg: msg.to_string() };
    for (i, &b) in s.iter().enumerate() {
        if b == b'\t' || b == b'\r' {
            return Err(err(i, "tabs and carriage returns are not allowed"));
        }
        if !(0x20..=0x7e).contains(&b) {
            return Err(err(i, "source text is ASCII only; write other bytes in strings as \\xNN"));
        }
    }
    let first = s.iter().position(|&b| b != b' ');
    if let Some(f) = first {
        if s[f] == b';' {
            let rest = &s[f..];
            if rest == b";;" || rest.starts_with(b";; ") {
                return Ok(Line::Comment);
            }
            return Err(err(f, "';' only starts a comment line: ';;' then a space"));
        }
    }
    let mut toks = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b' ' {
            i += 1;
            continue;
        }
        let name = |sig: usize| -> Result<(usize, String), LexErr> {
            match ident(s, sig) {
                Some(e) => Ok((e, line[sig..e].to_string())),
                None => {
                    Err(err(sig, "names are snake_case: lowercase letters and digits joined by single underscores"))
                }
            }
        };
        let (end, tok) = match c {
            b'(' => {
                let (e, k) = name(i + 1).map_err(|_| err(i, "'(' must be followed directly by a keyword"))?;
                (e, Tok::Head(k))
            }
            b')' => (i + 1, Tok::Close),
            b'a'..=b'z' => {
                let (e, k) = name(i)?;
                (e, Tok::Word(k))
            }
            b'%' => {
                let (e, k) = name(i + 1)?;
                (e, Tok::Local(k))
            }
            b'^' => {
                let (e, k) = name(i + 1)?;
                (e, Tok::Label(k))
            }
            b'#' => {
                let (e, k) = name(i + 1)?;
                (e, Tok::TName(k))
            }
            b'!' => {
                let (e, k) = name(i + 1)?;
                (e, Tok::Effect(k))
            }
            b'.' => {
                let (e, k) = name(i + 1)?;
                (e, Tok::Field(k))
            }
            b'@' => {
                let (mut e, _) = name(i + 1)?;
                while e < s.len() && s[e] == b'.' {
                    let (e2, _) = name(e + 1)?;
                    e = e2;
                }
                (e, Tok::Global(line[i + 1..e].to_string()))
            }
            b'0'..=b'9' | b'-' => match number(s, i) {
                Some((e, true)) => (e, Tok::Float(line[i..e].to_string())),
                Some((e, false)) => (e, Tok::Int(line[i..e].to_string())),
                None => return Err(err(i, "bad number: decimal only, no leading zeros, floats need digits after '.'")),
            },
            b'"' => match string(s, i) {
                Ok((e, v)) => (e, Tok::Str(v)),
                Err((col, m)) => return Err(err(col, m)),
            },
            b';' => return Err(err(i, "no comments after code: a comment is a whole line starting with ';;'")),
            _ => return Err(err(i, "no token class starts with this byte")),
        };
        if tok != Tok::Close && end < s.len() && s[end] != b' ' && s[end] != b')' {
            return Err(err(end, "tokens must be followed by a space or ')'"));
        }
        toks.push(tok);
        i = end;
    }
    Ok(Line::Toks(toks))
}

/// Lex a whole file: just every line on its own (S2).
pub fn lex(src: &str) -> Result<Vec<(Tok, usize)>, LexErr> {
    let mut out = Vec::new();
    for (k, line) in src.split('\n').enumerate() {
        if let Line::Toks(ts) = lex_line(line, k + 1)? {
            out.extend(ts.into_iter().map(|t| (t, k + 1)));
        }
    }
    Ok(out)
}
