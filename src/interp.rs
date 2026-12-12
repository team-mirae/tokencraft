//! The reference interpreter for Core: the semantics the backends are tested against.

use crate::check::*;
use crate::syntax::Ty;
use std::collections::{BTreeMap, HashMap};

pub enum Outcome {
    Ok(Vec<Val>),
    Trap { code: i128, msg: Vec<u8>, path: String },
    Ub { msg: String, path: String },
    Limit { msg: String, path: String },
    Unsupported { msg: String, path: String },
}

const DATA_BASE: u64 = 0x0040_0000;
const STACK_BASE: u64 = 0x7f00_0000_0000;
const HEAP_BASE: u64 = 0x1000_0000_0000;
/// Memory from @rt.pages is page-aligned; the interpreter uses the largest page size of the targets.
const PAGE: u64 = 0x1_0000;
const FN_BASE: u64 = 0x1000;
const EXT_BASE: u64 = 0x0010_0000;
const RT_BASE: u64 = 0x0030_0000;
/// Function references are encoded 16 bytes apart; each range holds this many.
const EXT_MAX: u64 = 65536;
/// Captured standard output and error together stop at this size and report `limit`.
const OUT_LIMIT: usize = 64 << 20;
/// Gap between regions, so a read past the end of one never lands in the next.
const GUARD: u64 = 64;
pub const MAX_DEPTH: usize = 10_000;
/// A trace names at most this many callers, the nearest first.
pub const TRACE_MAX: usize = 16;

pub struct Mem {
    regions: BTreeMap<u64, Vec<u8>>,
    sp: u64,
    /// Where the next memory from @rt.pages goes, and how much has been handed out.
    heap: u64,
    heap_used: u64,
    /// The memory budget: @rt.pages refuses a request that would take the total past it.
    budget: u64,
    data_addr: Vec<u64>,
    /// How many fn, extern and runtime functions exist, to tell a function address from a forged one.
    nfn: [u64; 3],
}

fn align_up(x: u64, a: u64) -> u64 {
    (x + a - 1) & !(a - 1)
}

impl Mem {
    pub fn new(p: &Program, budget: u64) -> Mem {
        let nfn = [p.fns.len() as u64, p.externs.len() as u64, p.rt.len() as u64];
        let mut m = Mem {
            regions: BTreeMap::new(),
            sp: STACK_BASE,
            heap: HEAP_BASE,
            heap_used: 0,
            budget,
            data_addr: vec![],
            nfn,
        };
        let mut at = DATA_BASE;
        for d in &p.data {
            at = align_up(at, d.align);
            m.data_addr.push(at);
            m.regions.insert(at, d.bytes.clone());
            at += d.bytes.len() as u64 + GUARD;
        }
        m
    }
    fn find(&self, a: u64, n: u64) -> Result<(u64, usize), String> {
        if let Some((base, bytes)) = self.regions.range(..=a).next_back() {
            let end = base + bytes.len() as u64;
            if a.checked_add(n).map(|e| e <= end).unwrap_or(false) && (n > 0 || a < end) {
                return Ok((*base, (a - base) as usize));
            }
        }
        Err(format!("{} bytes at address {:#x} are outside any live region", n, a))
    }
    fn read(&self, a: u64, n: u64) -> Result<Vec<u8>, String> {
        if n == 0 {
            return Ok(vec![]);
        }
        let (base, off) = self.find(a, n)?;
        Ok(self.regions[&base][off..off + n as usize].to_vec())
    }
    fn write(&mut self, a: u64, b: &[u8]) -> Result<(), String> {
        if b.is_empty() {
            return Ok(());
        }
        let (base, off) = self.find(a, b.len() as u64)?;
        self.regions.get_mut(&base).unwrap()[off..off + b.len()].copy_from_slice(b);
        Ok(())
    }
    fn stack(&mut self, size: u64, align: u64) -> u64 {
        let base = align_up(self.sp, align);
        self.regions.insert(base, vec![0; size as usize]);
        self.sp = base + size.max(1) + GUARD;
        base
    }
    /// A fresh zero-filled region of exactly `n` bytes, never freed. None if it does not fit the budget.
    fn pages(&mut self, n: u64) -> Option<u64> {
        if n > self.budget.saturating_sub(self.heap_used) {
            return None;
        }
        let base = self.heap;
        self.regions.insert(base, vec![0; n as usize]);
        self.heap = align_up(base + n + GUARD, PAGE);
        self.heap_used += n;
        Some(base)
    }
    fn free(&mut self, base: u64) {
        self.regions.remove(&base);
    }
}

pub fn sx(x: u64, w: u32) -> i64 {
    if w >= 64 {
        x as i64
    } else {
        ((x << (64 - w)) as i64) >> (64 - w)
    }
}

fn bits(v: Val) -> u64 {
    match v {
        Val::I(x) | Val::P(x) | Val::F64(x) => x,
        Val::F32(x) => x as u64,
        Val::B(b) => b as u64,
        Val::Fn(Callee::Fn(i)) => FN_BASE + 16 * i as u64,
        Val::Fn(Callee::Ext(i)) => EXT_BASE + 16 * i as u64,
        Val::Fn(Callee::Rt(i)) => RT_BASE + 16 * i as u64,
    }
}

fn c32(x: f32) -> Val {
    Val::F32(if x.is_nan() { CANON_NAN32 } else { x.to_bits() })
}
fn c64(x: f64) -> Val {
    Val::F64(if x.is_nan() { CANON_NAN64 } else { x.to_bits() })
}
fn f32v(v: Val) -> f32 {
    match v {
        Val::F32(b) => f32::from_bits(b),
        _ => unreachable!(),
    }
}
fn f64v(v: Val) -> f64 {
    match v {
        Val::F64(b) => f64::from_bits(b),
        _ => unreachable!(),
    }
}

fn fminmax<T: PartialOrd + Copy>(
    a: T,
    b: T,
    is_nan: impl Fn(T) -> bool,
    neg: impl Fn(T) -> bool,
    zero: impl Fn(T) -> bool,
    max: bool,
) -> Option<T> {
    if is_nan(a) || is_nan(b) {
        return None;
    }
    if zero(a) && zero(b) {
        // -0 is below +0
        let pick_a = if max { !neg(a) } else { neg(a) };
        return Some(if pick_a { a } else { b });
    }
    Some(if (a < b) != max { a } else { b })
}

struct Frame {
    f: usize,
    b: usize,
    pc: usize,
    env: Vec<Val>,
    stack: Vec<u64>,
    /// Set on a call of the allocator while memory is watched: what to record when it returns.
    note: Option<Note>,
}

enum Note {
    Alloc { arena: u64, size: u64, site: usize },
    Mark { arena: u64 },
    Reset { arena: u64, mark: u64 },
}

/// One piece of memory a program was given, and the instruction of the program that asked.
struct Block {
    size: u64,
    site: usize,
    arena: u64,
    /// Its number among the allocations of its arena, to know what a reset gives back.
    seq: u64,
}

/// The record of every allocation still held, kept only when a command asks for a memory report.
/// The interpreter knows the library's allocator by name: @std.arena's alloc, mark and reset.
pub struct Watch {
    hooks: [Option<usize>; 3],
    arena_module: Option<usize>,
    blocks: BTreeMap<u64, Block>,
    sites: Vec<String>,
    seq: HashMap<u64, u64>,
    marks: HashMap<(u64, u64), u64>,
}

fn in_std(p: &Program, f: usize) -> bool {
    let name = &p.mods[p.fns[f].module].name;
    name == "std" || name.starts_with("std.")
}

impl Watch {
    fn new(p: &Program) -> Watch {
        let arena_module = p.mods.iter().position(|m| m.name == "std.arena");
        let hook = |name: &str| p.fns.iter().position(|f| Some(f.module) == arena_module && f.name == name);
        Watch {
            hooks: [hook("alloc"), hook("mark"), hook("reset")],
            arena_module,
            blocks: BTreeMap::new(),
            sites: vec![],
            seq: HashMap::new(),
            marks: HashMap::new(),
        }
    }
    fn site(&mut self, path: String) -> usize {
        match self.sites.iter().position(|s| *s == path) {
            Some(i) => i,
            None => {
                self.sites.push(path);
                self.sites.len() - 1
            }
        }
    }
    /// The instruction a piece of memory is charged to: the nearest call that is not inside the
    /// library, so memory a container takes is charged to the program's call into the container.
    fn charged(p: &Program, frames: &[Frame]) -> String {
        let path = |f: &Frame| {
            let b = &p.fns[f.f].blocks.as_ref().unwrap()[f.b];
            b.insts.get(f.pc).map(|i| i.path.clone()).unwrap_or_else(|| b.term_path.clone())
        };
        match frames.iter().rev().find(|f| !in_std(p, f.f)).or(frames.first()) {
            Some(f) => path(f),
            None => "@".into(),
        }
    }
    fn add(&mut self, addr: u64, size: u64, site: usize, arena: u64) {
        // memory handed out again replaces whatever record was left of its earlier use
        let stale: Vec<u64> = self.blocks.range(addr..addr.saturating_add(size.max(1))).map(|(a, _)| *a).collect();
        for a in stale {
            self.blocks.remove(&a);
        }
        let seq = self.seq.entry(arena).or_insert(0);
        self.blocks.insert(addr, Block { size, site, arena, seq: *seq });
        *seq += 1;
    }
    fn returned(&mut self, note: Note, vals: &[Val]) {
        match note {
            Note::Alloc { arena, size, site } => self.add(bits(vals[0]), size, site, arena),
            Note::Mark { arena } => {
                let seq = *self.seq.get(&arena).unwrap_or(&0);
                self.marks.insert((arena, bits(vals[0])), seq);
            }
            Note::Reset { arena, mark } => {
                if let Some(cut) = self.marks.get(&(arena, mark)).copied() {
                    self.blocks.retain(|_, b| b.arena != arena || b.seq < cut);
                    self.seq.insert(arena, cut);
                }
            }
        }
    }
    /// The block an address lies in, if any. An address just past a block does not count.
    fn block_of(&self, v: u64) -> Option<u64> {
        let (a, b) = self.blocks.range(..=v).next_back()?;
        (v - a < b.size || (b.size == 0 && v == *a)).then_some(*a)
    }
}

pub struct Machine<'a> {
    p: &'a Program,
    pub mem: Mem,
    pub fuel: u64,
    /// What the program wrote to file descriptor 1 and 2 through @rt.write.
    pub out: Vec<u8>,
    pub err: Vec<u8>,
    /// What @rt.read reads: the bytes of standard input and how many are read already. None
    /// until the first read, when the whole of the process's standard input is taken.
    pub input: Option<Vec<u8>>,
    input_at: usize,
    /// When a run did not return: the calls that led to the instruction it stopped at, nearest
    /// first, each the path of a call instruction, with "..." last if there were more.
    pub trace: Vec<String>,
    /// The memory report, when memory is watched: taken as the entry function returns, or
    /// where the run stopped.
    pub watch: Option<Watch>,
    pub report: Vec<String>,
}

enum Step {
    Next,
    Jump(usize, Vec<Val>),
    Call(Callee, Vec<Val>),
    Ret(Vec<Val>),
    Tail(Callee, Vec<Val>),
    Stop(Outcome),
}

impl<'a> Machine<'a> {
    pub fn new(p: &'a Program, fuel: u64, budget: u64) -> Machine<'a> {
        let mem = Mem::new(p, budget);
        let (out, err, trace, report) = (vec![], vec![], vec![], vec![]);
        Machine { p, mem, fuel, out, err, input: None, input_at: 0, trace, watch: None, report }
    }

    /// Records every allocation from here on, for a memory report.
    pub fn watch_memory(&mut self) {
        self.watch = Some(Watch::new(self.p));
    }

    /// What to record when the call of `c` that is about to start returns.
    fn note(&mut self, c: Callee, args: &[Val], frames: &[Frame]) -> Option<Note> {
        let p = self.p;
        let w = self.watch.as_mut()?;
        let i = match c {
            Callee::Fn(i) => Some(i),
            _ => None,
        };
        if i.is_some() && i == w.hooks[0] {
            let site = w.site(Watch::charged(p, frames));
            Some(Note::Alloc { arena: bits(args[0]), size: bits(args[1]), site })
        } else if i.is_some() && i == w.hooks[1] {
            Some(Note::Mark { arena: bits(args[0]) })
        } else if i.is_some() && i == w.hooks[2] {
            Some(Note::Reset { arena: bits(args[0]), mark: bits(args[1]) })
        } else {
            None
        }
    }

    /// Which memory the program can still reach and which is hanging, by the instruction that
    /// asked for it. Reaching is by address: the values of every live frame, its stack slots and
    /// the data items are searched for addresses inside a block, then that block's bytes are
    /// searched the same way, at every byte offset.
    fn memory_report(&self, frames: &[Frame]) -> Vec<String> {
        let w = match &self.watch {
            Some(w) => w,
            None => return vec![],
        };
        let mut reached: std::collections::BTreeSet<u64> = Default::default();
        let mut todo: Vec<u64> = vec![];
        let (lo, hi) = (HEAP_BASE, self.mem.heap);
        let see = |v: u64, reached: &mut std::collections::BTreeSet<u64>, todo: &mut Vec<u64>| {
            if v >= lo && v < hi {
                if let Some(a) = w.block_of(v) {
                    if reached.insert(a) {
                        todo.push(a);
                    }
                }
            }
        };
        let scan = |bytes: &[u8], reached: &mut std::collections::BTreeSet<u64>, todo: &mut Vec<u64>| {
            for k in 0..bytes.len().saturating_sub(7) {
                see(u64::from_le_bytes(bytes[k..k + 8].try_into().unwrap()), reached, todo);
            }
        };
        for f in frames {
            for v in &f.env {
                scan(&bits(*v).to_le_bytes(), &mut reached, &mut todo);
            }
            for s in &f.stack {
                scan(&self.mem.regions[s], &mut reached, &mut todo);
            }
        }
        for d in &self.mem.data_addr {
            scan(&self.mem.regions[d], &mut reached, &mut todo);
        }
        while let Some(a) = todo.pop() {
            if let Ok(bytes) = self.mem.read(a, w.blocks[&a].size) {
                scan(&bytes, &mut reached, &mut todo);
            }
        }
        // per site: blocks and bytes reachable, blocks and bytes hanging
        let mut per = vec![[0u64; 4]; w.sites.len()];
        for (a, b) in &w.blocks {
            let k = if reached.contains(a) { 0 } else { 2 };
            per[b.site][k] += 1;
            per[b.site][k + 1] += b.size;
        }
        let sum = |k: usize| per.iter().map(|s| s[k]).sum::<u64>();
        let mut lines = vec![format!(
            "(memory (budget {}) (taken {}) (allocated {}) (reachable {}) (hanging {}))",
            self.mem.budget,
            self.mem.heap_used,
            sum(1) + sum(3),
            sum(1),
            sum(3)
        )];
        let mut order: Vec<usize> = (0..per.len()).filter(|i| per[*i][0] + per[*i][2] > 0).collect();
        order.sort_by(|x, y| per[*y][3].cmp(&per[*x][3]).then(w.sites[*x].cmp(&w.sites[*y])));
        for i in order {
            let s = per[i];
            lines.push(format!(
                "(site {} (reachable (blocks {}) (bytes {})) (hanging (blocks {}) (bytes {})))",
                w.sites[i], s[0], s[1], s[2], s[3]
            ));
        }
        lines
    }

    fn frame(&self, c: Callee, args: Vec<Val>, path: &str) -> Result<Frame, Outcome> {
        match c {
            Callee::Ext(i) => Err(Outcome::Unsupported {
                msg: format!("@{} is an extern; the interpreter cannot call outside the module", self.p.externs[i].0),
                path: path.to_string(),
            }),
            Callee::Rt(_) => unreachable!("runtime calls run inline"),
            Callee::Fn(i) => match &self.p.fns[i].blocks {
                None => Err(Outcome::Unsupported {
                    msg: format!("@{} is a Surface function; it runs once tokencraft lower exists", self.p.fns[i].name),
                    path: path.to_string(),
                }),
                Some(bs) => {
                    let mut env = args;
                    env.resize(bs[0].nslots, Val::B(false));
                    Ok(Frame { f: i, b: 0, pc: 0, env, stack: vec![], note: None })
                }
            },
        }
    }

    pub fn run(&mut self, c: Callee, args: Vec<Val>) -> Outcome {
        let mut frames = vec![];
        let out = self.go(c, args, &mut frames);
        if !matches!(out, Outcome::Ok(_)) && !frames.is_empty() {
            self.report = self.memory_report(&frames);
            // every frame under the top one is waiting in a call instruction
            let callers = &frames[..frames.len() - 1];
            self.trace = callers
                .iter()
                .rev()
                .take(TRACE_MAX)
                .map(|f| self.p.fns[f.f].blocks.as_ref().unwrap()[f.b].insts[f.pc].path.clone())
                .collect();
            if callers.len() > TRACE_MAX {
                self.trace.push("...".into());
            }
        }
        out
    }

    fn go(&mut self, c: Callee, args: Vec<Val>, frames: &mut Vec<Frame>) -> Outcome {
        match self.frame(c, args, "") {
            Ok(f) => frames.push(f),
            Err(o) => return o,
        }
        let prog = self.p;
        loop {
            let top = frames.last_mut().unwrap();
            let blocks = prog.fns[top.f].blocks.as_ref().unwrap();
            let blk = &blocks[top.b];
            let path = if top.pc < blk.insts.len() { &blk.insts[top.pc].path } else { &blk.term_path };
            if self.fuel == 0 {
                return Outcome::Limit {
                    msg: "fuel ran out; pass --fuel to allow more steps".into(),
                    path: path.clone(),
                };
            }
            self.fuel -= 1;
            let step = if top.pc < blk.insts.len() {
                let inst = &blk.insts[top.pc];
                match exec(&mut self.mem, top, &inst.op) {
                    Ok(Some(vals)) => {
                        for (s, v) in inst.outs.iter().zip(vals) {
                            top.env[*s] = v;
                        }
                        Step::Next
                    }
                    Ok(None) => match &inst.op {
                        COp::Call(c, a) => Step::Call(*c, a.iter().map(|r| get(&top.env, *r)).collect()),
                        COp::CallI(f, a, _) => match get(&top.env, *f) {
                            Val::Fn(c) => Step::Call(c, a.iter().map(|r| get(&top.env, *r)).collect()),
                            _ => unreachable!(),
                        },
                        _ => unreachable!(),
                    },
                    Err(o) => Step::Stop(fix_path(o, &inst.path)),
                }
            } else {
                let g = |r: &RV| get(&top.env, *r);
                let jump = |j: &Jump| Step::Jump(j.block, j.args.iter().map(g).collect());
                match &blk.term {
                    CTerm::Br(j) => jump(j),
                    CTerm::Cbr(c, a, b) => match g(c) {
                        Val::B(true) => jump(a),
                        _ => jump(b),
                    },
                    CTerm::Switch(v, cases, def) => {
                        let x = bits(g(v));
                        jump(cases.iter().find(|(k, _)| *k == x).map(|(_, j)| j).unwrap_or(def))
                    }
                    CTerm::Ret(vs) => Step::Ret(vs.iter().map(g).collect()),
                    CTerm::Tail(c, vs) => Step::Tail(*c, vs.iter().map(g).collect()),
                    CTerm::Trap(code, msg) => {
                        Step::Stop(Outcome::Trap { code: *code, msg: msg.clone(), path: blk.term_path.clone() })
                    }
                }
            };
            match step {
                Step::Next => top.pc += 1,
                Step::Jump(b, args) => {
                    let mut env = args;
                    env.resize(blocks[b].nslots, Val::B(false));
                    top.env = env;
                    top.b = b;
                    top.pc = 0;
                }
                Step::Call(Callee::Rt(i), args) => {
                    // a runtime function runs inline: no frame, and its results land like any call's
                    match rt_call(
                        &mut self.mem,
                        Io {
                            out: &mut self.out,
                            err: &mut self.err,
                            input: &mut self.input,
                            input_at: &mut self.input_at,
                        },
                        i,
                        &args,
                    ) {
                        Ok(vals) => {
                            // memory a program takes itself, not through the library's allocator
                            if let (RT_PAGES, Some(w), Val::P(a)) = (i, self.watch.as_mut(), vals[0]) {
                                if a != 0 && Some(prog.fns[top.f].module) != w.arena_module {
                                    let site = w.site(path.clone());
                                    w.add(a, bits(args[0]), site, 0);
                                }
                            }
                            for (s, v) in blk.insts[top.pc].outs.iter().zip(vals) {
                                top.env[*s] = v;
                            }
                            top.pc += 1;
                        }
                        Err(o) => return fix_path(o, path),
                    }
                }
                Step::Call(c, args) => {
                    if frames.len() >= MAX_DEPTH {
                        let p = path.clone();
                        return Outcome::Limit { msg: format!("call depth passed {}", MAX_DEPTH), path: p };
                    }
                    let p = path.clone();
                    let note = self.note(c, &args, frames);
                    match self.frame(c, args, &p) {
                        Ok(mut f) => {
                            f.note = note;
                            frames.push(f)
                        }
                        Err(o) => return o,
                    }
                }
                Step::Tail(c, args) => {
                    let p = path.clone();
                    let old = frames.pop().unwrap();
                    for s in old.stack {
                        self.mem.free(s);
                    }
                    if let Callee::Rt(i) = c {
                        // the frame is gone first, as for any tail call; then it acts like a return
                        match rt_call(
                            &mut self.mem,
                            Io {
                                out: &mut self.out,
                                err: &mut self.err,
                                input: &mut self.input,
                                input_at: &mut self.input_at,
                            },
                            i,
                            &args,
                        ) {
                            Ok(vals) => {
                                if let Some(vals) = give(frames, prog, vals) {
                                    return Outcome::Ok(vals);
                                }
                            }
                            Err(o) => return fix_path(o, &p),
                        }
                    } else {
                        let note = self.note(c, &args, frames);
                        match self.frame(c, args, &p) {
                            Ok(mut f) => {
                                f.note = note;
                                frames.push(f)
                            }
                            Err(o) => return o,
                        }
                    }
                }
                Step::Ret(vals) => {
                    if frames.len() == 1 {
                        // the entry function returns: what it still holds is what is reachable
                        self.report = self.memory_report(frames);
                    }
                    let old = frames.pop().unwrap();
                    if let (Some(n), Some(w)) = (old.note, self.watch.as_mut()) {
                        w.returned(n, &vals);
                    }
                    for s in old.stack {
                        self.mem.free(s);
                    }
                    if let Some(vals) = give(frames, prog, vals) {
                        return Outcome::Ok(vals);
                    }
                }
                Step::Stop(o) => return o,
            }
        }
    }
}

/// Hands returned values to the calling frame, or gives them back when no frame is left.
fn give(frames: &mut [Frame], p: &Program, vals: Vec<Val>) -> Option<Vec<Val>> {
    match frames.last_mut() {
        None => Some(vals),
        Some(caller) => {
            let cb = &p.fns[caller.f].blocks.as_ref().unwrap()[caller.b];
            for (s, v) in cb.insts[caller.pc].outs.iter().zip(vals) {
                caller.env[*s] = v;
            }
            caller.pc += 1;
            None
        }
    }
}

/// A built-in runtime function. The checks of @rt.write run in this order: fd, n < 0, n = 0, memory.
/// The streams of a run: what it has written, and what it reads.
struct Io<'a> {
    out: &'a mut Vec<u8>,
    err: &'a mut Vec<u8>,
    input: &'a mut Option<Vec<u8>>,
    input_at: &'a mut usize,
}

fn rt_call(mem: &mut Mem, io: Io, i: usize, args: &[Val]) -> Result<Vec<Val>, Outcome> {
    let Io { out, err, input, input_at } = io;
    match i {
        RT_WRITE => {
            let (fd, p, n) = (sx(bits(args[0]), 32), bits(args[1]), bits(args[2]) as i64);
            let int = |x: i64| Ok(vec![Val::I(x as u64)]);
            let total = out.len() + err.len();
            let buf = match fd {
                1 => out,
                2 => err,
                _ => return int(-9),
            };
            if n < 0 {
                return int(-22);
            }
            if n == 0 {
                return int(0);
            }
            let b = mem.read(p, n as u64).map_err(ub)?;
            if total + b.len() > OUT_LIMIT {
                return Err(Outcome::Limit { msg: format!("output passed {} bytes", OUT_LIMIT), path: String::new() });
            }
            buf.extend_from_slice(&b);
            int(n)
        }
        RT_PAGES => {
            // address 0 for a size that is not positive or does not fit the memory budget: the
            // budget is the same number in a binary, so both refuse the very same request
            let n = bits(args[0]) as i64;
            Ok(vec![Val::P(if n <= 0 { 0 } else { mem.pages(n as u64).unwrap_or(0) })])
        }
        RT_READ => {
            // the checks run in the order of @rt.write: fd, n < 0, n = 0, memory
            let (fd, p, n) = (sx(bits(args[0]), 32), bits(args[1]), bits(args[2]) as i64);
            let int = |x: i64| Ok(vec![Val::I(x as u64)]);
            if fd != 0 {
                return int(-9);
            }
            if n < 0 {
                return int(-22);
            }
            if n == 0 {
                return int(0);
            }
            mem.find(p, n as u64).map_err(ub)?;
            let all = input.get_or_insert_with(|| {
                let mut b = vec![];
                let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut b);
                b
            });
            // as many bytes as were asked for, fewer only when the input ends
            let k = (n as usize).min(all.len() - *input_at);
            mem.write(p, &all[*input_at..*input_at + k]).map_err(ub)?;
            *input_at += k;
            int(k as i64)
        }
        _ => unreachable!(),
    }
}

fn fix_path(o: Outcome, path: &str) -> Outcome {
    match o {
        Outcome::Trap { code, msg, .. } => Outcome::Trap { code, msg, path: path.into() },
        Outcome::Ub { msg, .. } => Outcome::Ub { msg, path: path.into() },
        Outcome::Limit { msg, .. } => Outcome::Limit { msg, path: path.into() },
        o => o,
    }
}

fn get(env: &[Val], r: RV) -> Val {
    match r {
        RV::Slot(s) => env[s],
        RV::K(v) => v,
    }
}

fn trap(code: i128, msg: &str) -> Outcome {
    Outcome::Trap { code, msg: msg.as_bytes().to_vec(), path: String::new() }
}
fn ub(msg: String) -> Outcome {
    Outcome::Ub { msg, path: String::new() }
}

fn decode(t: &Ty, b: &[u8], nfn: &[u64; 3]) -> Result<Val, String> {
    let mut x = [0u8; 8];
    x[..b.len()].copy_from_slice(b);
    let u = u64::from_le_bytes(x);
    Ok(match t {
        Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64 => Val::I(u),
        Ty::F32 => Val::F32(u as u32),
        Ty::F64 => Val::F64(u),
        Ty::Ptr => Val::P(u),
        Ty::Bool => match u {
            0 => Val::B(false),
            1 => Val::B(true),
            _ => return Err(format!("loaded byte {} is not a bool (0 or 1)", u)),
        },
        Ty::Fn(_) => {
            let at = |base: u64, n: u64| {
                (u >= base && (u - base) % 16 == 0 && (u - base) / 16 < n.min(EXT_MAX))
                    .then(|| ((u - base) / 16) as usize)
            };
            if let Some(i) = at(FN_BASE, nfn[0]) {
                Val::Fn(Callee::Fn(i))
            } else if let Some(i) = at(EXT_BASE, nfn[1]) {
                Val::Fn(Callee::Ext(i))
            } else if let Some(i) = at(RT_BASE, nfn[2]) {
                Val::Fn(Callee::Rt(i))
            } else {
                return Err(format!("loaded {:#x} is not the address of a function", u));
            }
        }
        _ => unreachable!(),
    })
}

/// Ok(Some(values)) for an operation that finished, Ok(None) for a call the machine must make.
fn exec(mem: &mut Mem, fr: &mut Frame, op: &COp) -> Result<Option<Vec<Val>>, Outcome> {
    let g = |r: &RV| get(&fr.env, *r);
    let i = |r: &RV| match g(r) {
        Val::I(x) | Val::P(x) => x,
        Val::B(b) => b as u64,
        _ => unreachable!(),
    };
    let one = |v: Val| Ok(Some(vec![v]));
    match op {
        COp::IBin(k, w, a, b) => {
            let (x, y, m) = (i(a), i(b), mask(*w));
            let n = (y % *w as u64) as u32;
            let r = match k {
                IB::Add => x.wrapping_add(y),
                IB::Sub => x.wrapping_sub(y),
                IB::Mul => x.wrapping_mul(y),
                IB::And => x & y,
                IB::Or => x | y,
                IB::Xor => x ^ y,
                IB::Shl => x << n,
                IB::ShrU => x >> n,
                IB::ShrS => (sx(x, *w) >> n) as u64,
            };
            one(Val::I(r & m))
        }
        COp::BBin(k, a, b) => {
            let (x, y) = (i(a) == 1, i(b) == 1);
            one(Val::B(match k {
                IB::And => x & y,
                IB::Or => x | y,
                _ => x ^ y,
            }))
        }
        COp::Ovf(k, w, a, b) => {
            let (x, y, m, w) = (i(a), i(b), mask(*w), *w);
            let (xs, ys) = (sx(x, w) as i128, sx(y, w) as i128);
            let (lo, hi) = (-(1i128 << (w - 1)), (1i128 << (w - 1)) - 1);
            let (r, o) = match k {
                Ov::AddU => {
                    let s = x as u128 + y as u128;
                    (s as u64, s > m as u128)
                }
                Ov::SubU => (x.wrapping_sub(y), x < y),
                Ov::MulU => {
                    let s = x as u128 * y as u128;
                    (s as u64, s > m as u128)
                }
                Ov::AddS => {
                    let s = xs + ys;
                    (s as u64, s < lo || s > hi)
                }
                Ov::SubS => {
                    let s = xs - ys;
                    (s as u64, s < lo || s > hi)
                }
                Ov::MulS => {
                    let s = xs * ys;
                    (s as u64, s < lo || s > hi)
                }
            };
            Ok(Some(vec![Val::I(r & m), Val::B(o)]))
        }
        COp::Div(k, w, a, b) => {
            let (x, y, w) = (i(a), i(b), *w);
            if y == 0 {
                return Err(trap(1, "division by zero"));
            }
            let (xs, ys) = (sx(x, w), sx(y, w));
            let min = if w == 64 { i64::MIN } else { -(1i64 << (w - 1)) };
            let r = match k {
                Dv::DivU => x / y,
                Dv::RemU => x % y,
                Dv::DivS => {
                    if xs == min && ys == -1 {
                        return Err(trap(1, "signed division overflow"));
                    }
                    xs.wrapping_div(ys) as u64
                }
                Dv::RemS => {
                    if ys == -1 {
                        0
                    } else {
                        xs.wrapping_rem(ys) as u64
                    }
                }
            };
            one(Val::I(r & mask(w)))
        }
        COp::Cmp(k, w, a, b) => {
            let (x, y) = (i(a), i(b));
            let (xs, ys) = (sx(x, *w), sx(y, *w));
            one(Val::B(match k {
                Cm::Eq => x == y,
                Cm::Ne => x != y,
                Cm::LtU => x < y,
                Cm::LeU => x <= y,
                Cm::GtU => x > y,
                Cm::GeU => x >= y,
                Cm::LtS => xs < ys,
                Cm::LeS => xs <= ys,
                Cm::GtS => xs > ys,
                Cm::GeS => xs >= ys,
            }))
        }
        COp::Sel(c, a, b) => one(if g(c) == Val::B(true) { g(a) } else { g(b) }),
        COp::FBin(k, d, a, b) => {
            if *d {
                let (x, y) = (f64v(g(a)), f64v(g(b)));
                let r = match k {
                    FB::Add => x + y,
                    FB::Sub => x - y,
                    FB::Mul => x * y,
                    FB::Div => x / y,
                    FB::Min | FB::Max => {
                        fminmax(x, y, |v| v.is_nan(), |v| v.is_sign_negative(), |v| v == 0.0, matches!(k, FB::Max))
                            .unwrap_or(f64::NAN)
                    }
                };
                one(c64(r))
            } else {
                let (x, y) = (f32v(g(a)), f32v(g(b)));
                let r = match k {
                    FB::Add => x + y,
                    FB::Sub => x - y,
                    FB::Mul => x * y,
                    FB::Div => x / y,
                    FB::Min | FB::Max => {
                        fminmax(x, y, |v| v.is_nan(), |v| v.is_sign_negative(), |v| v == 0.0, matches!(k, FB::Max))
                            .unwrap_or(f32::NAN)
                    }
                };
                one(c32(r))
            }
        }
        COp::FUn(k, d, a) => {
            // fneg and fabs only change the sign bit, as both targets do
            let v = g(a);
            one(match (k, d, v) {
                (FU::Neg, true, Val::F64(b)) => Val::F64(b ^ (1 << 63)),
                (FU::Abs, true, Val::F64(b)) => Val::F64(b & !(1 << 63)),
                (FU::Neg, false, Val::F32(b)) => Val::F32(b ^ (1 << 31)),
                (FU::Abs, false, Val::F32(b)) => Val::F32(b & !(1 << 31)),
                (FU::Sqrt, true, v) => c64(f64v(v).sqrt()),
                (FU::Sqrt, false, v) => c32(f32v(v).sqrt()),
                _ => unreachable!(),
            })
        }
        COp::Fma(d, a, b, c) => one(if *d {
            c64(f64v(g(a)).mul_add(f64v(g(b)), f64v(g(c))))
        } else {
            c32(f32v(g(a)).mul_add(f32v(g(b)), f32v(g(c))))
        }),
        COp::FCmp(k, d, a, b) => {
            let (x, y) = if *d { (f64v(g(a)), f64v(g(b))) } else { (f32v(g(a)) as f64, f32v(g(b)) as f64) };
            one(Val::B(match k {
                FC::Eq => x == y,
                FC::Ne => x != y,
                FC::Lt => x < y,
                FC::Le => x <= y,
                FC::Gt => x > y,
                FC::Ge => x >= y,
            }))
        }
        COp::Ext { signed, from, to, x } => {
            let v = i(x);
            let r = if *signed { sx(v, *from) as u64 } else { v };
            one(Val::I(r & mask(*to)))
        }
        COp::Trunc { to, x } => one(Val::I(i(x) & mask(*to))),
        COp::ItoF { signed, from, to64, x } => {
            let v = i(x);
            one(match (signed, to64) {
                (true, true) => c64(sx(v, *from) as f64),
                (true, false) => c32(sx(v, *from) as f32),
                (false, true) => c64(v as f64),
                (false, false) => c32(v as f32),
            })
        }
        COp::FtoI { signed, from64, to, x } => {
            let f = if *from64 { f64v(g(x)) } else { f32v(g(x)) as f64 };
            let bad = || Err(trap(3, "float to integer conversion out of range"));
            if f.is_nan() {
                return Err(trap(3, "float to integer conversion of NaN"));
            }
            let t = f.trunc();
            let w = *to as i32;
            let r = if *signed {
                let (lo, hi) = (-(2f64.powi(w - 1)), 2f64.powi(w - 1));
                if t < lo || t >= hi {
                    return bad();
                }
                (t as i64) as u64
            } else {
                if t < 0.0 || t >= 2f64.powi(w) {
                    return bad();
                }
                t as u64
            };
            one(Val::I(r & mask(*to)))
        }
        COp::Fext(x) => one(c64(f32v(g(x)) as f64)),
        COp::Ftrunc(x) => one(c32(f64v(g(x)) as f32)),
        COp::Bitcast { to, x } => {
            let b = bits(g(x));
            one(match to {
                Ty::F32 => Val::F32(b as u32),
                Ty::F64 => Val::F64(b),
                t => Val::I(b & mask(t.int_width().unwrap())),
            })
        }
        COp::Load(t, p) => {
            let a = i(p);
            let n = t.size().unwrap();
            let b = mem.read(a, n).map_err(ub)?;
            one(decode(t, &b, &mem.nfn).map_err(ub)?)
        }
        COp::Store(t, p, v) => {
            let n = t.size().unwrap() as usize;
            mem.write(i(p), &bits(g(v)).to_le_bytes()[..n]).map_err(ub)?;
            Ok(Some(vec![]))
        }
        COp::Copy(p, q, n) => {
            let b = mem.read(i(q), i(n)).map_err(ub)?;
            mem.write(i(p), &b).map_err(ub)?;
            Ok(Some(vec![]))
        }
        COp::Fill(p, v, n) => {
            // like copy, a fill of 0 bytes touches no memory, whatever the address
            let n = i(n);
            if n > 0 {
                mem.find(i(p), n).map_err(ub)?;
                mem.write(i(p), &vec![i(v) as u8; n as usize]).map_err(ub)?;
            }
            Ok(Some(vec![]))
        }
        COp::PtrAdd(p, n) => one(Val::P(i(p).wrapping_add(i(n)))),
        COp::PtrToInt(p) => one(Val::I(i(p))),
        COp::IntToPtr(x) => one(Val::P(i(x))),
        COp::Stack(size, align) => {
            let a = mem.stack(*size, *align);
            fr.stack.push(a);
            one(Val::P(a))
        }
        COp::Addr(d) => one(Val::P(mem.data_addr[*d])),
        COp::Call(..) | COp::CallI(..) => Ok(None),
        COp::Mov(r) => one(g(r)),
    }
}
