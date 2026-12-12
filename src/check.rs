//! Checker for Core: names (S9), types (S6), strict block scope (S7) and effects.
//! Produces a resolved program that the interpreter runs.

use crate::diag::Diag;
use crate::syntax::*;
use std::collections::HashMap;

pub const EFFECTS: &[&str] = &["alloc", "io", "raw", "trap"];
pub const CANON_NAN32: u32 = 0x7fc0_0000;
pub const CANON_NAN64: u64 = 0x7ff8_0000_0000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callee {
    Fn(usize),
    Ext(usize),
    /// A built-in runtime function: an index into `Program::rt`.
    Rt(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Val {
    I(u64),
    F32(u32),
    F64(u64),
    B(bool),
    P(u64),
    Fn(Callee),
}

#[derive(Clone, Copy, Debug)]
pub enum RV {
    Slot(usize),
    K(Val),
}

#[derive(Clone, Copy, Debug)]
pub enum IB {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Shl,
    ShrS,
    ShrU,
}
#[derive(Clone, Copy, Debug)]
pub enum Ov {
    AddS,
    AddU,
    SubS,
    SubU,
    MulS,
    MulU,
}
#[derive(Clone, Copy, Debug)]
pub enum Dv {
    DivS,
    DivU,
    RemS,
    RemU,
}
#[derive(Clone, Copy, Debug)]
pub enum Cm {
    Eq,
    Ne,
    LtS,
    LtU,
    LeS,
    LeU,
    GtS,
    GtU,
    GeS,
    GeU,
}
#[derive(Clone, Copy, Debug)]
pub enum FB {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
}
#[derive(Clone, Copy, Debug)]
pub enum FU {
    Sqrt,
    Neg,
    Abs,
}
#[derive(Clone, Copy, Debug)]
pub enum FC {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
pub enum COp {
    IBin(IB, u32, RV, RV),
    BBin(IB, RV, RV),
    Ovf(Ov, u32, RV, RV),
    Div(Dv, u32, RV, RV),
    /// width: integer width, 64 for ptr, 1 for bool
    Cmp(Cm, u32, RV, RV),
    Sel(RV, RV, RV),
    FBin(FB, bool, RV, RV),
    FUn(FU, bool, RV),
    Fma(bool, RV, RV, RV),
    FCmp(FC, bool, RV, RV),
    /// from == 1 means bool
    Ext {
        signed: bool,
        from: u32,
        to: u32,
        x: RV,
    },
    Trunc {
        to: u32,
        x: RV,
    },
    ItoF {
        signed: bool,
        from: u32,
        to64: bool,
        x: RV,
    },
    FtoI {
        signed: bool,
        from64: bool,
        to: u32,
        x: RV,
    },
    Fext(RV),
    Ftrunc(RV),
    Bitcast {
        to: Ty,
        x: RV,
    },
    Load(Ty, RV),
    Store(Ty, RV, RV),
    Copy(RV, RV, RV),
    Fill(RV, RV, RV),
    PtrAdd(RV, RV),
    PtrToInt(RV),
    IntToPtr(RV),
    Stack(u64, u64),
    Addr(usize),
    Call(Callee, Vec<RV>),
    /// The fnty is the one written on the function reference being called.
    CallI(RV, Vec<RV>, FnTy),
    Mov(RV),
}

#[derive(Clone, Debug)]
pub struct Jump {
    pub block: usize,
    pub args: Vec<RV>,
}

#[derive(Clone, Debug)]
pub enum CTerm {
    Br(Jump),
    Cbr(RV, Jump, Jump),
    Switch(RV, Vec<(u64, Jump)>, Jump),
    Ret(Vec<RV>),
    Tail(Callee, Vec<RV>),
    Trap(i128, Vec<u8>),
}

#[derive(Clone, Debug)]
pub struct CInst {
    pub op: COp,
    pub outs: Vec<usize>,
    pub path: String,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct CBlock {
    pub label: String,
    pub nslots: usize,
    pub insts: Vec<CInst>,
    pub term: CTerm,
    pub term_path: String,
    pub term_line: usize,
}

#[derive(Clone, Debug)]
pub struct CFn {
    /// The module that defines it: an index into `Program::mods`.
    pub module: usize,
    pub name: String,
    pub fnty: FnTy,
    pub line: usize,
    /// The functions, externs and data items it names, for finding what a program can reach.
    pub calls: Vec<usize>,
    pub exts: Vec<usize>,
    pub rts: Vec<usize>,
    pub datas: Vec<usize>,
    /// None for a Surface function, which the interpreter cannot run yet.
    pub blocks: Option<Vec<CBlock>>,
}

#[derive(Clone, Debug)]
pub struct CData {
    /// Module and item name joined by a dot, as listings print it.
    pub name: String,
    pub align: u64,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum Global {
    Fn(usize),
    Ext(usize),
    Data(usize),
    Const(Ty, Val),
    Rt(usize),
}

/// Names under this prefix belong to the runtime; a module cannot define one.
pub const RT_PREFIX: &str = "rt.";
pub const RT_WRITE: usize = 0;
pub const RT_PAGES: usize = 1;
pub const RT_READ: usize = 2;
/// The memory budget of a program unless `--mem` says otherwise: the most @rt.pages hands out in all.
pub const MEM_BUDGET: u64 = 1 << 30;

/// One module of a program: its own names, and the modules it may name items of.
pub struct ModInfo {
    pub name: String,
    pub uses: Vec<String>,
    pub globals: HashMap<String, Global>,
}

/// Every module given to a command, checked together. Functions, externs and data items of all
/// modules share one index space; names are looked up per module.
pub struct Program {
    pub fns: Vec<CFn>,
    pub externs: Vec<(String, FnTy)>,
    pub rt: Vec<(String, FnTy)>,
    pub data: Vec<CData>,
    pub mods: Vec<ModInfo>,
}

impl Program {
    /// The built-in runtime functions, in the order `Callee::Rt` indexes them.
    pub fn runtime() -> Vec<(String, FnTy)> {
        let f = |name: &str, params: Vec<Ty>, rets: Vec<Ty>, effs: &[&str]| {
            (name.to_string(), FnTy { params, rets, effs: effs.iter().map(|e| e.to_string()).collect() })
        };
        vec![
            f("rt.write", vec![Ty::I32, Ty::Ptr, Ty::I64], vec![Ty::I64], &["io", "raw"]),
            f("rt.pages", vec![Ty::I64], vec![Ty::Ptr], &["alloc"]),
            f("rt.read", vec![Ty::I32, Ty::Ptr, Ty::I64], vec![Ty::I64], &["io", "raw"]),
        ]
    }
    pub fn callee_fnty(&self, c: Callee) -> &FnTy {
        match c {
            Callee::Fn(i) => &self.fns[i].fnty,
            Callee::Ext(i) => &self.externs[i].1,
            Callee::Rt(i) => &self.rt[i].1,
        }
    }
    /// A callee's name as module `from` writes it: bare inside its own module, qualified outside.
    pub fn callee_name(&self, c: Callee, from: usize) -> String {
        match c {
            Callee::Fn(i) if self.fns[i].module != from => {
                format!("{}.{}", self.mods[self.fns[i].module].name, self.fns[i].name)
            }
            Callee::Fn(i) => self.fns[i].name.clone(),
            Callee::Ext(i) => self.externs[i].0.clone(),
            Callee::Rt(i) => self.rt[i].0.clone(),
        }
    }
    /// What `@name` means inside module `m`: one of its own items or a runtime function, or
    /// `@module.item` for an item of a module that `m` names in a `(use`.
    pub fn resolve(&self, m: usize, name: &str) -> Result<&Global, (&'static str, String)> {
        let me = &self.mods[m];
        if let Some(g) = me.globals.get(name) {
            return Ok(g);
        }
        let under = |module: &str| name.strip_prefix(module).and_then(|r| r.strip_prefix('.'));
        let mut lacks = None;
        for u in &me.uses {
            if let Some(rest) = under(u) {
                match self.mods.iter().find(|k| &k.name == u) {
                    None => {
                        return Err((
                            "unknown_module",
                            format!("(use @{}) names a module that is not part of this program; give its file too", u),
                        ))
                    }
                    Some(k) => match k.globals.get(rest) {
                        Some(g) if !matches!(g, Global::Rt(_)) => return Ok(g),
                        _ => lacks = Some(format!("@{} has no item @{}", u, rest)),
                    },
                }
            }
        }
        let has =
            |k: &&ModInfo| under(&k.name).map(|r| matches!(k.globals.get(r), Some(g) if !matches!(g, Global::Rt(_))));
        if let Some(k) = self.mods.iter().find(|k| has(k) == Some(true)) {
            return Err((
                "module_not_used",
                format!("@{} is an item of @{}; add (use @{}) to this module", name, k.name, k.name),
            ));
        }
        Err(("unknown_global", lacks.unwrap_or(format!("@{} is not defined in this module or in one it uses", name))))
    }
}

/// The function `tokencraft run` and `tokencraft build` start: `@main (params) (rets i32)` of module `m`.
pub fn entry(p: &Program, m: usize) -> Result<usize, String> {
    match p.mods[m].globals.get("main") {
        Some(Global::Fn(i)) if p.fns[*i].fnty.params.is_empty() && p.fns[*i].fnty.rets == [Ty::I32] => Ok(*i),
        Some(Global::Fn(_)) => Err("@main must be (fn @main (params) (rets i32) ...)".into()),
        _ => Err("this module has no (fn @main (params) (rets i32) ...) to start".into()),
    }
}

pub fn mask(w: u32) -> u64 {
    if w >= 64 {
        u64::MAX
    } else {
        (1u64 << w) - 1
    }
}

/// A literal of a known type.
pub fn literal(o: &Operand, t: &Ty) -> Option<Result<Val, String>> {
    let r = match (o, t) {
        (Operand::Int(v), t) if t.int_width().is_some() => {
            let w = t.int_width().unwrap();
            let lo = -(1i128 << (w - 1));
            let hi = (1i128 << w) - 1;
            if *v < lo || *v > hi {
                Err(format!("{} does not fit in {}", v, t))
            } else {
                Ok(Val::I((*v as u64) & mask(w)))
            }
        }
        (Operand::Int(v), Ty::Ptr) => {
            if *v < 0 || *v > u64::MAX as i128 {
                Err(format!("{} is not an address", v))
            } else {
                Ok(Val::P(*v as u64))
            }
        }
        (Operand::Int(v), Ty::F32 | Ty::F64) => Err(format!("float literals have a '.': write {}.0", v)),
        (Operand::Float(f), Ty::F64) => Ok(Val::F64(f.to_bits())),
        (Operand::Float(f), Ty::F32) => {
            let x = *f as f32;
            if x.is_infinite() {
                Err(format!("{} does not fit in f32", f))
            } else {
                Ok(Val::F32(x.to_bits()))
            }
        }
        (Operand::Inf, Ty::F64) => Ok(Val::F64(f64::INFINITY.to_bits())),
        (Operand::Inf, Ty::F32) => Ok(Val::F32(f32::INFINITY.to_bits())),
        (Operand::Nan, Ty::F64) => Ok(Val::F64(CANON_NAN64)),
        (Operand::Nan, Ty::F32) => Ok(Val::F32(CANON_NAN32)),
        (Operand::Bool(b), Ty::Bool) => Ok(Val::B(*b)),
        (Operand::Int(_) | Operand::Float(_) | Operand::Inf | Operand::Nan | Operand::Bool(_), t) => {
            Err(format!("this literal is not a {}", t))
        }
        _ => return None,
    };
    Some(r)
}

fn show(o: &Operand) -> String {
    match o {
        Operand::Local(x) => format!("%{}", x),
        Operand::Int(v) => v.to_string(),
        Operand::Float(f) => format!("{:?}", f),
        Operand::Bool(b) => b.to_string(),
        Operand::Inf => "inf".into(),
        Operand::Nan => "nan".into(),
        Operand::Word(w) => w.clone(),
        Operand::Global(g) => format!("@{}", g),
        Operand::TName(t) => format!("#{}", t),
        Operand::Field(f) => format!(".{}", f),
        Operand::Str => "a string".into(),
        Operand::Type(t) => t.to_string(),
    }
}

struct Env {
    names: HashMap<String, (usize, Ty)>,
    n: usize,
}

struct FnCx<'a> {
    p: &'a Program,
    /// The module being checked.
    m: usize,
    env: Env,
    effs: Vec<(String, String)>,
    calls: Vec<usize>,
    exts: Vec<usize>,
    rts: Vec<usize>,
    datas: Vec<usize>,
}

type E<T> = Result<T, (&'static str, String)>;

fn e<T>(code: &'static str, m: impl Into<String>) -> E<T> {
    Err((code, m.into()))
}

impl<'a> FnCx<'a> {
    fn bind(&mut self, name: &str, t: Ty) -> E<usize> {
        if self.env.names.contains_key(name) {
            return e("duplicate_name", format!("%{} is already bound in this block", name));
        }
        let s = self.env.n;
        self.env.n += 1;
        self.env.names.insert(name.to_string(), (s, t));
        Ok(s)
    }
    fn local(&self, x: &str) -> E<(RV, Ty)> {
        match self.env.names.get(x) {
            Some((s, t)) => Ok((RV::Slot(*s), t.clone())),
            None => e(
                "unbound_name",
                format!("%{} is not bound in this block; under block closure a block sees only its in list and its own lets", x),
            ),
        }
    }
    fn val(&self, o: &Operand, t: &Ty) -> E<RV> {
        match o {
            Operand::Local(x) => {
                let (rv, lt) = self.local(x)?;
                if &lt != t {
                    return e("type_mismatch", format!("%{} is {}, but {} is needed here", x, lt, t));
                }
                Ok(rv)
            }
            Operand::Global(g) => match self.p.resolve(self.m, g)? {
                Global::Const(ct, v) if ct == t => Ok(RV::K(*v)),
                Global::Const(ct, _) => e("type_mismatch", format!("@{} is {}, but {} is needed here", g, ct, t)),
                _ => e("bad_operand", format!("@{} is not a const; only consts can be used as values", g)),
            },
            _ => match literal(o, t) {
                Some(Ok(v)) => Ok(RV::K(v)),
                Some(Err(m)) => e("bad_literal", m),
                None => e("bad_operand", format!("expected a {} value, got {}", t, show(o))),
            },
        }
    }
    fn ty(&self, o: &Operand) -> E<Ty> {
        match o {
            Operand::Type(t) if t.is_core() => Ok(t.clone()),
            Operand::Type(t) => e("type_not_core", format!("{} is a Surface type; Core uses scalars and fnty", t)),
            _ => e("bad_operand", format!("expected a type, got {}", show(o))),
        }
    }
    fn int_ty(&self, o: &Operand) -> E<(Ty, u32)> {
        let t = self.ty(o)?;
        match t.int_width() {
            Some(w) => Ok((t, w)),
            None => e("type_mismatch", format!("expected an integer type, got {}", t)),
        }
    }
    fn float_ty(&self, o: &Operand) -> E<(Ty, bool)> {
        let t = self.ty(o)?;
        match t {
            Ty::F32 => Ok((t, false)),
            Ty::F64 => Ok((t, true)),
            _ => e("type_mismatch", format!("expected f32 or f64, got {}", t)),
        }
    }
    fn callee(&mut self, o: &Operand) -> E<Callee> {
        let p = self.p;
        match o {
            Operand::Global(g) => match p.resolve(self.m, g)? {
                Global::Fn(i) => {
                    self.calls.push(*i);
                    Ok(Callee::Fn(*i))
                }
                Global::Ext(i) => {
                    self.exts.push(*i);
                    Ok(Callee::Ext(*i))
                }
                Global::Rt(i) => {
                    self.rts.push(*i);
                    Ok(Callee::Rt(*i))
                }
                _ => e("bad_operand", format!("@{} is not a fn or extern", g)),
            },
            _ => e("bad_operand", format!("expected a @function, got {}", show(o))),
        }
    }
    fn args(&self, f: &FnTy, a: &[Operand], what: &str) -> E<Vec<RV>> {
        if a.len() != f.params.len() {
            return e("arity", format!("{} takes {} arguments, got {}", what, f.params.len(), a.len()));
        }
        a.iter().zip(&f.params).map(|(o, t)| self.val(o, t)).collect()
    }
    fn need(&mut self, eff: &str, why: String) {
        self.effs.push((eff.to_string(), why));
    }

    fn op(&mut self, op: &str, a: &[Operand]) -> E<(COp, Vec<Ty>)> {
        let n = |k: usize| -> E<()> {
            if a.len() == k {
                Ok(())
            } else {
                e("arity", format!("({} takes {} operands, got {}", op, k, a.len()))
            }
        };
        use COp::*;
        let ib = |s: &str| match s {
            "add" => IB::Add,
            "sub" => IB::Sub,
            "mul" => IB::Mul,
            "and" => IB::And,
            "or" => IB::Or,
            "xor" => IB::Xor,
            "shl" => IB::Shl,
            "shr_s" => IB::ShrS,
            _ => IB::ShrU,
        };
        Ok(match op {
            "add" | "sub" | "mul" | "shl" | "shr_s" | "shr_u" => {
                n(3)?;
                let (t, w) = self.int_ty(&a[0])?;
                (IBin(ib(op), w, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t])
            }
            "and" | "or" | "xor" => {
                n(3)?;
                let t = self.ty(&a[0])?;
                if t == Ty::Bool {
                    (BBin(ib(op), self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t])
                } else {
                    let (t, w) = self.int_ty(&a[0])?;
                    (IBin(ib(op), w, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t])
                }
            }
            "add_ovf_s" | "add_ovf_u" | "sub_ovf_s" | "sub_ovf_u" | "mul_ovf_s" | "mul_ovf_u" => {
                n(3)?;
                let (t, w) = self.int_ty(&a[0])?;
                let k = match op {
                    "add_ovf_s" => Ov::AddS,
                    "add_ovf_u" => Ov::AddU,
                    "sub_ovf_s" => Ov::SubS,
                    "sub_ovf_u" => Ov::SubU,
                    "mul_ovf_s" => Ov::MulS,
                    _ => Ov::MulU,
                };
                (Ovf(k, w, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t, Ty::Bool])
            }
            "div_s" | "div_u" | "rem_s" | "rem_u" => {
                n(3)?;
                let (t, w) = self.int_ty(&a[0])?;
                let k = match op {
                    "div_s" => Dv::DivS,
                    "div_u" => Dv::DivU,
                    "rem_s" => Dv::RemS,
                    _ => Dv::RemU,
                };
                self.need("trap", format!("({} traps on a zero divisor", op));
                (Div(k, w, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t])
            }
            "eq" | "ne" | "lt_s" | "lt_u" | "le_s" | "le_u" | "gt_s" | "gt_u" | "ge_s" | "ge_u" => {
                n(3)?;
                let t = self.ty(&a[0])?;
                let w = match &t {
                    Ty::Ptr => 64,
                    Ty::Bool if op == "eq" || op == "ne" => 1,
                    t => match t.int_width() {
                        Some(w) => w,
                        None => {
                            return e(
                                "type_mismatch",
                                format!(
                                    "({} compares integers or ptr{}, not {}",
                                    op,
                                    if op == "eq" || op == "ne" { " or bool" } else { "" },
                                    t
                                ),
                            )
                        }
                    },
                };
                let k = match op {
                    "eq" => Cm::Eq,
                    "ne" => Cm::Ne,
                    "lt_s" => Cm::LtS,
                    "lt_u" => Cm::LtU,
                    "le_s" => Cm::LeS,
                    "le_u" => Cm::LeU,
                    "gt_s" => Cm::GtS,
                    "gt_u" => Cm::GtU,
                    "ge_s" => Cm::GeS,
                    _ => Cm::GeU,
                };
                (Cmp(k, w, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![Ty::Bool])
            }
            "sel" => {
                n(4)?;
                let t = self.ty(&a[0])?;
                (Sel(self.val(&a[1], &Ty::Bool)?, self.val(&a[2], &t)?, self.val(&a[3], &t)?), vec![t])
            }
            "fadd" | "fsub" | "fmul" | "fdiv" | "fmin" | "fmax" => {
                n(3)?;
                let (t, d) = self.float_ty(&a[0])?;
                let k = match op {
                    "fadd" => FB::Add,
                    "fsub" => FB::Sub,
                    "fmul" => FB::Mul,
                    "fdiv" => FB::Div,
                    "fmin" => FB::Min,
                    _ => FB::Max,
                };
                (FBin(k, d, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![t])
            }
            "fsqrt" | "fneg" | "fabs" => {
                n(2)?;
                let (t, d) = self.float_ty(&a[0])?;
                let k = match op {
                    "fsqrt" => FU::Sqrt,
                    "fneg" => FU::Neg,
                    _ => FU::Abs,
                };
                (FUn(k, d, self.val(&a[1], &t)?), vec![t])
            }
            "fma" => {
                n(4)?;
                let (t, d) = self.float_ty(&a[0])?;
                (Fma(d, self.val(&a[1], &t)?, self.val(&a[2], &t)?, self.val(&a[3], &t)?), vec![t])
            }
            "feq" | "fne" | "flt" | "fle" | "fgt" | "fge" => {
                n(3)?;
                let (t, d) = self.float_ty(&a[0])?;
                let k = match op {
                    "feq" => FC::Eq,
                    "fne" => FC::Ne,
                    "flt" => FC::Lt,
                    "fle" => FC::Le,
                    "fgt" => FC::Gt,
                    _ => FC::Ge,
                };
                (FCmp(k, d, self.val(&a[1], &t)?, self.val(&a[2], &t)?), vec![Ty::Bool])
            }
            "zext" | "sext" => {
                n(3)?;
                let ta = self.ty(&a[0])?;
                let from = match (&ta, op) {
                    (Ty::Bool, "zext") => 1,
                    (t, _) => match t.int_width() {
                        Some(w) => w,
                        None => {
                            return e(
                                "type_mismatch",
                                format!(
                                    "({} widens an integer{}, not {}",
                                    op,
                                    if op == "zext" { " or bool" } else { "" },
                                    t
                                ),
                            )
                        }
                    },
                };
                let (tb, to) = self.int_ty(&a[1])?;
                if from >= to {
                    return e(
                        "type_mismatch",
                        format!("({} goes to a wider type; {} is not wider than {}", op, tb, ta),
                    );
                }
                (Ext { signed: op == "sext", from, to, x: self.val(&a[2], &ta)? }, vec![tb])
            }
            "trunc" => {
                n(3)?;
                let (ta, from) = self.int_ty(&a[0])?;
                let (tb, to) = self.int_ty(&a[1])?;
                if to >= from {
                    return e(
                        "type_mismatch",
                        format!("(trunc goes to a narrower type; {} is not narrower than {}", tb, ta),
                    );
                }
                (Trunc { to, x: self.val(&a[2], &ta)? }, vec![tb])
            }
            "itof_s" | "itof_u" => {
                n(3)?;
                let (ta, from) = self.int_ty(&a[0])?;
                let (tb, to64) = self.float_ty(&a[1])?;
                (ItoF { signed: op == "itof_s", from, to64, x: self.val(&a[2], &ta)? }, vec![tb])
            }
            "ftoi_s" | "ftoi_u" => {
                n(3)?;
                let (ta, from64) = self.float_ty(&a[0])?;
                let (tb, to) = self.int_ty(&a[1])?;
                self.need("trap", format!("({} traps on NaN or a value out of range", op));
                (FtoI { signed: op == "ftoi_s", from64, to, x: self.val(&a[2], &ta)? }, vec![tb])
            }
            "fext" | "ftrunc" => {
                n(3)?;
                let ta = self.ty(&a[0])?;
                let tb = self.ty(&a[1])?;
                let want = if op == "fext" { (Ty::F32, Ty::F64) } else { (Ty::F64, Ty::F32) };
                if (ta.clone(), tb.clone()) != want {
                    return e("type_mismatch", format!("({} goes from {} to {}", op, want.0, want.1));
                }
                let x = self.val(&a[2], &ta)?;
                (if op == "fext" { Fext(x) } else { Ftrunc(x) }, vec![tb])
            }
            "bitcast" => {
                n(3)?;
                let ta = self.ty(&a[0])?;
                let tb = self.ty(&a[1])?;
                let ok = |t: &Ty| t.int_width().is_some() || t.is_float();
                if !ok(&ta) || !ok(&tb) {
                    return e(
                        "type_mismatch",
                        "(bitcast converts between integer and float types only; it never makes a ptr, bool or fnty"
                            .to_string(),
                    );
                }
                if ta.size() != tb.size() {
                    return e("type_mismatch", format!("(bitcast needs equal widths; {} and {} differ", ta, tb));
                }
                (Bitcast { to: tb.clone(), x: self.val(&a[2], &ta)? }, vec![tb])
            }
            "load" => {
                n(2)?;
                let t = self.ty(&a[0])?;
                self.need("raw", "(load reads memory without checks".into());
                (Load(t.clone(), self.val(&a[1], &Ty::Ptr)?), vec![t])
            }
            "store" => {
                n(3)?;
                let t = self.ty(&a[0])?;
                self.need("raw", "(store writes memory without checks".into());
                (Store(t.clone(), self.val(&a[1], &Ty::Ptr)?, self.val(&a[2], &t)?), vec![])
            }
            "copy" | "fill" => {
                n(3)?;
                self.need("raw", format!("({} writes memory without checks", op));
                let p = self.val(&a[0], &Ty::Ptr)?;
                let len = self.val(&a[2], &Ty::I64)?;
                if op == "copy" {
                    (Copy(p, self.val(&a[1], &Ty::Ptr)?, len), vec![])
                } else {
                    (Fill(p, self.val(&a[1], &Ty::I8)?, len), vec![])
                }
            }
            "ptradd" => {
                n(2)?;
                (PtrAdd(self.val(&a[0], &Ty::Ptr)?, self.val(&a[1], &Ty::I64)?), vec![Ty::Ptr])
            }
            "ptrtoint" => {
                n(1)?;
                (PtrToInt(self.val(&a[0], &Ty::Ptr)?), vec![Ty::I64])
            }
            "inttoptr" => {
                n(1)?;
                (IntToPtr(self.val(&a[0], &Ty::I64)?), vec![Ty::Ptr])
            }
            "stack" => {
                n(2)?;
                match (&a[0], &a[1]) {
                    (Operand::Int(s), Operand::Int(al))
                        if *s >= 0 && *al > 0 && (*al as u64).is_power_of_two() && *al <= 4096 =>
                    {
                        (Stack(*s as u64, *al as u64), vec![Ty::Ptr])
                    }
                    _ => {
                        return e(
                            "bad_operand",
                            "(stack takes a size and a power-of-two alignment up to 4096, both integer literals",
                        )
                    }
                }
            }
            "addr" => {
                n(1)?;
                match &a[0] {
                    Operand::Global(g) => match self.p.resolve(self.m, g)? {
                        Global::Data(i) => {
                            self.datas.push(*i);
                            (Addr(*i), vec![Ty::Ptr])
                        }
                        _ => return e("bad_operand", format!("@{} is not a data item", g)),
                    },
                    o => return e("bad_operand", format!("(addr takes a @data item, got {}", show(o))),
                }
            }
            "call" => {
                if a.is_empty() {
                    return e("arity", "(call needs a @function");
                }
                let c = self.callee(&a[0])?;
                let f = self.p.callee_fnty(c).clone();
                for x in &f.effs {
                    self.need(x, format!("(call @{} has !{}", self.p.callee_name(c, self.m), x));
                }
                (Call(c, self.args(&f, &a[1..], &format!("@{}", self.p.callee_name(c, self.m)))?), f.rets.clone())
            }
            "fnref" => {
                n(1)?;
                let c = self.callee(&a[0])?;
                (Mov(RV::K(Val::Fn(c))), vec![Ty::Fn(self.p.callee_fnty(c).clone())])
            }
            "calli" => {
                if a.is_empty() {
                    return e("arity", "(calli needs a %name of a fnty type");
                }
                let (fp, ft) = match &a[0] {
                    Operand::Local(x) => self.local(x)?,
                    o => return e("bad_operand", format!("(calli calls through a %name, got {}", show(o))),
                };
                let f = match ft {
                    Ty::Fn(f) => f,
                    t => return e("type_mismatch", format!("(calli needs a fnty value, got {}", t)),
                };
                for x in &f.effs {
                    self.need(x, format!("(calli through {} has !{}", show(&a[0]), x));
                }
                (CallI(fp, self.args(&f, &a[1..], &show(&a[0]))?, f.clone()), f.rets.clone())
            }
            k => return e("unknown_op", format!("({} is not a Core operation", k)),
        })
    }
}

/// The result of checking a set of modules. Diagnostics and Surface functions carry the index of
/// their module in the set.
pub struct Checked {
    pub program: Program,
    pub diags: Vec<(usize, Diag)>,
    pub surface_fns: Vec<(usize, String)>,
}

/// Checks every module of a program together, so that names, types and effects hold across them.
pub fn check(mods: &[&Module]) -> Checked {
    let mut p = Program { fns: vec![], externs: vec![], rt: Program::runtime(), data: vec![], mods: vec![] };
    let mut all = Vec::new();
    let mut surface_fns = Vec::new();
    for (mi, m) in mods.iter().enumerate() {
        let mut globals = HashMap::new();
        for (i, (name, _)) in p.rt.iter().enumerate() {
            globals.insert(name.clone(), Global::Rt(i));
        }
        if mods.iter().enumerate().any(|(k, o)| k != mi && o.name == m.name) {
            let msg = format!("@{} is the name of two modules of this program", m.name);
            all.push((mi, Diag::new("duplicate_module", format!("@{}", m.name), m.line, msg)));
        }
        p.mods.push(ModInfo { name: m.name.clone(), uses: m.uses.clone(), globals });
    }
    // the names and signatures of every module come first, so a module can name another's items
    let mut first_fn = Vec::new();
    for (mi, m) in mods.iter().enumerate() {
        first_fn.push(p.fns.len());
        let mut diags = Vec::new();
        names(&mut p, mi, m, &mut diags);
        consts_and_data(&mut p, mi, m, &mut diags);
        all.extend(diags.into_iter().map(|d| (mi, d)));
    }
    for (mi, m) in mods.iter().enumerate() {
        let mut diags = Vec::new();
        functions(&mut p, mi, m, first_fn[mi], &mut diags, &mut surface_fns);
        all.extend(diags.into_iter().map(|d| (mi, d)));
    }
    all.sort_by_key(|(mi, _)| *mi);
    Checked { program: p, diags: all, surface_fns }
}

fn sig_ok(s: &Sig, path: &str, diags: &mut Vec<Diag>) -> bool {
    for x in &s.effs {
        if !EFFECTS.contains(&x.as_str()) {
            diags.push(Diag::new(
                "unknown_effect",
                path,
                s.line,
                format!("!{} is not an effect; effects are !trap !raw !alloc !io", x),
            ));
            return false;
        }
    }
    true
}

fn names(p: &mut Program, mi: usize, m: &Module, diags: &mut Vec<Diag>) {
    let mp = format!("@{}", m.name);
    let mut tnames: HashMap<String, usize> = HashMap::new();

    for it in &m.items {
        let (name, line) = match it {
            Item::Fn(f) => {
                p.mods[mi].globals.insert(f.name.clone(), Global::Fn(p.fns.len()));
                p.fns.push(CFn {
                    module: mi,
                    name: f.name.clone(),
                    fnty: f.sig.fnty(),
                    line: f.line,
                    calls: vec![],
                    exts: vec![],
                    rts: vec![],
                    datas: vec![],
                    blocks: None,
                });
                (&f.name, f.line)
            }
            Item::Extern { name, sig, line } => {
                p.mods[mi].globals.insert(name.clone(), Global::Ext(p.externs.len()));
                p.externs.push((name.clone(), sig.fnty()));
                (name, *line)
            }
            Item::Data { name, line, .. } => {
                p.mods[mi].globals.insert(name.clone(), Global::Data(p.data.len()));
                p.data.push(CData { name: format!("{}.{}", m.name, name), align: 1, bytes: vec![] });
                (name, *line)
            }
            Item::Const { name, ty, line, .. } => {
                p.mods[mi].globals.insert(name.clone(), Global::Const(ty.clone(), Val::B(false)));
                (name, *line)
            }
            Item::Type { name, line } => {
                if tnames.insert(name.clone(), *line).is_some() {
                    diags.push(Diag::new(
                        "duplicate_name",
                        format!("{}/#{}", mp, name),
                        *line,
                        format!("#{} is defined twice", name),
                    ));
                }
                continue;
            }
            Item::Example { .. } => continue,
        };
        if name.starts_with(RT_PREFIX) {
            diags.push(Diag::new(
                "reserved_name",
                format!("{}/@{}", mp, name),
                line,
                format!("@{} is under @rt., which is reserved for the runtime", name),
            ));
        }
        let count = m
            .items
            .iter()
            .filter(|i| match i {
                Item::Fn(f) => &f.name == name,
                Item::Extern { name: n, .. } | Item::Data { name: n, .. } | Item::Const { name: n, .. } => n == name,
                _ => false,
            })
            .count();
        if count > 1 && !diags.iter().any(|d| d.code == "duplicate_name" && d.path == format!("{}/@{}", mp, name)) {
            diags.push(Diag::new(
                "duplicate_name",
                format!("{}/@{}", mp, name),
                line,
                format!("@{} is defined {} times (S9)", name, count),
            ));
        }
    }
}

fn consts_and_data(p: &mut Program, mi: usize, m: &Module, diags: &mut Vec<Diag>) {
    let mp = format!("@{}", m.name);
    for it in &m.items {
        match it {
            Item::Const { name, ty, value, line } => {
                let path = format!("{}/@{}", mp, name);
                let v = if !ty.is_core() || matches!(ty, Ty::Fn(_)) {
                    Err(format!("a const is a scalar, not {}", ty))
                } else {
                    literal(value, ty).unwrap_or_else(|| Err("a const takes a literal".into()))
                };
                match v {
                    Ok(v) => {
                        p.mods[mi].globals.insert(name.clone(), Global::Const(ty.clone(), v));
                    }
                    Err(msg) => diags.push(Diag::new("bad_literal", path, *line, msg)),
                }
            }
            Item::Data { name, align, datums, line } => {
                let path = format!("{}/@{}", mp, name);
                if *align <= 0 || *align > 4096 || !(*align as u64).is_power_of_two() {
                    diags.push(Diag::new("bad_operand", path, *line, "data alignment is a power of two up to 4096"));
                    continue;
                }
                let mut bytes = Vec::new();
                let mut bad = None;
                for d in datums {
                    match d {
                        Datum::Bytes(b) => bytes.extend_from_slice(b),
                        Datum::Zero(n) if *n >= 0 && *n <= 1 << 24 => {
                            bytes.extend(std::iter::repeat(0).take(*n as usize))
                        }
                        Datum::Zero(_) => bad = Some("(zero takes a size from 0 to 16777216".to_string()),
                        Datum::Word(t, v) => match (t.size(), literal(v, t)) {
                            (Some(sz), Some(Ok(val))) if !matches!(t, Ty::Fn(_)) => {
                                let bits = match val {
                                    Val::I(x) | Val::P(x) | Val::F64(x) => x,
                                    Val::F32(x) => x as u64,
                                    Val::B(b) => b as u64,
                                    Val::Fn(_) => 0,
                                };
                                bytes.extend_from_slice(&bits.to_le_bytes()[..sz as usize]);
                            }
                            (_, Some(Err(m))) => bad = Some(m),
                            _ => bad = Some(format!("(word takes a scalar type and a literal, not {}", t)),
                        },
                    }
                }
                match bad {
                    Some(msg) => diags.push(Diag::new("bad_literal", path, *line, msg)),
                    None => {
                        if let Some(Global::Data(i)) = p.mods[mi].globals.get(name) {
                            let i = *i;
                            p.data[i].align = *align as u64;
                            p.data[i].bytes = bytes;
                        }
                    }
                }
            }
            Item::Extern { name, sig, line } => {
                let path = format!("{}/@{}", mp, name);
                sig_ok(sig, &path, diags);
                if let Some(t) = sig.params.iter().map(|x| &x.1).chain(sig.rets.iter()).find(|t| !t.is_core()) {
                    diags.push(Diag::new(
                        "type_not_core",
                        path,
                        *line,
                        format!("an extern signature uses Core types; {} is a Surface type", t),
                    ));
                }
            }
            _ => {}
        }
    }
}

fn functions(
    p: &mut Program,
    mi: usize,
    m: &Module,
    first_fn: usize,
    diags: &mut Vec<Diag>,
    surface_fns: &mut Vec<(usize, String)>,
) {
    let mp = format!("@{}", m.name);
    let mut fi = first_fn;
    for it in &m.items {
        let f = match it {
            Item::Fn(f) => f,
            _ => continue,
        };
        let idx = fi;
        fi += 1;
        let fpath = format!("{}/@{}", mp, f.name);
        if !sig_ok(&f.sig, &fpath, diags) {
            continue;
        }
        let blocks = match &f.code {
            Code::Body => {
                surface_fns.push((mi, f.name.clone()));
                continue;
            }
            Code::Blocks(b) => b,
        };
        match check_fn(p, mi, f, blocks, &fpath) {
            Ok((cb, calls, exts, rts, datas)) => {
                let cf = &mut p.fns[idx];
                (cf.blocks, cf.calls, cf.exts, cf.rts, cf.datas) = (Some(cb), calls, exts, rts, datas);
            }
            Err(d) => diags.push(d),
        }
    }
}

type Refs = (Vec<CBlock>, Vec<usize>, Vec<usize>, Vec<usize>, Vec<usize>);

/// Reserved trap codes the standard library raises itself: bounds, contract and memory.
const STD_TRAPS: [i128; 3] = [2, 4, 5];

fn check_fn(p: &Program, m: usize, f: &FnItem, blocks: &[Block], fpath: &str) -> Result<Refs, Diag> {
    let in_std = p.mods[m].name == "std" || p.mods[m].name.starts_with("std.");
    for a in &f.attrs {
        if let Attr::Pre(l) | Attr::Post(l) = a {
            return Err(Diag::new(
                "unsupported",
                fpath,
                *l,
                "contracts are Surface expressions; a Core function cannot carry (pre or (post yet",
            ));
        }
    }
    if let Some(t) = f.sig.params.iter().map(|x| &x.1).chain(f.sig.rets.iter()).find(|t| !t.is_core()) {
        return Err(Diag::new(
            "type_not_core",
            fpath,
            f.sig.line,
            format!("{} is a Surface type; a Core function uses scalars and fnty", t),
        ));
    }
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        if labels.insert(&b.label, i).is_some() {
            return Err(Diag::new(
                "duplicate_name",
                format!("{}/^{}", fpath, b.label),
                b.line,
                format!("^{} is defined twice (S9)", b.label),
            ));
        }
    }
    let entry = &blocks[0];
    let same = entry.ins.len() == f.sig.params.len() && entry.ins.iter().zip(&f.sig.params).all(|(a, b)| a == b);
    if !same {
        return Err(Diag::new(
            "entry_params",
            format!("{}/^{}", fpath, entry.label),
            entry.line,
            "the entry block's in list must equal the params list",
        ));
    }
    let mut all_effs: Vec<(String, String, String, usize)> = Vec::new();
    let mut out = Vec::new();
    let (mut calls, mut exts, mut rts, mut datas) = (vec![], vec![], vec![], vec![]);
    for b in blocks {
        let bpath = format!("{}/^{}", fpath, b.label);
        let env = Env { names: HashMap::new(), n: 0 };
        let mut cx = FnCx { p, m, env, effs: vec![], calls: vec![], exts: vec![], rts: vec![], datas: vec![] };
        for (name, t) in &b.ins {
            if !t.is_core() {
                return Err(Diag::new(
                    "type_not_core",
                    format!("{}/%{}", bpath, name),
                    b.line,
                    format!("{} is a Surface type", t),
                ));
            }
            cx.bind(name, t.clone()).map_err(|(c, m)| Diag::new(c, format!("{}/%{}", bpath, name), b.line, m))?;
        }
        let mut insts = Vec::new();
        for (k, inst) in b.insts.iter().enumerate() {
            let ipath = format!("{}/{}", bpath, k);
            let d = |(c, m): (&'static str, String)| Diag::new(c, &ipath, inst.line, m);
            let before = cx.effs.len();
            let (op, rets) = cx.op(&inst.op, &inst.args).map_err(d)?;
            for (eff, why) in cx.effs.drain(before..).collect::<Vec<_>>() {
                all_effs.push((eff, why, ipath.clone(), inst.line));
            }
            let outs = match &inst.binder {
                Binder::Do => vec![],
                Binder::One(x) => {
                    if rets.len() != 1 {
                        return Err(d((
                            "arity",
                            format!(
                                "({} gives {} values; bind them with (let (vals ...) or use (do",
                                inst.op,
                                rets.len()
                            ),
                        )));
                    }
                    vec![cx.bind(x, rets[0].clone()).map_err(d)?]
                }
                Binder::Vals(xs) => {
                    if rets.len() != xs.len() {
                        return Err(d((
                            "arity",
                            format!("({} gives {} values, (vals names {}", inst.op, rets.len(), xs.len()),
                        )));
                    }
                    let mut o = vec![];
                    for (x, t) in xs.iter().zip(rets) {
                        o.push(cx.bind(x, t).map_err(d)?);
                    }
                    o
                }
            };
            insts.push(CInst { op, outs, path: ipath, line: inst.line });
        }
        let tpath = format!("{}/{}", bpath, b.insts.len());
        let d = |(c, m): (&'static str, String)| Diag::new(c, &tpath, b.term_line, m);
        let jump = |cx: &FnCx, t: &Target| -> E<Jump> {
            let bi = match labels.get(t.label.as_str()) {
                Some(i) => *i,
                None => return e("unknown_label", format!("^{} is not a block of @{}", t.label, f.name)),
            };
            let ins = &blocks[bi].ins;
            if ins.len() != t.args.len() {
                return e("arity", format!("^{} takes {} values, got {}", t.label, ins.len(), t.args.len()));
            }
            let args = t.args.iter().zip(ins).map(|(o, (_, ty))| cx.val(o, ty)).collect::<E<Vec<_>>>()?;
            Ok(Jump { block: bi, args })
        };
        let term = match &b.term {
            Term::Br(t) => CTerm::Br(jump(&cx, t).map_err(d)?),
            Term::Cbr(c, x, y) => {
                CTerm::Cbr(cx.val(c, &Ty::Bool).map_err(d)?, jump(&cx, x).map_err(d)?, jump(&cx, y).map_err(d)?)
            }
            Term::Switch(t, v, cases, def) => {
                t.int_width()
                    .ok_or_else(|| d(("type_mismatch", format!("(switch takes an integer type, not {}", t))))?;
                let rv = cx.val(v, t).map_err(d)?;
                let mut cs: Vec<(u64, Jump)> = vec![];
                for (k, tg) in cases {
                    let kv = match literal(&Operand::Int(*k), t) {
                        Some(Ok(Val::I(x))) => x,
                        Some(Err(m)) => return Err(d(("bad_literal", m))),
                        _ => unreachable!(),
                    };
                    if cs.iter().any(|(x, _)| *x == kv) {
                        return Err(d(("duplicate_case", format!("(when {} appears twice", k))));
                    }
                    cs.push((kv, jump(&cx, tg).map_err(d)?));
                }
                CTerm::Switch(rv, cs, jump(&cx, def).map_err(d)?)
            }
            Term::Ret(vs) => {
                if vs.len() != f.sig.rets.len() {
                    return Err(d((
                        "arity",
                        format!("@{} returns {} values, (ret gives {}", f.name, f.sig.rets.len(), vs.len()),
                    )));
                }
                CTerm::Ret(vs.iter().zip(&f.sig.rets).map(|(o, t)| cx.val(o, t)).collect::<E<Vec<_>>>().map_err(d)?)
            }
            Term::Tail(g, vs) => {
                let c = cx.callee(&Operand::Global(g.clone())).map_err(d)?;
                let ft = p.callee_fnty(c).clone();
                if ft.rets != f.sig.rets {
                    return Err(d(("type_mismatch", format!("(tail @{} needs the same rets as @{}", g, f.name))));
                }
                for x in &ft.effs {
                    all_effs.push((x.clone(), format!("(tail @{} has !{}", g, x), tpath.clone(), b.term_line));
                }
                CTerm::Tail(c, cx.args(&ft, vs, &format!("@{}", g)).map_err(d)?)
            }
            Term::Trap(code, msg) => {
                if (*code < 100 || *code > i32::MAX as i128) && !(in_std && STD_TRAPS.contains(code)) {
                    return Err(d((
                        "bad_operand",
                        "an explicit (trap uses codes from 100; 1 to 99 are reserved".into(),
                    )));
                }
                all_effs.push(("trap".into(), "(trap stops the process".into(), tpath.clone(), b.term_line));
                CTerm::Trap(*code, msg.clone())
            }
        };
        out.push(CBlock {
            label: b.label.clone(),
            nslots: cx.env.n,
            insts,
            term,
            term_path: tpath,
            term_line: b.term_line,
        });
        calls.append(&mut cx.calls);
        exts.append(&mut cx.exts);
        rts.append(&mut cx.rts);
        datas.append(&mut cx.datas);
    }
    for (eff, why, path, line) in all_effs {
        if !f.sig.effs.contains(&eff) {
            return Err(Diag::new(
                "effect_missing",
                path,
                line,
                format!("{}, so @{} must declare !{}; it declares {}", why, f.name, eff, effs_text(&f.sig.effs)),
            ));
        }
    }
    Ok((out, calls, exts, rts, datas))
}
