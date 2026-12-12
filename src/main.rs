//! tokencraft: one stateless command. It reads only the files it is given, writes only
//! standard output, keeps no cache or config, and gives the same output for the same input.

mod check;
mod diag;
mod interp;
mod lex;
mod syntax;

use check::{literal, Callee, Global, Program, Val};
use diag::{quote, Diag};
use interp::{sx, Machine, Outcome};
use lex::Tok;
use syntax::{Expect, File, Item, Node, Ty};

const USAGE: &str = "(usage
  (tokencraft check FILE...)
  (tokencraft test [--fuel N] FILE...)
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
            let (target, args, expect) = match it {
                Item::Example { target, args, expect, .. } => (target, args, expect),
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
            let want_text = match (expect, &want) {
                (Expect::Trap(code), _) => format!("(trap {})", code),
                (_, Some(w)) => w.iter().zip(&ft.rets).map(|(v, t)| fmt_val(*v, t, p)).collect::<Vec<_>>().join(" "),
                _ => unreachable!(),
            };
            let mut mach = Machine::new(p, fuel);
            let out = mach.run(Callee::Fn(fi), argv);
            let (ok, got) = match (&out, expect, &want) {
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        Some("version") | Some("--version") => {
            println!("(tokencraft {} (lang 0))", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("check") if args.len() > 1 => cmd_check(&args[1..]),
        Some("test") => {
            let mut fuel: u64 = 100_000_000;
            let mut files = vec![];
            let mut it = args[1..].iter();
            let mut bad = false;
            while let Some(a) = it.next() {
                if a == "--fuel" {
                    match it.next().and_then(|n| n.parse().ok()) {
                        Some(n) => fuel = n,
                        None => bad = true,
                    }
                } else {
                    files.push(a.clone());
                }
            }
            if bad || files.is_empty() {
                println!("{}", USAGE);
                2
            } else {
                cmd_test(&files, fuel)
            }
        }
        _ => {
            println!("{}", USAGE);
            2
        }
    };
    std::process::exit(code);
}
