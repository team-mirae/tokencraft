;; tokencraft build (target arm64) (module @demo.milestone)
_start:
  ;; the process starts here: call @main, then exit with its result
  400100  79 00 00 94                     bl demo.milestone.main
  400104  c8 0b 80 d2                     movz x8, #0x5e
  400108  01 00 00 d4                     svc #0
demo.milestone.fact:
  40010c  fd 7b bf a9                     stp x29, x30, [sp, #-16]!
  400110  fd 03 00 91                     mov x29, sp
  400114  ff c3 00 d1                     sub sp, sp, #48
  400118  e9 03 00 aa                     mov x9, x0
  40011c  a9 83 1f f8                     stur x9, [x29, #-8]
.Lentry:
  ;; @demo.milestone/@fact/^entry/0
  400120  29 00 80 d2                     movz x9, #0x1
  400124  a9 03 1f f8                     stur x9, [x29, #-16]
.Lloop:
  ;; @demo.milestone/@fact/^loop/0
  400128  a9 83 5f f8                     ldur x9, [x29, #-8]
  40012c  2a 00 80 d2                     movz x10, #0x1
  400130  3f 01 0a eb                     cmp x9, x10
  400134  e9 87 9f 9a                     cset x9, ls
  400138  a9 83 1e f8                     stur x9, [x29, #-24]
  ;; @demo.milestone/@fact/^loop/1
  40013c  a9 83 5e f8                     ldur x9, [x29, #-24]
  400140  89 00 00 b4                     cbz x9, .Lelse
  400144  a9 03 5f f8                     ldur x9, [x29, #-16]
  400148  a9 83 1f f8                     stur x9, [x29, #-8]
  40014c  0e 00 00 14                     b .Lexit
.Lelse:
.Lstep:
  ;; @demo.milestone/@fact/^step/0
  400150  a9 03 5f f8                     ldur x9, [x29, #-16]
  400154  aa 83 5f f8                     ldur x10, [x29, #-8]
  400158  29 7d 0a 9b                     mul x9, x9, x10
  40015c  a9 83 1e f8                     stur x9, [x29, #-24]
  ;; @demo.milestone/@fact/^step/1
  400160  a9 83 5f f8                     ldur x9, [x29, #-8]
  400164  2a 00 80 d2                     movz x10, #0x1
  400168  29 01 0a cb                     sub x9, x9, x10
  40016c  a9 03 1e f8                     stur x9, [x29, #-32]
  ;; @demo.milestone/@fact/^step/2
  400170  a9 03 5e f8                     ldur x9, [x29, #-32]
  400174  a9 83 1f f8                     stur x9, [x29, #-8]
  400178  a9 83 5e f8                     ldur x9, [x29, #-24]
  40017c  a9 03 1f f8                     stur x9, [x29, #-16]
  400180  ea ff ff 17                     b .Lloop
.Lexit:
  ;; @demo.milestone/@fact/^exit/0
  400184  a0 83 5f f8                     ldur x0, [x29, #-8]
  400188  bf 03 00 91                     mov sp, x29
  40018c  fd 7b c1 a8                     ldp x29, x30, [sp], #16
  400190  c0 03 5f d6                     ret
demo.milestone.put_u64:
  400194  fd 7b bf a9                     stp x29, x30, [sp, #-16]!
  400198  fd 03 00 91                     mov x29, sp
  40019c  ff 83 01 d1                     sub sp, sp, #96
  4001a0  e9 03 00 aa                     mov x9, x0
  4001a4  a9 83 1f f8                     stur x9, [x29, #-8]
.Lentry:
  ;; @demo.milestone/@put_u64/^entry/0
  4001a8  09 04 80 d2                     movz x9, #0x20
  4001ac  ff 63 29 cb                     sub sp, sp, x9
  4001b0  ea 03 00 91                     mov x10, sp
  4001b4  4b 00 80 d2                     movz x11, #0x2
.Lzero:
  4001b8  5f 7d 81 a8                     stp xzr, xzr, [x10], #16
  4001bc  6b 05 00 d1                     sub x11, x11, #1
  4001c0  cb ff ff b5                     cbnz x11, .Lzero
  4001c4  e9 03 00 91                     mov x9, sp
  4001c8  a9 03 1f f8                     stur x9, [x29, #-16]
  ;; @demo.milestone/@put_u64/^entry/1
  4001cc  a9 03 5f f8                     ldur x9, [x29, #-16]
  4001d0  0a 03 80 d2                     movz x10, #0x18
  4001d4  29 01 0a 8b                     add x9, x9, x10
  4001d8  a9 83 1e f8                     stur x9, [x29, #-24]
  ;; @demo.milestone/@put_u64/^entry/2
  4001dc  a9 83 5e f8                     ldur x9, [x29, #-24]
  4001e0  a9 03 1f f8                     stur x9, [x29, #-16]
.Ldigit:
  ;; @demo.milestone/@put_u64/^digit/0
  4001e4  a9 83 5f f8                     ldur x9, [x29, #-8]
  4001e8  4a 01 80 d2                     movz x10, #0xa
  4001ec  ca 06 00 b4                     cbz x10, .Ltrap
  4001f0  29 09 ca 9a                     udiv x9, x9, x10
  4001f4  a9 03 1e f8                     stur x9, [x29, #-32]
  ;; @demo.milestone/@put_u64/^digit/1
  4001f8  a9 83 5f f8                     ldur x9, [x29, #-8]
  4001fc  4a 01 80 d2                     movz x10, #0xa
  400200  aa 06 00 b4                     cbz x10, .Ltrap
  400204  2b 09 ca 9a                     udiv x11, x9, x10
  400208  69 a5 0a 9b                     msub x9, x11, x10, x9
  40020c  a9 83 1d f8                     stur x9, [x29, #-40]
  ;; @demo.milestone/@put_u64/^digit/2
  400210  a9 83 5d f8                     ldur x9, [x29, #-40]
  400214  0a 06 80 d2                     movz x10, #0x30
  400218  29 01 0a 8b                     add x9, x9, x10
  40021c  a9 03 1d f8                     stur x9, [x29, #-48]
  ;; @demo.milestone/@put_u64/^digit/3
  400220  a9 03 5d f8                     ldur x9, [x29, #-48]
  400224  29 1d 40 92                     and x9, x9, #0xff
  400228  a9 83 1c f8                     stur x9, [x29, #-56]
  ;; @demo.milestone/@put_u64/^digit/4
  40022c  a9 03 5f f8                     ldur x9, [x29, #-16]
  400230  0a 00 80 92                     movn x10, #0x0
  400234  29 01 0a 8b                     add x9, x9, x10
  400238  a9 03 1c f8                     stur x9, [x29, #-64]
  ;; @demo.milestone/@put_u64/^digit/5
  40023c  aa 03 5c f8                     ldur x10, [x29, #-64]
  400240  a9 83 5c f8                     ldur x9, [x29, #-56]
  400244  49 01 00 39                     strb w9, [x10]
  ;; @demo.milestone/@put_u64/^digit/6
  400248  a9 03 5e f8                     ldur x9, [x29, #-32]
  40024c  0a 00 80 d2                     movz x10, #0x0
  400250  3f 01 0a eb                     cmp x9, x10
  400254  e9 07 9f 9a                     cset x9, ne
  400258  a9 83 1b f8                     stur x9, [x29, #-72]
  ;; @demo.milestone/@put_u64/^digit/7
  40025c  a9 83 5b f8                     ldur x9, [x29, #-72]
  400260  c9 00 00 b4                     cbz x9, .Lelse
  400264  a9 03 5e f8                     ldur x9, [x29, #-32]
  400268  a9 83 1f f8                     stur x9, [x29, #-8]
  40026c  a9 03 5c f8                     ldur x9, [x29, #-64]
  400270  a9 03 1f f8                     stur x9, [x29, #-16]
  400274  dc ff ff 17                     b .Ldigit
.Lelse:
  400278  a9 03 5c f8                     ldur x9, [x29, #-64]
  40027c  a9 83 1f f8                     stur x9, [x29, #-8]
  400280  a9 83 5e f8                     ldur x9, [x29, #-24]
  400284  a9 03 1f f8                     stur x9, [x29, #-16]
.Lemit:
  ;; @demo.milestone/@put_u64/^emit/0
  400288  a9 83 5f f8                     ldur x9, [x29, #-8]
  40028c  a9 83 1e f8                     stur x9, [x29, #-24]
  ;; @demo.milestone/@put_u64/^emit/1
  400290  a9 03 5f f8                     ldur x9, [x29, #-16]
  400294  a9 03 1e f8                     stur x9, [x29, #-32]
  ;; @demo.milestone/@put_u64/^emit/2
  400298  a9 03 5e f8                     ldur x9, [x29, #-32]
  40029c  aa 83 5e f8                     ldur x10, [x29, #-24]
  4002a0  29 01 0a cb                     sub x9, x9, x10
  4002a4  a9 83 1d f8                     stur x9, [x29, #-40]
  ;; @demo.milestone/@put_u64/^emit/3
  4002a8  20 00 80 d2                     movz x0, #0x1
  4002ac  a1 83 5f f8                     ldur x1, [x29, #-8]
  4002b0  a2 83 5d f8                     ldur x2, [x29, #-40]
  4002b4  3f 00 00 94                     bl rt.write
  ;; @demo.milestone/@put_u64/^emit/4
  4002b8  bf 03 00 91                     mov sp, x29
  4002bc  fd 7b c1 a8                     ldp x29, x30, [sp], #16
  4002c0  c0 03 5f d6                     ret
.Ltrap:
  4002c4  01 00 00 90                     adrp x1, .trap_line_4
  4002c8  21 64 16 91                     add x1, x1, :lo12:.trap_line_4
  4002cc  22 08 80 d2                     movz x2, #0x41
  4002d0  53 00 00 14                     b tokencraft_rt_trap
.Ltrap:
  4002d4  01 00 00 90                     adrp x1, .trap_line_5
  4002d8  21 68 17 91                     add x1, x1, :lo12:.trap_line_5
  4002dc  22 08 80 d2                     movz x2, #0x41
  4002e0  4f 00 00 14                     b tokencraft_rt_trap
demo.milestone.main:
  4002e4  fd 7b bf a9                     stp x29, x30, [sp, #-16]!
  4002e8  fd 03 00 91                     mov x29, sp
  4002ec  ff 03 01 d1                     sub sp, sp, #64
.Lentry:
  ;; @demo.milestone/@main/^entry/0
  4002f0  89 00 00 90                     adrp x9, demo.milestone.last
  4002f4  29 81 1b 91                     add x9, x9, :lo12:demo.milestone.last
  4002f8  a9 83 1f f8                     stur x9, [x29, #-8]
  ;; @demo.milestone/@main/^entry/1
  4002fc  aa 83 5f f8                     ldur x10, [x29, #-8]
  400300  49 01 40 f9                     ldr x9, [x10]
  400304  a9 03 1f f8                     stur x9, [x29, #-16]
  ;; @demo.milestone/@main/^entry/2
  400308  29 00 80 d2                     movz x9, #0x1
  40030c  a9 83 1f f8                     stur x9, [x29, #-8]
.Lline:
  ;; @demo.milestone/@main/^line/0
  400310  a9 83 5f f8                     ldur x9, [x29, #-8]
  400314  aa 03 5f f8                     ldur x10, [x29, #-16]
  400318  3f 01 0a eb                     cmp x9, x10
  40031c  e9 97 9f 9a                     cset x9, hi
  400320  a9 83 1e f8                     stur x9, [x29, #-24]
  ;; @demo.milestone/@main/^line/1
  400324  a9 83 5e f8                     ldur x9, [x29, #-24]
  400328  49 00 00 b4                     cbz x9, .Lelse
  40032c  1d 00 00 14                     b .Ldone
.Lelse:
.Lprint:
  ;; @demo.milestone/@main/^print/0
  400330  a0 83 5f f8                     ldur x0, [x29, #-8]
  400334  76 ff ff 97                     bl demo.milestone.fact
  400338  a0 83 1e f8                     stur x0, [x29, #-24]
  ;; @demo.milestone/@main/^print/1
  40033c  a0 83 5f f8                     ldur x0, [x29, #-8]
  400340  95 ff ff 97                     bl demo.milestone.put_u64
  ;; @demo.milestone/@main/^print/2
  400344  89 00 00 90                     adrp x9, demo.milestone.bang
  400348  29 a1 1b 91                     add x9, x9, :lo12:demo.milestone.bang
  40034c  a9 03 1e f8                     stur x9, [x29, #-32]
  ;; @demo.milestone/@main/^print/3
  400350  20 00 80 d2                     movz x0, #0x1
  400354  a1 03 5e f8                     ldur x1, [x29, #-32]
  400358  82 00 80 d2                     movz x2, #0x4
  40035c  15 00 00 94                     bl rt.write
  ;; @demo.milestone/@main/^print/4
  400360  a0 83 5e f8                     ldur x0, [x29, #-24]
  400364  8c ff ff 97                     bl demo.milestone.put_u64
  ;; @demo.milestone/@main/^print/5
  400368  89 00 00 90                     adrp x9, demo.milestone.newline
  40036c  29 b1 1b 91                     add x9, x9, :lo12:demo.milestone.newline
  400370  a9 83 1d f8                     stur x9, [x29, #-40]
  ;; @demo.milestone/@main/^print/6
  400374  20 00 80 d2                     movz x0, #0x1
  400378  a1 83 5d f8                     ldur x1, [x29, #-40]
  40037c  22 00 80 d2                     movz x2, #0x1
  400380  0c 00 00 94                     bl rt.write
  ;; @demo.milestone/@main/^print/7
  400384  a9 83 5f f8                     ldur x9, [x29, #-8]
  400388  2a 00 80 d2                     movz x10, #0x1
  40038c  29 01 0a 8b                     add x9, x9, x10
  400390  a9 03 1d f8                     stur x9, [x29, #-48]
  ;; @demo.milestone/@main/^print/8
  400394  a9 03 5d f8                     ldur x9, [x29, #-48]
  400398  a9 83 1f f8                     stur x9, [x29, #-8]
  40039c  dd ff ff 17                     b .Lline
.Ldone:
  ;; @demo.milestone/@main/^done/0
  4003a0  00 00 80 d2                     movz x0, #0x0
  4003a4  bf 03 00 91                     mov sp, x29
  4003a8  fd 7b c1 a8                     ldp x29, x30, [sp], #16
  4003ac  c0 03 5f d6                     ret
rt.write:
  ;; w0 = fd, x1 = p, x2 = n; the checks run in order: fd, n < 0, n = 0
  4003b0  1f 04 00 71                     cmp w0, #1
  4003b4  a0 00 00 54                     b.eq .Lfd_ok
  4003b8  1f 08 00 71                     cmp w0, #2
  4003bc  60 00 00 54                     b.eq .Lfd_ok
  4003c0  00 01 80 92                     movn x0, #0x8
  4003c4  c0 03 5f d6                     ret
.Lfd_ok:
  4003c8  5f 00 00 f1                     cmp x2, #0
  4003cc  6a 00 00 54                     b.ge .Lnot_negative
  4003d0  a0 02 80 92                     movn x0, #0x15
  4003d4  c0 03 5f d6                     ret
.Lnot_negative:
  4003d8  61 00 00 54                     b.ne .Lgo
  4003dc  00 00 80 d2                     movz x0, #0x0
  4003e0  c0 03 5f d6                     ret
.Lgo:
  4003e4  e9 03 00 aa                     mov x9, x0
  4003e8  ea 03 02 aa                     mov x10, x2
  4003ec  eb 03 02 aa                     mov x11, x2
.Lagain:
  ;; write(fd, p, rest) until every byte is out
  4003f0  e0 03 09 aa                     mov x0, x9
  4003f4  e2 03 0b aa                     mov x2, x11
  4003f8  08 08 80 d2                     movz x8, #0x40
  4003fc  01 00 00 d4                     svc #0
  400400  1f 00 00 f1                     cmp x0, #0
  400404  ad 00 00 54                     b.le .Ldone
  400408  21 00 00 8b                     add x1, x1, x0
  40040c  6b 01 00 eb                     subs x11, x11, x0
  400410  01 ff ff 54                     b.ne .Lagain
  400414  e0 03 0a aa                     mov x0, x10
.Ldone:
  400418  c0 03 5f d6                     ret
tokencraft_rt_trap:
  ;; x1 = the start of the trap line, x2 = its length, x29 = the frame that trapped
  40041c  40 00 80 d2                     movz x0, #0x2
  400420  08 08 80 d2                     movz x8, #0x40
  400424  01 00 00 d4                     svc #0
  400428  f3 03 1d aa                     mov x19, x29
  40042c  14 00 80 d2                     movz x20, #0x0
.Lframe:
  400430  69 06 40 f9                     ldr x9, [x19, #8]
  400434  15 00 00 90                     adrp x21, tokencraft_rt_sites
  400438  b5 d2 13 91                     add x21, x21, :lo12:tokencraft_rt_sites
.Lscan:
  40043c  aa 02 40 f9                     ldr x10, [x21, #0]
  400440  aa 03 00 b4                     cbz x10, .Lend
  400444  5f 01 09 eb                     cmp x10, x9
  400448  60 00 00 54                     b.eq .Lfound
  40044c  b5 62 00 91                     add x21, x21, #24
  400450  fb ff ff 17                     b .Lscan
.Lfound:
  400454  f4 00 00 b5                     cbnz x20, .Lnamed
  400458  01 00 00 90                     adrp x1, .piece_0
  40045c  21 30 16 91                     add x1, x1, :lo12:.piece_0
  400460  c2 00 80 d2                     movz x2, #0x6
  400464  40 00 80 d2                     movz x0, #0x2
  400468  08 08 80 d2                     movz x8, #0x40
  40046c  01 00 00 d4                     svc #0
.Lnamed:
  400470  9f 42 00 f1                     cmp x20, #16
  400474  20 01 00 54                     b.eq .Lmore
  400478  a1 06 40 f9                     ldr x1, [x21, #8]
  40047c  a2 0a 40 f9                     ldr x2, [x21, #16]
  400480  40 00 80 d2                     movz x0, #0x2
  400484  08 08 80 d2                     movz x8, #0x40
  400488  01 00 00 d4                     svc #0
  40048c  94 06 00 91                     add x20, x20, #1
  400490  73 02 40 f9                     ldr x19, [x19, #0]
  400494  e7 ff ff 17                     b .Lframe
.Lmore:
  400498  01 00 00 90                     adrp x1, .piece_1
  40049c  21 48 16 91                     add x1, x1, :lo12:.piece_1
  4004a0  82 00 80 d2                     movz x2, #0x4
  4004a4  40 00 80 d2                     movz x0, #0x2
  4004a8  08 08 80 d2                     movz x8, #0x40
  4004ac  01 00 00 d4                     svc #0
  4004b0  02 00 00 14                     b .Lclose
.Lend:
  4004b4  f4 00 00 b4                     cbz x20, .Llast
.Lclose:
  4004b8  01 00 00 90                     adrp x1, .piece_2
  4004bc  21 58 16 91                     add x1, x1, :lo12:.piece_2
  4004c0  22 00 80 d2                     movz x2, #0x1
  4004c4  40 00 80 d2                     movz x0, #0x2
  4004c8  08 08 80 d2                     movz x8, #0x40
  4004cc  01 00 00 d4                     svc #0
.Llast:
  4004d0  01 00 00 90                     adrp x1, .piece_3
  4004d4  21 5c 16 91                     add x1, x1, :lo12:.piece_3
  4004d8  42 00 80 d2                     movz x2, #0x2
  4004dc  40 00 80 d2                     movz x0, #0x2
  4004e0  08 08 80 d2                     movz x8, #0x40
  4004e4  01 00 00 d4                     svc #0
  4004e8  c0 08 80 d2                     movz x0, #0x46
  4004ec  c8 0b 80 d2                     movz x8, #0x5e
  4004f0  01 00 00 d4                     svc #0
tokencraft_rt_sites:
  ;; one row per call: the address it returns to, then its path and the path's length
  4004f4  (word 0x4002b8)
  4004fc  (word 0x40061b)
  400504  (word 0x21)
  40050c  (word 0x400338)
  400514  (word 0x40063c)
  40051c  (word 0x1f)
  400524  (word 0x400344)
  40052c  (word 0x40065b)
  400534  (word 0x1f)
  40053c  (word 0x400360)
  400544  (word 0x40067a)
  40054c  (word 0x1f)
  400554  (word 0x400368)
  40055c  (word 0x400699)
  400564  (word 0x1f)
  40056c  (word 0x400384)
  400574  (word 0x4006b8)
  40057c  (word 0x1f)
  400584  (word 0x0)
.piece_0:
  40058c  (bytes " (from")
.piece_1:
  400592  (bytes " ...")
.piece_2:
  400596  (bytes ")")
.piece_3:
  400597  (bytes ")\n")
.trap_line_4:
  400599  (bytes "(trap 1 \"division by zero\" (at @demo.milestone/@put_u64/^digit/0)")
.trap_line_5:
  4005da  (bytes "(trap 1 \"division by zero\" (at @demo.milestone/@put_u64/^digit/1)")
.site_0:
  40061b  (bytes " @demo.milestone/@put_u64/^emit/3")
.site_1:
  40063c  (bytes " @demo.milestone/@main/^print/0")
.site_2:
  40065b  (bytes " @demo.milestone/@main/^print/1")
.site_3:
  40067a  (bytes " @demo.milestone/@main/^print/3")
.site_4:
  400699  (bytes " @demo.milestone/@main/^print/4")
.site_5:
  4006b8  (bytes " @demo.milestone/@main/^print/6")
demo.milestone.last:
  4106e0  (bytes "\x14\x00\x00\x00\x00\x00\x00\x00")
demo.milestone.bang:
  4106e8  (bytes "! = ")
demo.milestone.newline:
  4106ec  (bytes "\n")
