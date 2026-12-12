//! Bracket tree (S4) and the syntactic grammar of the spec, producing an AST.

use crate::diag::Diag;
use crate::lex::Tok;

/// The closed keyword set of (lang 0) (S3).
pub const KEYWORDS: &[&str] = &[
    // module structure
    "module",
    "lang",
    "use",
    "fn",
    "params",
    "rets",
    "eff",
    "doc",
    "pre",
    "post",
    "export",
    "extern",
    "data",
    "bytes",
    "zero",
    "word",
    "const",
    "example",
    "args",
    "expect",
    "expect_trap",
    "stdout",
    "stdin",
    "type",
    "struct",
    "field",
    "enum",
    "variant",
    // Core
    "block",
    "in",
    "let",
    "do",
    "vals",
    "br",
    "cbr",
    "to",
    "switch",
    "when",
    "default",
    "ret",
    "tail",
    "trap",
    // types and literal words
    "i8",
    "i16",
    "i32",
    "i64",
    "f32",
    "f64",
    "bool",
    "ptr",
    "slice",
    "array",
    "result",
    "fnty",
    "true",
    "false",
    "inf",
    "nan",
    // operations
    "add",
    "sub",
    "mul",
    "add_ovf_s",
    "add_ovf_u",
    "sub_ovf_s",
    "sub_ovf_u",
    "mul_ovf_s",
    "mul_ovf_u",
    "div_s",
    "div_u",
    "rem_s",
    "rem_u",
    "and",
    "or",
    "xor",
    "shl",
    "shr_s",
    "shr_u",
    "eq",
    "ne",
    "lt_s",
    "lt_u",
    "le_s",
    "le_u",
    "gt_s",
    "gt_u",
    "ge_s",
    "ge_u",
    "sel",
    "fadd",
    "fsub",
    "fmul",
    "fdiv",
    "fsqrt",
    "fneg",
    "fabs",
    "fmin",
    "fmax",
    "fma",
    "feq",
    "fne",
    "flt",
    "fle",
    "fgt",
    "fge",
    "zext",
    "sext",
    "trunc",
    "itof_s",
    "itof_u",
    "ftoi_s",
    "ftoi_u",
    "fext",
    "ftrunc",
    "bitcast",
    "load",
    "store",
    "copy",
    "fill",
    "ptradd",
    "ptrtoint",
    "inttoptr",
    "stack",
    "addr",
    "call",
    "fnref",
    "calli",
    // Surface
    "body",
    "var",
    "set",
    "if",
    "then",
    "else",
    "loop",
    "break",
    "continue",
    "for",
    "each",
    "range",
    "match",
    "case",
    "at",
    "len",
    "str",
    "ok",
    "err",
    "tag",
    "is_ok",
    "out",
    "implies",
    "try",
    // patches
    "patch",
    "base",
    "put",
    "drop",
    "put_block",
    "eff_set",
];

pub fn is_keyword(k: &str) -> bool {
    KEYWORDS.contains(&k)
}

#[derive(Clone, Debug)]
pub enum Node {
    List { kw: String, kids: Vec<Node>, line: usize },
    Atom { tok: Tok, line: usize },
}

impl Node {
    pub fn line(&self) -> usize {
        match self {
            Node::List { line, .. } | Node::Atom { line, .. } => *line,
        }
    }
    pub fn head(&self) -> Option<&str> {
        match self {
            Node::List { kw, .. } => Some(kw),
            _ => None,
        }
    }
}

pub fn tree(toks: &[(Tok, usize)]) -> Result<Node, Diag> {
    let mut stack: Vec<(String, Vec<Node>, usize)> = Vec::new();
    let mut top: Option<Node> = None;
    for (t, line) in toks {
        match t {
            Tok::Head(k) => {
                if !is_keyword(k) {
                    return Err(Diag::new(
                        "unknown_keyword",
                        "",
                        *line,
                        format!("({} is not a keyword of (lang 0)", k),
                    ));
                }
                if top.is_some() && stack.is_empty() {
                    return Err(Diag::new("syntax", "", *line, "a file holds exactly one form"));
                }
                stack.push((k.clone(), Vec::new(), *line));
            }
            Tok::Close => {
                let (kw, kids, l) = stack.pop().ok_or_else(|| Diag::new("syntax", "", *line, "')' closes nothing"))?;
                let n = Node::List { kw, kids, line: l };
                match stack.last_mut() {
                    Some(p) => p.1.push(n),
                    None => top = Some(n),
                }
            }
            other => {
                if let Tok::Word(w) = other {
                    if !is_keyword(w) {
                        return Err(Diag::new(
                            "unknown_keyword",
                            "",
                            *line,
                            format!("{} is not a keyword of (lang 0)", w),
                        ));
                    }
                }
                match stack.last_mut() {
                    Some(p) => p.1.push(Node::Atom { tok: other.clone(), line: *line }),
                    None => return Err(Diag::new("syntax", "", *line, "atom outside any form")),
                }
            }
        }
    }
    if let Some((kw, _, l)) = stack.last() {
        return Err(Diag::new("syntax", "", *l, format!("({} is never closed", kw)));
    }
    top.ok_or_else(|| Diag::new("syntax", "", 1, "empty file"))
}

// ---------------------------------------------------------------- AST

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Bool,
    Ptr,
    Named(String),
    Slice(Box<Ty>),
    Array(u64, Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Fn(FnTy),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnTy {
    pub params: Vec<Ty>,
    pub rets: Vec<Ty>,
    /// sorted, no duplicates
    pub effs: Vec<String>,
}

impl Ty {
    pub fn prim(w: &str) -> Option<Ty> {
        Some(match w {
            "i8" => Ty::I8,
            "i16" => Ty::I16,
            "i32" => Ty::I32,
            "i64" => Ty::I64,
            "f32" => Ty::F32,
            "f64" => Ty::F64,
            "bool" => Ty::Bool,
            "ptr" => Ty::Ptr,
            _ => return None,
        })
    }
    pub fn int_width(&self) -> Option<u32> {
        match self {
            Ty::I8 => Some(8),
            Ty::I16 => Some(16),
            Ty::I32 => Some(32),
            Ty::I64 => Some(64),
            _ => None,
        }
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Ty::F32 | Ty::F64)
    }
    /// Bytes in memory, for scalar types.
    pub fn size(&self) -> Option<u64> {
        match self {
            Ty::I8 | Ty::Bool => Some(1),
            Ty::I16 => Some(2),
            Ty::I32 | Ty::F32 => Some(4),
            Ty::I64 | Ty::F64 | Ty::Ptr | Ty::Fn(_) => Some(8),
            _ => None,
        }
    }
    pub fn is_core(&self) -> bool {
        match self {
            Ty::Named(_) | Ty::Slice(_) | Ty::Array(..) | Ty::Result(..) => false,
            Ty::Fn(f) => f.params.iter().chain(f.rets.iter()).all(|t| t.is_core()),
            _ => true,
        }
    }
}

pub fn effs_text(e: &[String]) -> String {
    let mut s = String::from("(eff");
    for x in e {
        s.push_str(" !");
        s.push_str(x);
    }
    s.push(')');
    s
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Ty::I8 => write!(f, "i8"),
            Ty::I16 => write!(f, "i16"),
            Ty::I32 => write!(f, "i32"),
            Ty::I64 => write!(f, "i64"),
            Ty::F32 => write!(f, "f32"),
            Ty::F64 => write!(f, "f64"),
            Ty::Bool => write!(f, "bool"),
            Ty::Ptr => write!(f, "ptr"),
            Ty::Named(n) => write!(f, "#{}", n),
            Ty::Slice(t) => write!(f, "(slice {})", t),
            Ty::Array(n, t) => write!(f, "(array {} {})", n, t),
            Ty::Result(a, b) => write!(f, "(result {} {})", a, b),
            Ty::Fn(ft) => {
                write!(f, "(fnty")?;
                for p in &ft.params {
                    write!(f, " {}", p)?;
                }
                write!(f, " (rets")?;
                for r in &ft.rets {
                    write!(f, " {}", r)?;
                }
                write!(f, ") {})", effs_text(&ft.effs))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Operand {
    Local(String),
    Int(i128),
    Float(f64),
    Bool(bool),
    Inf,
    Nan,
    Word(String),
    Global(String),
    TName(String),
    Field(String),
    Str,
    Type(Ty),
}

#[derive(Clone, Debug)]
pub struct Sig {
    pub params: Vec<(String, Ty)>,
    pub rets: Vec<Ty>,
    pub effs: Vec<String>,
    pub line: usize,
}

impl Sig {
    pub fn fnty(&self) -> FnTy {
        FnTy {
            params: self.params.iter().map(|p| p.1.clone()).collect(),
            rets: self.rets.clone(),
            effs: self.effs.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Attr {
    Doc,
    Pre(usize),
    Post(usize),
    Export,
}

#[derive(Clone, Debug)]
pub enum Binder {
    Do,
    One(String),
    Vals(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub binder: Binder,
    pub op: String,
    pub args: Vec<Operand>,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub label: String,
    pub args: Vec<Operand>,
}

#[derive(Clone, Debug)]
pub enum Term {
    Br(Target),
    Cbr(Operand, Target, Target),
    Switch(Ty, Operand, Vec<(i128, Target)>, Target),
    Ret(Vec<Operand>),
    Tail(String, Vec<Operand>),
    Trap(i128, Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct Block {
    pub label: String,
    pub ins: Vec<(String, Ty)>,
    pub insts: Vec<Inst>,
    pub term: Term,
    pub term_line: usize,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum Code {
    Blocks(Vec<Block>),
    Body,
}

#[derive(Clone, Debug)]
pub struct FnItem {
    pub name: String,
    pub sig: Sig,
    pub attrs: Vec<Attr>,
    pub code: Code,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub enum Datum {
    Bytes(Vec<u8>),
    Zero(i128),
    Word(Ty, Operand),
}

#[derive(Clone, Debug)]
pub enum Expect {
    Vals(Vec<Node>),
    Trap(i128),
}

#[derive(Clone, Debug)]
pub enum Item {
    Fn(FnItem),
    Extern { name: String, sig: Sig, line: usize },
    Data { name: String, align: i128, datums: Vec<Datum>, line: usize },
    Const { name: String, ty: Ty, value: Operand, line: usize },
    Type { name: String, line: usize },
    Example { target: String, args: Vec<Node>, stdin: Vec<u8>, expect: Expect, stdout: Option<Vec<u8>> },
}

#[derive(Clone, Debug)]
pub struct Module {
    pub name: String,
    /// The modules named by `(use`, in order.
    pub uses: Vec<String>,
    pub items: Vec<Item>,
    pub line: usize,
}

pub enum File {
    Module(Module),
    Patch,
}

// ---------------------------------------------------------------- grammar

struct Cur<'a> {
    kids: &'a [Node],
    i: usize,
    kw: &'a str,
    line: usize,
}

type R<T> = Result<T, Diag>;

fn err<T>(line: usize, msg: impl Into<String>) -> R<T> {
    Err(Diag::new("syntax", "", line, msg))
}

fn describe(n: &Node) -> String {
    match n {
        Node::List { kw, .. } => format!("({}", kw),
        Node::Atom { tok, .. } => match tok {
            Tok::Word(w) => w.clone(),
            Tok::Local(x) => format!("%{}", x),
            Tok::Global(x) => format!("@{}", x),
            Tok::Label(x) => format!("^{}", x),
            Tok::TName(x) => format!("#{}", x),
            Tok::Effect(x) => format!("!{}", x),
            Tok::Field(x) => format!(".{}", x),
            Tok::Int(x) | Tok::Float(x) => x.clone(),
            Tok::Str(_) => "a string".into(),
            Tok::Head(_) | Tok::Close => "?".into(),
        },
    }
}

impl<'a> Cur<'a> {
    fn of(n: &'a Node) -> Cur<'a> {
        match n {
            Node::List { kw, kids, line } => Cur { kids, i: 0, kw, line: *line },
            _ => unreachable!(),
        }
    }
    fn peek(&self) -> Option<&'a Node> {
        self.kids.get(self.i)
    }
    fn at_head(&self, k: &str) -> bool {
        self.peek().and_then(|n| n.head()) == Some(k)
    }
    fn here(&self) -> usize {
        self.peek().map(|n| n.line()).unwrap_or(self.line)
    }
    fn want(&self, what: &str) -> Diag {
        let got = self.peek().map(describe).unwrap_or_else(|| ")".into());
        Diag::new("syntax", "", self.here(), format!("in ({}: expected {}, got {}", self.kw, what, got))
    }
    fn head(&mut self, k: &str) -> R<Cur<'a>> {
        if self.at_head(k) {
            let n = self.peek().unwrap();
            self.i += 1;
            Ok(Cur::of(n))
        } else {
            Err(self.want(&format!("({}", k)))
        }
    }
    fn any_node(&mut self, what: &str) -> R<&'a Node> {
        let n = self.peek().ok_or_else(|| self.want(what))?;
        self.i += 1;
        Ok(n)
    }
    fn tok(&mut self, what: &str, f: impl Fn(&Tok) -> bool) -> R<&'a Tok> {
        match self.peek() {
            Some(Node::Atom { tok, .. }) if f(tok) => {
                self.i += 1;
                Ok(tok)
            }
            _ => Err(self.want(what)),
        }
    }
    fn global(&mut self) -> R<String> {
        match self.tok("a @name", |t| matches!(t, Tok::Global(_)))? {
            Tok::Global(g) => Ok(g.clone()),
            _ => unreachable!(),
        }
    }
    fn local(&mut self) -> R<String> {
        match self.tok("a %name", |t| matches!(t, Tok::Local(_)))? {
            Tok::Local(g) => Ok(g.clone()),
            _ => unreachable!(),
        }
    }
    fn label(&mut self) -> R<String> {
        match self.tok("a ^label", |t| matches!(t, Tok::Label(_)))? {
            Tok::Label(g) => Ok(g.clone()),
            _ => unreachable!(),
        }
    }
    fn tname(&mut self) -> R<String> {
        match self.tok("a #type", |t| matches!(t, Tok::TName(_)))? {
            Tok::TName(g) => Ok(g.clone()),
            _ => unreachable!(),
        }
    }
    fn field(&mut self) -> R<String> {
        match self.tok("a .field", |t| matches!(t, Tok::Field(_)))? {
            Tok::Field(g) => Ok(g.clone()),
            _ => unreachable!(),
        }
    }
    fn int(&mut self) -> R<i128> {
        let line = self.here();
        match self.tok("an integer", |t| matches!(t, Tok::Int(_)))? {
            Tok::Int(s) => parse_int(s, line),
            _ => unreachable!(),
        }
    }
    fn string(&mut self) -> R<Vec<u8>> {
        match self.tok("a string", |t| matches!(t, Tok::Str(_)))? {
            Tok::Str(s) => Ok(s.clone()),
            _ => unreachable!(),
        }
    }
    fn effects(&mut self) -> R<Vec<String>> {
        let mut v = Vec::new();
        while let Some(Node::Atom { tok: Tok::Effect(e), .. }) = self.peek() {
            v.push(e.clone());
            self.i += 1;
        }
        v.sort();
        v.dedup();
        Ok(v)
    }
    fn more(&self) -> bool {
        self.i < self.kids.len()
    }
    fn end(&self) -> R<()> {
        if self.more() {
            Err(self.want(")"))
        } else {
            Ok(())
        }
    }
}

pub fn parse_int(s: &str, line: usize) -> R<i128> {
    match s.parse::<i128>() {
        Ok(v) if (-(1i128 << 64)..(1i128 << 64)).contains(&v) => Ok(v),
        _ => err(line, format!("integer {} does not fit in 64 bits", s)),
    }
}

fn ty(c: &mut Cur) -> R<Ty> {
    let n = c.any_node("a type")?;
    type_node(n)
        .map_err(|_| Diag::new("syntax", "", n.line(), format!("in ({}: expected a type, got {}", c.kw, describe(n))))
}

pub fn type_node(n: &Node) -> R<Ty> {
    match n {
        Node::Atom { tok: Tok::Word(w), line } => Ty::prim(w).ok_or(()).or_else(|_| err(*line, "not a type")),
        Node::Atom { tok: Tok::TName(t), .. } => Ok(Ty::Named(t.clone())),
        Node::List { kw, .. } => {
            let mut c = Cur::of(n);
            let t = match kw.as_str() {
                "slice" => Ty::Slice(Box::new(ty(&mut c)?)),
                "array" => {
                    let k = c.int()?;
                    if k < 0 {
                        return err(n.line(), "array length is not negative");
                    }
                    Ty::Array(k as u64, Box::new(ty(&mut c)?))
                }
                "result" => {
                    let a = ty(&mut c)?;
                    Ty::Result(Box::new(a), Box::new(ty(&mut c)?))
                }
                "fnty" => {
                    let mut params = Vec::new();
                    while !c.at_head("rets") {
                        params.push(ty(&mut c)?);
                    }
                    let mut r = c.head("rets")?;
                    let mut rets = Vec::new();
                    while r.more() {
                        rets.push(ty(&mut r)?);
                    }
                    let mut e = c.head("eff")?;
                    let effs = e.effects()?;
                    e.end()?;
                    Ty::Fn(FnTy { params, rets, effs })
                }
                _ => return err(n.line(), "not a type"),
            };
            c.end()?;
            Ok(t)
        }
        _ => err(n.line(), "not a type"),
    }
}

fn operand(n: &Node) -> R<Operand> {
    Ok(match n {
        Node::List { .. } => Operand::Type(type_node(n).map_err(|_| {
            Diag::new(
                "core_nesting",
                "",
                n.line(),
                format!("Core operands are atoms; {} is a nested form", describe(n)),
            )
        })?),
        Node::Atom { tok, line } => match tok {
            Tok::Local(x) => Operand::Local(x.clone()),
            Tok::Int(s) => Operand::Int(parse_int(s, *line)?),
            Tok::Float(s) => Operand::Float(s.parse::<f64>().map_err(|_| Diag::new("syntax", "", *line, "bad float"))?),
            Tok::Word(w) => match w.as_str() {
                "true" => Operand::Bool(true),
                "false" => Operand::Bool(false),
                "inf" => Operand::Inf,
                "nan" => Operand::Nan,
                _ => match Ty::prim(w) {
                    Some(t) => Operand::Type(t),
                    None => Operand::Word(w.clone()),
                },
            },
            Tok::Global(g) => Operand::Global(g.clone()),
            Tok::TName(t) => Operand::TName(t.clone()),
            Tok::Field(f) => Operand::Field(f.clone()),
            Tok::Str(_) => Operand::Str,
            Tok::Label(_) | Tok::Effect(_) => return err(*line, format!("{} is not an operand", describe(n))),
            Tok::Head(_) | Tok::Close => unreachable!(),
        },
    })
}

fn value(c: &mut Cur) -> R<Operand> {
    let n = c.any_node("a value")?;
    match operand(n)? {
        o @ (Operand::Local(_)
        | Operand::Int(_)
        | Operand::Float(_)
        | Operand::Bool(_)
        | Operand::Inf
        | Operand::Nan) => Ok(o),
        _ => err(n.line(), format!("in ({}: expected a value (a %name or a literal), got {}", c.kw, describe(n))),
    }
}

fn is_value_node(n: &Node) -> bool {
    matches!(n, Node::Atom { tok: Tok::Local(_) | Tok::Int(_) | Tok::Float(_), .. })
        || matches!(n, Node::Atom { tok: Tok::Word(w), .. } if matches!(w.as_str(), "true" | "false" | "inf" | "nan"))
}

fn target(c: &mut Cur) -> R<Target> {
    let label = c.label()?;
    let mut args = Vec::new();
    while c.peek().map(is_value_node).unwrap_or(false) {
        args.push(value(c)?);
    }
    Ok(Target { label, args })
}

fn sig(c: &mut Cur) -> R<Sig> {
    let line = c.here();
    let mut p = c.head("params")?;
    let mut params = Vec::new();
    while p.more() {
        let l = p.local()?;
        params.push((l, ty(&mut p)?));
    }
    let mut r = c.head("rets")?;
    let mut rets = Vec::new();
    while r.more() {
        rets.push(ty(&mut r)?);
    }
    let mut e = c.head("eff")?;
    let effs = e.effects()?;
    e.end()?;
    Ok(Sig { params, rets, effs, line })
}

fn block(n: &Node) -> R<Block> {
    let mut c = Cur::of(n);
    let label = c.label()?;
    let mut inl = c.head("in")?;
    let mut ins = Vec::new();
    while inl.more() {
        let l = inl.local()?;
        ins.push((l, ty(&mut inl)?));
    }
    let mut insts = Vec::new();
    while c.at_head("let") || c.at_head("do") {
        let node = c.any_node("an instruction")?;
        let mut ic = Cur::of(node);
        let binder = if ic.kw == "do" {
            Binder::Do
        } else if ic.at_head("vals") {
            let mut v = ic.head("vals")?;
            let mut names = vec![v.local()?, v.local()?];
            while v.more() {
                names.push(v.local()?);
            }
            Binder::Vals(names)
        } else {
            Binder::One(ic.local()?)
        };
        let opn = ic.any_node("an operation")?;
        ic.end()?;
        let (op, args) = match opn {
            Node::List { kw, kids, .. } => (kw.clone(), kids.iter().map(operand).collect::<R<Vec<_>>>()?),
            _ => return err(opn.line(), format!("expected an operation, got {}", describe(opn))),
        };
        insts.push(Inst { binder, op, args, line: node.line() });
    }
    let tn = c.any_node("a terminator (br, cbr, switch, ret, tail or trap)")?;
    let term_line = tn.line();
    let mut t = match tn {
        Node::List { .. } => Cur::of(tn),
        _ => return err(term_line, "expected a terminator"),
    };
    let term = match t.kw {
        "br" => Term::Br(target(&mut t)?),
        "cbr" => {
            let v = value(&mut t)?;
            let mut a = t.head("to")?;
            let ta = target(&mut a)?;
            a.end()?;
            let mut b = t.head("to")?;
            let tb = target(&mut b)?;
            b.end()?;
            Term::Cbr(v, ta, tb)
        }
        "switch" => {
            let ty_ = ty(&mut t)?;
            let v = value(&mut t)?;
            let mut cases = Vec::new();
            while t.at_head("when") {
                let mut w = t.head("when")?;
                let k = w.int()?;
                let tg = target(&mut w)?;
                w.end()?;
                cases.push((k, tg));
            }
            let mut d = t.head("default")?;
            let dt = target(&mut d)?;
            d.end()?;
            Term::Switch(ty_, v, cases, dt)
        }
        "ret" => {
            let mut v = Vec::new();
            while t.more() {
                v.push(value(&mut t)?);
            }
            Term::Ret(v)
        }
        "tail" => {
            let g = t.global()?;
            let mut v = Vec::new();
            while t.more() {
                v.push(value(&mut t)?);
            }
            Term::Tail(g, v)
        }
        "trap" => {
            let k = t.int()?;
            Term::Trap(k, t.string()?)
        }
        k => return err(term_line, format!("expected a terminator (br, cbr, switch, ret, tail or trap), got ({}", k)),
    };
    t.end()?;
    c.end().map_err(|_| Diag::new("syntax", "", c.here(), "a block ends with exactly one terminator"))?;
    Ok(Block { label, ins, insts, term, term_line, line: n.line() })
}

fn fn_item(n: &Node) -> R<FnItem> {
    let mut c = Cur::of(n);
    let name = c.global()?;
    let sig = sig(&mut c)?;
    let mut attrs = Vec::new();
    loop {
        if c.at_head("doc") {
            let mut d = c.head("doc")?;
            d.string()?;
            d.end()?;
            attrs.push(Attr::Doc);
        } else if c.at_head("pre") || c.at_head("post") {
            let node = c.any_node("a contract")?;
            let mut d = Cur::of(node);
            let e = d.any_node("an expression")?;
            expr(e)?;
            d.end()?;
            attrs.push(if d.kw == "pre" { Attr::Pre(node.line()) } else { Attr::Post(node.line()) });
        } else if c.at_head("export") {
            c.head("export")?.end()?;
            attrs.push(Attr::Export);
        } else {
            break;
        }
    }
    let code = if c.at_head("body") {
        let b = c.head("body")?;
        stmts(b)?;
        Code::Body
    } else {
        let mut blocks = vec![block(c.any_node("(block or (body").and_then(|b| {
            if b.head() == Some("block") {
                Ok(b)
            } else {
                Err(Diag::new("syntax", "", b.line(), format!("in (fn: expected (block or (body, got {}", describe(b))))
            }
        })?)?];
        while c.at_head("block") {
            blocks.push(block(c.any_node("")?)?);
        }
        Code::Blocks(blocks)
    };
    c.end()?;
    Ok(FnItem { name, sig, attrs, code, line: n.line() })
}

fn item(n: &Node) -> R<Item> {
    let mut c = match n {
        Node::List { .. } => Cur::of(n),
        _ => return err(n.line(), format!("expected an item, got {}", describe(n))),
    };
    let line = n.line();
    let it = match c.kw {
        "fn" => return Ok(Item::Fn(fn_item(n)?)),
        "extern" => {
            let name = c.global()?;
            let s = sig(&mut c)?;
            c.string()?;
            Item::Extern { name, sig: s, line }
        }
        "data" => {
            let name = c.global()?;
            let align = c.int()?;
            let mut datums = Vec::new();
            while c.more() {
                let dn = c.any_node("a datum")?;
                let mut d = match dn {
                    Node::List { .. } => Cur::of(dn),
                    _ => return err(dn.line(), "expected (bytes, (zero or (word"),
                };
                let x = match d.kw {
                    "bytes" => Datum::Bytes(d.string()?),
                    "zero" => Datum::Zero(d.int()?),
                    "word" => {
                        let t = ty(&mut d)?;
                        Datum::Word(t, value(&mut d)?)
                    }
                    _ => return err(dn.line(), "expected (bytes, (zero or (word"),
                };
                d.end()?;
                datums.push(x);
            }
            Item::Data { name, align, datums, line }
        }
        "const" => {
            let name = c.global()?;
            let t = ty(&mut c)?;
            let v = value(&mut c)?;
            Item::Const { name, ty: t, value: v, line }
        }
        "type" => {
            let name = c.tname()?;
            if c.at_head("struct") {
                let mut s = c.head("struct")?;
                while s.more() {
                    let mut f = s.head("field")?;
                    f.field()?;
                    ty(&mut f)?;
                    f.end()?;
                }
            } else {
                let mut e = c.head("enum")?;
                while e.more() {
                    let mut v = e.head("variant")?;
                    v.field()?;
                    if v.more() {
                        ty(&mut v)?;
                    }
                    v.end()?;
                }
            }
            Item::Type { name, line }
        }
        "example" => {
            let target = c.global()?;
            let a = c.head("args")?;
            let args: Vec<Node> = a.kids.to_vec();
            for x in &args {
                expr(x)?;
            }
            let stdin = if c.at_head("stdin") {
                let mut i = c.head("stdin")?;
                let b = i.string()?;
                i.end()?;
                b
            } else {
                vec![]
            };
            let expect = if c.at_head("expect_trap") {
                let mut e = c.head("expect_trap")?;
                let k = e.int()?;
                e.end()?;
                Expect::Trap(k)
            } else {
                let e = c.head("expect")?;
                for x in e.kids {
                    expr(x)?;
                }
                Expect::Vals(e.kids.to_vec())
            };
            let stdout = if c.at_head("stdout") {
                let mut o = c.head("stdout")?;
                let b = o.string()?;
                o.end()?;
                Some(b)
            } else {
                None
            };
            Item::Example { target, args, stdin, expect, stdout }
        }
        k => return err(line, format!("expected an item (fn, extern, data, const, type or example), got ({}", k)),
    };
    c.end()?;
    Ok(it)
}

// ---------------------------------------------------------------- Surface (grammar only)

fn expr(n: &Node) -> R<()> {
    match n {
        Node::Atom { tok, line } => match tok {
            Tok::Label(_) | Tok::Effect(_) => err(*line, format!("{} is not an expression", describe(n))),
            _ => Ok(()),
        },
        Node::List { kw, kids, .. } => {
            if matches!(kw.as_str(), "slice" | "array" | "result" | "fnty") {
                return type_node(n).map(|_| ());
            }
            for k in kids {
                expr(k)?;
            }
            Ok(())
        }
    }
}

fn stmts(mut c: Cur) -> R<()> {
    while c.more() {
        stmt(c.any_node("a statement")?)?;
    }
    Ok(())
}

fn stmt(n: &Node) -> R<()> {
    let mut c = match n {
        Node::List { .. } => Cur::of(n),
        _ => return err(n.line(), format!("expected a statement, got {}", describe(n))),
    };
    match c.kw {
        "let" => {
            if c.at_head("vals") {
                let mut v = c.head("vals")?;
                v.local()?;
                v.local()?;
                while v.more() {
                    v.local()?;
                }
            } else {
                c.local()?;
            }
            expr(c.any_node("an expression")?)?;
        }
        "do" => expr(c.any_node("an expression")?)?,
        "var" => {
            c.local()?;
            ty(&mut c)?;
            expr(c.any_node("an expression")?)?;
        }
        "set" => {
            c.local()?;
            expr(c.any_node("an expression")?)?;
        }
        "if" => {
            expr(c.any_node("an expression")?)?;
            stmts(c.head("then")?)?;
            if c.at_head("else") {
                stmts(c.head("else")?)?;
            }
        }
        "loop" => {
            c.label()?;
            while c.more() {
                stmt(c.any_node("")?)?;
            }
        }
        "break" | "continue" => {
            c.label()?;
        }
        "for" => {
            c.label()?;
            c.local()?;
            if c.at_head("each") {
                let mut e = c.head("each")?;
                expr(e.any_node("an expression")?)?;
                e.end()?;
            } else {
                let mut r = c.head("range")?;
                ty(&mut r)?;
                expr(r.any_node("an expression")?)?;
                expr(r.any_node("an expression")?)?;
                r.end()?;
            }
            while c.more() {
                stmt(c.any_node("")?)?;
            }
        }
        "match" => {
            expr(c.any_node("an expression")?)?;
            while c.more() {
                let mut k = c.head("case")?;
                k.field()?;
                if let Some(Node::Atom { tok: Tok::Local(_), .. }) = k.peek() {
                    k.local()?;
                }
                while k.more() {
                    stmt(k.any_node("")?)?;
                }
            }
        }
        "ret" => {
            while c.more() {
                expr(c.any_node("")?)?;
            }
        }
        "trap" => {
            c.int()?;
            c.string()?;
        }
        k => return err(n.line(), format!("expected a statement, got ({}", k)),
    }
    c.end()
}

// ---------------------------------------------------------------- patches

fn patch(n: &Node) -> R<()> {
    let mut c = Cur::of(n);
    c.global()?;
    let mut b = c.head("base")?;
    b.string()?;
    b.end()?;
    while c.more() {
        let e = c.any_node("an edit")?;
        let mut d = match e {
            Node::List { .. } => Cur::of(e),
            _ => return err(e.line(), "expected (put, (drop, (put_block or (eff_set"),
        };
        match d.kw {
            "put" => {
                item(d.any_node("an item")?)?;
            }
            "drop" => {
                d.global()?;
            }
            "put_block" => {
                d.global()?;
                let bn = d.head("block")?;
                let _ = bn;
                block(&d.kids[d.i - 1])?;
            }
            "eff_set" => {
                d.global()?;
                d.effects()?;
            }
            _ => return err(e.line(), "expected (put, (drop, (put_block or (eff_set"),
        }
        d.end()?;
    }
    Ok(())
}

pub fn file(root: &Node) -> R<File> {
    match root.head() {
        Some("patch") => {
            patch(root)?;
            Ok(File::Patch)
        }
        Some("module") => {
            let mut c = Cur::of(root);
            let name = c.global()?;
            let mut l = c.head("lang")?;
            let lang = l.int()?;
            l.end()?;
            if lang != 0 {
                return Err(Diag::new(
                    "lang",
                    "",
                    root.line(),
                    format!("this tokencraft knows (lang 0) only, not (lang {})", lang),
                ));
            }
            let mut uses = Vec::new();
            while c.at_head("use") {
                let mut u = c.head("use")?;
                uses.push(u.global()?);
                u.end()?;
            }
            let mut items = Vec::new();
            while c.more() {
                items.push(item(c.any_node("an item")?)?);
            }
            Ok(File::Module(Module { name, uses, items, line: root.line() }))
        }
        _ => err(root.line(), "a file is one (module or one (patch"),
    }
}
