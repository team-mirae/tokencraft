//! tokencraft build: lays out a Core program as a static Linux ELF executable.
//! The code generators live in x64.rs and a64.rs; this file holds what they share:
//! the assembler buffer with labels and fixups, the calling-convention split, the
//! listing and the ELF writer. Output depends only on the program, never on the host.

use crate::check::*;
use crate::diag::quote;
use crate::syntax::Ty;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Amd64,
    Arm64,
}

impl Target {
    pub fn parse(s: &str) -> Option<Target> {
        match s {
            "amd64" => Some(Target::Amd64),
            "arm64" => Some(Target::Arm64),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Target::Amd64 => "amd64",
            Target::Arm64 => "arm64",
        }
    }
    /// The largest page size the target's kernels use; segments are aligned to it.
    fn page(self) -> u64 {
        match self {
            Target::Amd64 => 0x1000,
            Target::Arm64 => 0x1_0000,
        }
    }
    fn machine(self) -> u16 {
        match self {
            Target::Amd64 => 62,
            Target::Arm64 => 183,
        }
    }
}

/// Where the image is loaded, and where code starts in the file (after the ELF headers).
pub const BASE: u64 = 0x40_0000;
pub const TEXT_OFF: u64 = 0x100;
/// The largest frame slot `(stack size align)` may ask for in a build.
pub const STACK_MAX: u64 = 1 << 30;

pub struct BuildErr {
    pub code: &'static str,
    pub path: String,
    pub line: usize,
    pub msg: String,
}

pub fn unsupported<T>(path: &str, line: usize, msg: impl Into<String>) -> Result<T, BuildErr> {
    Err(BuildErr { code: "unsupported", path: path.to_string(), line, msg: msg.into() })
}

#[derive(Clone, Copy)]
pub enum Fix {
    /// x86-64: a 32-bit displacement from the end of the field.
    Rel32,
    /// AArch64: the 26-bit word offset of b and bl.
    B26,
    /// AArch64: the 19-bit word offset of b.cond, cbz and cbnz.
    B19,
    /// AArch64: an adrp at the fixup and the add of the low 12 bits right after it.
    Adrp,
    /// A 64-bit absolute address, in the table of call sites.
    Abs64,
}

pub enum Line {
    Label(usize),
    Note(String),
    Ins {
        at: usize,
        len: usize,
        text: String,
    },
    Bytes {
        at: usize,
        len: usize,
    },
    /// 8-byte words, `len` bytes of them.
    Words {
        at: usize,
        len: usize,
    },
}

/// Machine code under construction. A label is an absolute address, so code and data share one kind.
pub struct Asm {
    pub code: Vec<u8>,
    pub names: Vec<String>,
    pub addrs: Vec<Option<u64>>,
    pub fixups: Vec<(usize, usize, Fix)>,
    pub lines: Vec<Line>,
}

impl Asm {
    pub fn label(&mut self, name: impl Into<String>) -> usize {
        self.names.push(name.into());
        self.addrs.push(None);
        self.names.len() - 1
    }
    pub fn here(&self) -> u64 {
        BASE + TEXT_OFF + self.code.len() as u64
    }
    pub fn bind(&mut self, l: usize) {
        self.addrs[l] = Some(self.here());
        self.lines.push(Line::Label(l));
    }
    /// Places a label here without a line of its own in the listing.
    pub fn mark(&mut self, l: usize) {
        self.addrs[l] = Some(self.here());
    }
    pub fn note(&mut self, s: impl Into<String>) {
        self.lines.push(Line::Note(s.into()));
    }
    pub fn ins(&mut self, bytes: &[u8], text: String) {
        self.lines.push(Line::Ins { at: self.code.len(), len: bytes.len(), text });
        self.code.extend_from_slice(bytes);
    }
    pub fn fix(&mut self, at: usize, label: usize, kind: Fix) {
        self.fixups.push((at, label, kind));
    }
    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.code[at..at + 4].try_into().unwrap())
    }
    fn resolve(&mut self) -> Result<(), String> {
        for k in 0..self.fixups.len() {
            let (at, l, kind) = self.fixups[k];
            let to = self.addrs[l].ok_or_else(|| format!("label {} is never placed", self.names[l]))? as i64;
            let pc = (BASE + TEXT_OFF) as i64 + at as i64;
            let far = || format!("{} is too far from the code that uses it", self.names[l]);
            match kind {
                Fix::Rel32 => {
                    let d = i32::try_from(to - (pc + 4)).map_err(|_| far())?;
                    self.code[at..at + 4].copy_from_slice(&d.to_le_bytes());
                }
                Fix::B26 | Fix::B19 => {
                    let bits = if matches!(kind, Fix::B26) { 26 } else { 19 };
                    let d = (to - pc) / 4;
                    if (to - pc) % 4 != 0 || d < -(1 << (bits - 1)) || d >= 1 << (bits - 1) {
                        return Err(far());
                    }
                    let field = (d as u32) & ((1 << bits) - 1);
                    let w = self.word(at) | if bits == 26 { field } else { field << 5 };
                    self.code[at..at + 4].copy_from_slice(&w.to_le_bytes());
                }
                Fix::Abs64 => self.code[at..at + 8].copy_from_slice(&(to as u64).to_le_bytes()),
                Fix::Adrp => {
                    let d = (to >> 12) - (pc >> 12);
                    if !(-(1 << 20)..1 << 20).contains(&d) {
                        return Err(far());
                    }
                    let d = d as u32;
                    let w = self.word(at) | (d & 3) << 29 | ((d >> 2) & 0x7ffff) << 5;
                    self.code[at..at + 4].copy_from_slice(&w.to_le_bytes());
                    let w = self.word(at + 4) | ((to as u32) & 0xfff) << 10;
                    self.code[at + 4..at + 8].copy_from_slice(&w.to_le_bytes());
                }
            }
        }
        Ok(())
    }
}

/// What a code generator works on: the program, the code so far and the labels of everything named.
pub struct Unit<'a> {
    pub p: &'a Program,
    /// Which functions and which runtime functions @main can reach; only these are built.
    pub reach: Vec<bool>,
    pub rt_reach: Vec<bool>,
    pub a: Asm,
    pub start: usize,
    pub entry: usize,
    pub fn_labels: Vec<usize>,
    pub rt_labels: Vec<usize>,
    pub data_labels: Vec<usize>,
    pub trap: usize,
    /// Read-only bytes placed after the code: what a trap prints.
    pub strings: Vec<(usize, Vec<u8>)>,
    /// Every call: the label of the address it returns to, and its path as the trap handler
    /// prints it. The handler finds a caller by looking a return address up here.
    pub sites: Vec<(usize, usize, usize)>,
    /// The table of call sites, and the fixed pieces of a trap line: " (from", " ...", ")", ")\n".
    pub table: usize,
    pub pieces: [usize; 4],
    /// The memory budget, and the 8 bytes of data where @rt.pages keeps how much it has handed out.
    pub mem: u64,
    pub mem_cell: usize,
}

impl<'a> Unit<'a> {
    pub fn callee(&self, c: Callee) -> usize {
        match c {
            Callee::Fn(i) => self.fn_labels[i],
            Callee::Rt(i) => self.rt_labels[i],
            Callee::Ext(_) => unreachable!("build rejects externs before code generation"),
        }
    }
    /// The start of the line a trap prints on standard error, exactly as `tokencraft run` prints
    /// it. The handler adds the calls that led there and closes the line.
    pub fn trap_line(&mut self, code: i128, msg: &[u8], path: &str) -> (usize, usize) {
        let text = format!("(trap {} {} (at {})", code, quote(msg), path).into_bytes();
        let l = self.a.label(format!(".trap_line_{}", self.strings.len()));
        let n = text.len();
        self.strings.push((l, text));
        (l, n)
    }
    /// Records the call at `path`: the label to place right after the call instruction.
    pub fn site(&mut self, path: &str) -> usize {
        let text = format!(" {}", path).into_bytes();
        let (l, s) = (self.a.label(".return"), self.a.label(format!(".site_{}", self.sites.len())));
        self.sites.push((l, s, text.len()));
        self.strings.push((s, text));
        l
    }
}

pub fn is_float(t: &Ty) -> bool {
    matches!(t, Ty::F32 | Ty::F64)
}

/// Bits of a value that carry meaning in its 8-byte slot; the rest are kept zero.
pub fn width(t: &Ty) -> u32 {
    match t {
        Ty::I8 | Ty::Bool => 8,
        Ty::I16 => 16,
        Ty::I32 | Ty::F32 => 32,
        _ => 64,
    }
}

/// The bits of a constant as its slot holds them.
pub fn const_bits(v: Val) -> u64 {
    match v {
        Val::I(x) | Val::P(x) | Val::F64(x) => x,
        Val::F32(x) => x as u64,
        Val::B(b) => b as u64,
        Val::Fn(_) => unreachable!("a function address is not a constant until layout"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loc {
    Int(usize),
    Flt(usize),
    Stack(usize),
}

/// Splits values over integer registers, float registers and stack words, in order, as the C
/// calling conventions of both targets do for scalars.
pub fn classify(tys: &[Ty], nint: usize, nflt: usize) -> Vec<Loc> {
    let (mut i, mut f, mut s) = (0, 0, 0);
    tys.iter()
        .map(|t| {
            let (n, max) = if is_float(t) { (&mut f, nflt) } else { (&mut i, nint) };
            if *n < max {
                *n += 1;
                if is_float(t) {
                    Loc::Flt(*n - 1)
                } else {
                    Loc::Int(*n - 1)
                }
            } else {
                s += 1;
                Loc::Stack(s - 1)
            }
        })
        .collect()
}

pub fn align_up(x: u64, a: u64) -> u64 {
    (x + a - 1) & !(a - 1)
}

pub struct Built {
    pub elf: Vec<u8>,
    pub listing: String,
    pub entry: u64,
    pub code_bytes: usize,
    pub data_bytes: usize,
}

/// Builds the program that starts at @main of module `root`. Only what @main can reach is built:
/// the functions it calls or takes references of, in any module, and the data they name.
pub fn build(p: &Program, root: usize, target: Target, mem: u64) -> Result<Built, BuildErr> {
    let module = p.mods[root].name.as_str();
    let mpath = format!("@{}", module);
    let entry = entry(p, root).map_err(|msg| BuildErr { code: "no_main", path: mpath.clone(), line: 1, msg })?;
    let (mut reach, mut data_reach, mut todo) = (vec![false; p.fns.len()], vec![false; p.data.len()], vec![entry]);
    let mut rt_reach = vec![false; p.rt.len()];
    while let Some(i) = todo.pop() {
        if std::mem::replace(&mut reach[i], true) {
            continue;
        }
        let f = &p.fns[i];
        let fpath = format!("@{}/@{}", p.mods[f.module].name, f.name);
        if f.blocks.is_none() {
            return unsupported(&fpath, f.line, "a Surface function is built once tokencraft lower exists");
        }
        if let Some(x) = f.exts.first() {
            let msg = format!(
                "it calls the extern @{}, which needs the linker to read system libraries; build takes Core alone",
                p.externs[*x].0
            );
            return unsupported(&fpath, f.line, msg);
        }
        todo.extend(&f.calls);
        for d in &f.datas {
            data_reach[*d] = true;
        }
        for r in &f.rts {
            rt_reach[*r] = true;
        }
    }

    let mut a = Asm { code: vec![], names: vec![], addrs: vec![], fixups: vec![], lines: vec![] };
    let start = a.label("_start");
    let fn_labels = p.fns.iter().map(|f| a.label(format!("{}.{}", p.mods[f.module].name, f.name))).collect();
    let rt_labels = p.rt.iter().map(|(n, _)| a.label(n.clone())).collect();
    let data_labels: Vec<usize> = p.data.iter().map(|d| a.label(d.name.clone())).collect();
    let trap = a.label("tokencraft_rt_trap");
    let table = a.label("tokencraft_rt_sites");
    let mut strings = vec![];
    let pieces = [" (from", " ...", ")", ")\n"].map(|t| {
        let l = a.label(format!(".piece_{}", strings.len()));
        strings.push((l, t.as_bytes().to_vec()));
        l
    });
    let (sites, mem_cell, uses_pages) = (vec![], a.label("tokencraft_rt_memory"), rt_reach[RT_PAGES]);
    let mut u = Unit {
        p,
        reach,
        rt_reach,
        a,
        start,
        entry,
        fn_labels,
        rt_labels,
        data_labels,
        trap,
        strings,
        sites,
        table,
        pieces,
        mem,
        mem_cell,
    };
    match target {
        Target::Amd64 => crate::x64::emit(&mut u)?,
        Target::Arm64 => crate::a64::emit(&mut u)?,
    }
    let Unit { mut a, strings, data_labels, sites, .. } = u;
    // the table of call sites: the address a call returns to, its path, the path's length; then 0
    a.bind(table);
    a.note("one row per call: the address it returns to, then its path and the path's length");
    let rows = a.code.len();
    for (l, s, n) in &sites {
        let at = a.code.len();
        a.code.extend_from_slice(&[0; 16]);
        a.code.extend_from_slice(&(*n as u64).to_le_bytes());
        a.fix(at, *l, Fix::Abs64);
        a.fix(at + 8, *s, Fix::Abs64);
    }
    a.code.extend_from_slice(&[0; 8]);
    a.lines.push(Line::Words { at: rows, len: a.code.len() - rows });
    for (l, bytes) in &strings {
        a.bind(*l);
        a.lines.push(Line::Bytes { at: a.code.len(), len: bytes.len() });
        a.code.extend_from_slice(bytes);
    }

    // layout: headers and text in one read-and-execute segment, data in a read-and-write one
    let text_end = TEXT_OFF + a.code.len() as u64;
    let data_off = align_up(text_end, 16);
    let data_base = BASE + align_up(text_end, target.page()) + data_off % target.page();
    let mut at = data_base;
    let mut data = Vec::new();
    for ((d, l), _) in p.data.iter().zip(&data_labels).zip(&data_reach).filter(|(_, r)| **r) {
        at = align_up(at, d.align);
        data.resize((at - data_base) as usize, 0);
        a.addrs[*l] = Some(at);
        data.extend_from_slice(&d.bytes);
        at += d.bytes.len() as u64;
    }
    if uses_pages {
        at = align_up(at, 8);
        data.resize((at - data_base) as usize, 0);
        a.addrs[mem_cell] = Some(at);
        data.extend_from_slice(&[0; 8]);
    }
    a.resolve().map_err(|msg| BuildErr { code: "too_far", path: mpath.clone(), line: 1, msg })?;

    let mut elf = Vec::new();
    elf.extend_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    elf.extend_from_slice(&2u16.to_le_bytes()); // an executable
    elf.extend_from_slice(&target.machine().to_le_bytes());
    elf.extend_from_slice(&1u32.to_le_bytes());
    let entry_addr = a.addrs[start].unwrap();
    elf.extend_from_slice(&entry_addr.to_le_bytes());
    elf.extend_from_slice(&64u64.to_le_bytes()); // program headers follow this header
    elf.extend_from_slice(&0u64.to_le_bytes()); // no section headers
    elf.extend_from_slice(&0u32.to_le_bytes());
    for x in [64u16, 56, 3, 64, 0, 0] {
        elf.extend_from_slice(&x.to_le_bytes());
    }
    let mut phdr = |kind: u32, flags: u32, off: u64, addr: u64, size: u64, align: u64| {
        elf.extend_from_slice(&kind.to_le_bytes());
        elf.extend_from_slice(&flags.to_le_bytes());
        for x in [off, addr, addr, size, size, align] {
            elf.extend_from_slice(&x.to_le_bytes());
        }
    };
    phdr(1, 5, 0, BASE, text_end, target.page());
    if data.is_empty() {
        phdr(0, 0, 0, 0, 0, 0);
    } else {
        phdr(1, 6, data_off, data_base, data.len() as u64, target.page());
    }
    phdr(0x6474_e551, 6, 0, 0, 0, 16); // the stack is not executable
    elf.resize(TEXT_OFF as usize, 0);
    elf.extend_from_slice(&a.code);
    if !data.is_empty() {
        elf.resize(data_off as usize, 0);
        elf.extend_from_slice(&data);
    }

    let listing = listing(&a, p, &data_labels, target, module);
    Ok(Built { elf, listing, entry: entry_addr, code_bytes: a.code.len(), data_bytes: data.len() })
}

fn listing(a: &Asm, p: &Program, data_labels: &[usize], target: Target, module: &str) -> String {
    let mut s = format!(";; tokencraft build (target {}) (module @{})\n", target.name(), module);
    for line in &a.lines {
        match line {
            Line::Label(l) => s.push_str(&format!("{}:\n", a.names[*l])),
            Line::Note(n) => s.push_str(&format!("  ;; {}\n", n)),
            Line::Ins { at, len, text } => {
                let hex: Vec<String> = a.code[*at..at + len].iter().map(|b| format!("{:02x}", b)).collect();
                let addr = BASE + TEXT_OFF + *at as u64;
                s.push_str(&format!("  {:x}  {:<30}  {}\n", addr, hex.join(" "), text));
            }
            Line::Bytes { at, len } => {
                let addr = BASE + TEXT_OFF + *at as u64;
                s.push_str(&format!("  {:x}  (bytes {})\n", addr, quote(&a.code[*at..at + len])));
            }
            Line::Words { at, len } => {
                for k in (*at..at + len).step_by(8) {
                    let w = u64::from_le_bytes(a.code[k..k + 8].try_into().unwrap());
                    s.push_str(&format!("  {:x}  (word {:#x})\n", BASE + TEXT_OFF + k as u64, w));
                }
            }
        }
    }
    for (d, l) in p.data.iter().zip(data_labels).filter(|(_, l)| a.addrs[**l].is_some()) {
        s.push_str(&format!("{}:\n  {:x}  (bytes {})\n", a.names[*l], a.addrs[*l].unwrap(), quote(&d.bytes)));
    }
    s
}
