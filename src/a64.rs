//! AArch64 code generator and instruction encoder (AAPCS64, Linux system calls).
//!
//! Like the x86-64 backend, it keeps every value in an 8-byte frame slot, zero-extended to 64
//! bits, and computes in scratch registers: x9 to x12 for integers, d0 to d2 for floats, x16 and
//! x17 for addresses. Frame slots sit below the frame pointer x29, so `(stack` can move sp freely.

use crate::build::*;
use crate::check::*;
use crate::syntax::{FnTy, Ty};

const X9: u8 = 9;
const X10: u8 = 10;
const X11: u8 = 11;
const X12: u8 = 12;
const X16: u8 = 16;
const X17: u8 = 17;
const FP: u8 = 29;
const SP: u8 = 31;

const EQ: u32 = 0;
const NE: u32 = 1;
const HS: u32 = 2;
const LO: u32 = 3;
const MI: u32 = 4;
const VS: u32 = 6;
const VC: u32 = 7;
const HI: u32 = 8;
const LS: u32 = 9;
const GE: u32 = 10;
const LT: u32 = 11;
const GT: u32 = 12;
const LE: u32 = 13;
const CC: [&str; 14] = ["eq", "ne", "hs", "lo", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le"];

const ADD: u32 = 0x8B00_0000;
const SUB: u32 = 0xCB00_0000;
const ADDS: u32 = 0xAB00_0000;
const SUBS: u32 = 0xEB00_0000;
const AND: u32 = 0x8A00_0000;
const ORR: u32 = 0xAA00_0000;
const EOR: u32 = 0xCA00_0000;
const MUL: u32 = 0x9B00_7C00;
const UMULH: u32 = 0x9BC0_7C00;
const SMULH: u32 = 0x9B40_7C00;
const UDIV: u32 = 0x9AC0_0800;
const SDIV: u32 = 0x9AC0_0C00;
const LSL: u32 = 0x9AC0_2000;
const LSR: u32 = 0x9AC0_2400;
const ASR: u32 = 0x9AC0_2800;

fn x(r: u8) -> String {
    if r == 31 {
        "sp".into()
    } else {
        format!("x{}", r)
    }
}

struct A<'a, 'b> {
    u: &'a mut Unit<'b>,
    blocks: Vec<usize>,
    traps: Vec<(usize, usize, usize)>,
    /// The first frame slot kept free for parallel moves.
    staging: usize,
}

pub fn emit(u: &mut Unit) -> Result<(), BuildErr> {
    let mut a = A { u, blocks: vec![], traps: vec![], staging: 0 };
    a.start();
    for i in 0..a.u.p.fns.len() {
        if a.u.reach[i] {
            a.func(i)?;
        }
    }
    if a.u.rt_reach[RT_WRITE] {
        a.rt_write();
    }
    if a.u.rt_reach[RT_PAGES] {
        a.rt_pages();
    }
    if a.u.rt_reach[RT_READ] {
        a.rt_read();
    }
    a.rt_trap();
    Ok(())
}

impl<'a, 'b> A<'a, 'b> {
    // ------------------------------------------------------------ encoder

    fn w(&mut self, word: u32, text: String) {
        self.u.a.ins(&word.to_le_bytes(), text);
    }
    fn rrr(&mut self, op: u32, d: u8, n: u8, m: u8) {
        let name = match op {
            ADD => "add",
            SUB => "sub",
            ADDS => "adds",
            SUBS => "subs",
            AND => "and",
            ORR => "orr",
            EOR => "eor",
            MUL => "mul",
            UMULH => "umulh",
            SMULH => "smulh",
            UDIV => "udiv",
            SDIV => "sdiv",
            LSL => "lsl",
            LSR => "lsr",
            _ => "asr",
        };
        self.w(op | (m as u32) << 16 | (n as u32) << 5 | d as u32, format!("{} x{}, x{}, x{}", name, d, n, m));
    }
    fn mov_rr(&mut self, d: u8, s: u8) {
        self.w(ORR | (s as u32) << 16 | 31 << 5 | d as u32, format!("mov x{}, x{}", d, s));
    }
    /// add or sub of an immediate below 4096; register 31 is sp here.
    fn addsub_i(&mut self, sub: bool, d: u8, n: u8, v: u32) {
        let op = if sub { 0xD100_0000 } else { 0x9100_0000 };
        let text = match (sub, v) {
            (false, 0) => format!("mov {}, {}", x(d), x(n)),
            _ => format!("{} {}, {}, #{}", if sub { "sub" } else { "add" }, x(d), x(n), v),
        };
        self.w(op | v << 10 | (n as u32) << 5 | d as u32, text);
    }
    fn cmp(&mut self, n: u8, m: u8) {
        self.w(SUBS | (m as u32) << 16 | (n as u32) << 5 | 31, format!("cmp x{}, x{}", n, m));
    }
    fn cmp_i(&mut self, n: u8, v: u32) {
        self.w(0xF100_001F | v << 10 | (n as u32) << 5, format!("cmp x{}, #{}", n, v));
    }
    /// Zero-extends the low `w` bits of a register over it.
    fn norm(&mut self, r: u8, w: u32) {
        if w < 64 {
            let word = 0x9240_0000 | (w - 1) << 10 | (r as u32) << 5 | r as u32;
            self.w(word, format!("and x{}, x{}, #{:#x}", r, r, mask(w)));
        }
    }
    /// Sign-extends the low `w` bits of a register over it.
    fn sext(&mut self, r: u8, w: u32) {
        let (op, name) = match w {
            8 => (0x9340_1C00, "sxtb"),
            16 => (0x9340_3C00, "sxth"),
            32 => (0x9340_7C00, "sxtw"),
            _ => return,
        };
        self.w(op | (r as u32) << 5 | r as u32, format!("{} x{}, w{}", name, r, r));
    }
    fn cset(&mut self, d: u8, cond: u32) {
        self.w(0x9A9F_07E0 | (cond ^ 1) << 12 | d as u32, format!("cset x{}, {}", d, CC[cond as usize]));
    }
    fn csel(&mut self, d: u8, n: u8, m: u8, cond: u32) {
        let word = 0x9A80_0000 | (m as u32) << 16 | cond << 12 | (n as u32) << 5 | d as u32;
        self.w(word, format!("csel x{}, x{}, x{}, {}", d, n, m, CC[cond as usize]));
    }
    fn mov_i(&mut self, r: u8, v: u64) {
        let chunk = |v: u64, k: u32| ((v >> (16 * k)) & 0xffff) as u32;
        let zeros = (0..4).filter(|k| chunk(v, *k) == 0).count();
        let ones = (0..4).filter(|k| chunk(v, *k) == 0xffff).count();
        // start from all zeros or all ones, whichever leaves fewer 16-bit pieces to set
        let (base, fill, name) = if ones > zeros { (0x9280_0000u32, 0xffff, "movn") } else { (0xD280_0000, 0, "movz") };
        let first = (0..4).find(|k| chunk(v, *k) != fill).unwrap_or(0);
        let piece = if fill == 0 { chunk(v, first) } else { chunk(!v, first) };
        let shift = |k: u32| if k == 0 { String::new() } else { format!(", lsl #{}", 16 * k) };
        self.w(base | first << 21 | piece << 5 | r as u32, format!("{} x{}, #{:#x}{}", name, r, piece, shift(first)));
        for k in first + 1..4 {
            if chunk(v, k) != fill {
                let word = 0xF280_0000 | k << 21 | chunk(v, k) << 5 | r as u32;
                self.w(word, format!("movk x{}, #{:#x}{}", r, chunk(v, k), shift(k)));
            }
        }
    }
    fn branch(&mut self, word: u32, text: String, l: usize, kind: Fix) {
        let at = self.u.a.code.len();
        let t = format!("{} {}", text, self.u.a.names[l]);
        self.w(word, t);
        self.u.a.fix(at, l, kind);
    }
    fn b(&mut self, l: usize) {
        self.branch(0x1400_0000, "b".into(), l, Fix::B26);
    }
    fn bl(&mut self, l: usize) {
        self.branch(0x9400_0000, "bl".into(), l, Fix::B26);
    }
    fn bcc(&mut self, cond: u32, l: usize) {
        self.branch(0x5400_0000 | cond, format!("b.{}", CC[cond as usize]), l, Fix::B19);
    }
    fn cbz(&mut self, r: u8, l: usize) {
        self.branch(0xB400_0000 | r as u32, format!("cbz x{},", r), l, Fix::B19);
    }
    fn cbnz(&mut self, r: u8, l: usize) {
        self.branch(0xB500_0000 | r as u32, format!("cbnz x{},", r), l, Fix::B19);
    }
    /// The address of a label: adrp for its page, add for the offset inside it.
    fn adr(&mut self, r: u8, l: usize) {
        let at = self.u.a.code.len();
        let name = self.u.a.names[l].clone();
        self.w(0x9000_0000 | r as u32, format!("adrp x{}, {}", r, name));
        self.w(0x9100_0000 | (r as u32) << 5 | r as u32, format!("add x{}, x{}, :lo12:{}", r, r, name));
        self.u.a.fix(at, l, Fix::Adrp);
    }
    /// Loads or stores a frame slot: slot s is the 8 bytes at x29 - 8(s + 1).
    fn slot(&mut self, store: bool, r: u8, s: usize) {
        let off = 8 * (s as u32 + 1);
        let name = if store { "st" } else { "ld" };
        if off <= 256 {
            let op = if store { 0xF800_0000 } else { 0xF840_0000 };
            let word = op | (off.wrapping_neg() & 0x1ff) << 12 | (FP as u32) << 5 | r as u32;
            self.w(word, format!("{}ur x{}, [x29, #-{}]", name, r, off));
        } else {
            if off >> 12 != 0 {
                let word = 0xD140_0000 | (off >> 12) << 10 | (FP as u32) << 5 | X16 as u32;
                self.w(word, format!("sub x16, x29, #{}, lsl #12", off >> 12));
                if off & 0xfff != 0 {
                    self.addsub_i(true, X16, X16, off & 0xfff);
                }
            } else {
                self.addsub_i(true, X16, FP, off);
            }
            let op = if store { 0xF900_0000 } else { 0xF940_0000 };
            self.w(op | (X16 as u32) << 5 | r as u32, format!("{}r x{}, [x16]", name, r));
        }
    }
    /// Float bits from a general register into a float register.
    fn to_f(&mut self, d: bool, f: u8, r: u8) {
        if d {
            self.w(0x9E67_0000 | (r as u32) << 5 | f as u32, format!("fmov d{}, x{}", f, r));
        } else {
            self.w(0x1E27_0000 | (r as u32) << 5 | f as u32, format!("fmov s{}, w{}", f, r));
        }
    }
    /// Float bits from a float register into a general register; a single clears the high half.
    fn from_f(&mut self, d: bool, r: u8, f: u8) {
        if d {
            self.w(0x9E66_0000 | (f as u32) << 5 | r as u32, format!("fmov x{}, d{}", r, f));
        } else {
            self.w(0x1E26_0000 | (f as u32) << 5 | r as u32, format!("fmov w{}, s{}", r, f));
        }
    }
    /// fadd, fsub, fmul or fdiv on float registers, double or single.
    fn fop(&mut self, d: bool, op: u32, name: &str, rd: u8, rn: u8, rm: u8) {
        let (base, k) = if d { (0x1E60_0000, 'd') } else { (0x1E20_0000, 's') };
        let word = base | op | (rm as u32) << 16 | (rn as u32) << 5 | rd as u32;
        self.w(word, format!("{} {}{}, {}{}, {}{}", name, k, rd, k, rn, k, rm));
    }
    fn fcmp(&mut self, d: bool, n: u8, m: u8) {
        let (base, k) = if d { (0x1E60_2000, 'd') } else { (0x1E20_2000, 's') };
        self.w(base | (m as u32) << 16 | (n as u32) << 5, format!("fcmp {}{}, {}{}", k, n, k, m));
    }

    // ------------------------------------------------------------ values

    fn load(&mut self, r: u8, v: RV) {
        match v {
            RV::Slot(s) => self.slot(false, r, s),
            RV::K(Val::Fn(c)) => {
                let l = self.u.callee(c);
                self.adr(r, l);
            }
            RV::K(k) => self.mov_i(r, const_bits(k)),
        }
    }
    fn put(&mut self, outs: &[usize], k: usize, r: u8) {
        if let Some(s) = outs.get(k) {
            self.slot(true, r, *s);
        }
    }
    fn fload(&mut self, d: bool, f: u8, v: RV) {
        self.load(X9, v);
        self.to_f(d, f, X9);
    }
    /// Moves a float result from d0 to x9, replacing any NaN by the canonical one.
    fn canon(&mut self, d: bool) {
        let ok = self.u.a.label(".Lnum");
        self.fcmp(d, 0, 0);
        self.from_f(d, X9, 0);
        self.bcc(VC, ok);
        self.mov_i(X9, if d { CANON_NAN64 } else { CANON_NAN32 as u64 });
        self.u.a.bind(ok);
    }
    fn trap_to(&mut self, code: i128, msg: &str, path: &str) -> usize {
        let (line, n) = self.u.trap_line(code, msg.as_bytes(), path);
        let l = self.u.a.label(".Ltrap");
        self.traps.push((l, line, n));
        l
    }
    fn svc(&mut self) {
        self.w(0xD400_0001, "svc #0".into());
    }
    fn ret(&mut self) {
        self.w(0xD65F_03C0, "ret".into());
    }

    // ------------------------------------------------------------ functions

    fn start(&mut self) {
        let (start, main) = (self.u.start, self.u.fn_labels[self.u.entry]);
        self.u.a.bind(start);
        self.u.a.note("the process starts here: call @main, then exit with its result");
        self.bl(main);
        self.mov_i(8, 94);
        self.svc();
    }

    fn rt_write(&mut self) {
        let a = &mut self.u.a;
        let (ok, nn, go, again, done) =
            (a.label(".Lfd_ok"), a.label(".Lnot_negative"), a.label(".Lgo"), a.label(".Lagain"), a.label(".Ldone"));
        let write = self.u.rt_labels[RT_WRITE];
        self.u.a.bind(write);
        self.u.a.note("w0 = fd, x1 = p, x2 = n; the checks run in order: fd, n < 0, n = 0");
        self.w(0x7100_041F, "cmp w0, #1".into());
        self.bcc(EQ, ok);
        self.w(0x7100_081F, "cmp w0, #2".into());
        self.bcc(EQ, ok);
        self.mov_i(0, -9i64 as u64);
        self.ret();
        self.u.a.bind(ok);
        self.cmp_i(2, 0);
        self.bcc(GE, nn);
        self.mov_i(0, -22i64 as u64);
        self.ret();
        self.u.a.bind(nn);
        self.bcc(NE, go);
        self.mov_i(0, 0);
        self.ret();
        self.u.a.bind(go);
        self.mov_rr(X9, 0);
        self.mov_rr(X10, 2);
        self.mov_rr(X11, 2);
        self.u.a.bind(again);
        self.u.a.note("write(fd, p, rest) until every byte is out");
        self.mov_rr(0, X9);
        self.mov_rr(2, X11);
        self.mov_i(8, 64);
        self.svc();
        self.cmp_i(0, 0);
        self.bcc(LE, done);
        self.rrr(ADD, 1, 1, 0);
        self.rrr(SUBS, X11, X11, 0);
        self.bcc(NE, again);
        self.mov_rr(0, X10);
        self.u.a.bind(done);
        self.ret();
    }

    fn rt_read(&mut self) {
        let a = &mut self.u.a;
        let (ok, nn, go, again, done) =
            (a.label(".Lfd_ok"), a.label(".Lnot_negative"), a.label(".Lgo"), a.label(".Lagain"), a.label(".Ldone"));
        let read = self.u.rt_labels[RT_READ];
        self.u.a.bind(read);
        self.u.a.note("w0 = fd, x1 = p, x2 = n; the checks run in order: fd, n < 0, n = 0");
        self.w(0x7100_001F, "cmp w0, #0".into());
        self.bcc(EQ, ok);
        self.mov_i(0, -9i64 as u64);
        self.ret();
        self.u.a.bind(ok);
        self.cmp_i(2, 0);
        self.bcc(GE, nn);
        self.mov_i(0, -22i64 as u64);
        self.ret();
        self.u.a.bind(nn);
        self.bcc(NE, go);
        self.mov_i(0, 0);
        self.ret();
        self.u.a.bind(go);
        self.mov_rr(X10, 2);
        self.mov_rr(X11, 2);
        self.u.a.bind(again);
        self.u.a.note("read(0, p, rest) until n bytes are in or the input ends");
        self.mov_i(0, 0);
        self.mov_rr(2, X11);
        self.mov_i(8, 63);
        self.svc();
        self.cmp_i(0, 0);
        self.bcc(LE, done);
        self.rrr(ADD, 1, 1, 0);
        self.rrr(SUBS, X11, X11, 0);
        self.bcc(NE, again);
        self.u.a.bind(done);
        self.rrr(SUB, 0, X10, X11);
        self.ret();
    }

    fn rt_pages(&mut self) {
        let (pages, ok, go) = (self.u.rt_labels[RT_PAGES], self.u.a.label(".Lmapped"), self.u.a.label(".Lmap"));
        let (refuse, cell, budget) = (self.u.a.label(".Lrefuse"), self.u.mem_cell, self.u.mem);
        self.u.a.bind(pages);
        self.u.a.note("x0 = n; n <= 0 gives address 0 without asking the system");
        self.cmp_i(0, 0);
        self.bcc(GT, go);
        self.u.a.bind(refuse);
        self.mov_i(0, 0);
        self.ret();
        self.u.a.bind(go);
        self.u.a.note("the memory budget: refuse if what was handed out so far plus n would pass it");
        self.adr(X9, cell);
        self.ldr_at(X10, X9, 0);
        self.rrr(ADDS, X10, X10, 0);
        self.bcc(HS, refuse);
        self.mov_i(X11, budget);
        self.cmp(X10, X11);
        self.bcc(HI, refuse);
        self.u.a.note("mmap(0, n, read and write, private and anonymous, -1, 0); address 0 if refused");
        self.mov_rr(1, 0);
        self.mov_i(0, 0);
        self.mov_i(2, 3);
        self.mov_i(3, 0x22);
        self.mov_i(4, -1i64 as u64);
        self.mov_i(5, 0);
        self.mov_i(8, 222);
        self.svc();
        // an error is a value from -4095 to -1: adding 4095 carries out exactly then
        self.w(0xB13F_FC1F, "cmn x0, #4095".into());
        self.bcc(LO, ok);
        self.mov_i(0, 0);
        self.ret();
        self.u.a.bind(ok);
        self.u.a.note("store the new total, which x10 still holds, against the budget");
        self.w(0xF900_0000 | (X9 as u32) << 5 | X10 as u32, "str x10, [x9]".into());
        self.ret();
    }

    fn rt_trap(&mut self) {
        let trap = self.u.trap;
        self.u.a.bind(trap);
        self.u.a.note("x1 = the start of the trap line, x2 = its length, x29 = the frame that trapped");
        self.write_err();
        // walk the frames: each holds its caller's frame at 0 and the address it returns to at 8;
        // x19 is the frame, x20 counts the callers printed, x21 walks the table of call sites
        let a = &mut self.u.a;
        let (frame, scan, found, named) =
            (a.label(".Lframe"), a.label(".Lscan"), a.label(".Lfound"), a.label(".Lnamed"));
        let (more, end, close, last) = (a.label(".Lmore"), a.label(".Lend"), a.label(".Lclose"), a.label(".Llast"));
        let (table, pieces) = (self.u.table, self.u.pieces);
        self.mov_rr(19, FP);
        self.mov_i(20, 0);
        self.u.a.bind(frame);
        self.ldr_at(X9, 19, 8);
        self.adr(21, table);
        self.u.a.bind(scan);
        self.ldr_at(X10, 21, 0);
        self.cbz(X10, end);
        self.cmp(X10, X9);
        self.bcc(EQ, found);
        self.addsub_i(false, 21, 21, 24);
        self.b(scan);
        self.u.a.bind(found);
        self.cbnz(20, named);
        self.adr(1, pieces[0]);
        self.mov_i(2, 6);
        self.write_err();
        self.u.a.bind(named);
        self.cmp_i(20, 16);
        self.bcc(EQ, more);
        self.ldr_at(1, 21, 8);
        self.ldr_at(2, 21, 16);
        self.write_err();
        self.addsub_i(false, 20, 20, 1);
        self.ldr_at(19, 19, 0);
        self.b(frame);
        self.u.a.bind(more);
        self.adr(1, pieces[1]);
        self.mov_i(2, 4);
        self.write_err();
        self.b(close);
        self.u.a.bind(end);
        self.cbz(20, last);
        self.u.a.bind(close);
        self.adr(1, pieces[2]);
        self.mov_i(2, 1);
        self.write_err();
        self.u.a.bind(last);
        self.adr(1, pieces[3]);
        self.mov_i(2, 2);
        self.write_err();
        self.mov_i(0, 70);
        self.mov_i(8, 94);
        self.svc();
    }

    /// write(2, x1, x2). The system call keeps every register but x0.
    fn write_err(&mut self) {
        self.mov_i(0, 2);
        self.mov_i(8, 64);
        self.svc();
    }

    /// ldr xt, [xn, #off], for an offset that is a multiple of 8.
    fn ldr_at(&mut self, t: u8, n: u8, off: u32) {
        self.w(0xF940_0000 | (off / 8) << 10 | (n as u32) << 5 | t as u32, format!("ldr x{}, [x{}, #{}]", t, n, off));
    }

    fn epilogue(&mut self) {
        self.addsub_i(false, SP, FP, 0);
        self.w(0xA8C1_7BFD, "ldp x29, x30, [sp], #16".into());
    }

    /// sp = sp - x9. sp stays 16-byte aligned, as the hardware requires whenever it is used.
    fn sub_sp_x9(&mut self) {
        self.w(0xCB29_63FF, "sub sp, sp, x9".into());
    }

    fn func(&mut self, i: usize) -> Result<(), BuildErr> {
        let p = self.u.p;
        let f = &p.fns[i];
        let bs = f.blocks.as_ref().unwrap();
        self.u.a.bind(self.u.fn_labels[i]);
        self.blocks = bs.iter().map(|b| self.u.a.label(format!(".L{}", b.label))).collect();
        self.traps.clear();
        self.staging = bs.iter().map(|b| b.nslots).max().unwrap_or(0);
        let widest = bs
            .iter()
            .map(|b| match &b.term {
                CTerm::Br(j) => j.args.len(),
                CTerm::Cbr(_, a, b) => a.args.len().max(b.args.len()),
                CTerm::Switch(_, cases, d) => cases.iter().map(|c| c.1.args.len()).max().unwrap_or(0).max(d.args.len()),
                _ => 0,
            })
            .max()
            .unwrap_or(0);
        let frame = align_up(8 * (self.staging + widest) as u64, 16);
        self.w(0xA9BF_7BFD, "stp x29, x30, [sp, #-16]!".into());
        self.addsub_i(false, FP, SP, 0);
        if frame >= 4096 {
            self.mov_i(X9, frame);
            self.sub_sp_x9();
        } else if frame > 0 {
            self.addsub_i(true, SP, SP, frame as u32);
        }
        for (k, (t, loc)) in f.fnty.params.iter().zip(classify(&f.fnty.params, 8, 8)).enumerate() {
            match loc {
                Loc::Int(r) => self.mov_rr(X9, r as u8),
                Loc::Flt(r) => self.from_f(*t == Ty::F64, X9, r as u8),
                Loc::Stack(s) => {
                    let word = 0xF940_0000 | (2 + s as u32) << 10 | (FP as u32) << 5 | X9 as u32;
                    self.w(word, format!("ldr x9, [x29, #{}]", 16 + 8 * s));
                }
            }
            if !matches!(loc, Loc::Flt(_)) {
                self.norm(X9, width(t));
            }
            self.slot(true, X9, k);
        }
        for (bi, b) in bs.iter().enumerate() {
            self.u.a.bind(self.blocks[bi]);
            for inst in &b.insts {
                self.u.a.note(inst.path.clone());
                self.inst(inst)?;
            }
            self.u.a.note(b.term_path.clone());
            self.term(f, b, bi + 1)?;
        }
        for (l, line, n) in std::mem::take(&mut self.traps) {
            self.u.a.bind(l);
            self.adr(1, line);
            self.mov_i(2, n as u64);
            let trap = self.u.trap;
            self.b(trap);
        }
        Ok(())
    }

    /// Passes a block's arguments: they become slots 0, 1, 2... of the target block.
    fn edge(&mut self, j: &Jump, next: usize) {
        let moves: Vec<(usize, RV)> =
            j.args.iter().copied().enumerate().filter(|(i, a)| !matches!(a, RV::Slot(s) if s == i)).collect();
        let clash = moves.iter().any(|(i, a)| matches!(a, RV::Slot(s) if moves.iter().any(|(d, _)| d == s && d < i)));
        if clash {
            // a parallel move: read every source before any slot is overwritten
            for (k, (_, a)) in moves.iter().enumerate() {
                self.load(X9, *a);
                self.slot(true, X9, self.staging + k);
            }
            for (k, (i, _)) in moves.iter().enumerate() {
                self.slot(false, X9, self.staging + k);
                self.slot(true, X9, *i);
            }
        } else {
            for (i, a) in &moves {
                self.load(X9, *a);
                self.slot(true, X9, *i);
            }
        }
        if j.block != next {
            let l = self.blocks[j.block];
            self.b(l);
        }
    }

    fn reg_args(&mut self, ft: &FnTy, locs: &[Loc], args: &[RV]) {
        for ((t, loc), a) in ft.params.iter().zip(locs).zip(args) {
            match loc {
                Loc::Flt(r) => self.fload(*t == Ty::F64, *r as u8, *a),
                Loc::Int(r) => self.load(*r as u8, *a),
                Loc::Stack(_) => {}
            }
        }
    }

    fn call(
        &mut self,
        ft: &FnTy,
        direct: Option<usize>,
        fp: Option<RV>,
        args: &[RV],
        inst: &CInst,
    ) -> Result<(), BuildErr> {
        let locs = classify(&ft.params, 8, 8);
        let rets = classify(&ft.rets, 8, 8);
        if rets.iter().any(|l| matches!(l, Loc::Stack(_))) {
            return unsupported(&inst.path, inst.line, "a call returns at most 8 integer and 8 float values");
        }
        let on_stack = locs.iter().filter(|l| matches!(l, Loc::Stack(_))).count();
        let room = align_up(8 * on_stack as u64, 16);
        if room >= 4096 {
            return unsupported(&inst.path, inst.line, "a call passes at most 511 arguments on the stack");
        }
        if room > 0 {
            self.addsub_i(true, SP, SP, room as u32);
            for (loc, a) in locs.iter().zip(args) {
                if let Loc::Stack(s) = loc {
                    self.load(X9, *a);
                    let word = 0xF900_0000 | (*s as u32) << 10 | (SP as u32) << 5 | X9 as u32;
                    self.w(word, format!("str x9, [sp, #{}]", 8 * s));
                }
            }
        }
        if let Some(fp) = fp {
            self.load(X17, fp);
        }
        self.reg_args(ft, &locs, args);
        match direct {
            Some(l) => self.bl(l),
            None => self.w(0xD63F_0220, "blr x17".into()),
        }
        let back = self.u.site(&inst.path);
        self.u.a.mark(back);
        if room > 0 {
            self.addsub_i(false, SP, SP, room as u32);
        }
        if inst.outs.is_empty() {
            return Ok(());
        }
        for (k, (t, loc)) in ft.rets.iter().zip(&rets).enumerate() {
            match loc {
                Loc::Int(r) => self.slot(true, *r as u8, inst.outs[k]),
                Loc::Flt(r) => {
                    self.from_f(*t == Ty::F64, X9, *r as u8);
                    self.slot(true, X9, inst.outs[k]);
                }
                Loc::Stack(_) => {}
            }
        }
        Ok(())
    }

    fn term(&mut self, f: &CFn, b: &CBlock, next: usize) -> Result<(), BuildErr> {
        match &b.term {
            CTerm::Br(j) => self.edge(j, next),
            CTerm::Cbr(c, yes, no) => {
                let other = self.u.a.label(".Lelse");
                self.load(X9, *c);
                self.cbz(X9, other);
                self.edge(yes, usize::MAX);
                self.u.a.bind(other);
                self.edge(no, next);
            }
            CTerm::Switch(v, cases, default) => {
                self.load(X9, *v);
                let mut arms = vec![];
                for (k, j) in cases {
                    let l = self.u.a.label(".Lwhen");
                    self.mov_i(X10, *k);
                    self.cmp(X9, X10);
                    self.bcc(EQ, l);
                    arms.push((l, j));
                }
                self.edge(default, usize::MAX);
                for (l, j) in arms {
                    self.u.a.bind(l);
                    self.edge(j, usize::MAX);
                }
            }
            CTerm::Ret(vs) => {
                let locs = classify(&f.fnty.rets, 8, 8);
                if locs.iter().any(|l| matches!(l, Loc::Stack(_))) {
                    let msg = "a function returns at most 8 integer and 8 float values";
                    return unsupported(&b.term_path, b.term_line, msg);
                }
                for ((t, loc), v) in f.fnty.rets.iter().zip(&locs).zip(vs) {
                    match loc {
                        Loc::Flt(r) => self.fload(*t == Ty::F64, *r as u8, *v),
                        Loc::Int(r) => self.load(*r as u8, *v),
                        Loc::Stack(_) => {}
                    }
                }
                self.epilogue();
                self.ret();
            }
            CTerm::Tail(c, args) => {
                let ft = self.u.p.callee_fnty(*c);
                let locs = classify(&ft.params, 8, 8);
                if locs.iter().any(|l| matches!(l, Loc::Stack(_))) {
                    let msg = "a tail call passes at most 8 integer and 8 float arguments on arm64";
                    return unsupported(&b.term_path, b.term_line, msg);
                }
                self.reg_args(ft, &locs, args);
                self.epilogue();
                let l = self.u.callee(*c);
                self.b(l);
            }
            CTerm::Trap(code, msg) => {
                let (line, n) = self.u.trap_line(*code, msg, &b.term_path);
                self.adr(1, line);
                self.mov_i(2, n as u64);
                let trap = self.u.trap;
                self.b(trap);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ operations

    fn inst(&mut self, inst: &CInst) -> Result<(), BuildErr> {
        let o = &inst.outs;
        match &inst.op {
            COp::IBin(k, w, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                match k {
                    IB::Add => self.rrr(ADD, X9, X9, X10),
                    IB::Sub => self.rrr(SUB, X9, X9, X10),
                    IB::Mul => self.rrr(MUL, X9, X9, X10),
                    IB::And => self.rrr(AND, X9, X9, X10),
                    IB::Or => self.rrr(ORR, X9, X9, X10),
                    IB::Xor => self.rrr(EOR, X9, X9, X10),
                    IB::Shl | IB::ShrU | IB::ShrS => {
                        // the count is taken modulo the width of the type, not of the register
                        if matches!(k, IB::ShrS) {
                            self.sext(X9, *w);
                        }
                        self.norm(X10, w.trailing_zeros());
                        self.rrr(
                            match k {
                                IB::Shl => LSL,
                                IB::ShrU => LSR,
                                _ => ASR,
                            },
                            X9,
                            X9,
                            X10,
                        );
                    }
                }
                self.norm(X9, *w);
                self.put(o, 0, X9);
            }
            COp::BBin(k, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                self.rrr(
                    match k {
                        IB::And => AND,
                        IB::Or => ORR,
                        _ => EOR,
                    },
                    X9,
                    X9,
                    X10,
                );
                self.put(o, 0, X9);
            }
            COp::Ovf(k, w, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                let signed = matches!(k, Ov::AddS | Ov::SubS | Ov::MulS);
                if *w < 64 {
                    // compute in 64 bits, where nothing overflows; the result overflowed its type
                    // exactly when extending its low bits does not give it back
                    if signed {
                        self.sext(X9, *w);
                        self.sext(X10, *w);
                    }
                    self.rrr(
                        match k {
                            Ov::AddS | Ov::AddU => ADD,
                            Ov::SubS | Ov::SubU => SUB,
                            _ => MUL,
                        },
                        X9,
                        X9,
                        X10,
                    );
                    self.mov_rr(X11, X9);
                    if signed {
                        self.sext(X11, *w);
                    } else {
                        self.norm(X11, *w);
                    }
                    self.cmp(X9, X11);
                    self.cset(X10, NE);
                    self.norm(X9, *w);
                } else {
                    match k {
                        Ov::AddS | Ov::AddU => {
                            self.rrr(ADDS, X9, X9, X10);
                            self.cset(X10, if signed { VS } else { HS });
                        }
                        Ov::SubS | Ov::SubU => {
                            self.rrr(SUBS, X9, X9, X10);
                            self.cset(X10, if signed { VS } else { LO });
                        }
                        Ov::MulU => {
                            self.rrr(UMULH, X11, X9, X10);
                            self.rrr(MUL, X9, X9, X10);
                            self.cmp_i(X11, 0);
                            self.cset(X10, NE);
                        }
                        Ov::MulS => {
                            // the high half must be the sign of the low half
                            self.rrr(SMULH, X11, X9, X10);
                            self.rrr(MUL, X9, X9, X10);
                            self.w(0x937F_FC00 | (X9 as u32) << 5 | X12 as u32, "asr x12, x9, #63".into());
                            self.cmp(X11, X12);
                            self.cset(X10, NE);
                        }
                    }
                }
                self.put(o, 0, X9);
                self.put(o, 1, X10);
            }
            COp::Div(k, w, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                // sdiv and udiv return 0 for a zero divisor, so the trap is explicit
                let zero = self.trap_to(1, "division by zero", &inst.path);
                self.cbz(X10, zero);
                let msub = |s: &mut Self| {
                    let word = 0x9B00_8000 | (X10 as u32) << 16 | (X9 as u32) << 10 | (X11 as u32) << 5 | X9 as u32;
                    s.w(word, "msub x9, x11, x10, x9".into());
                };
                match k {
                    Dv::DivU => self.rrr(UDIV, X9, X9, X10),
                    Dv::RemU => {
                        self.rrr(UDIV, X11, X9, X10);
                        msub(self);
                    }
                    Dv::DivS => {
                        self.sext(X9, *w);
                        self.sext(X10, *w);
                        let go = self.u.a.label(".Ldiv");
                        let over = self.trap_to(1, "signed division overflow", &inst.path);
                        self.w(0xB100_041F | (X10 as u32) << 5, "cmn x10, #1".into());
                        self.bcc(NE, go);
                        self.mov_i(X11, (-1i64 << (*w - 1)) as u64);
                        self.cmp(X9, X11);
                        self.bcc(EQ, over);
                        self.u.a.bind(go);
                        self.rrr(SDIV, X9, X9, X10);
                    }
                    Dv::RemS => {
                        // MIN / -1 wraps to MIN in sdiv, which makes the remainder 0 as Core wants
                        self.sext(X9, *w);
                        self.sext(X10, *w);
                        self.rrr(SDIV, X11, X9, X10);
                        msub(self);
                    }
                }
                self.norm(X9, *w);
                self.put(o, 0, X9);
            }
            COp::Cmp(k, w, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                if matches!(k, Cm::LtS | Cm::LeS | Cm::GtS | Cm::GeS) {
                    self.sext(X9, *w);
                    self.sext(X10, *w);
                }
                self.cmp(X9, X10);
                let cc = match k {
                    Cm::Eq => EQ,
                    Cm::Ne => NE,
                    Cm::LtS => LT,
                    Cm::LeS => LE,
                    Cm::GtS => GT,
                    Cm::GeS => GE,
                    Cm::LtU => LO,
                    Cm::LeU => LS,
                    Cm::GtU => HI,
                    Cm::GeU => HS,
                };
                self.cset(X9, cc);
                self.put(o, 0, X9);
            }
            COp::Sel(c, a, b) => {
                self.load(X9, *a);
                self.load(X10, *b);
                self.load(X11, *c);
                self.cmp_i(X11, 0);
                self.csel(X9, X9, X10, NE);
                self.put(o, 0, X9);
            }
            COp::FBin(k, d, a, b) => {
                let d = *d;
                self.fload(d, 0, *a);
                self.load(X10, *b);
                self.to_f(d, 1, X10);
                match k {
                    FB::Add => self.fop(d, 0x2800, "fadd", 0, 0, 1),
                    FB::Sub => self.fop(d, 0x3800, "fsub", 0, 0, 1),
                    FB::Mul => self.fop(d, 0x0800, "fmul", 0, 0, 1),
                    FB::Div => self.fop(d, 0x1800, "fdiv", 0, 0, 1),
                    FB::Min | FB::Max => {
                        // NaN if either is NaN, and -0 is below +0; x9 and x10 still hold the bits
                        let max = matches!(k, FB::Max);
                        let a = &mut self.u.a;
                        let (nan, same, done) = (a.label(".Lnan"), a.label(".Lsame"), a.label(".Lpicked"));
                        self.fcmp(d, 0, 1);
                        self.bcc(VS, nan);
                        self.bcc(EQ, same);
                        if max {
                            self.csel(X9, X10, X9, MI);
                        } else {
                            self.csel(X9, X9, X10, MI);
                        }
                        self.b(done);
                        self.u.a.bind(same);
                        self.rrr(if max { AND } else { ORR }, X9, X9, X10);
                        self.b(done);
                        self.u.a.bind(nan);
                        self.mov_i(X9, if d { CANON_NAN64 } else { CANON_NAN32 as u64 });
                        self.u.a.bind(done);
                        self.put(o, 0, X9);
                        return Ok(());
                    }
                }
                self.canon(d);
                self.put(o, 0, X9);
            }
            COp::FUn(k, d, a) => {
                let sign = if *d { 1u64 << 63 } else { 1 << 31 };
                match k {
                    FU::Sqrt => {
                        self.fload(*d, 0, *a);
                        let (op, t) = if *d { (0x1E61_C000, "fsqrt d0, d0") } else { (0x1E21_C000, "fsqrt s0, s0") };
                        self.w(op, t.into());
                        self.canon(*d);
                    }
                    FU::Neg => {
                        self.load(X9, *a);
                        self.mov_i(X10, sign);
                        self.rrr(EOR, X9, X9, X10);
                    }
                    FU::Abs => {
                        self.load(X9, *a);
                        self.mov_i(X10, sign - 1);
                        self.rrr(AND, X9, X9, X10);
                    }
                }
                self.put(o, 0, X9);
            }
            COp::Fma(d, a, b, c) => {
                self.fload(*d, 0, *a);
                self.fload(*d, 1, *b);
                self.fload(*d, 2, *c);
                // d0 = d2 + d0 * d1, rounded once
                if *d {
                    self.w(0x1F40_0000 | 1 << 16 | 2 << 10, "fmadd d0, d0, d1, d2".into());
                } else {
                    self.w(0x1F00_0000 | 1 << 16 | 2 << 10, "fmadd s0, s0, s1, s2".into());
                }
                self.canon(*d);
                self.put(o, 0, X9);
            }
            COp::FCmp(k, d, a, b) => {
                self.fload(*d, 0, *a);
                self.fload(*d, 1, *b);
                self.fcmp(*d, 0, 1);
                // after fcmp these conditions are false when either operand is NaN; ne is true
                let cc = match k {
                    FC::Eq => EQ,
                    FC::Ne => NE,
                    FC::Lt => MI,
                    FC::Le => LS,
                    FC::Gt => GT,
                    FC::Ge => GE,
                };
                self.cset(X9, cc);
                self.put(o, 0, X9);
            }
            COp::Ext { signed, from, to, x } => {
                self.load(X9, *x);
                if *signed {
                    self.sext(X9, *from);
                    self.norm(X9, *to);
                }
                self.put(o, 0, X9);
            }
            COp::Trunc { to, x } => {
                self.load(X9, *x);
                self.norm(X9, *to);
                self.put(o, 0, X9);
            }
            COp::ItoF { signed, from, to64, x } => {
                self.load(X9, *x);
                if *signed {
                    self.sext(X9, *from);
                }
                let (op, t) = match (*signed, *to64) {
                    (true, true) => (0x9E62_0000, "scvtf d0, x9"),
                    (false, true) => (0x9E63_0000, "ucvtf d0, x9"),
                    (true, false) => (0x9E22_0000, "scvtf s0, x9"),
                    (false, false) => (0x9E23_0000, "ucvtf s0, x9"),
                };
                self.w(op | (X9 as u32) << 5, t.into());
                self.from_f(*to64, X9, 0);
                self.put(o, 0, X9);
            }
            COp::FtoI { signed, from64, to, x } => {
                self.fload(*from64, 0, *x);
                if !*from64 {
                    self.w(0x1E22_C000, "fcvt d0, s0".into());
                }
                let nan = self.trap_to(3, "float to integer conversion of NaN", &inst.path);
                let range = self.trap_to(3, "float to integer conversion out of range", &inst.path);
                self.fcmp(true, 0, 0);
                self.bcc(VS, nan);
                // fcvtzs and fcvtzu saturate instead of trapping, so the range is checked first;
                // truncation keeps a value whose fraction alone is out of range, so the low bound
                // is the last integer below the type, compared strictly
                let w = *to as i32;
                let (lo, strict, hi) = match (*signed, w) {
                    (true, 64) => (-(2f64.powi(63)), false, 2f64.powi(63)),
                    (true, _) => (-(2f64.powi(w - 1)) - 1.0, true, 2f64.powi(w - 1)),
                    (false, _) => (-1.0, true, 2f64.powi(w)),
                };
                self.mov_i(X10, lo.to_bits());
                self.to_f(true, 1, X10);
                self.fcmp(true, 0, 1);
                self.bcc(if strict { LS } else { MI }, range);
                self.mov_i(X10, hi.to_bits());
                self.to_f(true, 1, X10);
                self.fcmp(true, 0, 1);
                self.bcc(GE, range);
                if *signed {
                    self.w(0x9E78_0000 | X9 as u32, "fcvtzs x9, d0".into());
                } else {
                    self.w(0x9E79_0000 | X9 as u32, "fcvtzu x9, d0".into());
                }
                self.norm(X9, *to);
                self.put(o, 0, X9);
            }
            COp::Fext(x) => {
                self.fload(false, 0, *x);
                self.w(0x1E22_C000, "fcvt d0, s0".into());
                self.canon(true);
                self.put(o, 0, X9);
            }
            COp::Ftrunc(x) => {
                self.fload(true, 0, *x);
                self.w(0x1E62_4000, "fcvt s0, d0".into());
                self.canon(false);
                self.put(o, 0, X9);
            }
            COp::Bitcast { x, .. } | COp::Mov(x) | COp::PtrToInt(x) | COp::IntToPtr(x) => {
                self.load(X9, *x);
                self.put(o, 0, X9);
            }
            COp::Load(t, p) => {
                self.load(X10, *p);
                let (op, text) = match t.size().unwrap() {
                    1 => (0x3940_0000, "ldrb w9, [x10]"),
                    2 => (0x7940_0000, "ldrh w9, [x10]"),
                    4 => (0xB940_0000, "ldr w9, [x10]"),
                    _ => (0xF940_0000, "ldr x9, [x10]"),
                };
                self.w(op | (X10 as u32) << 5 | X9 as u32, text.into());
                self.put(o, 0, X9);
            }
            COp::Store(t, p, v) => {
                self.load(X10, *p);
                self.load(X9, *v);
                let (op, text) = match t.size().unwrap() {
                    1 => (0x3900_0000, "strb w9, [x10]"),
                    2 => (0x7900_0000, "strh w9, [x10]"),
                    4 => (0xB900_0000, "str w9, [x10]"),
                    _ => (0xF900_0000, "str x9, [x10]"),
                };
                self.w(op | (X10 as u32) << 5 | X9 as u32, text.into());
            }
            COp::Copy(p, q, n) => {
                // memmove: copy backwards when the destination starts inside the source
                let a = &mut self.u.a;
                let (fwd, back, done) = (a.label(".Lforward"), a.label(".Lbackward"), a.label(".Lcopied"));
                self.load(X9, *p);
                self.load(X10, *q);
                self.load(X11, *n);
                self.rrr(SUB, X12, X9, X10);
                self.cmp(X12, X11);
                self.bcc(HS, fwd);
                self.rrr(ADD, X9, X9, X11);
                self.rrr(ADD, X10, X10, X11);
                self.u.a.bind(back);
                self.cbz(X11, done);
                self.w(0x385F_FC00 | (X10 as u32) << 5 | X12 as u32, "ldrb w12, [x10, #-1]!".into());
                self.w(0x381F_FC00 | (X9 as u32) << 5 | X12 as u32, "strb w12, [x9, #-1]!".into());
                self.addsub_i(true, X11, X11, 1);
                self.b(back);
                self.u.a.bind(fwd);
                self.cbz(X11, done);
                self.w(0x3840_1400 | (X10 as u32) << 5 | X12 as u32, "ldrb w12, [x10], #1".into());
                self.w(0x3800_1400 | (X9 as u32) << 5 | X12 as u32, "strb w12, [x9], #1".into());
                self.addsub_i(true, X11, X11, 1);
                self.b(fwd);
                self.u.a.bind(done);
            }
            COp::Fill(p, v, n) => {
                let (again, done) = (self.u.a.label(".Lfill"), self.u.a.label(".Lfilled"));
                self.load(X9, *p);
                self.load(X10, *v);
                self.load(X11, *n);
                self.u.a.bind(again);
                self.cbz(X11, done);
                self.w(0x3800_1400 | (X9 as u32) << 5 | X10 as u32, "strb w10, [x9], #1".into());
                self.addsub_i(true, X11, X11, 1);
                self.b(again);
                self.u.a.bind(done);
            }
            COp::PtrAdd(p, n) => {
                self.load(X9, *p);
                self.load(X10, *n);
                self.rrr(ADD, X9, X9, X10);
                self.put(o, 0, X9);
            }
            COp::Stack(size, align) => {
                if *size > STACK_MAX {
                    return unsupported(&inst.path, inst.line, format!("(stack takes at most {} bytes", STACK_MAX));
                }
                // a fresh zero-filled slot each time the instruction runs, freed with the frame
                let bytes = align_up((*size).max(1), 16);
                self.mov_i(X9, bytes);
                self.sub_sp_x9();
                if *align > 16 {
                    let a = align.trailing_zeros();
                    self.addsub_i(false, X10, SP, 0);
                    let word = 0x9240_0000 | (64 - a) << 16 | (63 - a) << 10 | (X10 as u32) << 5 | X10 as u32;
                    self.w(word, format!("and x10, x10, #-{}", align));
                    self.addsub_i(false, SP, X10, 0);
                }
                let zero = self.u.a.label(".Lzero");
                self.addsub_i(false, X10, SP, 0);
                self.mov_i(X11, bytes / 16);
                self.u.a.bind(zero);
                self.w(0xA881_7C1F | (X10 as u32) << 5, "stp xzr, xzr, [x10], #16".into());
                self.addsub_i(true, X11, X11, 1);
                self.cbnz(X11, zero);
                self.addsub_i(false, X9, SP, 0);
                self.put(o, 0, X9);
            }
            COp::Addr(d) => {
                let l = self.u.data_labels[*d];
                self.adr(X9, l);
                self.put(o, 0, X9);
            }
            COp::Call(c, args) => {
                let ft = self.u.p.callee_fnty(*c);
                let l = self.u.callee(*c);
                self.call(ft, Some(l), None, args, inst)?;
            }
            COp::CallI(fp, args, ft) => self.call(ft, None, Some(*fp), args, inst)?,
        }
        Ok(())
    }
}
