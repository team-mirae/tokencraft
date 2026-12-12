//! tokencraft: one stateless command. It reads only the files it is given, writes only
//! standard output (and, for `run`, the program's standard error), keeps no cache or config,
//! and gives the same output for the same input.

mod a64;
mod build;
mod check;
mod diag;
mod interp;
mod lex;
mod syntax;
mod x64;

use check::{literal, Callee, Global, Program, Val};
use diag::{quote, Diag};
use interp::{sx, Machine, Outcome};
use lex::Tok;
use syntax::{Expect, File, Item, Node, Ty};

const USAGE: &str = "(usage
  (tokencraft check FILE...)
  (tokencraft test [--fuel N] FILE...)
  (tokencraft run [--fuel N] FILE)
  (tokencraft build --target amd64|arm64 [-o OUT] [--asm OUT] FILE)
  (tokencraft version))";

fn load(path: &str) -> Result<(File, syntax::Node), Diag> {
    let bytes = std::fs::read(path).map_err(|e| Diag::new("io", "", 0, format!("cannot read file: {}", e)))?;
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

fn fmt_val(v: Val, t: &Ty, p: &Program) -> String {
    match v {
        Val::I(x) => sx(x, t.int_width().unwrap_or(64)).to_string(),
        Val::P(x) => x.to_string(),
        Val::B(b) => b.to_string(),
        Val::F32(b) => fmt_float(f32::from_bits(b) as f64, format!("{:?}", f32::from_bits(b))),
        Val::F64(b) => fmt_float(f64::from_bits(b), format!("{:?}", f64::from_bits(b))),
        Val::Fn(c) => format!("(fnref @{})", p.callee_name(c)),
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
fn example_val(n: &Node, t: &Ty, p: &Program) -> Result<Val, String> {
    let op = match n {
        Node::Atom { tok, line } => match tok {
            Tok::Int(s) => syntax::Operand::Int(syntax::parse_int(s, *line).map_err(|d| d.msg)?),
            Tok::Float(s) => syntax::Operand::Float(s.parse().map_err(|_| "bad float".to_string())?),
            Tok::Word(w) if w == "true" => syntax::Operand::Bool(true),
            Tok::Word(w) if w == "false" => syntax::Operand::Bool(false),
            Tok::Word(w) if w == "inf" => syntax::Operand::Inf,
            Tok::Word(w) if w == "nan" => syntax::Operand::Nan,
            Tok::Global(g) => {
                return match p.globals.get(g) {
                    Some(Global::Const(ct, v)) if ct == t => Ok(*v),
                    _ => Err(format!("@{} is not a const of type {}", g, t)),
                }
            }
            _ => return Err(format!("this value is not a {}", t)),
        },
        Node::List { kw, kids, .. } if kw == "fnref" => {
            let c = match kids.as_slice() {
                [Node::Atom { tok: Tok::Global(g), .. }] => match p.globals.get(g) {
                    Some(Global::Fn(i)) => Callee::Fn(*i),
                    Some(Global::Ext(i)) => Callee::Ext(*i),
                    Some(Global::Rt(i)) => Callee::Rt(*i),
                    _ => return Err(format!("@{} is not a function", g)),
                },
                _ => return Err("(fnref takes one @function".into()),
            };
            return match t {
                Ty::Fn(ft) if ft == p.callee_fnty(c) => Ok(Val::Fn(c)),
                _ => Err(format!("(fnref @{}) is {}, not {}", p.callee_name(c), Ty::Fn(p.callee_fnty(c).clone()), t)),
            };
        }
        Node::List { kw, .. } => {
            return Err(format!("({} is a Surface value; Core examples take literals, consts and (fnref", kw))
        }
    };
    literal(&op, t).unwrap_or_else(|| Err("not a literal".into()))
}

fn cmd_check(files: &[String]) -> i32 {
    let mut status = 0;
    for f in files {
        match load(f) {
            Err(d) => {
                println!("{}", d.render(f));
                status = 1;
            }
            Ok((File::Patch, _)) => println!("(ok (file {}) (patch))", quote(f.as_bytes())),
            Ok((File::Module(m), _)) => {
                let c = check::check(&m);
                for d in &c.diags {
                    println!("{}", d.render(f));
                }
                for s in &c.surface_fns {
                    println!(
                        "(note surface_not_checked (at @{}/@{}) (msg \"grammar checked; types and effects of Surface are checked once tokencraft lower exists\"))",
                        m.name, s
                    );
                }
                if c.diags.is_empty() {
                    println!("(ok (file {}) (items {}))", quote(f.as_bytes()), m.items.len());
                } else {
                    status = 1;
                }
            }
        }
    }
    status
}

fn cmd_test(files: &[String], fuel: u64) -> i32 {
    let mut status = 0;
    for f in files {
        let m = match load(f) {
            Err(d) => {
                println!("{}", d.render(f));
                status = 1;
                continue;
            }
            Ok((File::Patch, _)) => {
                println!(
                    "(diag error not_a_module (at @) (file {}) (line 1) (msg \"a patch has no examples to run\"))",
                    quote(f.as_bytes())
                );
                status = 1;
                continue;
            }
            Ok((File::Module(m), _)) => m,
        };
        let c = check::check(&m);
        if !c.diags.is_empty() {
            for d in &c.diags {
                println!("{}", d.render(f));
            }
            status = 1;
            continue;
        }
        let p = &c.program;
        let (mut pass, mut fail, mut skip) = (0, 0, 0);
        let mut k = 0;
        for it in &m.items {
            let (target, args, expect, stdout) = match it {
                Item::Example { target, args, expect, stdout } => (target, args, expect, stdout),
                _ => continue,
            };
            let path = format!("@{}/example/{}", m.name, k);
            k += 1;
            let head = format!("{} (fn @{})", path, target);
            let fi = match p.globals.get(target) {
                Some(Global::Fn(i)) => *i,
                _ => {
                    println!("(fail {} (msg \"@{} is not a function of this module\"))", head, target);
                    fail += 1;
                    continue;
                }
            };
            let cf = &p.fns[fi];
            if cf.blocks.is_none() {
                println!("(skip {} (msg \"Surface functions run once tokencraft lower exists\"))", head);
                skip += 1;
                continue;
            }
            let ft = &cf.fnty;
            let built: Result<Vec<Val>, String> = if args.len() != ft.params.len() {
                Err(format!("@{} takes {} arguments, the example gives {}", target, ft.params.len(), args.len()))
            } else {
                args.iter().zip(&ft.params).map(|(n, t)| example_val(n, t, p)).collect()
            };
            let want: Result<Option<Vec<Val>>, String> = match expect {
                Expect::Trap(_) => Ok(None),
                Expect::Vals(vs) if vs.len() != ft.rets.len() => {
                    Err(format!("@{} returns {} values, the example expects {}", target, ft.rets.len(), vs.len()))
                }
                Expect::Vals(vs) => {
                    vs.iter().zip(&ft.rets).map(|(n, t)| example_val(n, t, p)).collect::<Result<Vec<_>, _>>().map(Some)
                }
            };
            let (argv, want) = match (built, want) {
                (Ok(a), Ok(w)) => (a, w),
                (Err(e), _) | (_, Err(e)) => {
                    println!("(fail {} (msg {}))", head, quote(e.as_bytes()));
                    fail += 1;
                    continue;
                }
            };
            let mut want_text = match (expect, &want) {
                (Expect::Trap(code), _) => format!("(trap {})", code),
                (_, Some(w)) => w.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p)).collect::<Vec<_>>().join(" "),
                _ => unreachable!(),
            };
            let mut mach = Machine::new(p, fuel);
            let out = mach.run(Callee::Fn(fi), argv);
            let (mut ok, mut got) = match (&out, expect, &want) {
                (Outcome::Ok(vs), _, Some(w)) => {
                    (vs == w, vs.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p)).collect::<Vec<_>>().join(" "))
                }
                (Outcome::Ok(vs), _, None) => {
                    (false, vs.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p)).collect::<Vec<_>>().join(" "))
                }
                (Outcome::Trap { code, msg, path }, Expect::Trap(w), _) => {
                    (code == w, format!("(trap {} {} (at {}))", code, quote(msg), path))
                }
                (Outcome::Trap { code, msg, path }, _, _) => {
                    (false, format!("(trap {} {} (at {}))", code, quote(msg), path))
                }
                (Outcome::Ub { msg, path }, _, _) => {
                    (false, format!("(undefined {} (at {}))", quote(msg.as_bytes()), path))
                }
                (Outcome::Limit { msg, path }, _, _) => {
                    (false, format!("(limit {} (at {}))", quote(msg.as_bytes()), path))
                }
                (Outcome::Unsupported { msg, path }, _, _) => {
                    println!(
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
                println!("(pass {} {})", head, form("got", &got));
                pass += 1;
            } else {
                println!("(fail {} {} {})", head, form("want", &want_text), form("got", &got));
                fail += 1;
            }
        }
        println!("(summary (file {}) (pass {}) (fail {}) (skip {}))", quote(f.as_bytes()), pass, fail, skip);
        if fail > 0 {
            status = 1;
        }
    }
    status
}

/// Runs @main under the interpreter. Standard output and error carry only what the program wrote,
/// then one line on standard error if it did not return. This is the oracle for the backends.
fn cmd_run(f: &str, fuel: u64) -> i32 {
    let m = match load(f) {
        Err(d) => {
            eprintln!("{}", d.render(f));
            return 1;
        }
        Ok((File::Patch, _)) => {
            eprintln!(
                "(diag error not_a_module (at @) (file {}) (line 1) (msg \"a patch has no @main to run\"))",
                quote(f.as_bytes())
            );
            return 1;
        }
        Ok((File::Module(m), _)) => m,
    };
    let c = check::check(&m);
    if !c.diags.is_empty() {
        for d in &c.diags {
            eprintln!("{}", d.render(f));
        }
        return 1;
    }
    let p = &c.program;
    let fi = match check::entry(p) {
        Ok(i) => i,
        Err(msg) => {
            eprintln!("{}", Diag::new("no_main", format!("@{}", m.name), 1, msg).render(f));
            return 1;
        }
    };
    let mut mach = Machine::new(p, fuel);
    let out = mach.run(Callee::Fn(fi), vec![]);
    use std::io::Write;
    let wrote = std::io::stdout().write_all(&mach.out).and_then(|_| std::io::stdout().flush());
    let wrote = wrote.and_then(|_| std::io::stderr().write_all(&mach.err));
    if wrote.is_err() {
        return 3;
    }
    let at = |path: &str| if path.is_empty() { "@".to_string() } else { path.to_string() };
    match out {
        Outcome::Ok(vs) => match vs.as_slice() {
            [Val::I(x)] => (*x & 0xff) as i32,
            _ => unreachable!(),
        },
        Outcome::Trap { code, msg, path } => {
            eprintln!("(trap {} {} (at {}))", code, quote(&msg), path);
            70
        }
        Outcome::Ub { msg, path } => {
            eprintln!("(undefined {} (at {}))", quote(msg.as_bytes()), at(&path));
            3
        }
        Outcome::Limit { msg, path } => {
            eprintln!("(limit {} (at {}))", quote(msg.as_bytes()), at(&path));
            3
        }
        Outcome::Unsupported { msg, path } => {
            eprintln!("(unsupported {} (at {}))", quote(msg.as_bytes()), at(&path));
            3
        }
    }
}

/// Compiles a Core module to a static Linux executable. It writes the executable only where -o
/// says and the assembly listing only where --asm says; without either it just reports.
fn cmd_build(f: &str, target: build::Target, out: Option<&str>, asm: Option<&str>) -> i32 {
    let m = match load(f) {
        Err(d) => {
            println!("{}", d.render(f));
            return 1;
        }
        Ok((File::Patch, _)) => {
            println!(
                "(diag error not_a_module (at @) (file {}) (line 1) (msg \"a patch has nothing to build\"))",
                quote(f.as_bytes())
            );
            return 1;
        }
        Ok((File::Module(m), _)) => m,
    };
    let c = check::check(&m);
    if !c.diags.is_empty() {
        for d in &c.diags {
            println!("{}", d.render(f));
        }
        return 1;
    }
    let b = match build::build(&c.program, &m.name, target) {
        Ok(b) => b,
        Err(e) => {
            println!("{}", Diag::new(e.code, e.path, e.line, e.msg).render(f));
            return 1;
        }
    };
    let mut wrote = String::new();
    for (path, bytes, kw) in [(out, &b.elf[..], "out"), (asm, b.listing.as_bytes(), "asm")] {
        if let Some(path) = path {
            if let Err(e) = write_file(path, bytes, kw == "out") {
                println!("{}", Diag::new("io", "", 0, format!("cannot write {}: {}", path, e)).render(f));
                return 1;
            }
            wrote.push_str(&format!(" ({} {})", kw, quote(path.as_bytes())));
        }
    }
    println!(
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

fn write_file(path: &str, bytes: &[u8], executable: bool) -> std::io::Result<()> {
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

/// Splits `[--fuel N] FILE...`; None if the fuel is not a number.
fn fuel_and_files(args: &[String]) -> Option<(u64, Vec<String>)> {
    let mut fuel: u64 = 100_000_000;
    let mut files = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--fuel" {
            fuel = it.next().and_then(|n| n.parse().ok())?;
        } else {
            files.push(a.clone());
        }
    }
    Some((fuel, files))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("version") | Some("--version") => {
            println!("(tokencraft {} (lang 0))", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("check") if args.len() > 1 => cmd_check(&args[1..]),
        Some("test") => match fuel_and_files(&args[1..]) {
            Some((fuel, files)) if !files.is_empty() => cmd_test(&files, fuel),
            _ => {
                println!("{}", USAGE);
                2
            }
        },
        Some("build") => {
            let (mut target, mut out, mut asm, mut files, mut bad) = (None, None, None, vec![], false);
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--target" => match it.next().and_then(|t| build::Target::parse(t)) {
                        Some(t) => target = Some(t),
                        None => bad = true,
                    },
                    "-o" => out = it.next(),
                    "--asm" => asm = it.next(),
                    _ => files.push(a),
                }
            }
            match (target, files.as_slice()) {
                (Some(t), [f]) if !bad => cmd_build(f, t, out.map(|s| s.as_str()), asm.map(|s| s.as_str())),
                _ => {
                    println!("{}", USAGE);
                    2
                }
            }
        }
        Some("run") => match fuel_and_files(&args[1..]) {
            Some((fuel, files)) if files.len() == 1 => cmd_run(&files[0], fuel),
            _ => {
                println!("{}", USAGE);
                2
            }
        },
        _ => {
            println!("{}", USAGE);
            2
        }
    };
    std::process::exit(code);
}
