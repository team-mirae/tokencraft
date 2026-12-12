//! The commands of tokencraft, written against a host instead of the process: what a command
//! prints, reads and writes goes through `Host`, so the same code is the command-line program
//! and, compiled to WebAssembly, the toolchain a web page runs.

use crate::check::{literal, Callee, Global, Program, Val};
use crate::diag::{quote, Diag};
use crate::interp::{sx, Machine, Outcome};
use crate::lex::Tok;
use crate::syntax::{Expect, File, Item, Node, Ty};
use crate::{build, check, lex, stdlib, syntax};

/// Where a command's output goes and where its files come from.
#[derive(Default)]
pub struct Host {
    /// What the command wrote to standard output and standard error.
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// Files by name, in place of the file system. None means the real file system.
    pub files: Option<Vec<(String, Vec<u8>)>>,
    /// Files the command wrote, when it was given its files instead of the file system.
    pub written: Vec<(String, Vec<u8>)>,
    /// What a program run by `run` reads. None means the process's standard input.
    pub stdin: Option<Vec<u8>>,
}

macro_rules! outln {
    ($h:expr, $($a:tt)*) => {{
        $h.out.extend_from_slice(format!($($a)*).as_bytes());
        $h.out.push(b'\n');
    }};
}
macro_rules! errln {
    ($h:expr, $($a:tt)*) => {{
        $h.err.extend_from_slice(format!($($a)*).as_bytes());
        $h.err.push(b'\n');
    }};
}

const USAGE: &str = "(usage
  (tokencraft check FILE...)
  (tokencraft test [--fuel N] [--mem N] [--mem-report] FILE...)
  (tokencraft run [--fuel N] [--mem N] [--mem-report] FILE [MODULE...])
  (tokencraft build --target amd64|arm64 [--mem N] [-o OUT] [--asm OUT] FILE [MODULE...])
  (tokencraft version))";

fn load(h: &Host, path: &str) -> Result<(File, syntax::Node), Diag> {
    let bytes = match &h.files {
        Some(files) => match files.iter().find(|(name, _)| name == path) {
            Some((_, bytes)) => bytes.clone(),
            None => return Err(Diag::new("io", "", 0, "cannot read file: it was not given")),
        },
        None => std::fs::read(path).map_err(|e| Diag::new("io", "", 0, format!("cannot read file: {}", e)))?,
    };
    parse(bytes)
}

fn parse(bytes: Vec<u8>) -> Result<(File, syntax::Node), Diag> {
    let src = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            let ok = &e.as_bytes()[..e.utf8_error().valid_up_to()];
            let line = ok.iter().filter(|&&b| b == b'\n').count() + 1;
            return Err(Diag::new("lex", "", line, "source text is ASCII only; write other bytes in strings as \\xNN"));
        }
    };
    let toks = lex::lex(&src).map_err(|e| Diag::new("lex", "", e.line, format!("column {}: {}", e.col, e.msg)))?;
    let root = syntax::tree(&toks)?;
    Ok((syntax::file(&root)?, root))
}

/// What one file given on the command line turned out to be.
enum Loaded {
    /// A module: its index in `Set::mods`.
    Module(usize),
    Patch,
    Bad(Diag),
}

/// Every file of one command, loaded as one program: a module may use any other module of the set.
struct Set {
    mods: Vec<syntax::Module>,
    /// The file each module came from.
    files: Vec<String>,
    /// One entry per file given, in order.
    loaded: Vec<Loaded>,
    std_bad: Vec<String>,
}

impl Set {
    fn load(h: &Host, files: &[String]) -> Set {
        let mut set = Set { mods: vec![], files: vec![], loaded: vec![], std_bad: vec![] };
        for f in files {
            set.loaded.push(match load(h, f) {
                Err(d) => Loaded::Bad(d),
                Ok((File::Patch, _)) => Loaded::Patch,
                Ok((File::Module(m), _)) => {
                    set.mods.push(m);
                    set.files.push(f.clone());
                    Loaded::Module(set.mods.len() - 1)
                }
            });
        }
        // the standard library is part of every program, unless a given file has the module's name
        for (file, src) in stdlib::MODULES {
            match parse(src.as_bytes().to_vec()) {
                Ok((File::Module(m), _)) if set.mods.iter().all(|k| k.name != m.name) => {
                    set.mods.push(m);
                    set.files.push(file.to_string());
                }
                Ok(_) => {}
                Err(d) => set.std_bad.push(d.render(file)),
            }
        }
        set
    }
    /// Problems in the built-in library itself, which no file given on the command line answers for.
    fn std_problems(&self, c: &check::Checked) -> Vec<String> {
        let given = self.loaded.iter().filter(|l| matches!(l, Loaded::Module(_))).count();
        let mut out = self.std_bad.clone();
        out.extend(c.diags.iter().filter(|(m, _)| *m >= given).map(|(m, d)| d.render(&self.files[*m])));
        out
    }
    fn check(&self) -> check::Checked {
        check::check(&self.mods.iter().collect::<Vec<_>>())
    }
    /// For commands that need the whole program sound: every problem as a rendered line, the
    /// root module being the first file given.
    fn problems(&self, c: &check::Checked, files: &[String]) -> Vec<String> {
        let mut out = vec![];
        for (f, l) in files.iter().zip(&self.loaded) {
            match l {
                Loaded::Bad(d) => out.push(d.render(f)),
                Loaded::Patch => out.push(Diag::new("not_a_module", "", 1, "a patch is not a module").render(f)),
                Loaded::Module(_) => {}
            }
        }
        out.extend(c.diags.iter().map(|(m, d)| d.render(&self.files[*m])));
        out.extend(self.std_bad.iter().cloned());
        out
    }
}

fn fmt_val(v: Val, t: &Ty, p: &Program, m: usize) -> String {
    match v {
        Val::I(x) => sx(x, t.int_width().unwrap_or(64)).to_string(),
        Val::P(x) => x.to_string(),
        Val::B(b) => b.to_string(),
        Val::F32(b) => fmt_float(f32::from_bits(b) as f64, format!("{:?}", f32::from_bits(b))),
        Val::F64(b) => fmt_float(f64::from_bits(b), format!("{:?}", f64::from_bits(b))),
        Val::Fn(c) => format!("(fnref @{})", p.callee_name(c, m)),
    }
}

/// Where a run stopped: the path of the instruction, then the calls that led there if any.
fn at(path: &str, trace: &[String]) -> String {
    let p = if path.is_empty() { "@" } else { path };
    if trace.is_empty() {
        format!("(at {})", p)
    } else {
        format!("(at {}) (from {})", p, trace.join(" "))
    }
}

fn form(k: &str, body: &str) -> String {
    if body.is_empty() {
        format!("({})", k)
    } else {
        format!("({} {})", k, body)
    }
}

fn fmt_float(f: f64, dbg: String) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "(fneg inf)".into() };
    }
    match dbg.find('e') {
        Some(k) if !dbg[..k].contains('.') => format!("{}.0{}", &dbg[..k], &dbg[k..]),
        _ => dbg,
    }
}

/// An example argument or expected value: a literal, a const, or (fnref @f).
fn example_val(n: &Node, t: &Ty, p: &Program, m: usize) -> Result<Val, String> {
    let op = match n {
        Node::Atom { tok, line } => match tok {
            Tok::Int(s) => syntax::Operand::Int(syntax::parse_int(s, *line).map_err(|d| d.msg)?),
            Tok::Float(s) => syntax::Operand::Float(s.parse().map_err(|_| "bad float".to_string())?),
            Tok::Word(w) if w == "true" => syntax::Operand::Bool(true),
            Tok::Word(w) if w == "false" => syntax::Operand::Bool(false),
            Tok::Word(w) if w == "inf" => syntax::Operand::Inf,
            Tok::Word(w) if w == "nan" => syntax::Operand::Nan,
            Tok::Global(g) => {
                return match p.resolve(m, g) {
                    Ok(Global::Const(ct, v)) if ct == t => Ok(*v),
                    _ => Err(format!("@{} is not a const of type {}", g, t)),
                }
            }
            _ => return Err(format!("this value is not a {}", t)),
        },
        Node::List { kw, kids, .. } if kw == "fnref" => {
            let c = match kids.as_slice() {
                [Node::Atom { tok: Tok::Global(g), .. }] => match p.resolve(m, g) {
                    Ok(Global::Fn(i)) => Callee::Fn(*i),
                    Ok(Global::Ext(i)) => Callee::Ext(*i),
                    Ok(Global::Rt(i)) => Callee::Rt(*i),
                    _ => return Err(format!("@{} is not a function", g)),
                },
                _ => return Err("(fnref takes one @function".into()),
            };
            return match t {
                Ty::Fn(ft) if ft == p.callee_fnty(c) => Ok(Val::Fn(c)),
                _ => {
                    Err(format!("(fnref @{}) is {}, not {}", p.callee_name(c, m), Ty::Fn(p.callee_fnty(c).clone()), t))
                }
            };
        }
        Node::List { kw, .. } => {
            return Err(format!("({} is a Surface value; Core examples take literals, consts and (fnref", kw))
        }
    };
    literal(&op, t).unwrap_or_else(|| Err("not a literal".into()))
}

fn cmd_check(h: &mut Host, files: &[String]) -> i32 {
    let set = Set::load(h, files);
    let c = set.check();
    let mut status = 0;
    for (f, l) in files.iter().zip(&set.loaded) {
        let k = match l {
            Loaded::Bad(d) => {
                outln!(h, "{}", d.render(f));
                status = 1;
                continue;
            }
            Loaded::Patch => {
                outln!(h, "(ok (file {}) (patch))", quote(f.as_bytes()));
                continue;
            }
            Loaded::Module(k) => *k,
        };
        let m = &set.mods[k];
        let mut clean = true;
        for (_, d) in c.diags.iter().filter(|(mi, _)| *mi == k) {
            outln!(h, "{}", d.render(f));
            clean = false;
        }
        for (_, s) in c.surface_fns.iter().filter(|(mi, _)| *mi == k) {
            outln!(h,
                "(note surface_not_checked (at @{}/@{}) (msg \"grammar checked; types and effects of Surface are checked once tokencraft lower exists\"))",
                m.name, s
            );
        }
        if clean {
            outln!(h, "(ok (file {}) (items {}))", quote(f.as_bytes()), m.items.len());
        } else {
            status = 1;
        }
    }
    for line in set.std_problems(&c) {
        outln!(h, "{}", line);
        status = 1;
    }
    status
}

fn cmd_test(h: &mut Host, files: &[String], fuel: u64, mem: u64, report: bool) -> i32 {
    let set = Set::load(h, files);
    let c = set.check();
    let p = &c.program;
    let mut status = 0;
    for (f, l) in files.iter().zip(&set.loaded) {
        let mi = match l {
            Loaded::Bad(d) => {
                outln!(h, "{}", d.render(f));
                status = 1;
                continue;
            }
            Loaded::Patch => {
                outln!(
                    h,
                    "(diag error not_a_module (at @) (file {}) (line 1) (msg \"a patch has no examples to run\"))",
                    quote(f.as_bytes())
                );
                status = 1;
                continue;
            }
            Loaded::Module(k) => *k,
        };
        let m = &set.mods[mi];
        if c.diags.iter().any(|(k, _)| *k == mi) {
            for (_, d) in c.diags.iter().filter(|(k, _)| *k == mi) {
                outln!(h, "{}", d.render(f));
            }
            status = 1;
            continue;
        }
        let (mut pass, mut fail, mut skip) = (0, 0, 0);
        let mut k = 0;
        for it in &m.items {
            let (target, args, stdin, expect, stdout) = match it {
                Item::Example { target, args, stdin, expect, stdout } => (target, args, stdin, expect, stdout),
                _ => continue,
            };
            let path = format!("@{}/example/{}", m.name, k);
            k += 1;
            let head = format!("{} (fn @{})", path, target);
            let fi = match p.resolve(mi, target) {
                Ok(Global::Fn(i)) => *i,
                _ => {
                    outln!(h, "(fail {} (msg \"@{} is not a function this module can name\"))", head, target);
                    fail += 1;
                    continue;
                }
            };
            let cf = &p.fns[fi];
            if cf.blocks.is_none() {
                outln!(h, "(skip {} (msg \"Surface functions run once tokencraft lower exists\"))", head);
                skip += 1;
                continue;
            }
            let ft = &cf.fnty;
            let built: Result<Vec<Val>, String> = if args.len() != ft.params.len() {
                Err(format!("@{} takes {} arguments, the example gives {}", target, ft.params.len(), args.len()))
            } else {
                args.iter().zip(&ft.params).map(|(n, t)| example_val(n, t, p, mi)).collect()
            };
            let want: Result<Option<Vec<Val>>, String> = match expect {
                Expect::Trap(_) => Ok(None),
                Expect::Vals(vs) if vs.len() != ft.rets.len() => {
                    Err(format!("@{} returns {} values, the example expects {}", target, ft.rets.len(), vs.len()))
                }
                Expect::Vals(vs) => vs
                    .iter()
                    .zip(&ft.rets)
                    .map(|(n, t)| example_val(n, t, p, mi))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Some),
            };
            let (argv, want) = match (built, want) {
                (Ok(a), Ok(w)) => (a, w),
                (Err(e), _) | (_, Err(e)) => {
                    outln!(h, "(fail {} (msg {}))", head, quote(e.as_bytes()));
                    fail += 1;
                    continue;
                }
            };
            let mut want_text = match (expect, &want) {
                (Expect::Trap(code), _) => format!("(trap {})", code),
                (_, Some(w)) => {
                    w.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p, mi)).collect::<Vec<_>>().join(" ")
                }
                _ => unreachable!(),
            };
            let mut mach = Machine::new(p, fuel, mem);
            // an example reads what its (stdin clause gives, or nothing: never the terminal
            mach.input = Some(stdin.clone());
            if report {
                mach.watch_memory();
            }
            let out = mach.run(Callee::Fn(fi), argv);
            let (mut ok, mut got) = match (&out, expect, &want) {
                (Outcome::Ok(vs), _, Some(w)) => {
                    (vs == w, vs.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p, mi)).collect::<Vec<_>>().join(" "))
                }
                (Outcome::Ok(vs), _, None) => {
                    (false, vs.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p, mi)).collect::<Vec<_>>().join(" "))
                }
                (Outcome::Trap { code, msg, path }, Expect::Trap(w), _) => {
                    (code == w, format!("(trap {} {} {})", code, quote(msg), at(path, &mach.trace)))
                }
                (Outcome::Trap { code, msg, path }, _, _) => {
                    (false, format!("(trap {} {} {})", code, quote(msg), at(path, &mach.trace)))
                }
                (Outcome::Ub { msg, path }, _, _) => {
                    (false, format!("(undefined {} {})", quote(msg.as_bytes()), at(path, &mach.trace)))
                }
                (Outcome::Limit { msg, path }, _, _) => {
                    (false, format!("(limit {} {})", quote(msg.as_bytes()), at(path, &mach.trace)))
                }
                (Outcome::Unsupported { msg, path }, _, _) => {
                    outln!(
                        h,
                        "(skip {} (msg {}) (at {}))",
                        head,
                        quote(msg.as_bytes()),
                        if path.is_empty() { "@" } else { path }
                    );
                    skip += 1;
                    continue;
                }
            };
            // an example with a (stdout clause also pins what the call wrote to file descriptor 1
            if let Some(w) = stdout {
                ok = ok && *w == mach.out;
                for (text, bytes) in [(&mut want_text, w), (&mut got, &mach.out)] {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&format!("(stdout {})", quote(bytes)));
                }
            }
            if ok {
                outln!(h, "(pass {} {})", head, form("got", &got));
                pass += 1;
            } else {
                outln!(h, "(fail {} {} {})", head, form("want", &want_text), form("got", &got));
                fail += 1;
            }
            for line in &mach.report {
                outln!(h, "  {}", line);
            }
        }
        outln!(h, "(summary (file {}) (pass {}) (fail {}) (skip {}))", quote(f.as_bytes()), pass, fail, skip);
        if fail > 0 {
            status = 1;
        }
    }
    status
}

/// Runs @main of the first file under the interpreter; the other files are modules it may use. Standard output and error carry only what the program wrote,
/// then one line on standard error if it did not return. This is the oracle for the backends.
fn cmd_run(h: &mut Host, files: &[String], fuel: u64, mem: u64, report: bool) -> i32 {
    let set = Set::load(h, files);
    let c = set.check();
    let problems = set.problems(&c, files);
    if !problems.is_empty() {
        for line in problems {
            errln!(h, "{}", line);
        }
        return 1;
    }
    let p = &c.program;
    let fi = match check::entry(p, 0) {
        Ok(i) => i,
        Err(msg) => {
            errln!(h, "{}", Diag::new("no_main", format!("@{}", set.mods[0].name), 1, msg).render(&files[0]));
            return 1;
        }
    };
    let mut mach = Machine::new(p, fuel, mem);
    // a host that supplies standard input gives it here; otherwise the first read takes the process's
    mach.input = h.stdin.clone();
    if report {
        mach.watch_memory();
    }
    let out = mach.run(Callee::Fn(fi), vec![]);
    h.out.extend_from_slice(&mach.out);
    h.err.extend_from_slice(&mach.err);
    let trace = mach.trace.clone();
    let status = match out {
        Outcome::Ok(vs) => match vs.as_slice() {
            [Val::I(x)] => (*x & 0xff) as i32,
            _ => unreachable!(),
        },
        Outcome::Trap { code, msg, path } => {
            errln!(h, "(trap {} {} {})", code, quote(&msg), at(&path, &trace));
            70
        }
        Outcome::Ub { msg, path } => {
            errln!(h, "(undefined {} {})", quote(msg.as_bytes()), at(&path, &trace));
            3
        }
        Outcome::Limit { msg, path } => {
            errln!(h, "(limit {} {})", quote(msg.as_bytes()), at(&path, &trace));
            3
        }
        Outcome::Unsupported { msg, path } => {
            errln!(h, "(unsupported {} {})", quote(msg.as_bytes()), at(&path, &trace));
            3
        }
    };
    for line in &mach.report {
        errln!(h, "{}", line);
    }
    status
}

/// Compiles the first file, with the other files as modules it may use, to a static Linux executable. It writes the executable only where -o
/// says and the assembly listing only where --asm says; without either it just reports.
fn cmd_build(
    h: &mut Host,
    files: &[String],
    target: build::Target,
    mem: u64,
    out: Option<&str>,
    asm: Option<&str>,
) -> i32 {
    let f = &files[0];
    let set = Set::load(h, files);
    let c = set.check();
    let problems = set.problems(&c, files);
    if !problems.is_empty() {
        for line in problems {
            outln!(h, "{}", line);
        }
        return 1;
    }
    let b = match build::build(&c.program, 0, target, mem) {
        Ok(b) => b,
        Err(e) => {
            outln!(h, "{}", Diag::new(e.code, e.path, e.line, e.msg).render(f));
            return 1;
        }
    };
    let mut wrote = String::new();
    for (path, bytes, kw) in [(out, &b.elf[..], "out"), (asm, b.listing.as_bytes(), "asm")] {
        if let Some(path) = path {
            if let Err(e) = write_file(h, path, bytes, kw == "out") {
                outln!(h, "{}", Diag::new("io", "", 0, format!("cannot write {}: {}", path, e)).render(f));
                return 1;
            }
            wrote.push_str(&format!(" ({} {})", kw, quote(path.as_bytes())));
        }
    }
    outln!(
        h,
        "(ok (file {}) (target {}) (bytes {}) (code {}) (data {}) (entry {}){})",
        quote(f.as_bytes()),
        target.name(),
        b.elf.len(),
        b.code_bytes,
        b.data_bytes,
        b.entry,
        wrote
    );
    0
}

fn write_file(h: &mut Host, path: &str, bytes: &[u8], executable: bool) -> std::io::Result<()> {
    if h.files.is_some() {
        h.written.push((path.to_string(), bytes.to_vec()));
        return Ok(());
    }
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}

/// Splits `[--fuel N] [--mem N] [--mem-report] FILE...`; None if a number is not one.
fn limits_and_files(args: &[String]) -> Option<(u64, u64, bool, Vec<String>)> {
    let (mut fuel, mut mem, mut report, mut files) = (100_000_000u64, check::MEM_BUDGET, false, vec![]);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--fuel" => fuel = it.next().and_then(|n| n.parse().ok())?,
            "--mem" => mem = it.next().and_then(|n| n.parse().ok())?,
            "--mem-report" => report = true,
            _ => files.push(a.clone()),
        }
    }
    Some((fuel, mem, report, files))
}

/// Runs one command line, without the program's name. Everything it prints goes to the host, and
/// its result is the exit status.
pub fn command(args: &[String], h: &mut Host) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("version") | Some("--version") => {
            outln!(h, "(tokencraft {} (lang 0))", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("check") if args.len() > 1 => cmd_check(h, &args[1..]),
        Some("test") => match limits_and_files(&args[1..]) {
            Some((fuel, mem, report, files)) if !files.is_empty() => cmd_test(h, &files, fuel, mem, report),
            _ => {
                outln!(h, "{}", USAGE);
                2
            }
        },
        Some("build") => {
            let (mut target, mut out, mut asm, mut files, mut bad) = (None, None, None, vec![], false);
            let mut mem = check::MEM_BUDGET;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--target" => match it.next().and_then(|t| build::Target::parse(t)) {
                        Some(t) => target = Some(t),
                        None => bad = true,
                    },
                    "--mem" => match it.next().and_then(|n| n.parse().ok()) {
                        Some(n) => mem = n,
                        None => bad = true,
                    },
                    "-o" => out = it.next(),
                    "--asm" => asm = it.next(),
                    _ => files.push(a.clone()),
                }
            }
            match target {
                Some(t) if !bad && !files.is_empty() => {
                    cmd_build(h, &files, t, mem, out.map(|s| s.as_str()), asm.map(|s| s.as_str()))
                }
                _ => {
                    outln!(h, "{}", USAGE);
                    2
                }
            }
        }
        Some("run") => match limits_and_files(&args[1..]) {
            Some((fuel, mem, report, files)) if !files.is_empty() => cmd_run(h, &files, fuel, mem, report),
            _ => {
                outln!(h, "{}", USAGE);
                2
            }
        },
        _ => {
            outln!(h, "{}", USAGE);
            2
        }
    }
}
