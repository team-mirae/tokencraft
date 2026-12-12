;; tokencraft build (target amd64) (module @demo.milestone)
_start:
  ;; the process starts here: call @main, then exit with its result
  400100  e8 da 01 00 00                  call demo.milestone.main
  400105  89 c7                           mov edi, eax
  400107  b8 e7 00 00 00                  mov eax, 231
  40010c  0f 05                           syscall
demo.milestone.fact:
  40010e  55                              push rbp
  40010f  48 89 e5                        mov rbp, rsp
  400112  48 83 ec 20                     sub rsp, 32
  400116  48 89 f8                        mov rax, rdi
  400119  48 89 45 f8                     mov [rbp-8], rax
.Lentry:
  ;; @demo.milestone/@fact/^entry/0
  40011d  b8 01 00 00 00                  mov eax, 1
  400122  48 89 45 f0                     mov [rbp-16], rax
.Lloop:
  ;; @demo.milestone/@fact/^loop/0
  400126  48 8b 45 f8                     mov rax, [rbp-8]
  40012a  b9 01 00 00 00                  mov ecx, 1
  40012f  48 39 c8                        cmp rax, rcx
  400132  0f 96 c0                        setbe al
  400135  0f b6 c0                        movzx eax, al
  400138  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@fact/^loop/1
  40013c  48 8b 45 e8                     mov rax, [rbp-24]
  400140  48 85 c0                        test rax, rax
  400143  0f 84 0d 00 00 00               je .Lelse
  400149  48 8b 45 f0                     mov rax, [rbp-16]
  40014d  48 89 45 f8                     mov [rbp-8], rax
  400151  e9 35 00 00 00                  jmp .Lexit
.Lelse:
.Lstep:
  ;; @demo.milestone/@fact/^step/0
  400156  48 8b 45 f0                     mov rax, [rbp-16]
  40015a  48 8b 4d f8                     mov rcx, [rbp-8]
  40015e  48 0f af c1                     imul rax, rcx
  400162  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@fact/^step/1
  400166  48 8b 45 f8                     mov rax, [rbp-8]
  40016a  b9 01 00 00 00                  mov ecx, 1
  40016f  48 29 c8                        sub rax, rcx
  400172  48 89 45 e0                     mov [rbp-32], rax
  ;; @demo.milestone/@fact/^step/2
  400176  48 8b 45 e0                     mov rax, [rbp-32]
  40017a  48 89 45 f8                     mov [rbp-8], rax
  40017e  48 8b 45 e8                     mov rax, [rbp-24]
  400182  48 89 45 f0                     mov [rbp-16], rax
  400186  e9 9b ff ff ff                  jmp .Lloop
.Lexit:
  ;; @demo.milestone/@fact/^exit/0
  40018b  48 8b 45 f8                     mov rax, [rbp-8]
  40018f  48 89 ec                        mov rsp, rbp
  400192  5d                              pop rbp
  400193  c3                              ret
demo.milestone.put_u64:
  400194  55                              push rbp
  400195  48 89 e5                        mov rbp, rsp
  400198  48 83 ec 50                     sub rsp, 80
  40019c  48 89 f8                        mov rax, rdi
  40019f  48 89 45 f8                     mov [rbp-8], rax
.Lentry:
  ;; @demo.milestone/@put_u64/^entry/0
  4001a3  48 83 ec 20                     sub rsp, 32
  4001a7  48 89 e7                        mov rdi, rsp
  4001aa  31 c0                           xor eax, eax
  4001ac  b9 20 00 00 00                  mov ecx, 32
  4001b1  f3 aa                           rep stosb
  4001b3  48 89 65 f0                     mov [rbp-16], rsp
  ;; @demo.milestone/@put_u64/^entry/1
  4001b7  48 8b 45 f0                     mov rax, [rbp-16]
  4001bb  b9 18 00 00 00                  mov ecx, 24
  4001c0  48 01 c8                        add rax, rcx
  4001c3  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@put_u64/^entry/2
  4001c7  48 8b 45 e8                     mov rax, [rbp-24]
  4001cb  48 89 45 f0                     mov [rbp-16], rax
.Ldigit:
  ;; @demo.milestone/@put_u64/^digit/0
  4001cf  48 8b 45 f8                     mov rax, [rbp-8]
  4001d3  b9 0a 00 00 00                  mov ecx, 10
  4001d8  48 85 c9                        test rcx, rcx
  4001db  0f 84 dc 00 00 00               je .Ltrap
  4001e1  31 d2                           xor edx, edx
  4001e3  48 f7 f1                        div rcx
  4001e6  48 89 45 e0                     mov [rbp-32], rax
  ;; @demo.milestone/@put_u64/^digit/1
  4001ea  48 8b 45 f8                     mov rax, [rbp-8]
  4001ee  b9 0a 00 00 00                  mov ecx, 10
  4001f3  48 85 c9                        test rcx, rcx
  4001f6  0f 84 d2 00 00 00               je .Ltrap
  4001fc  31 d2                           xor edx, edx
  4001fe  48 f7 f1                        div rcx
  400201  48 89 d0                        mov rax, rdx
  400204  48 89 45 d8                     mov [rbp-40], rax
  ;; @demo.milestone/@put_u64/^digit/2
  400208  48 8b 45 d8                     mov rax, [rbp-40]
  40020c  b9 30 00 00 00                  mov ecx, 48
  400211  48 01 c8                        add rax, rcx
  400214  48 89 45 d0                     mov [rbp-48], rax
  ;; @demo.milestone/@put_u64/^digit/3
  400218  48 8b 45 d0                     mov rax, [rbp-48]
  40021c  0f b6 c0                        movzx eax, al
  40021f  48 89 45 c8                     mov [rbp-56], rax
  ;; @demo.milestone/@put_u64/^digit/4
  400223  48 8b 45 f0                     mov rax, [rbp-16]
  400227  48 c7 c1 ff ff ff ff            mov rcx, -1
  40022e  48 01 c8                        add rax, rcx
  400231  48 89 45 c0                     mov [rbp-64], rax
  ;; @demo.milestone/@put_u64/^digit/5
  400235  48 8b 4d c0                     mov rcx, [rbp-64]
  400239  48 8b 45 c8                     mov rax, [rbp-56]
  40023d  88 01                           mov [rcx], al
  ;; @demo.milestone/@put_u64/^digit/6
  40023f  48 8b 45 e0                     mov rax, [rbp-32]
  400243  b9 00 00 00 00                  mov ecx, 0
  400248  48 39 c8                        cmp rax, rcx
  40024b  0f 95 c0                        setne al
  40024e  0f b6 c0                        movzx eax, al
  400251  48 89 45 b8                     mov [rbp-72], rax
  ;; @demo.milestone/@put_u64/^digit/7
  400255  48 8b 45 b8                     mov rax, [rbp-72]
  400259  48 85 c0                        test rax, rax
  40025c  0f 84 15 00 00 00               je .Lelse
  400262  48 8b 45 e0                     mov rax, [rbp-32]
  400266  48 89 45 f8                     mov [rbp-8], rax
  40026a  48 8b 45 c0                     mov rax, [rbp-64]
  40026e  48 89 45 f0                     mov [rbp-16], rax
  400272  e9 58 ff ff ff                  jmp .Ldigit
.Lelse:
  400277  48 8b 45 c0                     mov rax, [rbp-64]
  40027b  48 89 45 f8                     mov [rbp-8], rax
  40027f  48 8b 45 e8                     mov rax, [rbp-24]
  400283  48 89 45 f0                     mov [rbp-16], rax
.Lemit:
  ;; @demo.milestone/@put_u64/^emit/0
  400287  48 8b 45 f8                     mov rax, [rbp-8]
  40028b  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@put_u64/^emit/1
  40028f  48 8b 45 f0                     mov rax, [rbp-16]
  400293  48 89 45 e0                     mov [rbp-32], rax
  ;; @demo.milestone/@put_u64/^emit/2
  400297  48 8b 45 e0                     mov rax, [rbp-32]
  40029b  48 8b 4d e8                     mov rcx, [rbp-24]
  40029f  48 29 c8                        sub rax, rcx
  4002a2  48 89 45 d8                     mov [rbp-40], rax
  ;; @demo.milestone/@put_u64/^emit/3
  4002a6  bf 01 00 00 00                  mov edi, 1
  4002ab  48 8b 75 f8                     mov rsi, [rbp-8]
  4002af  48 8b 55 d8                     mov rdx, [rbp-40]
  4002b3  e8 f7 00 00 00                  call rt.write
  ;; @demo.milestone/@put_u64/^emit/4
  4002b8  48 89 ec                        mov rsp, rbp
  4002bb  5d                              pop rbp
  4002bc  c3                              ret
.Ltrap:
  4002bd  48 8d 35 d8 02 00 00            lea rsi, [rip+.trap_line_4]
  4002c4  ba 41 00 00 00                  mov edx, 65
  4002c9  e9 3e 01 00 00                  jmp tokencraft_rt_trap
.Ltrap:
  4002ce  48 8d 35 08 03 00 00            lea rsi, [rip+.trap_line_5]
  4002d5  ba 41 00 00 00                  mov edx, 65
  4002da  e9 2d 01 00 00                  jmp tokencraft_rt_trap
demo.milestone.main:
  4002df  55                              push rbp
  4002e0  48 89 e5                        mov rbp, rsp
  4002e3  48 83 ec 30                     sub rsp, 48
.Lentry:
  ;; @demo.milestone/@main/^entry/0
  4002e7  48 8d 05 f2 13 00 00            lea rax, [rip+demo.milestone.last]
  4002ee  48 89 45 f8                     mov [rbp-8], rax
  ;; @demo.milestone/@main/^entry/1
  4002f2  48 8b 4d f8                     mov rcx, [rbp-8]
  4002f6  48 8b 01                        mov rax, [rcx]
  4002f9  48 89 45 f0                     mov [rbp-16], rax
  ;; @demo.milestone/@main/^entry/2
  4002fd  b8 01 00 00 00                  mov eax, 1
  400302  48 89 45 f8                     mov [rbp-8], rax
.Lline:
  ;; @demo.milestone/@main/^line/0
  400306  48 8b 45 f8                     mov rax, [rbp-8]
  40030a  48 8b 4d f0                     mov rcx, [rbp-16]
  40030e  48 39 c8                        cmp rax, rcx
  400311  0f 97 c0                        seta al
  400314  0f b6 c0                        movzx eax, al
  400317  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@main/^line/1
  40031b  48 8b 45 e8                     mov rax, [rbp-24]
  40031f  48 85 c0                        test rax, rax
  400322  0f 84 05 00 00 00               je .Lelse
  400328  e9 78 00 00 00                  jmp .Ldone
.Lelse:
.Lprint:
  ;; @demo.milestone/@main/^print/0
  40032d  48 8b 7d f8                     mov rdi, [rbp-8]
  400331  e8 d8 fd ff ff                  call demo.milestone.fact
  400336  48 89 45 e8                     mov [rbp-24], rax
  ;; @demo.milestone/@main/^print/1
  40033a  48 8b 7d f8                     mov rdi, [rbp-8]
  40033e  e8 51 fe ff ff                  call demo.milestone.put_u64
  ;; @demo.milestone/@main/^print/2
  400343  48 8d 05 9e 13 00 00            lea rax, [rip+demo.milestone.bang]
  40034a  48 89 45 e0                     mov [rbp-32], rax
  ;; @demo.milestone/@main/^print/3
  40034e  bf 01 00 00 00                  mov edi, 1
  400353  48 8b 75 e0                     mov rsi, [rbp-32]
  400357  ba 04 00 00 00                  mov edx, 4
  40035c  e8 4e 00 00 00                  call rt.write
  ;; @demo.milestone/@main/^print/4
  400361  48 8b 7d e8                     mov rdi, [rbp-24]
  400365  e8 2a fe ff ff                  call demo.milestone.put_u64
  ;; @demo.milestone/@main/^print/5
  40036a  48 8d 05 7b 13 00 00            lea rax, [rip+demo.milestone.newline]
  400371  48 89 45 d8                     mov [rbp-40], rax
  ;; @demo.milestone/@main/^print/6
  400375  bf 01 00 00 00                  mov edi, 1
  40037a  48 8b 75 d8                     mov rsi, [rbp-40]
  40037e  ba 01 00 00 00                  mov edx, 1
  400383  e8 27 00 00 00                  call rt.write
  ;; @demo.milestone/@main/^print/7
  400388  48 8b 45 f8                     mov rax, [rbp-8]
  40038c  b9 01 00 00 00                  mov ecx, 1
  400391  48 01 c8                        add rax, rcx
  400394  48 89 45 d0                     mov [rbp-48], rax
  ;; @demo.milestone/@main/^print/8
  400398  48 8b 45 d0                     mov rax, [rbp-48]
  40039c  48 89 45 f8                     mov [rbp-8], rax
  4003a0  e9 61 ff ff ff                  jmp .Lline
.Ldone:
  ;; @demo.milestone/@main/^done/0
  4003a5  b8 00 00 00 00                  mov eax, 0
  4003aa  48 89 ec                        mov rsp, rbp
  4003ad  5d                              pop rbp
  4003ae  c3                              ret
rt.write:
  ;; edi = fd, rsi = p, rdx = n; the checks run in order: fd, n < 0, n = 0
  4003af  83 ff 01                        cmp edi, 1
  4003b2  0f 84 11 00 00 00               je .Lfd_ok
  4003b8  83 ff 02                        cmp edi, 2
  4003bb  0f 84 08 00 00 00               je .Lfd_ok
  4003c1  48 c7 c0 f7 ff ff ff            mov rax, -9
  4003c8  c3                              ret
.Lfd_ok:
  4003c9  48 85 d2                        test rdx, rdx
  4003cc  0f 89 08 00 00 00               jns .Lnot_negative
  4003d2  48 c7 c0 ea ff ff ff            mov rax, -22
  4003d9  c3                              ret
.Lnot_negative:
  4003da  0f 85 03 00 00 00               jne .Lgo
  4003e0  31 c0                           xor eax, eax
  4003e2  c3                              ret
.Lgo:
  4003e3  49 89 d0                        mov r8, rdx
  4003e6  49 89 d1                        mov r9, rdx
.Lagain:
  ;; write(fd, p, rest) until every byte is out
  4003e9  b8 01 00 00 00                  mov eax, 1
  4003ee  4c 89 ca                        mov rdx, r9
  4003f1  0f 05                           syscall
  4003f3  48 85 c0                        test rax, rax
  4003f6  0f 8e 0f 00 00 00               jle .Ldone
  4003fc  48 01 c6                        add rsi, rax
  4003ff  49 29 c1                        sub r9, rax
  400402  0f 85 e1 ff ff ff               jne .Lagain
  400408  4c 89 c0                        mov rax, r8
.Ldone:
  40040b  c3                              ret
tokencraft_rt_trap:
  ;; rsi = the start of the trap line, rdx = its length, rbp = the frame that trapped
  40040c  bf 02 00 00 00                  mov edi, 2
  400411  b8 01 00 00 00                  mov eax, 1
  400416  0f 05                           syscall
  400418  48 89 eb                        mov rbx, rbp
  40041b  41 b9 00 00 00 00               mov r9d, 0
.Lframe:
  400421  48 8b 43 08                     mov rax, [rbx+8]
  400425  4c 8d 15 cb 00 00 00            lea r10, [rip+tokencraft_rt_sites]
.Lscan:
  40042c  49 8b 0a                        mov rcx, [r10]
  40042f  48 85 c9                        test rcx, rcx
  400432  0f 84 7a 00 00 00               je .Lend
  400438  48 39 c1                        cmp rcx, rax
  40043b  0f 84 09 00 00 00               je .Lfound
  400441  49 83 c2 18                     add r10, 24
  400445  e9 e2 ff ff ff                  jmp .Lscan
.Lfound:
  40044a  4d 85 c9                        test r9, r9
  40044d  0f 85 18 00 00 00               jne .Lnamed
  400453  48 8d 35 35 01 00 00            lea rsi, [rip+.piece_0]
  40045a  ba 06 00 00 00                  mov edx, 6
  40045f  bf 02 00 00 00                  mov edi, 2
  400464  b8 01 00 00 00                  mov eax, 1
  400469  0f 05                           syscall
.Lnamed:
  40046b  49 83 f9 10                     cmp r9, 16
  40046f  0f 84 20 00 00 00               je .Lmore
  400475  49 8b 72 08                     mov rsi, [r10+8]
  400479  49 8b 52 10                     mov rdx, [r10+16]
  40047d  bf 02 00 00 00                  mov edi, 2
  400482  b8 01 00 00 00                  mov eax, 1
  400487  0f 05                           syscall
  400489  49 83 c1 01                     add r9, 1
  40048d  48 8b 1b                        mov rbx, [rbx]
  400490  e9 8c ff ff ff                  jmp .Lframe
.Lmore:
  400495  48 8d 35 f9 00 00 00            lea rsi, [rip+.piece_1]
  40049c  ba 04 00 00 00                  mov edx, 4
  4004a1  bf 02 00 00 00                  mov edi, 2
  4004a6  b8 01 00 00 00                  mov eax, 1
  4004ab  0f 05                           syscall
  4004ad  e9 09 00 00 00                  jmp .Lclose
.Lend:
  4004b2  4d 85 c9                        test r9, r9
  4004b5  0f 84 18 00 00 00               je .Llast
.Lclose:
  4004bb  48 8d 35 d7 00 00 00            lea rsi, [rip+.piece_2]
  4004c2  ba 01 00 00 00                  mov edx, 1
  4004c7  bf 02 00 00 00                  mov edi, 2
  4004cc  b8 01 00 00 00                  mov eax, 1
  4004d1  0f 05                           syscall
.Llast:
  4004d3  48 8d 35 c0 00 00 00            lea rsi, [rip+.piece_3]
  4004da  ba 02 00 00 00                  mov edx, 2
  4004df  bf 02 00 00 00                  mov edi, 2
  4004e4  b8 01 00 00 00                  mov eax, 1
  4004e9  0f 05                           syscall
  4004eb  bf 46 00 00 00                  mov edi, 70
  4004f0  b8 e7 00 00 00                  mov eax, 231
  4004f5  0f 05                           syscall
tokencraft_rt_sites:
  ;; one row per call: the address it returns to, then its path and the path's length
  4004f7  (word 0x4002b8)
  4004ff  (word 0x40061e)
  400507  (word 0x21)
  40050f  (word 0x400336)
  400517  (word 0x40063f)
  40051f  (word 0x1f)
  400527  (word 0x400343)
  40052f  (word 0x40065e)
  400537  (word 0x1f)
  40053f  (word 0x400361)
  400547  (word 0x40067d)
  40054f  (word 0x1f)
  400557  (word 0x40036a)
  40055f  (word 0x40069c)
  400567  (word 0x1f)
  40056f  (word 0x400388)
  400577  (word 0x4006bb)
  40057f  (word 0x1f)
  400587  (word 0x0)
.piece_0:
  40058f  (bytes " (from")
.piece_1:
  400595  (bytes " ...")
.piece_2:
  400599  (bytes ")")
.piece_3:
  40059a  (bytes ")\n")
.trap_line_4:
  40059c  (bytes "(trap 1 \"division by zero\" (at @demo.milestone/@put_u64/^digit/0)")
.trap_line_5:
  4005dd  (bytes "(trap 1 \"division by zero\" (at @demo.milestone/@put_u64/^digit/1)")
.site_0:
  40061e  (bytes " @demo.milestone/@put_u64/^emit/3")
.site_1:
  40063f  (bytes " @demo.milestone/@main/^print/0")
.site_2:
  40065e  (bytes " @demo.milestone/@main/^print/1")
.site_3:
  40067d  (bytes " @demo.milestone/@main/^print/3")
.site_4:
  40069c  (bytes " @demo.milestone/@main/^print/4")
.site_5:
  4006bb  (bytes " @demo.milestone/@main/^print/6")
demo.milestone.last:
  4016e0  (bytes "\x14\x00\x00\x00\x00\x00\x00\x00")
demo.milestone.bang:
  4016e8  (bytes "! = ")
demo.milestone.newline:
  4016ec  (bytes "\n")
