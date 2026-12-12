//! x86-64 code generator and instruction encoder (System V calling convention, Linux system calls).
//!
//! The first backend keeps every value in an 8-byte frame slot: an operation loads its operands
//! into scratch registers, computes, and stores the result. A slot holds its value zero-extended
//! to 64 bits, so narrow integers never carry stale high bits. Register allocation comes later.

use crate::build::*;
use crate::check::*;
use crate::syntax::{FnTy, Ty};

const RAX: u8 = 0;
const RCX: u8 = 1;
const RDX: u8 = 2;
const RBX: u8 = 3;
const RSP: u8 = 4;
const RBP: u8 = 5;
const RSI: u8 = 6;
const RDI: u8 = 7;
const R8: u8 = 8;
const R9: u8 = 9;
const R10: u8 = 10;
const R11: u8 = 11;
/// Integer arguments, then integer results: the C registers first, then scratch registers.
const ARG: [u8; 6] = [RDI, RSI, RDX, RCX, R8, R9];
const RET: [u8; 8] = [RAX, RDX, RCX, RSI, RDI, R8, R9, 10];

const N64: [&str; 12] = ["rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11"];
const N32: [&str; 12] = ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi", "r8d", "r9d", "r10d", "r11d"];
const N16: [&str; 3] = ["ax", "cx", "dx"];
const N8: [&str; 3] = ["al", "cl", "dl"];
const CC: [&str; 16] = ["o", "no", "b", "ae", "e", "ne", "be", "a", "s", "ns", "p", "np", "l", "ge", "le", "g"];
const O: u8 = 0;
const B: u8 = 2;
const AE: u8 = 3;
const E: u8 = 4;
const NE: u8 = 5;
const BE: u8 = 6;
const A: u8 = 7;
const S: u8 = 8;
const NS: u8 = 9;
const P: u8 = 10;
const NP: u8 = 11;
const L: u8 = 12;
const GE: u8 = 13;
const LE: u8 = 14;
const G: u8 = 15;

#[derive(Clone, Copy)]
enum Rm {
    R(u8),
    M(u8, i32),
    Rip(usize),
}

fn imm(v: u64) -> String {
    if v < 4096 {
        v.to_string()
    } else {
        format!("{:#x}", v)
    }
}

fn mem(base: u8, d: i32) -> String {
    match d {
        0 => format!("[{}]", N64[base as usize]),
        d if d < 0 => format!("[{}-{}]", N64[base as usize], -(d as i64)),
        d => format!("[{}+{}]", N64[base as usize], d),
    }
}

struct X<'a, 'b> {
    u: &'a mut Unit<'b>,
    blocks: Vec<usize>,
    /// Trap stubs of the current function: the label to jump to, the line to print and its length.
    traps: Vec<(usize, usize, usize)>,
}

pub fn emit(u: &mut Unit) -> Result<(), BuildErr> {
    let mut x = X { u, blocks: vec![], traps: vec![] };
    x.start();
    for i in 0..x.u.p.fns.len() {
        if x.u.reach[i] {
            x.func(i)?;
        }
    }
    if x.u.rt_reach[RT_WRITE] {
        x.rt_write();
    }
    if x.u.rt_reach[RT_PAGES] {
        x.rt_pages();
    }
    if x.u.rt_reach[RT_READ] {
        x.rt_read();
    }
    x.rt_trap();
    Ok(())
}

impl<'a, 'b> X<'a, 'b> {
    // ------------------------------------------------------------ encoder

    /// [prefixes] [REX] opcode ModRM [SIB] [displacement] [immediate]
    fn enc(&mut self, pre: &[u8], w: bool, opc: &[u8], reg: u8, rm: Rm, tail: &[u8], text: String) {
        let mut b = pre.to_vec();
        let low = match rm {
            Rm::R(r) | Rm::M(r, _) => r,
            Rm::Rip(_) => 0,
        };
        let rex = 0x40 | (w as u8) << 3 | (reg >> 3) << 2 | (low >> 3);
        if rex != 0x40 {
            b.push(rex);
        }
        b.extend_from_slice(opc);
        let mut fix = None;
        match rm {
            Rm::R(r) => b.push(0xC0 | (reg & 7) << 3 | (r & 7)),
            Rm::M(base, d) => {
                let md = if d == 0 && base & 7 != 5 {
                    0
                } else if (-128..=127).contains(&d) {
                    1
                } else {
                    2
                };
                b.push(md << 6 | (reg & 7) << 3 | (base & 7));
                if base & 7 == 4 {
                    b.push(0x24);
                }
                match md {
                    1 => b.push(d as u8),
                    2 => b.extend_from_slice(&d.to_le_bytes()),
                    _ => {}
                }
            }
            Rm::Rip(l) => {
                b.push((reg & 7) << 3 | 5);
                fix = Some((b.len(), l));
                b.extend_from_slice(&[0; 4]);
            }
        }
        b.extend_from_slice(tail);
        let at = self.u.a.code.len();
        self.u.a.ins(&b, text);
        if let Some((o, l)) = fix {
            self.u.a.fix(at + o, l, Fix::Rel32);
        }
    }
    fn raw(&mut self, b: &[u8], text: &str) {
        self.u.a.ins(b, text.to_string());
    }
    fn mov_rr(&mut self, d: u8, s: u8) {
        self.enc(&[], true, &[0x89], s, Rm::R(d), &[], format!("mov {}, {}", N64[d as usize], N64[s as usize]));
    }
    fn ld(&mut self, d: u8, base: u8, disp: i32) {
        let t = format!("mov {}, {}", N64[d as usize], mem(base, disp));
        self.enc(&[], true, &[0x8B], d, Rm::M(base, disp), &[], t);
    }
    fn st(&mut self, base: u8, disp: i32, s: u8) {
        let t = format!("mov {}, {}", mem(base, disp), N64[s as usize]);
        self.enc(&[], true, &[0x89], s, Rm::M(base, disp), &[], t);
    }
    fn mov_ri(&mut self, d: u8, v: u64) {
        if v <= u32::MAX as u64 {
            let mut b = vec![];
            if d >= 8 {
                b.push(0x41);
            }
            b.push(0xB8 + (d & 7));
            b.extend_from_slice(&(v as u32).to_le_bytes());
            self.u.a.ins(&b, format!("mov {}, {}", N32[d as usize], imm(v)));
        } else if v as i64 >= i32::MIN as i64 && (v as i64) < 0 {
            let t = format!("mov {}, {}", N64[d as usize], v as i64);
            self.enc(&[], true, &[0xC7], 0, Rm::R(d), &(v as u32).to_le_bytes(), t);
        } else {
            let mut b = vec![0x48 | (d >> 3), 0xB8 + (d & 7)];
            b.extend_from_slice(&v.to_le_bytes());
            self.u.a.ins(&b, format!("mov {}, {}", N64[d as usize], imm(v)));
        }
    }
    /// add, or, and, sub, xor, cmp or test between two 64-bit registers.
    fn alu(&mut self, op: &str, d: u8, s: u8) {
        let opc = match op {
            "add" => 0x01,
            "or" => 0x09,
            "and" => 0x21,
            "sub" => 0x29,
            "xor" => 0x31,
            "cmp" => 0x39,
            _ => 0x85,
        };
        self.enc(&[], true, &[opc], s, Rm::R(d), &[], format!("{} {}, {}", op, N64[d as usize], N64[s as usize]));
    }
    /// add, or, and, sub, xor or cmp of a register with a sign-extended immediate.
    fn alu_i(&mut self, op: &str, w: bool, d: u8, v: i32) {
        let ext = match op {
            "add" => 0,
            "or" => 1,
            "and" => 4,
            "sub" => 5,
            "xor" => 6,
            _ => 7,
        };
        let name = if w { N64[d as usize] } else { N32[d as usize] };
        let t = format!("{} {}, {}", op, name, v);
        if (-128..=127).contains(&v) {
            self.enc(&[], w, &[0x83], ext, Rm::R(d), &[v as u8], t);
        } else {
            self.enc(&[], w, &[0x81], ext, Rm::R(d), &v.to_le_bytes(), t);
        }
    }
    fn lea(&mut self, d: u8, l: usize) {
        let t = format!("lea {}, [rip+{}]", N64[d as usize], self.u.a.names[l]);
        self.enc(&[], true, &[0x8D], d, Rm::Rip(l), &[], t);
    }
    fn branch(&mut self, opc: &[u8], name: &str, l: usize) {
        let at = self.u.a.code.len();
        let mut b = opc.to_vec();
        b.extend_from_slice(&[0; 4]);
        let t = format!("{} {}", name, self.u.a.names[l]);
        self.u.a.ins(&b, t);
        self.u.a.fix(at + opc.len(), l, Fix::Rel32);
    }
    fn jmp(&mut self, l: usize) {
        self.branch(&[0xE9], "jmp", l);
    }
    fn jcc(&mut self, cc: u8, l: usize) {
        self.branch(&[0x0F, 0x80 + cc], &format!("j{}", CC[cc as usize]), l);
    }
    fn call_l(&mut self, l: usize) {
        self.branch(&[0xE8], "call", l);
    }
    /// setcc into the low byte of rax, rcx or rdx, then widen it to the whole register.
    fn setcc(&mut self, cc: u8, r: u8) {
        self.enc(
            &[],
            false,
            &[0x0F, 0x90 + cc],
            0,
            Rm::R(r),
            &[],
            format!("set{} {}", CC[cc as usize], N8[r as usize]),
        );
        self.norm(r, 8);
    }
    fn cmov(&mut self, cc: u8, d: u8, s: u8) {
        let t = format!("cmov{} {}, {}", CC[cc as usize], N64[d as usize], N64[s as usize]);
        self.enc(&[], true, &[0x0F, 0x40 + cc], d, Rm::R(s), &[], t);
    }
    /// Zero-extends the low `w` bits of rax, rcx or rdx over the register.
    fn norm(&mut self, r: u8, w: u32) {
        let (n32, i) = (N32[r as usize], r as usize);
        match w {
            8 => self.enc(&[], false, &[0x0F, 0xB6], r, Rm::R(r), &[], format!("movzx {}, {}", n32, N8[i])),
            16 => self.enc(&[], false, &[0x0F, 0xB7], r, Rm::R(r), &[], format!("movzx {}, {}", n32, N16[i])),
            32 => self.enc(&[], false, &[0x89], r, Rm::R(r), &[], format!("mov {}, {}", n32, n32)),
            _ => {}
        }
    }
    /// Sign-extends the low `w` bits of rax, rcx or rdx over the register.
    fn sext(&mut self, r: u8, w: u32) {
        let (n64, i) = (N64[r as usize], r as usize);
        match w {
            8 => self.enc(&[], true, &[0x0F, 0xBE], r, Rm::R(r), &[], format!("movsx {}, {}", n64, N8[i])),
            16 => self.enc(&[], true, &[0x0F, 0xBF], r, Rm::R(r), &[], format!("movsx {}, {}", n64, N16[i])),
            32 => self.enc(&[], true, &[0x63], r, Rm::R(r), &[], format!("movsxd {}, {}", n64, N32[i])),
            _ => {}
        }
    }
    /// An SSE instruction between two registers; `pre` is its mandatory prefix or 0.
    fn sse(&mut self, pre: u8, w: bool, op: u8, reg: u8, rm: u8, text: String) {
        let p = [pre];
        self.enc(if pre == 0 { &[] } else { &p }, w, &[0x0F, op], reg, Rm::R(rm), &[], text);
    }
    /// A scalar float instruction on xmm registers, double or single.
    fn fop(&mut self, d: bool, op: u8, name: &str, x: u8, y: u8) {
        let t = format!("{}{} xmm{}, xmm{}", name, if d { "sd" } else { "ss" }, x, y);
        self.sse(if d { 0xF2 } else { 0xF3 }, false, op, x, y, t);
    }
    fn ucomi(&mut self, d: bool, x: u8, y: u8) {
        let t = format!("ucomis{} xmm{}, xmm{}", if d { "d" } else { "s" }, x, y);
        self.sse(if d { 0x66 } else { 0 }, false, 0x2E, x, y, t);
    }
    /// Float bits from a general register into an xmm register.
    fn to_xmm(&mut self, d: bool, x: u8, r: u8) {
        if d {
            self.sse(0x66, true, 0x6E, x, r, format!("movq xmm{}, {}", x, N64[r as usize]));
        } else {
            self.sse(0x66, false, 0x6E, x, r, format!("movd xmm{}, {}", x, N32[r as usize]));
        }
    }
    /// Float bits from an xmm register into a general register; a single clears the high half.
    fn from_xmm(&mut self, d: bool, r: u8, x: u8) {
        if d {
            self.sse(0x66, true, 0x7E, x, r, format!("movq {}, xmm{}", N64[r as usize], x));
        } else {
            self.sse(0x66, false, 0x7E, x, r, format!("movd {}, xmm{}", N32[r as usize], x));
        }
    }

    // ------------------------------------------------------------ values

    fn slot(s: usize) -> i32 {
        -8 * (s as i32 + 1)
    }
    fn load(&mut self, r: u8, v: RV) {
        match v {
            RV::Slot(s) => self.ld(r, RBP, Self::slot(s)),
            RV::K(Val::Fn(c)) => {
                let l = self.u.callee(c);
                self.lea(r, l);
            }
            RV::K(k) => self.mov_ri(r, const_bits(k)),
        }
    }
    fn put(&mut self, outs: &[usize], k: usize, r: u8) {
        if let Some(s) = outs.get(k) {
            self.st(RBP, Self::slot(*s), r);
        }
    }
    fn fload(&mut self, d: bool, x: u8, v: RV) {
        self.load(RAX, v);
        self.to_xmm(d, x, RAX);
    }
    /// Moves a float result from xmm0 to rax, replacing any NaN by the canonical one.
    fn canon(&mut self, d: bool) {
        let ok = self.u.a.label(".Lnum");
        self.ucomi(d, 0, 0);
        self.from_xmm(d, RAX, 0);
        self.jcc(NP, ok);
        self.mov_ri(RAX, if d { CANON_NAN64 } else { CANON_NAN32 as u64 });
        self.u.a.bind(ok);
    }
    fn trap_to(&mut self, code: i128, msg: &str, path: &str) -> usize {
        let (line, n) = self.u.trap_line(code, msg.as_bytes(), path);
        let l = self.u.a.label(".Ltrap");
        self.traps.push((l, line, n));
        l
    }

    // ------------------------------------------------------------ functions

    fn start(&mut self) {
        let (start, main) = (self.u.start, self.u.fn_labels[self.u.entry]);
        self.u.a.bind(start);
        self.u.a.note("the process starts here: call @main, then exit with its result");
        self.call_l(main);
        self.raw(&[0x89, 0xC7], "mov edi, eax");
        self.mov_ri(RAX, 231);
        self.raw(&[0x0F, 0x05], "syscall");
    }

    fn rt_write(&mut self) {
        let a = &mut self.u.a;
        let (ok, nn, go, again, done) =
            (a.label(".Lfd_ok"), a.label(".Lnot_negative"), a.label(".Lgo"), a.label(".Lagain"), a.label(".Ldone"));
        let write = self.u.rt_labels[RT_WRITE];
        self.u.a.bind(write);
        self.u.a.note("edi = fd, rsi = p, rdx = n; the checks run in order: fd, n < 0, n = 0");
        self.alu_i("cmp", false, RDI, 1);
        self.jcc(E, ok);
        self.alu_i("cmp", false, RDI, 2);
        self.jcc(E, ok);
        self.mov_ri(RAX, -9i64 as u64);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(ok);
        self.alu("test", RDX, RDX);
        self.jcc(NS, nn);
        self.mov_ri(RAX, -22i64 as u64);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(nn);
        self.jcc(NE, go);
        self.raw(&[0x31, 0xC0], "xor eax, eax");
        self.raw(&[0xC3], "ret");
        self.u.a.bind(go);
        self.mov_rr(R8, RDX);
        self.mov_rr(R9, RDX);
        self.u.a.bind(again);
        self.u.a.note("write(fd, p, rest) until every byte is out");
        self.mov_ri(RAX, 1);
        self.mov_rr(RDX, R9);
        self.raw(&[0x0F, 0x05], "syscall");
        self.alu("test", RAX, RAX);
        self.jcc(LE, done);
        self.alu("add", RSI, RAX);
        self.alu("sub", R9, RAX);
        self.jcc(NE, again);
        self.mov_rr(RAX, R8);
        self.u.a.bind(done);
        self.raw(&[0xC3], "ret");
    }

    fn rt_read(&mut self) {
        let a = &mut self.u.a;
        let (ok, nn, go, again, done) =
            (a.label(".Lfd_ok"), a.label(".Lnot_negative"), a.label(".Lgo"), a.label(".Lagain"), a.label(".Ldone"));
        let read = self.u.rt_labels[RT_READ];
        self.u.a.bind(read);
        self.u.a.note("edi = fd, rsi = p, rdx = n; the checks run in order: fd, n < 0, n = 0");
        self.alu_i("cmp", false, RDI, 0);
        self.jcc(E, ok);
        self.mov_ri(RAX, -9i64 as u64);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(ok);
        self.alu("test", RDX, RDX);
        self.jcc(NS, nn);
        self.mov_ri(RAX, -22i64 as u64);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(nn);
        self.jcc(NE, go);
        self.raw(&[0x31, 0xC0], "xor eax, eax");
        self.raw(&[0xC3], "ret");
        self.u.a.bind(go);
        self.mov_rr(R8, RDX);
        self.mov_rr(R9, RDX);
        self.u.a.bind(again);
        self.u.a.note("read(0, p, rest) until n bytes are in or the input ends");
        self.mov_ri(RAX, 0);
        self.mov_rr(RDX, R9);
        self.raw(&[0x0F, 0x05], "syscall");
        self.alu("test", RAX, RAX);
        self.jcc(LE, done);
        self.alu("add", RSI, RAX);
        self.alu("sub", R9, RAX);
        self.jcc(NE, again);
        self.u.a.bind(done);
        self.mov_rr(RAX, R8);
        self.alu("sub", RAX, R9);
        self.raw(&[0xC3], "ret");
    }

    fn rt_pages(&mut self) {
        let (pages, ok, go) = (self.u.rt_labels[RT_PAGES], self.u.a.label(".Lmapped"), self.u.a.label(".Lmap"));
        let (refuse, cell, budget) = (self.u.a.label(".Lrefuse"), self.u.mem_cell, self.u.mem);
        self.u.a.bind(pages);
        self.u.a.note("rdi = n; n <= 0 gives address 0 without asking the system");
        self.alu("test", RDI, RDI);
        self.jcc(G, go);
        self.u.a.bind(refuse);
        self.mov_ri(RAX, 0);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(go);
        self.u.a.note("the memory budget: refuse if what was handed out so far plus n would pass it");
        self.lea(RDX, cell);
        self.ld(RAX, RDX, 0);
        self.alu("add", RAX, RDI);
        self.jcc(B, refuse);
        self.mov_ri(RCX, budget);
        self.alu("cmp", RAX, RCX);
        self.jcc(A, refuse);
        self.u.a.note("mmap(0, n, read and write, private and anonymous, -1, 0); address 0 if refused");
        self.mov_rr(RSI, RDI);
        self.mov_ri(RDI, 0);
        self.mov_ri(RDX, 3);
        self.mov_ri(10, 0x22);
        self.mov_ri(R8, -1i64 as u64);
        self.mov_ri(R9, 0);
        self.mov_ri(RAX, 9);
        self.raw(&[0x0F, 0x05], "syscall");
        self.alu_i("cmp", true, RAX, -4095);
        self.jcc(B, ok);
        self.mov_ri(RAX, 0);
        self.raw(&[0xC3], "ret");
        self.u.a.bind(ok);
        self.u.a.note("count the n bytes, which rsi still holds, against the budget");
        self.lea(RDX, cell);
        self.enc(&[], true, &[0x01], RSI, Rm::M(RDX, 0), &[], "add [rdx], rsi".into());
        self.raw(&[0xC3], "ret");
    }

    fn rt_trap(&mut self) {
        let trap = self.u.trap;
        self.u.a.bind(trap);
        self.u.a.note("rsi = the start of the trap line, rdx = its length, rbp = the frame that trapped");
        self.write_err();
        // walk the frames: each holds its caller's frame at 0 and the address it returns to at 8;
        // rbx is the frame, r9 counts the callers printed, r10 walks the table of call sites
        let a = &mut self.u.a;
        let (frame, scan, found, named) =
            (a.label(".Lframe"), a.label(".Lscan"), a.label(".Lfound"), a.label(".Lnamed"));
        let (more, end, close, last) = (a.label(".Lmore"), a.label(".Lend"), a.label(".Lclose"), a.label(".Llast"));
        let (table, pieces) = (self.u.table, self.u.pieces);
        self.mov_rr(RBX, RBP);
        self.mov_ri(R9, 0);
        self.u.a.bind(frame);
        self.ld(RAX, RBX, 8);
        self.lea(R10, table);
        self.u.a.bind(scan);
        self.ld(RCX, R10, 0);
        self.alu("test", RCX, RCX);
        self.jcc(E, end);
        self.alu("cmp", RCX, RAX);
        self.jcc(E, found);
        self.alu_i("add", true, R10, 24);
        self.jmp(scan);
        self.u.a.bind(found);
        self.alu("test", R9, R9);
        self.jcc(NE, named);
        self.lea(RSI, pieces[0]);
        self.mov_ri(RDX, 6);
        self.write_err();
        self.u.a.bind(named);
        self.alu_i("cmp", true, R9, 16);
        self.jcc(E, more);
        self.ld(RSI, R10, 8);
        self.ld(RDX, R10, 16);
        self.write_err();
        self.alu_i("add", true, R9, 1);
        self.ld(RBX, RBX, 0);
        self.jmp(frame);
        self.u.a.bind(more);
        self.lea(RSI, pieces[1]);
        self.mov_ri(RDX, 4);
        self.write_err();
        self.jmp(close);
        self.u.a.bind(end);
        self.alu("test", R9, R9);
        self.jcc(E, last);
        self.u.a.bind(close);
        self.lea(RSI, pieces[2]);
        self.mov_ri(RDX, 1);
        self.write_err();
        self.u.a.bind(last);
        self.lea(RSI, pieces[3]);
        self.mov_ri(RDX, 2);
        self.write_err();
        self.mov_ri(RDI, 70);
        self.mov_ri(RAX, 231);
        self.raw(&[0x0F, 0x05], "syscall");
    }

    /// write(2, rsi, rdx). The system call keeps every register but rax, rcx and r11.
    fn write_err(&mut self) {
        self.mov_ri(RDI, 2);
        self.mov_ri(RAX, 1);
        self.raw(&[0x0F, 0x05], "syscall");
    }

    fn epilogue(&mut self) {
        self.mov_rr(RSP, RBP);
        self.raw(&[0x5D], "pop rbp");
    }

    fn func(&mut self, i: usize) -> Result<(), BuildErr> {
        let p = self.u.p;
        let f = &p.fns[i];
        let bs = f.blocks.as_ref().unwrap();
        self.u.a.bind(self.u.fn_labels[i]);
        self.blocks = bs.iter().map(|b| self.u.a.label(format!(".L{}", b.label))).collect();
        self.traps.clear();
        let slots = bs.iter().map(|b| b.nslots).max().unwrap_or(0) as u64;
        self.raw(&[0x55], "push rbp");
        self.mov_rr(RBP, RSP);
        if slots > 0 {
            self.alu_i("sub", true, RSP, align_up(8 * slots, 16) as i32);
        }
        for (k, (t, loc)) in f.fnty.params.iter().zip(classify(&f.fnty.params, 6, 8)).enumerate() {
            match loc {
                Loc::Int(r) => self.mov_rr(RAX, ARG[r]),
                Loc::Flt(r) => self.from_xmm(*t == Ty::F64, RAX, r as u8),
                Loc::Stack(s) => self.ld(RAX, RBP, 16 + 8 * s as i32),
            }
            if !matches!(loc, Loc::Flt(_)) {
                self.norm(RAX, width(t));
            }
            self.st(RBP, Self::slot(k), RAX);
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
            self.lea(RSI, line);
            self.mov_ri(RDX, n as u64);
            let trap = self.u.trap;
            self.jmp(trap);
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
            for (_, a) in &moves {
                match a {
                    RV::Slot(s) => {
                        let d = Self::slot(*s);
                        self.enc(&[], false, &[0xFF], 6, Rm::M(RBP, d), &[], format!("push qword {}", mem(RBP, d)));
                    }
                    a => {
                        self.load(RAX, *a);
                        self.raw(&[0x50], "push rax");
                    }
                }
            }
            for (i, _) in moves.iter().rev() {
                let d = Self::slot(*i);
                self.enc(&[], false, &[0x8F], 0, Rm::M(RBP, d), &[], format!("pop qword {}", mem(RBP, d)));
            }
        } else {
            for (i, a) in &moves {
                self.load(RAX, *a);
                self.st(RBP, Self::slot(*i), RAX);
            }
        }
        if j.block != next {
            let l = self.blocks[j.block];
            self.jmp(l);
        }
    }

    /// Loads arguments into their registers. Stack arguments must already be pushed.
    fn reg_args(&mut self, ft: &FnTy, locs: &[Loc], args: &[RV]) {
        for ((t, loc), a) in ft.params.iter().zip(locs).zip(args) {
            if let Loc::Flt(r) = loc {
                self.fload(*t == Ty::F64, *r as u8, *a);
            }
        }
        for (loc, a) in locs.iter().zip(args) {
            if let Loc::Int(r) = loc {
                self.load(ARG[*r], *a);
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
        let locs = classify(&ft.params, 6, 8);
        let rets = classify(&ft.rets, 8, 8);
        if rets.iter().any(|l| matches!(l, Loc::Stack(_))) {
            return unsupported(&inst.path, inst.line, "a call returns at most 8 integer and 8 float values");
        }
        let on_stack: Vec<RV> =
            locs.iter().zip(args).filter(|(l, _)| matches!(l, Loc::Stack(_))).map(|(_, a)| *a).collect();
        let pad = on_stack.len() % 2;
        if pad == 1 {
            self.alu_i("sub", true, RSP, 8);
        }
        for a in on_stack.iter().rev() {
            self.load(RAX, *a);
            self.raw(&[0x50], "push rax");
        }
        if let Some(fp) = fp {
            self.load(R11, fp);
        }
        self.reg_args(ft, &locs, args);
        match direct {
            Some(l) => self.call_l(l),
            None => self.raw(&[0x41, 0xFF, 0xD3], "call r11"),
        }
        let back = self.u.site(&inst.path);
        self.u.a.mark(back);
        if !on_stack.is_empty() {
            self.alu_i("add", true, RSP, 8 * (on_stack.len() + pad) as i32);
        }
        if inst.outs.is_empty() {
            return Ok(());
        }
        for (k, loc) in rets.iter().enumerate() {
            if let Loc::Int(r) = loc {
                self.st(RBP, Self::slot(inst.outs[k]), RET[*r]);
            }
        }
        for (k, (t, loc)) in ft.rets.iter().zip(&rets).enumerate() {
            if let Loc::Flt(r) = loc {
                self.from_xmm(*t == Ty::F64, RAX, *r as u8);
                self.st(RBP, Self::slot(inst.outs[k]), RAX);
            }
        }
        Ok(())
    }

    fn term(&mut self, f: &CFn, b: &CBlock, next: usize) -> Result<(), BuildErr> {
        match &b.term {
            CTerm::Br(j) => self.edge(j, next),
            CTerm::Cbr(c, yes, no) => {
                let other = self.u.a.label(".Lelse");
                self.load(RAX, *c);
                self.alu("test", RAX, RAX);
                self.jcc(E, other);
                self.edge(yes, usize::MAX);
                self.u.a.bind(other);
                self.edge(no, next);
            }
            CTerm::Switch(v, cases, default) => {
                self.load(RAX, *v);
                let mut arms = vec![];
                for (k, j) in cases {
                    let l = self.u.a.label(".Lwhen");
                    self.mov_ri(RCX, *k);
                    self.alu("cmp", RAX, RCX);
                    self.jcc(E, l);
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
                    if let Loc::Flt(r) = loc {
                        self.fload(*t == Ty::F64, *r as u8, *v);
                    }
                }
                for (loc, v) in locs.iter().zip(vs) {
                    if let Loc::Int(r) = loc {
                        self.load(RET[*r], *v);
                    }
                }
                self.epilogue();
                self.raw(&[0xC3], "ret");
            }
            CTerm::Tail(c, args) => {
                let ft = self.u.p.callee_fnty(*c);
                let locs = classify(&ft.params, 6, 8);
                if locs.iter().any(|l| matches!(l, Loc::Stack(_))) {
                    let msg = "a tail call passes at most 6 integer and 8 float arguments on amd64";
                    return unsupported(&b.term_path, b.term_line, msg);
                }
                self.reg_args(ft, &locs, args);
                self.epilogue();
                let l = self.u.callee(*c);
                self.jmp(l);
            }
            CTerm::Trap(code, msg) => {
                let (line, n) = self.u.trap_line(*code, msg, &b.term_path);
                self.lea(RSI, line);
                self.mov_ri(RDX, n as u64);
                let trap = self.u.trap;
                self.jmp(trap);
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ operations

    fn inst(&mut self, inst: &CInst) -> Result<(), BuildErr> {
        let o = &inst.outs;
        match &inst.op {
            COp::IBin(k, w, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                match k {
                    IB::Add => self.alu("add", RAX, RCX),
                    IB::Sub => self.alu("sub", RAX, RCX),
                    IB::And => self.alu("and", RAX, RCX),
                    IB::Or => self.alu("or", RAX, RCX),
                    IB::Xor => self.alu("xor", RAX, RCX),
                    IB::Mul => self.enc(&[], true, &[0x0F, 0xAF], RAX, Rm::R(RCX), &[], "imul rax, rcx".into()),
                    IB::Shl | IB::ShrU | IB::ShrS => {
                        // the count is taken modulo the width; x86 does that only for 32 and 64 bits
                        if matches!(k, IB::ShrS) {
                            self.sext(RAX, *w);
                        }
                        self.alu_i("and", true, RCX, *w as i32 - 1);
                        let (ext, name) = match k {
                            IB::Shl => (4, "shl"),
                            IB::ShrU => (5, "shr"),
                            _ => (7, "sar"),
                        };
                        self.enc(&[], true, &[0xD3], ext, Rm::R(RAX), &[], format!("{} rax, cl", name));
                    }
                }
                self.norm(RAX, *w);
                self.put(o, 0, RAX);
            }
            COp::BBin(k, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                self.alu(
                    match k {
                        IB::And => "and",
                        IB::Or => "or",
                        _ => "xor",
                    },
                    RAX,
                    RCX,
                );
                self.put(o, 0, RAX);
            }
            COp::Ovf(k, w, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                let signed = matches!(k, Ov::AddS | Ov::SubS | Ov::MulS);
                if *w < 64 {
                    // compute in 64 bits, where nothing overflows; the result overflowed its type
                    // exactly when extending its low bits does not give it back
                    if signed {
                        self.sext(RAX, *w);
                        self.sext(RCX, *w);
                    }
                    match k {
                        Ov::AddS | Ov::AddU => self.alu("add", RAX, RCX),
                        Ov::SubS | Ov::SubU => self.alu("sub", RAX, RCX),
                        _ => self.enc(&[], true, &[0x0F, 0xAF], RAX, Rm::R(RCX), &[], "imul rax, rcx".into()),
                    }
                    self.mov_rr(RDX, RAX);
                    if signed {
                        self.sext(RDX, *w);
                    } else {
                        self.norm(RDX, *w);
                    }
                    self.alu("cmp", RAX, RDX);
                    self.setcc(NE, RCX);
                    self.norm(RAX, *w);
                } else {
                    match k {
                        Ov::AddS | Ov::AddU => self.alu("add", RAX, RCX),
                        Ov::SubS | Ov::SubU => self.alu("sub", RAX, RCX),
                        Ov::MulS => self.enc(&[], true, &[0x0F, 0xAF], RAX, Rm::R(RCX), &[], "imul rax, rcx".into()),
                        Ov::MulU => self.enc(&[], true, &[0xF7], 4, Rm::R(RCX), &[], "mul rcx".into()),
                    }
                    self.setcc(if signed { O } else { B }, RCX);
                }
                self.put(o, 0, RAX);
                self.put(o, 1, RCX);
            }
            COp::Div(k, w, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                let zero = self.trap_to(1, "division by zero", &inst.path);
                self.alu("test", RCX, RCX);
                self.jcc(E, zero);
                match k {
                    Dv::DivU | Dv::RemU => {
                        self.raw(&[0x31, 0xD2], "xor edx, edx");
                        self.enc(&[], true, &[0xF7], 6, Rm::R(RCX), &[], "div rcx".into());
                        if matches!(k, Dv::RemU) {
                            self.mov_rr(RAX, RDX);
                        }
                    }
                    Dv::DivS => {
                        self.sext(RAX, *w);
                        self.sext(RCX, *w);
                        let go = self.u.a.label(".Ldiv");
                        let over = self.trap_to(1, "signed division overflow", &inst.path);
                        self.alu_i("cmp", true, RCX, -1);
                        self.jcc(NE, go);
                        self.mov_ri(RDX, (-1i64 << (*w - 1)) as u64);
                        self.alu("cmp", RAX, RDX);
                        self.jcc(E, over);
                        self.u.a.bind(go);
                        self.raw(&[0x48, 0x99], "cqo");
                        self.enc(&[], true, &[0xF7], 7, Rm::R(RCX), &[], "idiv rcx".into());
                    }
                    Dv::RemS => {
                        // the remainder by -1 is 0, and idiv must not see MIN / -1
                        self.sext(RAX, *w);
                        self.sext(RCX, *w);
                        let (go, done) = (self.u.a.label(".Lrem"), self.u.a.label(".Lrem_done"));
                        self.alu_i("cmp", true, RCX, -1);
                        self.jcc(NE, go);
                        self.raw(&[0x31, 0xC0], "xor eax, eax");
                        self.jmp(done);
                        self.u.a.bind(go);
                        self.raw(&[0x48, 0x99], "cqo");
                        self.enc(&[], true, &[0xF7], 7, Rm::R(RCX), &[], "idiv rcx".into());
                        self.mov_rr(RAX, RDX);
                        self.u.a.bind(done);
                    }
                }
                self.norm(RAX, *w);
                self.put(o, 0, RAX);
            }
            COp::Cmp(k, w, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                if matches!(k, Cm::LtS | Cm::LeS | Cm::GtS | Cm::GeS) {
                    self.sext(RAX, *w);
                    self.sext(RCX, *w);
                }
                self.alu("cmp", RAX, RCX);
                let cc = match k {
                    Cm::Eq => E,
                    Cm::Ne => NE,
                    Cm::LtS => L,
                    Cm::LeS => LE,
                    Cm::GtS => G,
                    Cm::GeS => GE,
                    Cm::LtU => B,
                    Cm::LeU => BE,
                    Cm::GtU => A,
                    Cm::GeU => AE,
                };
                self.setcc(cc, RAX);
                self.put(o, 0, RAX);
            }
            COp::Sel(c, a, b) => {
                self.load(RAX, *a);
                self.load(RCX, *b);
                self.load(RDX, *c);
                self.alu("test", RDX, RDX);
                self.cmov(E, RAX, RCX);
                self.put(o, 0, RAX);
            }
            COp::FBin(k, d, a, b) => {
                let d = *d;
                self.fload(d, 0, *a);
                self.fload(d, 1, *b);
                match k {
                    FB::Add => self.fop(d, 0x58, "add", 0, 1),
                    FB::Sub => self.fop(d, 0x5C, "sub", 0, 1),
                    FB::Mul => self.fop(d, 0x59, "mul", 0, 1),
                    FB::Div => self.fop(d, 0x5E, "div", 0, 1),
                    FB::Min | FB::Max => {
                        // NaN if either is NaN, and -0 is below +0: neither is what minsd does
                        let max = matches!(k, FB::Max);
                        let a = &mut self.u.a;
                        let (nan, same, done) = (a.label(".Lnan"), a.label(".Lsame"), a.label(".Lpicked"));
                        self.from_xmm(d, RAX, 0);
                        self.from_xmm(d, RCX, 1);
                        self.ucomi(d, 0, 1);
                        self.jcc(P, nan);
                        self.jcc(E, same);
                        self.cmov(if max { B } else { AE }, RAX, RCX);
                        self.jmp(done);
                        self.u.a.bind(same);
                        self.alu(if max { "and" } else { "or" }, RAX, RCX);
                        self.jmp(done);
                        self.u.a.bind(nan);
                        self.mov_ri(RAX, if d { CANON_NAN64 } else { CANON_NAN32 as u64 });
                        self.u.a.bind(done);
                        self.put(o, 0, RAX);
                        return Ok(());
                    }
                }
                self.canon(d);
                self.put(o, 0, RAX);
            }
            COp::FUn(k, d, a) => {
                let sign = if *d { 1u64 << 63 } else { 1 << 31 };
                match k {
                    FU::Sqrt => {
                        self.fload(*d, 0, *a);
                        self.fop(*d, 0x51, "sqrt", 0, 0);
                        self.canon(*d);
                    }
                    FU::Neg => {
                        self.load(RAX, *a);
                        self.mov_ri(RCX, sign);
                        self.alu("xor", RAX, RCX);
                    }
                    FU::Abs => {
                        self.load(RAX, *a);
                        self.mov_ri(RCX, sign - 1);
                        self.alu("and", RAX, RCX);
                    }
                }
                self.put(o, 0, RAX);
            }
            COp::Fma(d, a, b, c) => {
                self.fload(*d, 0, *a);
                self.fload(*d, 1, *b);
                self.fload(*d, 2, *c);
                // xmm0 = xmm1 * xmm0 + xmm2, rounded once (FMA3)
                if *d {
                    self.raw(&[0xC4, 0xE2, 0xF1, 0xA9, 0xC2], "vfmadd213sd xmm0, xmm1, xmm2");
                } else {
                    self.raw(&[0xC4, 0xE2, 0x71, 0xA9, 0xC2], "vfmadd213ss xmm0, xmm1, xmm2");
                }
                self.canon(*d);
                self.put(o, 0, RAX);
            }
            COp::FCmp(k, d, a, b) => {
                self.fload(*d, 0, *a);
                self.fload(*d, 1, *b);
                match k {
                    // an unordered compare sets ZF, PF and CF together
                    FC::Eq | FC::Ne => {
                        self.ucomi(*d, 0, 1);
                        let (cc, pc, op) = if matches!(k, FC::Eq) { (E, NP, "and") } else { (NE, P, "or") };
                        self.setcc(cc, RAX);
                        self.setcc(pc, RCX);
                        self.alu(op, RAX, RCX);
                    }
                    FC::Lt | FC::Le => {
                        self.ucomi(*d, 1, 0);
                        self.setcc(if matches!(k, FC::Lt) { A } else { AE }, RAX);
                    }
                    FC::Gt | FC::Ge => {
                        self.ucomi(*d, 0, 1);
                        self.setcc(if matches!(k, FC::Gt) { A } else { AE }, RAX);
                    }
                }
                self.put(o, 0, RAX);
            }
            COp::Ext { signed, from, to, x } => {
                self.load(RAX, *x);
                if *signed {
                    self.sext(RAX, *from);
                    self.norm(RAX, *to);
                }
                self.put(o, 0, RAX);
            }
            COp::Trunc { to, x } => {
                self.load(RAX, *x);
                self.norm(RAX, *to);
                self.put(o, 0, RAX);
            }
            COp::ItoF { signed, from, to64, x } => {
                let d = *to64;
                let name = if d { "cvtsi2sd xmm0, rax" } else { "cvtsi2ss xmm0, rax" };
                let pre = if d { 0xF2 } else { 0xF3 };
                self.load(RAX, *x);
                if *signed {
                    self.sext(RAX, *from);
                    self.sse(pre, true, 0x2A, 0, RAX, name.into());
                } else if *from < 64 {
                    self.sse(pre, true, 0x2A, 0, RAX, name.into());
                } else {
                    // no unsigned convert: halve a value with the top bit set, keeping the bit
                    // shifted out as a sticky bit so the rounding is still exact, then double
                    let (big, done) = (self.u.a.label(".Lbig"), self.u.a.label(".Lconverted"));
                    self.alu("test", RAX, RAX);
                    self.jcc(S, big);
                    self.sse(pre, true, 0x2A, 0, RAX, name.into());
                    self.jmp(done);
                    self.u.a.bind(big);
                    self.mov_rr(RCX, RAX);
                    self.raw(&[0x48, 0xD1, 0xE8], "shr rax, 1");
                    self.alu_i("and", true, RCX, 1);
                    self.alu("or", RAX, RCX);
                    self.sse(pre, true, 0x2A, 0, RAX, name.into());
                    self.fop(d, 0x58, "add", 0, 0);
                    self.u.a.bind(done);
                }
                self.from_xmm(d, RAX, 0);
                self.put(o, 0, RAX);
            }
            COp::FtoI { signed, from64, to, x } => {
                self.fload(*from64, 0, *x);
                if !*from64 {
                    self.sse(0xF3, false, 0x5A, 0, 0, "cvtss2sd xmm0, xmm0".into());
                }
                let nan = self.trap_to(3, "float to integer conversion of NaN", &inst.path);
                let range = self.trap_to(3, "float to integer conversion out of range", &inst.path);
                self.ucomi(true, 0, 0);
                self.jcc(P, nan);
                // truncation keeps a value whose fraction alone is out of range, so the low bound
                // is the last integer below the type, compared strictly
                let w = *to as i32;
                let (lo, strict, hi) = match (*signed, w) {
                    (true, 64) => (-(2f64.powi(63)), false, 2f64.powi(63)),
                    (true, _) => (-(2f64.powi(w - 1)) - 1.0, true, 2f64.powi(w - 1)),
                    (false, _) => (-1.0, true, 2f64.powi(w)),
                };
                self.mov_ri(RAX, lo.to_bits());
                self.to_xmm(true, 1, RAX);
                self.ucomi(true, 0, 1);
                self.jcc(if strict { BE } else { B }, range);
                self.mov_ri(RAX, hi.to_bits());
                self.to_xmm(true, 1, RAX);
                self.ucomi(true, 0, 1);
                self.jcc(AE, range);
                if !*signed && w == 64 {
                    let (big, done) = (self.u.a.label(".Lbig"), self.u.a.label(".Lconverted"));
                    self.mov_ri(RAX, 2f64.powi(63).to_bits());
                    self.to_xmm(true, 1, RAX);
                    self.ucomi(true, 0, 1);
                    self.jcc(AE, big);
                    self.sse(0xF2, true, 0x2C, RAX, 0, "cvttsd2si rax, xmm0".into());
                    self.jmp(done);
                    self.u.a.bind(big);
                    self.fop(true, 0x5C, "sub", 0, 1);
                    self.sse(0xF2, true, 0x2C, RAX, 0, "cvttsd2si rax, xmm0".into());
                    self.mov_ri(RCX, 1 << 63);
                    self.alu("xor", RAX, RCX);
                    self.u.a.bind(done);
                } else {
                    self.sse(0xF2, true, 0x2C, RAX, 0, "cvttsd2si rax, xmm0".into());
                }
                self.norm(RAX, *to);
                self.put(o, 0, RAX);
            }
            COp::Fext(x) => {
                self.fload(false, 0, *x);
                self.sse(0xF3, false, 0x5A, 0, 0, "cvtss2sd xmm0, xmm0".into());
                self.canon(true);
                self.put(o, 0, RAX);
            }
            COp::Ftrunc(x) => {
                self.fload(true, 0, *x);
                self.sse(0xF2, false, 0x5A, 0, 0, "cvtsd2ss xmm0, xmm0".into());
                self.canon(false);
                self.put(o, 0, RAX);
            }
            COp::Bitcast { x, .. } | COp::Mov(x) | COp::PtrToInt(x) | COp::IntToPtr(x) => {
                self.load(RAX, *x);
                self.put(o, 0, RAX);
            }
            COp::Load(t, p) => {
                self.load(RCX, *p);
                match t.size().unwrap() {
                    1 => self.enc(&[], false, &[0x0F, 0xB6], RAX, Rm::M(RCX, 0), &[], "movzx eax, byte [rcx]".into()),
                    2 => self.enc(&[], false, &[0x0F, 0xB7], RAX, Rm::M(RCX, 0), &[], "movzx eax, word [rcx]".into()),
                    4 => self.enc(&[], false, &[0x8B], RAX, Rm::M(RCX, 0), &[], "mov eax, [rcx]".into()),
                    _ => self.ld(RAX, RCX, 0),
                }
                self.put(o, 0, RAX);
            }
            COp::Store(t, p, v) => {
                self.load(RCX, *p);
                self.load(RAX, *v);
                match t.size().unwrap() {
                    1 => self.enc(&[], false, &[0x88], RAX, Rm::M(RCX, 0), &[], "mov [rcx], al".into()),
                    2 => self.enc(&[0x66], false, &[0x89], RAX, Rm::M(RCX, 0), &[], "mov [rcx], ax".into()),
                    4 => self.enc(&[], false, &[0x89], RAX, Rm::M(RCX, 0), &[], "mov [rcx], eax".into()),
                    _ => self.st(RCX, 0, RAX),
                }
            }
            COp::Copy(p, q, n) => {
                // memmove: copy backwards when the destination starts inside the source
                let (fwd, done) = (self.u.a.label(".Lforward"), self.u.a.label(".Lcopied"));
                self.load(RDI, *p);
                self.load(RSI, *q);
                self.load(RCX, *n);
                self.mov_rr(RAX, RDI);
                self.alu("sub", RAX, RSI);
                self.alu("cmp", RAX, RCX);
                self.jcc(AE, fwd);
                self.alu("add", RDI, RCX);
                self.alu_i("sub", true, RDI, 1);
                self.alu("add", RSI, RCX);
                self.alu_i("sub", true, RSI, 1);
                self.raw(&[0xFD], "std");
                self.raw(&[0xF3, 0xA4], "rep movsb");
                self.raw(&[0xFC], "cld");
                self.jmp(done);
                self.u.a.bind(fwd);
                self.raw(&[0xF3, 0xA4], "rep movsb");
                self.u.a.bind(done);
            }
            COp::Fill(p, v, n) => {
                self.load(RDI, *p);
                self.load(RAX, *v);
                self.load(RCX, *n);
                self.raw(&[0xF3, 0xAA], "rep stosb");
            }
            COp::PtrAdd(p, n) => {
                self.load(RAX, *p);
                self.load(RCX, *n);
                self.alu("add", RAX, RCX);
                self.put(o, 0, RAX);
            }
            COp::Stack(size, align) => {
                if *size > STACK_MAX {
                    return unsupported(&inst.path, inst.line, format!("(stack takes at most {} bytes", STACK_MAX));
                }
                // a fresh zero-filled slot each time the instruction runs, freed with the frame
                let bytes = align_up((*size).max(1), 16);
                self.alu_i("sub", true, RSP, bytes as i32);
                if *align > 16 {
                    self.alu_i("and", true, RSP, -(*align as i32));
                }
                self.mov_rr(RDI, RSP);
                self.raw(&[0x31, 0xC0], "xor eax, eax");
                self.mov_ri(RCX, bytes);
                self.raw(&[0xF3, 0xAA], "rep stosb");
                self.put(o, 0, RSP);
            }
            COp::Addr(d) => {
                let l = self.u.data_labels[*d];
                self.lea(RAX, l);
                self.put(o, 0, RAX);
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
