# tokencraft: an agent-first programming language, draft spec v0

Draft of 12 December 2026.

## Summary

tokencraft is a two-layer language that agents write, read and patch. Nothing in it has to be human-readable: it uses ASCII and English words only because language models are trained on them. **Core** is a typed SSA instruction set: it is the normative abstract machine and lowers directly to x86-64 and AArch64 machine code. **Surface** adds structured forms (if, loop, for, match, structs, enums, slices), each defined by a lowering rule into Core. Both layers share one grammar.

The grammar is parenthesised prefix notation with a closed, versioned keyword set and sigil-typed names. It is LL(1), lexable one line at a time, and has exactly one canonical text per program. "Stateless" is defined precisely in the grammar section as nine properties, S1 to S9.

Decisions in this draft, all settled on 12 December 2026 (each is listed again under Decisions):

- **Target:** tokencraft owns the whole stack from the command line to the executable: its own Core machine, code generator, assembler and linker, all shipped as stateless open-source command-line tools, producing x86-64 (Linux) and AArch64 (macOS and Linux) binaries with no LLVM or system toolchain.
- **Syntax:** S-expressions where every list starts with a keyword and every user name carries a sigil (`%` value, `@` global, `^` block, `#` type, `!` effect, `.` field).
- **Block closure (settled):** a basic block sees only the values passed to it, so each block reads on its own.
- **No undefined behaviour** outside functions that declare the `!raw` effect; everything else is defined or traps deterministically.
- **Effects in signatures:** `!trap`, `!raw`, `!alloc`, `!io`, checked syntactically.
- **Naming:** every keyword and name is lowercase snake\_case (`div_s`, `parse_u64`). Dots appear only between module segments in `@` names (`@std.io.print`) and as the field sigil. Source files end in `.tc` and the command is `tokencraft`.
- **Whole-line comments only:** a line whose first non-space characters are `;;` is a comment. Nothing can follow code on the same line. Exported documentation still uses `(doc "...")`, which lives in the tree.

## Design goals

An agent differs from a human programmer in four ways that shape the language. It sees code in fragments (grep hits, diffs, truncated files), so meaning must be recoverable from a fragment. It generates left to right, one token at a time, so every prefix must constrain what comes next. It is bad at counting and at holding implicit tables in mind, so nesting must be shallow and nothing may depend on precedence or inference. And it edits by replacing text, so the unit of meaning should be the unit of editing.

| Human-language feature | Cost to an agent | Rule in tokencraft |
| --- | --- | --- |
| Operator precedence and associativity | Must recall a table to read `a - b * c`; silent misreads | Prefix forms only; every operation is `(op ...)` |
| Significant whitespace, layout rules, ASI | Meaning changes with indentation an agent cannot see in a diff | Whitespace only separates tokens |
| Lexer modes (string interpolation, heredocs, nested comments) | A line cannot be tokenised without the lines before it | Lexing is line-local (S2) |
| Context-dependent identifiers (is `x` a type, a value, a macro?) | Needs a symbol table to parse | Name class is in the first byte (S1) |
| Type inference and implicit conversions | Types exist only in the checker's head | Every result type is readable from the line (S6) |
| Overloading, macros, operator sections | One spelling, many meanings | Closed keyword set, no macros (S3) |
| Many ways to write one program | Noisy diffs, unstable hashes, style drift | One canonical text per tree (S8) |
| Undefined behaviour | Bugs that tests cannot reveal | Defined or trapping, except inside `!raw` |
| Comments trailing code or spanning lines | A line can't be read without knowing whether it sits inside a comment; edits leave stale notes on the wrong line | Whole-line `;;` comments attached to the next form; `(doc ...)` for exported docs |
| Errors as prose for humans | Must be parsed back into structure | Diagnostics in tokencraft syntax, with paths and patch suggestions |

Further goals:

1. **Machine-checkable intent.** Effects in every signature, optional `pre` and `post` contracts, and `example` items that the compiler runs as tests.
2. **Addressable structure.** Every node has a path such as `@app.parse/@parse_u64/^loop/%acc`, because names are unique in their scope (S9). Edits, diagnostics and traps all refer to paths.
3. **Shallow nesting.** Core lines nest at most three levels inside a block; container forms nest at most three deep (module, function, block). An agent never counts more than a handful of closing brackets.
4. **Token economy, not character economy.** Keywords are short, common mnemonics (`add`, `load`, `br`) that tokenisers already know. Sigils and parentheses are single tokens. Redundancy is accepted where it makes a line checkable on its own.
5. **Machine-first.** Nothing has to be human-readable. Source is ASCII and keywords are English words or mnemonics only because models are trained on them, and where token cost or reliable generation conflicts with human readability, the model wins.

## Machine model

The lowest level is the instruction set itself, but raw assembly is the wrong floor for an agent: it is full of hidden state. Condition flags are set as a side effect, `idiv` reads and writes `rdx:rax` implicitly, shifts read their count from `cl`, and two targets mean two dialects. tokencraft therefore defines its own abstract machine, Core, one step above the ISA: every data dependency is a named operand, and every Core instruction maps to one to five machine instructions on each target.

### Why not an existing IR

| Option | For | Against | Verdict |
| --- | --- | --- | --- |
| Native assembly (x86-64, AArch64) | Truly lowest level; no abstraction cost | Hidden state (flags, implicit registers); two dialects; huge instruction sets | Lowering target, not the language |
| WebAssembly | Portable, sandboxed, well specified | Stack machine: operands live in implicit stack state; no direct native ABI | Possible third target later |
| LLVM IR | Mature optimiser, many targets | Large; `undef`, `poison` and many UB rules; textual format not stable across versions | Rejected: tokencraft owns the stack |
| Cranelift IR | Block parameters, small, fast | An embedded IR, not a source language; no effect system | Closest model; borrowed from |
| **tokencraft Core (own)** | Exactly the properties S1 to S9; no UB outside `!raw` | We write the backend ourselves | **Chosen** |

### Layers

1. **Surface:** structured forms. Defined only by lowering into Core.
2. **Core:** typed SSA with block parameters. The normative semantics; everything is specified here.
3. **Targets:** x86-64 (SysV ABI on Linux) and AArch64 (AAPCS64 on Linux, Apple arm64 ABI on macOS). Core lowers straight to machine code and an executable through tokencraft's own assembler and linker; an assembly listing can be printed beside it, so an agent can always read what was emitted.

### The abstract machine

- **Values:** `i8`, `i16`, `i32`, `i64` are sign-less bit vectors; signedness lives in the operation (`div_s`, `lt_u`). `f32` and `f64` are IEEE 754 binary32 and binary64. `bool` is its own type. `ptr` is a 64-bit address.
- **Memory:** one flat, byte-addressed, little-endian space of 2^64 bytes. Plain loads and stores may be unaligned (both targets allow it for normal memory in user mode). Three kinds of region exist: frame slots from `stack` (freed on return), globals from `data` items, and heap memory from the runtime's `@rt.pages` (`!alloc`).
- **Frames:** a call pushes a frame holding the current block and an environment that maps `%` names to values.
- **Block closure:** on every branch the environment is replaced by the target block's parameters. Apart from memory, the only state that crosses a block boundary is the argument list written on the branch.
- **Termination of a step:** each instruction either produces values, changes memory, transfers control, or traps. A trap stops the process with a code, a message and the path of the trapping instruction.
- **Concurrency:** none in v0. A single thread, so no data races and no memory-ordering model yet.

### Machine-level guarantees the spec pins down

The two targets disagree on several edge cases, so Core defines each one and the backend pays the cost where a target differs:

- **Integer division** by zero, and `MIN / -1` for `div_s`, trap. x86-64 `idiv` faults on both; AArch64 `sdiv` returns 0 or `MIN`, so the AArch64 backend inserts checks.
- **Shift counts** are taken modulo the bit width. Both ISAs do this natively for 32- and 64-bit shifts; 8- and 16-bit shifts need an explicit mask.
- **Floating point** uses round-to-nearest-even only, no fused contraction unless `fma` is written, and arithmetic that yields NaN yields the canonical quiet NaN, because the two targets produce different NaN bit patterns.
- **Integer arithmetic** wraps modulo 2^n. Overflow is detected only by the explicit `_ovf` operations.

## Syntax and grammar

tokencraft's syntax is stateless in a precise sense: the lexer is a regular function of a single line, and the parser is a deterministic LL(1) machine whose only state is its bracket stack. Nothing the checker learns ever feeds back into lexing or parsing, so there is no equivalent of C's typedef problem.

### What "stateless" means: properties S1 to S9

| Id | Property | Consequence for an agent |
| --- | --- | --- |
| S1 | The class of every token is fixed by its first byte | A token's role is known without context |
| S2 | No token spans a line break, so any line lexes alone | A grep hit or diff hunk is always tokenisable |
| S3 | The keyword set is closed and versioned by `(lang N)`; user names always carry a sigil | New keywords can never change an old program; no reserved-word clashes |
| S4 | Every `(` is fused with the keyword after it into one head token, and each head keyword has exactly one production | LL(1); any balanced fragment starting at a head parses on its own |
| S5 | No precedence, associativity, optional delimiters or layout | One reading per text |
| S6 | An expression's result type follows from its own text plus the declarations it names by sigil; literals take the type argument of their form | No inference; each line is type-checked with a few lookups |
| S7 | Block closure: a Core block refers only to its `in` values, literals and globals | A block is a closed unit; Surface has lexical scope with no shadowing |
| S8 | A total printer exists with parse(print(t)) = t, and each tree has exactly one canonical text | Stable hashes, minimal diffs, no style debates |
| S9 | Each `^` label is bound once per function and each `%` name once per block, so the same `%` name may appear in the `in` lists of several blocks; each `@` and `#` name once per module | Every node has a unique path |

### Lexical grammar

Applied to each line on its own. Whitespace is the space character and the line feed; tabs and carriage returns are errors. Source text is ASCII: printable characters 0x20 to 0x7E plus the line feed. Any other byte, in a string or anywhere else, is an error; a string carries other bytes as \\xNN escapes. Two atoms must be separated by a space; an atom may be followed directly by `)`.

```ebnf
line    = comment | { token } ;              (* any line, lexed alone *)
comment = { " " } ";;" [ " " { cchar } ] ;   (* the whole line *)
token   = head | ")" | word | local | global | label | tname
        | effect | field | int | float | string ;
head    = "(" keyword ;                      (* no space allowed between *)
word    = keyword ;                          (* types, literals: i64, true, nan *)
keyword = ident ;                            (* must be in the closed set *)
ident   = lower { alnum } { "_" alnum { alnum } } ;   (* snake_case *)
local   = "%" ident ;
global  = "@" ident { "." ident } ;
label   = "^" ident ;
tname   = "#" ident ;
effect  = "!" ident ;
field   = "." ident ;
int     = [ "-" ] dec ;
float   = [ "-" ] dec "." digit { digit } [ "e" [ "-" ] dec ] ;
dec     = "0" | nonzero { digit } ;
string  = '"' { schar | escape } '"' ;
schar   = (* printable ASCII 0x20..0x7E except '"' and '\' *) ;
escape  = "\" ( "n" | "t" | "\" | '"' | "x" hex hex ) ;
cchar   = (* printable ASCII 0x20..0x7E *) ;
alnum   = lower | digit ;
lower   = "a" .. "z" ;  digit = "0" .. "9" ;  nonzero = "1" .. "9" ;
hex     = digit | "a" .. "f" ;
```

First-byte table (S1): `(` head, `)` close, `a`-`z` keyword, `%` local, `@` global, `^` label, `#` type name, `!` effect, `.` field, `0`-`9` or `-` number, `"` string, and `;` a comment line (only as the first non-space byte of a line). Integers are decimal only and floats have one canonical spelling, so each number has exactly one text. Names are snake\_case: lowercase letters and digits in segments joined by single underscores, so `parse_u64` is valid and `parse__u64`, `_x` and `x_` are not. A `;` anywhere but the start of a line is an error, so there are no trailing comments and a comment never changes how the rest of a line lexes.

### Syntactic grammar

Over head tokens, so every choice is made by one token of lookahead. `(kw` below is the head token for keyword `kw`.

```ebnf
module  = "(module" global "(lang" int ")" { "(use" global ")" } { item } ")" ;
item    = fn | extern | data | const | typedef | example ;

fn      = "(fn" global sig { attr } ( block { block } | body ) ")" ;
sig     = "(params" { local type } ")" "(rets" { type } ")" "(eff" { effect } ")" ;
attr    = "(doc" string ")" | "(pre" expr ")" | "(post" expr ")" | "(export" ")" ;
extern  = "(extern" global sig string ")" ;          (* string = linker symbol *)
data    = "(data" global int { datum } ")" ;          (* int = alignment *)
datum   = "(bytes" string ")" | "(zero" int ")" | "(word" type value ")" ;
const   = "(const" global type value ")" ;
example = "(example" global "(args" { expr } ")" [ "(stdin" string ")" ]
          ( "(expect" { expr } ")" | "(expect_trap" int ")" ) [ "(stdout" string ")" ] ")" ;

(* Core *)
block   = "(block" label "(in" { local type } ")" { inst } term ")" ;
inst    = "(let" binder op ")" | "(do" op ")" ;
binder  = local | "(vals" local local { local } ")" ;
op      = head { atom | ctype } ")" ;           (* Core: operands are atoms, no nesting *)
term    = "(br" target ")"
        | "(cbr" value "(to" target ")" "(to" target ")" ")"
        | "(switch" type value { "(when" int target ")" } "(default" target ")" ")"
        | "(ret" { value } ")" | "(tail" global { value } ")" | "(trap" int string ")" ;
target  = label { value } ;
value   = local | int | float | "true" | "false" | "inf" | "nan" ;
atom    = value | word | global | tname | field | string ;

(* Types *)
type    = "i8" | "i16" | "i32" | "i64" | "f32" | "f64" | "bool" | "ptr" | tname | ctype ;
ctype   = "(slice" type ")" | "(array" int type ")" | "(result" type type ")"
        | "(fnty" { type } "(rets" { type } ")" "(eff" { effect } ")" ")" ;
typedef = "(type" tname ( "(struct" { "(field" field type ")" } ")"
                         | "(enum" { "(variant" field [ type ] ")" } ")" ) ")" ;

(* Surface *)
body    = "(body" { stmt } ")" ;
stmt    = inst' | "(var" local type expr ")" | "(set" local expr ")"
        | "(if" expr "(then" { stmt } ")" [ "(else" { stmt } ")" ] ")"
        | "(loop" label { stmt } ")" | "(break" label ")" | "(continue" label ")"
        | "(for" label local ( "(each" expr ")" | "(range" type expr expr ")" ) { stmt } ")"
        | "(match" expr { "(case" field [ local ] { stmt } ")" } ")"
        | "(ret" { expr } ")" | "(trap" int string ")" ;
inst'   = "(let" binder expr ")" | "(do" expr ")" ;   (* nesting allowed *)
expr    = atom | head { expr | ctype } ")" ;
```

The context-free grammar deliberately treats every operation as `head { operand } ")"`. Arity and operand kinds per operation come from the operation table in the next section, checked after parsing, so adding an operation never touches the grammar. Core's rule that operands are atoms, never nested forms, is likewise checked after parsing, so let and do have one production shared by both layers.

### Canonical form (S8)

- One space between tokens and none before `)`. A head token such as `(add` never contains a space.
- Leaf forms (instructions, terminators, statements without children, `use`, `data`, `example`) print on one line.
- Container forms (`module`, `fn`, `block`, `body`, `type`, `if`, `then`, `else`, `loop`, `for`, `match`, `case`) print their head line, then each child on its own line indented two spaces, then `)` alone at the container's indentation.
- A function's head line holds its whole signature, so `grep '(fn @name'` returns it in one line.
- A comment line prints at the indentation of the form after it, or of the container's closing `)` when it is last. Comments belong to the canonical text but are left out of the item's hash, so editing one never changes what the item means.
- An empty `else` is omitted. Items keep source order; item identity is a hash of the item's own canonical text without its comment lines, so reordering never changes an item's hash.
- Every line is therefore one of three kinds: a complete balanced form, a container's opening line, or a lone `)`. Line diffs are instruction diffs.
- Tools accept any spacing between tokens and print the canonical text back (`tokencraft fmt`), CI rejects a file that is not already canonical, and hashes always use the canonical text.

### Paths (S9)

`@module/@item/^label/%name` names any binding; Surface statements without names are addressed by index, as in `@demo.parse/@parse_u64/body/4`. Diagnostics, traps and patches use paths.

## Core semantics

Core is a typed SSA language with block parameters. Its operations are total or trap deterministically; the only escape hatch is `!raw`, which a function must declare in its signature.

### Operations

The result type column is what makes S6 hold: it depends only on the operation and its type arguments. `T` is an integer type, `F` a float type.

| Operation | Form | Result | Effect | Defined behaviour |
| --- | --- | --- | --- | --- |
| `add` `sub` `mul` | `(add T a b)` | T | none | Wraps modulo 2^n |
| `add_ovf_s` `add_ovf_u`, `sub_ovf_*`, `mul_ovf_*` | `(mul_ovf_u T a b)` | T, bool | none | Wrapped result plus an overflow flag |
| `div_s` `div_u` `rem_s` `rem_u` | `(div_s T a b)` | T | `!trap` | Traps if b = 0, and on `MIN / -1` for `div_s`; `rem_s MIN -1` is 0 |
| `and` `or` `xor` | `(and T a b)` | T | none | T may also be `bool` |
| `shl` `shr_s` `shr_u` | `(shl T a n)` | T | none | n taken modulo the bit width of T |
| `eq` `ne` `lt_s` `lt_u` `le_*` `gt_*` `ge_*` | `(lt_u T a b)` | bool | none | T may be `ptr`; `eq` and `ne` also take `bool` |
| `sel` | `(sel T c a b)` | T | none | c is `bool` |
| `fadd` `fsub` `fmul` `fdiv` `fsqrt` `fneg` `fabs` `fmin` `fmax` `fma` | `(fadd F a b)` | F | none | IEEE 754, round to nearest even, canonical NaN |
| `feq` `fne` `flt` `fle` `fgt` `fge` | `(flt F a b)` | bool | none | Ordered; `fne` is true if either operand is NaN |
| `zext` `sext` `trunc` | `(zext A B x)` | B | none | Width change |
| `itof_s` `itof_u` | `(itof_s T F x)` | F | none | Round to nearest even |
| `ftoi_s` `ftoi_u` | `(ftoi_s F T x)` | T | `!trap` | Truncates toward zero; traps on NaN or out of range |
| `fext` `ftrunc` `bitcast` | `(bitcast A B x)` | B | none | `bitcast` needs equal widths |
| `load` | `(load T p)` | T | `!raw` | Any alignment |
| `store` | `(do (store T p v))` | none | `!raw` | Any alignment |
| `copy` `fill` | `(do (copy p q n))` | none | `!raw` | `copy` has memmove semantics |
| `ptradd` `ptrtoint` `inttoptr` | `(ptradd p n)` | ptr / i64 | none | Wrapping arithmetic on addresses |
| `stack` | `(stack size align)` | ptr | none | Frame slot, zero-filled, freed on return |
| `addr` | `(addr @g)` | ptr | none | Address of a `data` item |
| `call` | `(call @f v...)` | rets of `@f` | effects of `@f` | Arity and types checked against `@f` |
| `fnref` | `(fnref @f)` | `(fnty ...)` matching `@f`'s signature | none | `@f` is an `fn` or `extern` item; the value is a code address that is never null |
| `calli` | `(calli %fp v...)` | rets of `%fp`'s `fnty` | effects in `%fp`'s `fnty` | Arity and types checked against the `fnty` of `%fp`, which strict scope puts in the same block |

**Function references.** A `fnty` type such as `(fnty i64 i64 (rets i64) (eff !trap))` lists parameter types, return types and effects. `(fnref @f)` makes one from a named function and `(calli %fp v...)` calls through it. There are no closures: captured state is passed as an explicit argument, usually a `ptr` to an arena record. A `fnty` value cannot be made from an integer or a pointer (`bitcast` and `inttoptr` refuse it), so outside `!raw` every `calli` target is a real function with the declared signature; `load` and `store` of a `fnty` need `!raw` like any memory access. On x86-64 `fnref` lowers to `lea r, [rip+f]` and `calli` to `call r`; on AArch64 to `adrp` and `add`, then `blr x`.

### Effects

A function declares a set of effects with `(eff ...)`. The checker requires that every operation and every callee in the body has effects contained in that set. The check is syntactic, so it never needs a proof.

- `!trap`: may stop the process with a trap.
- `!raw`: may read or write memory without checks; undefined behaviour is possible only here.
- `!alloc`: may allocate from the heap.
- `!io`: may perform I/O, read clocks or read randomness; this is the only source of nondeterminism.

A function with `(eff)` is pure: deterministic, cannot trap, and touches no memory except its own frame and the slices it was given. Effects of `extern` items are declared and trusted. Termination is not tracked.

### The runtime

Names under `@rt.` belong to the runtime. They are built in, so every module can call them without a `use` or an `extern`, and a module that defines a name under `@rt.` is rejected with the diagnostic `reserved_name`. A runtime function is an ordinary callee: `call`, `tail`, `fnref` and `calli` all take it, and its effects are checked like any other function's. v0 has three:

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@rt.write` | `(params %fd i32 %p ptr %n i64) (rets i64) (eff !io !raw)` | Writes the `n` bytes at `p` to file descriptor `fd` and returns `n` |
| `@rt.pages` | `(params %n i64) (rets ptr) (eff !alloc)` | Returns the address of `n` fresh zero-filled bytes, or address 0 |
| `@rt.read` | `(params %fd i32 %p ptr %n i64) (rets i64) (eff !io !raw)` | Reads up to `n` bytes of standard input into the memory at `p` and returns how many |

`@rt.write` checks its arguments in this order, on every target and in the interpreter alike: an `fd` other than 1 (standard output) or 2 (standard error) returns -9; `n < 0` returns -22; `n = 0` returns 0 without reading memory; otherwise all `n` bytes are written and `n` is returned. The bytes must lie inside one live region, like any `!raw` access. On the targets it is the `write` system call, repeated until every byte is out; if the system refuses, the negated error number is returned.

`@rt.read` is how a program takes input. Its checks run in the order of `@rt.write`'s: an `fd` other than 0 (standard input) returns -9; `n < 0` returns -22; `n = 0` returns 0; otherwise the `n` bytes at `p` must lie inside one live region, whatever the input holds. It returns `n` unless the input ends first: fewer than `n`, and 0 from then on, mean the end of the input and nothing else, so a program reads to the end by reading until it gets 0. On the targets it is the `read` system call, repeated until `n` bytes are in or the input ends.

`@rt.pages` is where heap memory comes from: every allocator is written in tokencraft on top of it. The memory is zero-filled, aligned to at least 4096 bytes, and lives until the process ends; nothing gives it back in v0. `n <= 0` returns address 0 without asking the system, and so does a size the system refuses, so a caller must test the result before using it.

**The memory budget.** A program has a memory budget: the most bytes `@rt.pages` hands out in all, counted as the `n` of each call it granted. A call that would take the total past the budget returns address 0, exactly as if the system had refused. The budget is 1 GiB unless `--mem N` gives another number of bytes to `run`, `test` or `build`; a binary carries its budget inside. Because the count is of bytes asked for, not of what a machine has, the interpreter and a binary of the same program refuse the very same call, on every machine. On the targets it is an anonymous private `mmap`, which rounds `n` up to whole pages; a program may use only the `n` bytes it asked for. A build includes a runtime function only if the program can reach it.

### Modules

A program is a set of modules: every file given to one command. Module names are unique in the set (`duplicate_module`).

- **`(use @m)`** lets a module name the items of `@m` as `@m.item`: its functions, externs, consts and data. Every item of a used module is visible; `(export)` is about C linkage, not visibility. A module's own names are looked up first, and the runtime's `@rt.` names are never reached through another module.
- **Checking crosses modules.** Arity, types and effects of a call to `@m.f` are checked against `@m`'s declaration exactly as for a local function, so a pure function cannot call a `!raw` one in another module either.
- **Diagnostics:** `module_not_used` when `@m.item` exists but the module has no `(use @m)`; `unknown_module` when a name is written under a used module whose file was not given; `unknown_global` when the used module has no such item. A `(use` of a module that was not given is not an error until a name under it is needed.
- **Commands:** `check` and `test` take any number of files, treat them as one program and report file by file. `run` and `build` start at `@main` of the first file; the other files are the modules it may use.
- **Linking** is part of `build`. Only what `@main` can reach is built: the functions it calls or takes references of, in any module, and the data they name. A listing names each function `module.function`.

### The entry point

A program starts at `(fn @main (params) (rets i32) ...)`, which may declare any effects. The low 8 bits of its result are the exit status of the process. `tokencraft run` and `tokencraft build` report `no_main` for a module without one; `check` and `test` do not need it.

### Control flow and calls

- A function is a list of blocks; the first is the entry block, and its `in` list must equal the `params` list.
- Each block ends in exactly one terminator: `br`, `cbr`, `switch`, `ret`, `tail` (a guaranteed tail call) or `trap`.
- Branch arguments are matched to the target's `in` list by position and type. Under block closure (S7), nothing else carries over.
- Every function uses the platform C calling convention, so exported functions need no shim.

### Errors

There are three tiers, and no exceptions or unwinding:

1. **Compile-time diagnostics,** printed as tokencraft forms with a path and, where possible, a suggested patch.
2. **Recoverable errors as values.** Core returns an extra status value; Surface has `(result T E)` and `try`.
3. **Traps.** The process stops, prints one line such as `(trap 2 "index out of bounds" (at @std.vec/@at/^bad/0) (from @demo/@third/^entry/0 @demo/@main/^entry/2))` on stderr, and exits with status 70. `at` is the path of the trapping instruction. `from` is the trace: the calls that led there, nearest first, each the path of a call instruction, so a trap inside the library points back at the instruction of the program that caused it. A trace names at most 16 callers and ends in `...` if there were more; it is left out when the entry function itself trapped. A `tail` leaves no frame, so it is not in a trace. The interpreter and the binaries print the same line. Codes 1 to 99 are reserved (1 division, 2 bounds, 3 float conversion, 4 contract, 5 memory); explicit `trap` uses codes from 100. The standard library is the one exception: a module named under `@std.` may raise 2, 4 and 5 itself, because it is where bounds, contracts and memory are implemented until the compiler does it.

### Contracts and examples

- `(pre e)` and `(post e)` take pure boolean Surface expressions. `(out N)` names the Nth return value and `implies` is available. Contracts are checked in every build by default and trap with code 4.
- `(example @f (args ...) (expect ...))` items are run by `tokencraft test`. They double as documentation an agent can trust, because they are executed.
- An example may give `(stdin "...")` after `args`: the bytes its call reads through `@rt.read`. Without the clause the input is empty; an example never reads the terminal.
- An example may end with `(stdout "...")`, after `expect` or `expect_trap`. The bytes the call wrote to file descriptor 1 must then equal the string exactly; without the clause, output is not compared.

### Details the interpreter fixes

The reference interpreter (`tokencraft test`) had to decide a few points this draft left open. Each is now part of Core, and the backends must match it:

- **Operand order:** `(copy dst src n)` has memmove semantics; `(fill dst byte n)` takes an `i8` byte. With `n = 0` neither touches memory, so any address is fine.
- **`fmin` and `fmax`:** NaN if either operand is NaN; `-0.0` counts as below `+0.0`.
- **`fneg` and `fabs`:** change only the sign bit, as both targets do, so they never rewrite a NaN.
- **`zext`** also widens a `bool` to 0 or 1.
- **Literals:** an integer literal fits a type if it is in its signed or its unsigned range, so `(add i8 %a 255)` and `(add i8 %a -1)` mean the same; float types take only float literals (`1.0`, `inf`, `nan`).
- **Consts** may stand in for a value in an operation; terminators take only `%` names and literals.
- **`(do ...)`** may discard the results of an operation or call.
- **Explicit traps** use codes from 100 to 2147483647.
- **Memory outside `!raw` guarantees:** a load or store outside every live region (a data item, a live frame slot) is undefined behaviour on the targets; the interpreter stops and reports it as `undefined` with the path, instead of guessing a value.
- **Fuel:** termination is not tracked, so `tokencraft test` and `tokencraft run` stop after a step budget (`--fuel N`, 100 million by default) and report `limit`. A call to a runtime function is one step.
- **Captured output:** the interpreter keeps what a program writes in memory, and reports `limit` once standard output and standard error together pass 64 MiB.
- **Heap in the interpreter:** each `@rt.pages` call is a live region of exactly `n` bytes, so a read or write past them is reported as `undefined` even where a real page would have slack.
- **`tail` to a runtime function** frees the frame and then acts like a return of the function's results, so a buffer in the caller's own frame is already dead when `@rt.write` reads it.
- **`--mem N`** sets the memory budget for `run`, `test` and `build`. **`--mem-report`** makes `run` print the memory report on standard error after everything else, and `test` print it under each example.
- **`tokencraft run`:** runs `@main` and is the oracle the backends are compared against. It writes what the program wrote to standard output and standard error, and exits with the low 8 bits of `@main`'s result. A trap adds the one trap line on standard error and exits with status 70. Failures only the interpreter can see (`undefined`, `limit`, `unsupported`) add one line of the same shape and exit with status 3; a file that does not check prints its diagnostics on standard error and exits with status 1.

### Surface lowering

Surface exists only as these rewrites into Core.

| Surface form | Core lowering |
| --- | --- |
| `var`, `set` | Standard SSA construction: each `set` makes a fresh name; values live at a join become block parameters |
| `if` | `cbr` to then and else blocks, then a join block |
| `loop`, `for` | A header block whose parameters are the loop-carried values; `break` goes to the exit block, `continue` to the header |
| `for ... (each xs)` | An `i64` index loop over the slice's pointer and length; loads need no bounds check, so no `!trap` |
| `(at T xs i)` | Bounds check `cbr` to a trap block (code 2), then `load`; requires `!trap` |
| `match`, `try` | Load the tag, `switch` on it; `try` returns early on `.err` |
| Nested expressions | Evaluated left to right, depth first, each into a fresh `%` name |
| `(slice T)` | Two values: `ptr` and `i64` length |
| `#struct` | One value per scalar field when there are 4 or fewer fields; otherwise a frame slot and a `ptr` |
| `#enum`, `(result T E)` | An `i32` tag plus the payload values of the largest case |

Memory management in Surface is explicit: heap memory comes from an arena passed as a parameter to any `!alloc` function. There is no garbage collector.

### Lowering Core to the targets

| Core | x86-64 | AArch64 |
| --- | --- | --- |
| `(add i32 %a %b)` | `add r32, r32` or `lea` | `add w, w, w` |
| `(div_s i64 %a %b)` | zero test, `MIN / -1` test, `cqo`, `idiv` | `cbz` to trap, `MIN / -1` test, `sdiv` |
| `(shl i8 %a %n)` | `and cl, 7`, `shl r8, cl` | `and w, w, #7`, `lsl w` |
| `(lt_s i64 %a %b)` | `cmp`, `setl` | `cmp`, `cset lt` |
| `(sel i64 %c %a %b)` | `test`, `cmovne` | `tst`, `csel` |
| `(load i64 %q)` | `mov r64, [q]` | `ldr x, [q]` |
| `(cbr %c (to ...) (to ...))` | `test`, `jne`, `jmp` | `cbnz`, `b` |
| `(trap N "m")` | `call tokencraft_rt_trap` (never returns) | `bl tokencraft_rt_trap` |

Block parameters become parallel moves in each predecessor, with critical edges split first. v0 uses linear-scan register allocation and always keeps a frame pointer, so stack traces work. Register x18 is never used on Apple targets. The backend encodes machine code itself, and builds are deterministic: the same source gives the same bytes.

### What `tokencraft build` does today

`tokencraft build --target amd64|arm64 [-o OUT] [--asm OUT] FILE` compiles a Core module that has an `@main` to a static Linux executable. It writes the executable only where `-o` says and the assembly listing only where `--asm` says; with neither it only reports. The first backends are deliberately plain, and they are tested by running every example of the test suite natively and comparing it with `tokencraft run`:

- **Values live in frame slots.** Every value has an 8-byte slot below the frame pointer and is kept zero-extended to 64 bits. An operation loads its operands into scratch registers, computes, and stores the result, so the table above shows the instruction at the centre of each lowering, not the loads and stores around it. Linear-scan register allocation replaces this later; no program changes meaning when it does.
- **Block parameters** are slots 0, 1, 2... of the target block. A branch copies its arguments there, through the stack (x86-64) or spare slots (AArch64) when a plain copy would overwrite a value still to be read.
- **`(stack size align)`** moves the stack pointer when it runs, so each execution gives a fresh zero-filled slot, and they are all freed with the frame. A build accepts sizes up to 2^30 bytes.
- **Calls** follow the C calling convention of the target for scalars: integers, `bool`, `ptr` and `fnty` values in `rdi rsi rdx rcx r8 r9` or `x0` to `x7`, floats in `xmm0` to `xmm7` or `v0` to `v7`, the rest on the stack. A single result is returned as C returns it. Further results continue in `rdx rcx rsi rdi r8 r9 r10` and `xmm1` to `xmm7`, or in `x1` to `x7` and `v1` to `v7`; a function returns at most 8 integer and 8 float values. A `tail` whose arguments do not all fit in registers is refused with `unsupported`, because its frame is gone before the callee could read them.
- **Traps:** the start of the line a trap prints is laid out as read-only bytes when the program is built, one per trap site. A trapping check jumps to a stub that passes it to `tokencraft_rt_trap`, which writes it to standard error. The handler then follows the chain of frame pointers: each frame holds the address its function returns to, and a table with one row per call instruction, `tokencraft_rt_sites`, turns that address into the call's path. It prints those paths as the trace, closes the line and exits with status 70.
- **`fma`** is one instruction on both targets. On x86-64 that is `vfmadd213sd`, so a program that uses `fma` needs a processor with FMA3.
- **The executable** is an ELF file loaded at 0x400000 with no section headers: one read-and-execute segment holding the headers, the code and the trap lines, one read-and-write segment holding the `data` items, and a stack that is not executable. `_start` calls `@main` and exits with its result; `@rt.write` and `tokencraft_rt_trap` are the only other code the program did not write itself.
- **Not built yet:** `extern` items and Surface functions are refused with `unsupported`, and a module without `@main` with `no_main`. There is no optimiser.

## The standard library

The library is written in tokencraft, lives in the repository's `std/` folder, and is carried inside the `tokencraft` command, so a release stays one file and `(use @std.arena)` needs no path. Its modules are part of every program; a file given on the command line with the same module name takes the place of the built-in one. Like any module, it costs nothing in a build unless `@main` reaches it.

There are no generics (decision 3), so library routines take sizes as values and elements by pointer, and they are `!raw`.

**The developer handles memory; the toolchain shows where.** There is no `free` for a single object and no collector, and nothing reclaims memory behind a program's back, so the memory a program takes is the same sequence of requests on every machine and in every run. Dealing with memory that is no longer needed is the developer's work. For an agent it is not a chore: the report names the instruction, and the remedies are few. Use a container again instead of making a new one, `clear` it, or take a `mark` before a piece of work and `reset` the arena after it. What each container asks the developer to plan for is stated with it: which addresses go stale when it grows, and that the blocks it grew out of stay in the arena. The toolchain's part is to find the two things that go wrong: hanging memory, and a runaway, which is a program that allocates until the machine has none left.

**Hanging memory** is memory the program has no way to obtain again. An object that a list and an array both referred to is hanging once every reference to it has been abandoned: when it was removed from both, or when the list and the array are themselves hanging. Any part of it hangs with it; a field of the object is not kept by a reference that no longer exists. Memory is not hanging while some chain of addresses, starting from a value the program still holds, leads to any byte of it.

**A runaway is stopped by the memory budget.** A program that allocates without end reaches its budget, `@rt.pages` returns address 0, and the arena traps with code 5. The trap's trace names the instruction of the program that asked for the memory, and it is the same instruction in the interpreter and in a binary, because both count the same bytes against the same number. A runaway therefore ends in one line that says where, instead of a machine out of memory or a process killed by the system with no word.

**Hanging memory is found by the interpreter.** `tokencraft run --mem-report` and `tokencraft test --mem-report` record every allocation and, when the entry function returns or the run is stopped, report what the program can still reach and what is hanging:

```lisp
(trap 5 "out of memory" (at @std.arena/@grow/^full/0) (from @std.arena/@alloc/^grow/0 @std.vec/@reserve/^copy/2 @std.vec/@extend/^entry/0 @t.garbage/@numbers/^entry/1 @t.garbage/@main/^loop/0))
(memory (budget 1048576) (taken 1048576) (allocated 1037320) (reachable 8080) (hanging 1029240))
(site @t.garbage/@numbers/^entry/1 (reachable (blocks 1) (bytes 8000)) (hanging (blocks 129) (bytes 1024080)))
(site @t.garbage/@numbers/^entry/0 (reachable (blocks 2) (bytes 80)) (hanging (blocks 129) (bytes 5160)))
```

- **`memory`** gives the budget, the bytes taken from `@rt.pages`, and the bytes of every allocation the program still has, split into reachable and hanging. Memory given back by a `reset` is in neither: it is the arena's again.
- **`site`** lines split the same by the instruction that asked for the memory, the most hanging bytes first. Memory a container takes is charged to the nearest call outside the library, so the line names the program's own `push`, not the arena.
- **Reaching is by address.** The search starts from what the program holds at that moment: the values of the current block of every function still running, their `stack` slots, and the `data` items. Any 8 bytes there that are an address inside an allocation reach it, and its bytes are then searched the same way, at every byte offset. An address anywhere inside an allocation reaches all of it, so holding the address of one field keeps the object. An address just past the end does not.
- **Block closure makes holding exact.** A Core block holds only its `in` values and its own lets, so a value not passed on to the next block is no longer held, and the report sees that.
- **The containers clear what they give up.** `pop`, `clear` and `remove` zero the element they vacate, so an address that was removed from a container cannot keep its object reachable from inside the container's memory.
- **The search is cautious in one direction.** A number that happens to equal an address inside an allocation counts as reaching it, so the report can call reachable what is in truth hanging, never the reverse. The interpreter's heap addresses start at 2^44, far from ordinary numbers.
- **The report is facts, not a verdict.** Some hanging memory is expected: the block a vector grew out of hangs by design. What marks a leak is hanging memory that grows with the work done, as on the first `site` line above. Nothing fails a run for hanging memory; the budget is what stops a program.
- **Only the interpreter reports.** A binary enforces the budget and prints the trace; it does not record allocations.

### `@std.arena`

Heap memory in tokencraft comes from arenas. An arena is the address of its header; it takes memory from `@rt.pages` in chunks and hands it out by moving a pointer. Nothing is freed one piece at a time.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.arena.new` | `(params %first i64) (rets ptr) (eff !alloc !raw !trap)` | A new arena whose first chunk holds at least `first` bytes |
| `@std.arena.alloc` | `(params %a ptr %size i64 %align i64) (rets ptr) (eff !alloc !raw !trap)` | The address of `size` zero-filled bytes, a multiple of `align`, which is a power of two |
| `@std.arena.mark` | `(params %a ptr) (rets ptr) (eff !raw)` | The arena's position now |
| `@std.arena.reset` | `(params %a ptr %mark ptr) (rets) (eff !raw !trap)` | Gives back everything allocated since `mark` was taken |

- Memory from `alloc` is always zero, also when it was given back by a `reset` and is used again.
- When a chunk is full the arena moves to the next one, asking `@rt.pages` for a new chunk twice the size of the last, up to 64 MiB, or as large as one allocation needs. After a `reset` the chunks it already has are used again before any new one is made.
- An address allocated after a mark is dead once the arena is reset to that mark. Using it afterwards is a `!raw` error that neither the interpreter nor a binary can detect, because the memory is still the arena's.
- Traps: code 4 for a negative size, an `align` that is not a power of two, or a mark that is not from this arena; code 5, `"out of memory"`, when `@rt.pages` returns address 0.

### `@std.vec`

A growable array of elements of one size, kept in an arena. A vector is the address of its header. The element size is a value given once, to `new`; elements are passed by address and copied in and out, so one vector holds `i64`, `f64` or a 24-byte record equally, and a vector of 1-byte elements is the byte buffer.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.vec.new` | `(params %a ptr %elem i64) (rets ptr) (eff !alloc !raw !trap)` | An empty vector in arena `a` of elements `elem` bytes long |
| `@std.vec.len` | `(params %v ptr) (rets i64) (eff !raw)` | The number of elements |
| `@std.vec.at` | `(params %v ptr %i i64) (rets ptr) (eff !raw !trap)` | The address of element `i`; traps with code 2 unless `0 <= i < len` |
| `@std.vec.data` | `(params %v ptr) (rets ptr) (eff !raw)` | The address of element 0; the elements lie one after another |
| `@std.vec.push` | `(params %v ptr %x ptr) (rets) (eff !alloc !raw !trap)` | Adds a copy of the element at `x` at the end |
| `@std.vec.append` | `(params %v ptr %p ptr %n i64) (rets) (eff !alloc !raw !trap)` | Adds copies of the `n` elements at `p`, which may point into the vector itself |
| `@std.vec.extend` | `(params %v ptr %n i64) (rets ptr) (eff !alloc !raw !trap)` | Adds `n` zero-filled elements and returns the address of the first |
| `@std.vec.reserve` | `(params %v ptr %extra i64) (rets) (eff !alloc !raw !trap)` | Makes room for `extra` more elements |
| `@std.vec.pop` | `(params %v ptr %out ptr) (rets) (eff !raw !trap)` | Removes the last element, copying it to `out`; traps with code 2 when empty |
| `@std.vec.clear` | `(params %v ptr) (rets) (eff !raw)` | Removes every element and keeps the memory |

- **Growing moves the elements** to a block at least twice as large; the old block stays in the arena until a `reset`. An address from `at`, `data` or `extend` is dead once the vector has grown: read the element again through `at`.
- **Only `at` and `pop` are bounds-checked.** Reading through an address past the element it was given for is a `!raw` error like any other.
- Traps: code 2 for an index out of bounds; code 4 for an element size that is not positive or a negative count; code 5 when the arena has no memory or a size does not fit in 64 bits.

### `@std.list`

A doubly linked list of elements of one size, kept in an arena. A list is the address of its header and a position in it is the address of a node. Address 0 means no node: `first` and `last` return it for an empty list, `next` and `prev` at the ends, so a walk ends on `(eq ptr %n 0)`.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.list.new` | `(params %a ptr %elem i64) (rets ptr) (eff !alloc !raw !trap)` | An empty list in arena `a` of elements `elem` bytes long |
| `@std.list.len` | `(params %l ptr) (rets i64) (eff !raw)` | The number of elements |
| `@std.list.first`, `last` | `(params %l ptr) (rets ptr) (eff !raw)` | The first or last node, or address 0 |
| `@std.list.next`, `prev` | `(params %n ptr) (rets ptr) (eff !raw)` | The node after or before `n`, or address 0 |
| `@std.list.value` | `(params %n ptr) (rets ptr) (eff)` | The address of the element in node `n` |
| `@std.list.push_back`, `push_front` | `(params %l ptr %x ptr) (rets ptr) (eff !alloc !raw !trap)` | Adds a copy of the element at `x` at that end and returns its node |
| `@std.list.insert_after`, `insert_before` | `(params %l ptr %at ptr %x ptr) (rets ptr) (eff !alloc !raw !trap)` | Adds a copy of the element at `x` next to node `at` and returns its node |
| `@std.list.remove` | `(params %l ptr %n ptr) (rets) (eff !raw)` | Takes node `n` out of the list |
| `@std.list.pop_front`, `pop_back` | `(params %l ptr %out ptr) (rets) (eff !raw !trap)` | Removes the element at that end, copying it to `out`; traps with code 2 when empty |

- **A node's address stays good** until that node is removed, however the list changes around it. This is what the list offers over the vector, whose elements move.
- **A removed node is used again** by the same list for a later element, so a list that stays the same length takes no more memory from its arena. A removed node's address is dead at once: when removing during a walk, read `next` first.
- **Nothing checks that a node belongs to the list** it is passed with; that is a `!raw` error like any other.
- Traps: code 2 for a pop on an empty list; code 4 for an element size that is not positive; code 5 when the arena has no memory.

### `@std.map`

A hash map from keys of one size to values of one size, kept in an arena. A map is the address of its header. A value size of 0 makes it a set.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.map.new` | `(params %a ptr %ksize i64 %vsize i64) (rets ptr) (eff !alloc !raw !trap)` | An empty map in arena `a` |
| `@std.map.len` | `(params %m ptr) (rets i64) (eff !raw)` | The number of keys |
| `@std.map.put` | `(params %m ptr %key ptr %value ptr) (rets bool) (eff !alloc !raw !trap)` | Sets the key's value to a copy of the value at `value`; true if the key is new |
| `@std.map.get` | `(params %m ptr %key ptr) (rets ptr) (eff !raw)` | The address of the key's value, or address 0 |
| `@std.map.has` | `(params %m ptr %key ptr) (rets bool) (eff !raw)` | Whether the map has the key |
| `@std.map.remove` | `(params %m ptr %key ptr) (rets bool) (eff !raw)` | Removes the key; true if the map had it |
| `@std.map.next` | `(params %m ptr %i i64) (rets i64) (eff !raw)` | The number of the first entry at or after number `i`, or -1 |
| `@std.map.key_at`, `value_at` | `(params %m ptr %i i64) (rets ptr) (eff !raw !trap)` | The address of the key or value of entry number `i`; traps with code 2 unless `next` could have returned `i` |
| `@std.map.hash` | `(params %p ptr %n i64) (rets i64) (eff !raw)` | The hash the map uses, of the `n` bytes at `p` |

- **Keys are compared byte for byte.** Two keys are the same key exactly when their `ksize` bytes are equal, so the floats `0.0` and `-0.0` are two keys, and a record used as a key must have its unused bytes cleared.
- **The hash is fixed:** 64-bit FNV-1a over the key's bytes, with no seed. Nothing in a map depends on the machine or the run.
- **A walk is in the order the keys were put.** It starts with `(call @std.map.next %m 0)` and goes on with one more than the last number until the result is -1. Replacing a key's value keeps its place; a key put again after being removed goes to the end.
- **A `put` of a new key may move the entries.** Addresses from `get`, `key_at` and `value_at`, and entry numbers from `next`, are dead after it. Replacing the value of a key the map already has moves nothing.
- **Removed entries are cleared out** when the entries are next moved, so a map whose keys come and go stays the same size. The blocks it moved out of stay in the arena until a `reset`, like a vector's.
- Traps: code 2 for an entry number that is out of range or removed; code 4 for a key size that is not positive, or a size that is negative or above 2^30; code 5 when the arena has no memory.

### Cryptography

The modules from here to the end of this section are cryptographic. They follow the rules of the rest of the library (addresses and lengths, no generics, traps 2, 4 and 5 only), and four more of their own:

- **Unaudited.** They are written from the standards and tested against independent implementations, but nobody has reviewed them for side channels or misuse, and they are not ready for production use.
- **No randomness comes from the runtime.** v0 has no entropy source, so no function here makes a key, a nonce or a salt out of nothing: a function that needs random bytes takes them as an argument, and getting them from a good source is the caller's work. Each such function says so.
- **Failure is a value, not a trap.** A tag that does not match, a padding that does not check or a malformed key is reported in the result, and nothing is written to the output that depends on the secret. Traps are for a caller's mistake: code 4 for a negative length or a size the algorithm does not allow.
- **Timing.** Where the algorithm allows, secret bytes never decide a branch or an address: comparisons accumulate a difference instead of stopping early, and choices between two secret values are made with arithmetic. Where a module does index a table by secret data, its comment says so. None of this has been measured, and the code generators make no promise to keep it, so no module claims to run in constant time.

A context or a key schedule is memory the caller owns, of a size the module names in a `const`; a frame slot from `(stack ...)` or arena memory both serve.

### `@std.sha2`

SHA-256, SHA-384 and SHA-512 as FIPS 180-4 defines them. The functions below are the SHA-256 ones; `sha384` and `sha512` have the same four each, and share the context size `@std.sha2.sha512_ctx`.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.sha2.sha256` | `(params %p ptr %n i64 %out ptr) (rets) (eff !raw !trap)` | Writes the digest of the `n` bytes at `p` to `out` |
| `@std.sha2.sha256_init` | `(params %c ptr) (rets) (eff !raw)` | Starts a hash in the context at `c` |
| `@std.sha2.sha256_update` | `(params %c ptr %p ptr %n i64) (rets) (eff !raw !trap)` | Adds the `n` bytes at `p` to the hash |
| `@std.sha2.sha256_final` | `(params %c ptr %out ptr) (rets) (eff !raw)` | Writes the digest to `out` and clears the context |

- **Sizes** are consts: a context is `sha256_ctx` (104) or `sha512_ctx` (200) bytes, aligned to 8; a digest is `sha256_len` (32), `sha384_len` (48) or `sha512_len` (64) bytes.
- **One-shot and incremental agree:** any split of a message into `update` calls, empty ones included, gives the digest of the whole.
- **`final` ends the hash.** The context is zero afterwards and needs `init` before it is used again.
- No branch and no address depends on the message bytes, only on lengths.
- Traps: code 4 for a negative length.

### `@std.sha3`

SHA3-256, SHA3-512, SHAKE128 and SHAKE256 as FIPS 202 defines them, over one Keccak-f[1600]. All four are one sponge: a context of `@std.sha3.ctx` (232) bytes, aligned to 8, that `absorb` feeds and `squeeze` reads, so a SHAKE takes its input and gives its output in as many pieces as the caller likes. That is what ML-KEM needs of it.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.sha3.sha3_256`, `sha3_512` | `(params %p ptr %n i64 %out ptr) (rets) (eff !raw !trap)` | Writes the 32- or 64-byte digest of the `n` bytes at `p` to `out` |
| `@std.sha3.shake128`, `shake256` | `(params %p ptr %n i64 %out ptr %m i64) (rets) (eff !raw !trap)` | Writes `m` bytes of output for the `n` bytes at `p` to `out` |
| `@std.sha3.sha3_256_init`, `sha3_512_init`, `shake128_init`, `shake256_init` | `(params %c ptr) (rets) (eff !raw)` | Starts that function in the context at `c` |
| `@std.sha3.absorb` | `(params %c ptr %p ptr %n i64) (rets) (eff !raw !trap)` | Adds the `n` bytes at `p` to the input |
| `@std.sha3.squeeze` | `(params %c ptr %out ptr %n i64) (rets) (eff !raw !trap)` | Writes the next `n` bytes of output to `out` |
| `@std.sha3.sha3_256_final`, `sha3_512_final` | `(params %c ptr %out ptr) (rets) (eff !raw !trap)` | Writes the digest to `out` and clears the context |
| `@std.sha3.keccak` | `(params %s ptr) (rets) (eff !raw)` | Keccak-f[1600] on the 25 lanes at `s` |

- **The first `squeeze` ends the input:** it pads and permutes, and every later `squeeze` continues the same output stream, so reading 3 bytes 100 times gives the first 300 bytes.
- **A context is not cleared by `squeeze`,** because more output may be wanted; a caller that absorbed a secret clears the 232 bytes itself when done. The one-shot calls and the two `final` functions do clear.
- No branch and no address depends on the bytes absorbed or squeezed, only on lengths.
- Traps: code 4 for a negative length, for `absorb` after a `squeeze`, and for a `final` after a `squeeze`.

### `@std.hmac`

HMAC as RFC 2104 and FIPS 198-1 define it, over the three hashes of `@std.sha2`. The hash is chosen by a number, `alg`: 256, 384 or 512. A tag is as long as the hash's digest, which `len` returns.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.hmac.sha256`, `sha384`, `sha512` | `(params %key ptr %klen i64 %p ptr %n i64 %out ptr) (rets) (eff !raw !trap)` | Writes the tag of the `n` bytes at `p` under the `klen`-byte key to `out` |
| `@std.hmac.mac` | `(params %alg i64 %key ptr %klen i64 %p ptr %n i64 %out ptr) (rets) (eff !raw !trap)` | The same, with the hash `alg` names |
| `@std.hmac.init` | `(params %c ptr %alg i64 %key ptr %klen i64) (rets) (eff !raw !trap)` | Starts a MAC in the context at `c`, which is `@std.hmac.ctx` (336) bytes, aligned to 8 |
| `@std.hmac.update` | `(params %c ptr %p ptr %n i64) (rets) (eff !raw !trap)` | Adds the `n` bytes at `p` to the message |
| `@std.hmac.final` | `(params %c ptr %out ptr) (rets) (eff !raw !trap)` | Writes the tag to `out` and clears the context |
| `@std.hmac.len` | `(params %alg i64) (rets i64) (eff !trap)` | The tag length: 32, 48 or 64 |
| `@std.hmac.equal` | `(params %a ptr %b ptr %n i64) (rets bool) (eff !raw !trap)` | Whether the `n` bytes at `a` and at `b` are the same, reading every byte |

- **A key of any length is taken,** as the RFC says: one longer than the hash's block is hashed first. The module does not judge whether a key is long enough to be secure.
- **Check a tag with `equal`,** never with a loop that stops at the first difference: it accumulates the differences of all `n` bytes and tests once at the end.
- No branch and no address depends on key or message bytes, only on lengths and on `alg`.
- Traps: code 4 for a negative length or an `alg` that is not 256, 384 or 512.

### `@std.hkdf`

HKDF as RFC 5869 defines it, over `@std.hmac`, with the same `alg`.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.hkdf.extract` | `(params %alg i64 %salt ptr %slen i64 %ikm ptr %ilen i64 %prk ptr) (rets) (eff !raw !trap)` | Writes the pseudorandom key for the keying material at `ikm` and the salt to `prk`: as many bytes as the hash gives |
| `@std.hkdf.expand` | `(params %alg i64 %prk ptr %plen i64 %info ptr %ilen i64 %out ptr %n i64) (rets) (eff !raw !trap)` | Writes `n` bytes of output keying material to `out`, from the key at `prk` and the context at `info` |

- **A salt of length 0** is the RFC's default salt of zeros. HKDF does not make randomness: a salt, if wanted, is random bytes the caller brings.
- Traps: code 4 for a negative length, a bad `alg`, or an `n` above 255 times the hash's length.

### `@std.aes`

AES-256 as FIPS 197 defines it, with CTR mode (NIST SP 800-38A) and GCM (NIST SP 800-38D). A key is 32 bytes; `expand` turns it into a key schedule of `@std.aes.schedule` (240) bytes that the caller owns, aligned to 4, and every other function takes the schedule. A GCM tag is 16 bytes.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.aes.expand` | `(params %ks ptr %key ptr) (rets) (eff !raw)` | Writes the key schedule of the 32-byte key to `ks` |
| `@std.aes.encrypt_block`, `decrypt_block` | `(params %ks ptr %in ptr %out ptr) (rets) (eff !raw)` | Encrypts or decrypts the 16-byte block at `in` to `out` |
| `@std.aes.ctr` | `(params %ks ptr %counter ptr %in ptr %out ptr %n i64) (rets) (eff !raw !trap)` | CTR mode over the `n` bytes at `in`, starting from the 16-byte counter block at `counter`, which is left at the next unused value |
| `@std.aes.gcm_seal` | `(params %ks ptr %iv ptr %ivlen i64 %aad ptr %alen i64 %in ptr %n i64 %out ptr %tag ptr) (rets) (eff !raw !trap)` | Encrypts the `n` bytes at `in` to `out` and writes the tag over them and the associated data to `tag` |
| `@std.aes.gcm_open` | `(params %ks ptr %iv ptr %ivlen i64 %aad ptr %alen i64 %in ptr %n i64 %tag ptr %out ptr) (rets bool) (eff !raw !trap)` | Checks the tag, and only if it is right decrypts the `n` bytes at `in` to `out` and returns true |

- **The nonce is the caller's.** Nothing here is random. A CTR counter block or a GCM nonce used twice under one key breaks the mode: in GCM it gives away the authentication key. A GCM nonce may be any length of at least one byte; 12 bytes is the one the standard recommends.
- **`gcm_open` writes nothing on a wrong tag,** and compares the whole tag before its one branch on the result.
- `in` and `out` may be the same address in every function.
- **The CTR counter** is one 128-bit big-endian number. A message may be passed in several calls if every call but the last is a multiple of 16 bytes long.
- **Timing: the cipher is table-based.** `encrypt_block`, `decrypt_block` and `expand` look bytes up in the S-box at indices that depend on the key and the data, so on a machine with a data cache their timing can leak them, and this module does not defend against that. GCM's multiplication and tag comparison use no table and no branch on secret data.
- Traps: code 4 for a negative length, an empty GCM nonce, or a GCM plaintext above 2^36 - 32 bytes.

### `@std.mlkem`

ML-KEM-1024 as FIPS 203 defines it: the key-encapsulation mechanism at security category 5. An encapsulation key is `@std.mlkem.ek_len` (1568) bytes, a decapsulation key `dk_len` (3168), a ciphertext `ct_len` (1568) and a shared secret `ss_len` (32).

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.mlkem.keygen` | `(params %d ptr %z ptr %ek ptr %dk ptr) (rets) (eff !raw !trap)` | Writes the key pair that follows from the two 32-byte seeds at `d` and `z` |
| `@std.mlkem.encaps` | `(params %ek ptr %eklen i64 %m ptr %ct ptr %ss ptr) (rets bool) (eff !raw !trap)` | Writes a ciphertext for the key at `ek` and the shared secret it carries, from the 32 bytes at `m`; false, with nothing written, if the key is malformed |
| `@std.mlkem.decaps` | `(params %dk ptr %dklen i64 %ct ptr %ctlen i64 %ss ptr) (rets bool) (eff !raw !trap)` | Writes the shared secret for the ciphertext at `ct`; false, with nothing written, if the key or a length is malformed |
| `@std.mlkem.check_ek` | `(params %ek ptr %n i64) (rets bool) (eff !raw)` | Whether the `n` bytes at `ek` are a well-formed encapsulation key |
| `@std.mlkem.check_dk` | `(params %dk ptr %n i64) (rets bool) (eff !raw !trap)` | Whether the `n` bytes at `dk` are a well-formed decapsulation key |

- **The random bytes are the caller's.** `keygen` and `encaps` are the standard's internal functions, `ML-KEM.KeyGen_internal(d, z)` and `ML-KEM.Encaps_internal(ek, m)`: the same inputs give the same outputs. The seeds `d` and `z` and the message `m` must each be 32 fresh bytes from a good random source, used once and kept secret. A key or a ciphertext made from guessable bytes protects nothing.
- **The checks are the standard's.** An encapsulation key must be 1568 bytes whose 12-bit numbers are all below 3329. A decapsulation key must be 3168 bytes whose stored hash is the SHA3-256 digest of the encapsulation key inside it, and a ciphertext must be 1568 bytes. The hash check does not show that the secret half of a decapsulation key belongs to the public half.
- **A wrong ciphertext is not a failure.** `decaps` returns true for any ciphertext of the right length. One that was changed, or made for another key, gives a secret that depends on the key and the ciphertext and matches nobody's: the standard's implicit rejection. The choice between the two secrets is made with a mask after comparing every byte.
- No branch, no address and no division depends on secret data: reduction modulo 3329 and compression multiply and shift. The branches on data are on public values, in the sampling of the matrix and the checks of the keys.
- It does not trap on any input of its own; `!trap` is there because `@std.sha3` has it.

### `@std.bigint`

Unsigned numbers of many words, and arithmetic modulo an odd number: what `@std.rsa` is built on. A number of `n` limbs is `4 n` bytes at an address the caller owns, aligned to 4: `n` values of `i32`, the least significant first. A result may be the same address as an operand unless a row says otherwise.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.bigint.from_bytes` | `(params %x ptr %n i64 %p ptr %len i64) (rets) (eff !raw !trap)` | Writes to `x` the number that the `len` bytes at `p` spell, the most significant first |
| `@std.bigint.to_bytes` | `(params %x ptr %n i64 %out ptr %len i64) (rets bool) (eff !raw !trap)` | Writes `x` as `len` bytes, the most significant first; false if it does not fit |
| `@std.bigint.add`, `sub` | `(params %r ptr %a ptr %b ptr %n i64) (rets i64) (eff !raw)` | Writes `a + b` or `a - b` to `r` and returns the carry or the borrow out of the top |
| `@std.bigint.mul` | `(params %r ptr %a ptr %b ptr %n i64) (rets) (eff !raw)` | Writes the product to `r`, which is `2 n` limbs and must not overlap the operands |
| `@std.bigint.lt`, `eq` | `(params %a ptr %b ptr %n i64) (rets bool) (eff !raw)` | Whether `a` is less than `b`, or equal to it |
| `@std.bigint.is_zero` | `(params %a ptr %n i64) (rets bool) (eff !raw)` | Whether `a` is zero |
| `@std.bigint.select` | `(params %r ptr %a ptr %b ptr %n i64 %take bool) (rets) (eff !raw)` | Writes `a` to `r` if `take` is true and `b` if not, without a branch |
| `@std.bigint.mont_init` | `(params %ctx ptr %m ptr %n i64) (rets bool) (eff !raw)` | Sets a Montgomery context of `@std.bigint.mont_size` (1040) bytes, aligned to 8, for the modulus `m`; false unless `m` is odd, above 1, and of 1 to `max_limbs` (128) limbs |
| `@std.bigint.mont_mul` | `(params %ctx ptr %r ptr %a ptr %b ptr) (rets) (eff !raw)` | Writes `a b / 2^(32 n)` modulo the modulus to `r`; one operand must be below the modulus |
| `@std.bigint.mod_wide` | `(params %ctx ptr %r ptr %x ptr) (rets) (eff !raw)` | Writes the number `x` of `2 n` limbs, modulo the modulus, to `r` |
| `@std.bigint.mont_pow` | `(params %ctx ptr %r ptr %a ptr %e ptr %elimbs i64) (rets) (eff !raw)` | Writes `a` to the power `e`, modulo the modulus, to `r`; for a secret exponent |
| `@std.bigint.pow_public` | `(params %ctx ptr %r ptr %a ptr %e ptr %elimbs i64) (rets) (eff !raw)` | The same result, for a public exponent only |

- **A modulus is at most 4096 bits,** 128 limbs, and a context serves one modulus.
- **The limb counts are public; the numbers need not be.** No function but `pow_public` branches on a number or uses one as an address. `mont_pow` takes the exponent four bits at a time, and for each four bits squares four times, reads all sixteen entries of its table and multiplies once. `pow_public` multiplies only where a bit of the exponent is set, so its time shows the exponent: it is for exponents like 65537.
- **The multiplication is the machine's.** Whether a processor multiplies two 32-bit numbers in the same time for all operands is outside this module.
- Division, greatest common divisors and inverses are not here; the inverse modulo a prime `p` is the power `p - 2`.
- Traps: code 4 from `from_bytes` if `len` is negative or more than `4 n`, and from `to_bytes` if `len` is negative.

### `@std.rsa`

RSA as RFC 8017 (PKCS #1 version 2.2) defines it: encryption with RSAES-OAEP and signatures with RSASSA-PSS, both with SHA-512 as the hash and MGF1 over SHA-512 as the mask generation function. A modulus may be up to 4096 bits. Numbers enter and leave as bytes with the most significant first, as the RFC writes them; a ciphertext and a signature are as many bytes as the modulus.

A key is a record the caller owns, aligned to 8: `@std.rsa.public_size` (1584) bytes for a public key and `private_size` (4440) for a private one. A private key may be given wherever a public one is asked for.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.rsa.public_init` | `(params %key ptr %n ptr %nlen i64 %e ptr %elen i64) (rets bool) (eff !raw !trap)` | Sets a public key from the modulus and the public exponent |
| `@std.rsa.private_init` | `(params %key ptr %n ptr %nlen i64 %e ptr %elen i64 %p ptr %q ptr %dp ptr %dq ptr %qinv ptr) (rets bool) (eff !raw !trap)` | Sets a private key from the modulus, the public exponent, and `p`, `q`, `dP`, `dQ` and `qInv`, each half as many bytes as the modulus |
| `@std.rsa.oaep_encrypt` | `(params %key ptr %msg ptr %mlen i64 %label ptr %llen i64 %seed ptr %out ptr) (rets bool) (eff !raw !trap)` | Encrypts the message with the 64-byte seed and writes the ciphertext; false if the message is too long |
| `@std.rsa.oaep_decrypt` | `(params %key ptr %ct ptr %clen i64 %label ptr %llen i64 %out ptr) (rets i64) (eff !raw !trap)` | Decrypts, writes the message and returns its length; -1, with nothing written, if the ciphertext does not decode |
| `@std.rsa.pss_sign` | `(params %key ptr %msg ptr %mlen i64 %salt ptr %slen i64 %sig ptr) (rets bool) (eff !raw !trap)` | Signs the message with the given salt and writes the signature; false if the salt is too long for the modulus or the result fails its check |
| `@std.rsa.pss_verify` | `(params %key ptr %msg ptr %mlen i64 %sig ptr %siglen i64 %slen i64) (rets bool) (eff !raw !trap)` | Whether the signature is one of the message, made with a salt of `slen` bytes |
| `@std.rsa.pss_sign_hash`, `pss_verify_hash` | as above, with `%mhash ptr` in place of `%msg ptr %mlen i64` | The same for a caller that has the 64-byte SHA-512 digest of the message |
| `@std.rsa.keygen` | `(params %k i64 %seed ptr %slen i64 %n ptr %p ptr %q ptr %dp ptr %dq ptr %qinv ptr) (rets bool) (eff !raw !trap)` | Makes a key with a modulus of `k` bytes and the exponent 65537 from the seed, and writes the six numbers `private_init` takes; false unless `k` is a multiple of 8 from 64 to 512 and the seed is at least 32 bytes |
| `@std.rsa.public_op`, `private_op` | `(params %key ptr %out ptr %in ptr) (rets bool) (eff !raw)` | The RFC's primitives on numbers of the key's limbs; false if the number is not below the modulus, or if the private result fails its check |

- **The random bytes are the caller's.** OAEP needs a seed of 64 bytes and PSS a salt, 64 bytes by custom; both must be fresh from a good random source for every call. A salt of no bytes is allowed and gives a signature that depends on the message alone. `keygen` takes a seed the same way.
- **A key is checked when it is set.** The modulus must be odd and at most 512 bytes, and the exponent odd, at least 3 and below the modulus. A private key's modulus must be a multiple of 8 bytes long, with `p q` equal to it and `qInv q` equal to 1 modulo `p`; the two primes are then the same length, which is what the usual tools make. That `dP` and `dQ` belong to the primes is not checked, and nothing checks that `p` and `q` are prime.
- **A private-key result is checked before it leaves.** It is raised to the public exponent and compared with the input, so a hardware fault or an inconsistent key gives false and no output, never a wrong signature, which could give the key away.
- **Decryption says only that it failed.** A wrong key, a wrong label and a damaged ciphertext all return -1 with nothing written, and every byte of the padding is examined before the one branch on the verdict. The message may be up to the modulus length less 130 bytes, and `out` must have room for that.
- **Verification takes the salt length,** as the RFC's does: a signature made with another length is refused.
- **A key is a function of its seed.** `keygen` feeds the seed, then the two bytes of `k`, to SHAKE256, and takes everything from that stream. A candidate for a prime is the next `k / 2` bytes, the least significant first, with its two top bits and its two bottom bits set; it is passed over if an odd prime below 1024 divides it or if it is 1 modulo 65537, and kept if it passes ten rounds of the Miller-Rabin test, each with the next `k / 2` bytes of the stream, reduced modulo the candidate, as its base. The first prime kept is followed by the next one that differs from it in its top 96 bits, and `p` is the larger of the two. Both primes are 3 modulo 4, and the modulus has all its `8 k` bits. The procedure is this library's own, so the same seed gives another key in another library; whoever knows the seed knows the key. The time taken shows how many candidates were passed over, and nothing of the primes kept. A `k` below 256 makes a key too short to be safe, and the function does not refuse it.
- Private-key operations use the Chinese remainder theorem and `@std.bigint.mont_pow`. There is no blinding, because blinding needs random numbers.
- A private-key operation at 4096 bits takes about 600 million steps in the interpreter, above the default `--fuel` of 100 million; one at 2048 bits takes about 75 million. Making a key of 4096 bits needs some hundred such exponentiations and is not practical in the interpreter: it is a matter for a build.
- Traps: code 4 for a negative length.

### `@std.chacha`

ChaCha20, Poly1305 and the AEAD made of the two, as RFC 8439 defines them. A key is 32 bytes, a nonce 12 and a tag 16.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.chacha.seal` | `(params %key ptr %nonce ptr %aad ptr %alen i64 %in ptr %n i64 %out ptr %tag ptr) (rets) (eff !raw !trap)` | ChaCha20-Poly1305: encrypts the `n` bytes at `in` to `out` and writes the tag over them and the associated data to `tag` |
| `@std.chacha.open` | `(params %key ptr %nonce ptr %aad ptr %alen i64 %in ptr %n i64 %tag ptr %out ptr) (rets bool) (eff !raw !trap)` | Checks the tag, and only if it is right decrypts the `n` bytes at `in` to `out` and returns true |
| `@std.chacha.xor` | `(params %key ptr %nonce ptr %counter i64 %in ptr %out ptr %n i64) (rets) (eff !raw !trap)` | ChaCha20 alone: combines the `n` bytes at `in` with the key stream that starts at block `counter` |
| `@std.chacha.block` | `(params %key ptr %counter i32 %nonce ptr %out ptr) (rets) (eff !raw)` | Writes the 64 bytes of key stream of one block |
| `@std.chacha.poly1305` | `(params %key ptr %p ptr %n i64 %tag ptr) (rets) (eff !raw !trap)` | Poly1305 alone: the tag of the `n` bytes at `p` under a 32-byte one-time key |

- **The nonce is the caller's.** Nothing here is random, and a nonce used twice under one key gives away the difference of the plaintexts and lets tags be forged. A Poly1305 key is for one message; the AEAD makes its own from the key and the nonce.
- **`open` writes nothing on a wrong tag,** and compares the whole tag before its one branch on the result. `in` and `out` may be the same address.
- There are no tables and no branches on secret data: ChaCha20 is additions, rotations and exclusive ors, and Poly1305 multiplies limbs of 26 bits and reduces with masks.
- Traps: code 4 for a negative length, a plaintext above 2^38 - 64 bytes, or, in `xor`, a counter outside 0 to 2^32 - 1 or one that the blocks needed would take past 2^32.

### `@std.x25519`

The Diffie-Hellman function X25519 on Curve25519, as RFC 7748 defines it. A private key, a public key and a shared secret are 32 bytes each.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.x25519.public` | `(params %out ptr %key ptr) (rets) (eff !raw)` | Writes to `out` the public key of the private key at `key` |
| `@std.x25519.shared` | `(params %out ptr %key ptr %point ptr) (rets bool) (eff !raw)` | Writes to `out` the secret that the private key at `key` shares with the public key at `point`; false if the secret is all zeros |

- **The private key is the caller's:** 32 fresh random bytes from a good source, because nothing here is random. It is clamped as the RFC says, so any 32 bytes are a key, and the top bit of the other side's public key is ignored.
- **A false result means the secret must not be used.** The other side sent a point of small order, and the secret is all zeros whatever the private key is. The zeros are written all the same, and the check reads every byte before its one branch.
- **The secret is not a key.** Pass it through `@std.hkdf` with both public keys before using it as one.
- The ladder takes the same 255 steps for every key and swaps by masks; reduction is by carries and masks, with no branch and no address that depends on a secret.
- The module also holds the arithmetic modulo 2^255 - 19 (`fe_add`, `fe_sub`, `fe_mul`, `fe_invert`, `fe_from_bytes`, `fe_to_bytes`, `fe_swap`, `fe_carry`) on elements of 16 limbs of `i64`, 128 bytes aligned to 8, for the modules built on the same field.

### `@std.ed25519`

The signature scheme Ed25519, as RFC 8032 defines it: the plain scheme, with no context and no prehash. A private key is the RFC's 32-byte seed, a public key is 32 bytes and a signature 64.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.ed25519.public` | `(params %out ptr %seed ptr) (rets) (eff !raw !trap)` | Writes to `out` the public key of the private key at `seed` |
| `@std.ed25519.sign` | `(params %sig ptr %seed ptr %msg ptr %n i64) (rets) (eff !raw !trap)` | Writes to `sig` the signature of the `n` bytes at `msg` under the private key at `seed` |
| `@std.ed25519.verify` | `(params %sig ptr %key ptr %msg ptr %n i64) (rets bool) (eff !raw !trap)` | Whether `sig` is the signature of the `n` bytes at `msg` under the public key at `key` |

- **The seed is the caller's:** 32 fresh random bytes from a good source, because nothing here is random. Signing itself needs no random bytes: the same key and message always give the same signature.
- **`sign` works the public key out from the seed** rather than taking it from the caller, because a signature made with a public key that does not belong to the seed gives the private key away. That makes a signature cost two multiplications of the base point instead of one. `sig` may be the same address as `msg`.
- **`verify` is as strict as the RFC.** It is false for a signature whose second half is not below the order of the base point, so one signature cannot be rewritten into another that passes, and for a public key that is not the one spelling of a point: y not below 2^255 - 19, no x on the curve, or x = 0 with the sign bit set. OpenSSL takes the first and the last of those keys; this module does not.
- **Keys of small order are not refused,** as the RFC does not refuse them: under such a key a signature can pass for many messages. A caller that needs a key to commit to its messages must check the key itself.
- In `public` and `sign` no branch and no address depends on secret data: the ladder takes the same 256 steps for every scalar and swaps by masks. `verify` works on public data only.
- Traps: code 4 for a negative length.

### `@std.mldsa`

ML-DSA-87, as FIPS 204 defines it: the signature scheme at security category 5. A public key is `@std.mldsa.pk_len` (2592) bytes, a private key `sk_len` (4896), a signature `sig_len` (4627), and the seed and `rnd` 32 bytes each.

| Function | Signature | Behaviour |
| --- | --- | --- |
| `@std.mldsa.keygen` | `(params %pk ptr %sk ptr %seed ptr) (rets) (eff !raw !trap)` | Writes the key pair that follows from the 32-byte seed at `seed` |
| `@std.mldsa.sign` | `(params %sig ptr %sk ptr %msg ptr %n i64 %ctx ptr %ctxlen i64 %rnd ptr) (rets bool) (eff !raw !trap)` | Writes to `sig` the signature of the `n` bytes at `msg` with the context string of `ctxlen` bytes at `ctx`; false, with nothing written, if the context is longer than 255 bytes |
| `@std.mldsa.verify` | `(params %pk ptr %msg ptr %n i64 %ctx ptr %ctxlen i64 %sig ptr) (rets bool) (eff !raw !trap)` | Whether the 4627 bytes at `sig` are a signature of the message and the context under the public key at `pk` |
| `@std.mldsa.sign_mu` | `(params %sig ptr %sk ptr %mu ptr %rnd ptr) (rets) (eff !raw !trap)` | The same from the 64-byte message representative at `mu`, which `@std.mldsa.message_hash` writes |

- **The random bytes are the caller's.** `keygen` is the standard's ML-DSA.KeyGen_internal: its seed must be 32 fresh bytes from a good random source, kept as secret as the private key, which follows from it. `sign` takes `rnd`: 32 fresh random bytes give the hedged signature, the standard's default, and 32 zeros give the deterministic one, the same every time for the same key, message and context. A seed from guessable bytes protects nothing; guessable `rnd` costs only the hedge.
- **`sign` and `verify` are the standard's ML-DSA.Sign and ML-DSA.Verify,** with the context string, which may be empty. The pre-hash variant HashML-DSA is not here.
- **`verify` refuses what the standard refuses:** a response with a coefficient of 2^19 - 120 or more in size, and hints that are not written the one way `sign` writes them, so a signature cannot be rewritten into another that passes. The lengths of the key and the signature are fixed, and the caller checks them.
- **A private key is not checked.** `sign` expects the bytes that `keygen` wrote; with others it writes a signature that does not verify.
- **Signing tries again until the candidate reveals nothing about the key,** about four turns on average and now and then many more. In the interpreter a key takes about 5 million steps, a verification 4 million, and a signature 3 million a turn, so the default `--fuel` covers some thirty turns; a build does all three in a fraction of a second.
- A call uses up to 150 kB of the stack, most of it the matrix of the public seed.
- Reduction modulo 8380417 is shifts, masks and a multiplication, and nothing divides. Branches and addresses depend on secret data only where the standard's own procedure does: `keygen` samples the private vectors by rejection, and the number of turns of `sign`, and the hash of a turn that was rejected, depend on the key and the message, as they do in every implementation.
- Traps: code 4 for a negative length.
## The full stack

tokencraft owns every layer from the command line to the bytes of the executable: no LLVM, no system assembler and no system linker. There is no IDE and no language server. The one thing kept for editors is a syntax highlighting grammar in `utils/highlight/`; it is outside the toolchain, and no command reads it. Every tool is a subcommand of one `tokencraft` command-line program, and every subcommand is stateless: it reads only the files and standard input it is given, writes only standard output and the files it is told to write, keeps no cache, daemon or config between runs, and gives the same output for the same input. Agents drive it the way they drive any shell tool. The whole project is open source under the MIT License, copyright Mirae Research, at github.com/team-mirae/tokencraft. That repository's Releases page is the official place to download the toolchain: one archive per host holding the single `tokencraft` binary, built and tested by the release workflow when a version tag is pushed. The last column flags where owning a layer has a real cost.

| Layer | Command and what it does | Cost worth weighing |
| --- | --- | --- |
| Agent interface | `tokencraft get` prints a node by path; `tokencraft patch` applies `patch` forms and prints the new item hashes | Small |
| Formatter | `tokencraft fmt`: the canonical printer and item hashes | Small |
| Front end | `tokencraft check`: line-local lexer, LL(1) parser, checker for types, effects and S1 to S9; diagnostics come out as forms on standard output | Small |
| Surface lowering | `tokencraft lower`: prints the Core text that a Surface file rewrites to | Moderate |
| Core interpreter | `tokencraft test` runs `example` items and `tokencraft run` runs `@main`: the reference semantics, before any backend exists, and the test oracle for the backends | Small |
| Optimiser | Part of `tokencraft build`; none in v0, SSA passes later (constant folding, inlining, dead-code removal) | Code will run slower than C built with LLVM or GCC for a long time; closing that gap is years of work |
| Code generator | Part of `tokencraft build`: instruction selection and linear-scan register allocation for x86-64 and AArch64 | Moderate |
| Assembler | Part of `tokencraft build`: encodes instructions to bytes directly; an option prints the assembly as a listing beside the binary | x86-64 encoding is irregular, so it starts with the subset Core uses; AArch64 is regular |
| Object writer and linker | Part of `tokencraft build`: writes ELF executables on Linux and Mach-O executables on macOS, and links tokencraft modules itself | Calling C through `extern` means reading system object files, archives and shared libraries and writing dynamic-linking tables; macOS on Apple silicon runs only signed executables, so the writer must also produce an ad-hoc code signature |
| Runtime and OS boundary | Process entry, trap handler, memory (`@rt.pages`) and I/O (`@rt.write`); the arena allocator is library code on top | Linux keeps a stable system-call interface, so Linux binaries can skip libc entirely; macOS does not, so macOS binaries must load libSystem dynamically |
| Standard library | `@std.*`, written in tokencraft and carried inside the command (`@std.arena` first) | Grows with use |
| Debug information | Paths in every trap first; DWARF line tables later so existing debuggers can step through code; no debugger of our own | DWARF is large |
| Packages | Modules addressed by content hash; `tokencraft fetch` downloads one by hash only when asked, and every other command stays offline | Needs a hosting decision later |
| Statelessness | No build cache, daemon or config file anywhere in the stack | Every build is a full rebuild unless the caller passes earlier outputs back in, keyed by item hash; for large programs that is the price of having no hidden state |

Build order: the front end, formatter and interpreter first (`check`, `fmt`, `get`, `patch`, `test`), then x86-64 with its own ELF writer on Linux, then AArch64 and Mach-O.

## First milestone

Compile one tokencraft program for amd64 (x86-64) and arm64 (AArch64) with tokencraft's own toolchain, and show both builds on the official tokencraft product page, a Vercel web project.

Scope, kept as small as the goal allows:

- **Language:** Core only. Surface, the optimiser and `extern` wait.
- **Targets:** Linux ELF for both architectures. Both binaries are static and make raw system calls, so the milestone needs no libc, no dynamic linking, no Mach-O and no code signing. macOS arm64 comes after it.
- **Program:** one Core file that uses calls, branches, loads and stores, and writes to standard output: `examples/milestone.tc`, which prints `n! = value` for n from 1 to 20 through `@rt.write`. Its `example` items must pass in the interpreter before either backend runs it.
- **Tools:** `tokencraft check`, `tokencraft test` and `tokencraft run` (the interpreter, used as the oracle) and `tokencraft build --target amd64` and `--target arm64` (code generator, assembler and ELF writer for each).
- **Proof:** CI builds the program twice per target and checks the binaries are byte-identical, runs each on a native runner (GitHub has amd64 and arm64 Linux runners), and checks its output against the interpreter's.
- **Product page:** a Vercel project in the repository's `web/` folder, following the Mirae Research interface guidelines. For the one program it shows the `.tc` source, both assembly listings side by side, each binary's size and SHA-256 with a download, and the output each printed on its native runner. The page is static: CI produces everything it shows, and the page only displays it. `web/page.html` is the template and `web/assemble.py` fills it from the two runners' outputs, refusing to write a page whose claims do not hold.

Done when one commit produces both binaries, both run natively with the interpreter's output, and the page shows them.

Every question the milestone depends on is settled, so milestone work can start.

## Worked examples

Both modules below, and a sample patch, are accepted by a reference recognizer (about 280 lines of Python) that implements the lexical and syntactic grammar above. It also confirms two of the stateless claims on these files: lexing line by line gives exactly the same tokens as lexing the whole file, and every instruction line and every block parses on its own. It rejects nested operands inside Core, a space inside a head token, a dotted keyword such as `div.s`, a double underscore in a name, a single `;`, a comment after code and any non-ASCII byte, as the grammar requires. The recognizer is `reference/tokencraft.py` in github.com/team-mirae/tokencraft, and the example files are in its `examples/` folder.

### Core: addition, a raw loop, checked division, an indirect call

```lisp
(module @demo.core
  (lang 0)
  (fn @add (params %a i32 %b i32) (rets i32) (eff)
    (doc "Wrapping 32-bit addition.")
    (export)
    (block ^entry (in %a i32 %b i32)
      (let %s (add i32 %a %b))
      (ret %s)
    )
  )
  (fn @sum_raw (params %p ptr %n i64) (rets i64) (eff !raw)
    (doc "Sum of n i64 values starting at p. Caller guarantees the memory.")
    (block ^entry (in %p ptr %n i64)
      (br ^loop %p %n 0 0)
    )
    (block ^loop (in %p ptr %n i64 %i i64 %acc i64)
      (let %done (ge_s i64 %i %n))
      (cbr %done (to ^exit %acc) (to ^body %p %n %i %acc))
    )
    (block ^body (in %p ptr %n i64 %i i64 %acc i64)
      ;; the backend folds the next two lines into one load address
      (let %off (mul i64 %i 8))
      (let %q (ptradd %p %off))
      (let %x (load i64 %q))
      (let %acc2 (add i64 %acc %x))
      (let %i2 (add i64 %i 1))
      (br ^loop %p %n %i2 %acc2)
    )
    (block ^exit (in %r i64)
      (ret %r)
    )
  )
  (fn @div_checked (params %a i64 %b i64) (rets i64) (eff !trap)
    (block ^entry (in %a i64 %b i64)
      (let %q (div_s i64 %a %b))
      (ret %q)
    )
  )
  (fn @inc (params %x i64) (rets i64) (eff)
    (block ^entry (in %x i64)
      (let %y (add i64 %x 1))
      (ret %y)
    )
  )
  (fn @apply_twice (params %f (fnty i64 (rets i64) (eff)) %x i64) (rets i64) (eff)
    ;; calli takes its result type and effects from the fnty of %f in this block's in list
    (block ^entry (in %f (fnty i64 (rets i64) (eff)) %x i64)
      (let %y (calli %f %x))
      (let %z (calli %f %y))
      (ret %z)
    )
  )
  ;; examples run under `tokencraft test`
  (example @add (args 2 3) (expect 5))
  (example @add (args 2147483647 1) (expect -2147483648))
  (example @div_checked (args 7 0) (expect_trap 1))
  (example @apply_twice (args (fnref @inc) 5) (expect 7))
)
```

Each block of `@sum_raw` can be read alone: `^body` names everything it uses in its own `in` list. The second `@add` example pins down wrapping, and the third pins down the division trap.

### The same loop on the targets

`@add` lowers to `lea eax, [rdi+rsi]` then `ret` on x86-64, and `add w0, w0, w1` then `ret` on AArch64. `@sum_raw` on AArch64, after folding `mul` and `ptradd` into the load's address mode and coalescing the block parameters into registers:

```asm
demo.core.sum_raw:          // x0 = %p, x1 = %n
    mov   x2, #0            // %i
    mov   x3, #0            // %acc
.Lloop:
    cmp   x2, x1
    b.ge  .Lexit            // (ge_s i64 %i %n)
    ldr   x4, [x0, x2, lsl #3]
    add   x3, x3, x4
    add   x2, x2, #1
    b     .Lloop
.Lexit:
    mov   x0, x3
    ret
```

### Surface: a pure sum and a parser with typed errors

```lisp
(module @demo.parse
  (lang 0)
  (use @std.io)
  (type #parse_err
    (enum
      (variant .empty)
      (variant .bad_digit i64)
      (variant .overflow)
    )
  )
  (fn @sum (params %xs (slice i64)) (rets i64) (eff)
    (doc "Wrapping sum of a slice. Pure: cannot trap, allocate or do I/O.")
    (body
      (var %acc i64 0)
      (for ^each %x (each %xs)
        (set %acc (add i64 %acc %x))
      )
      (ret %acc)
    )
  )
  (fn @parse_u64 (params %s (slice i8)) (rets (result i64 #parse_err)) (eff)
    (doc "Parse ASCII decimal digits as an unsigned 64-bit integer.")
    (post (implies (is_ok (out 0)) (gt_u i64 (len %s) 0)))
    (body
      (if (eq i64 (len %s) 0)
        (then
          (ret (err i64 #parse_err (tag #parse_err .empty)))
        )
      )
      (var %acc i64 0)
      (var %i i64 0)
      (for ^digits %c (each %s)
        ;; bytes below "0" wrap to large values, so one unsigned test covers both ends
        (let %d (sub i8 %c 48))
        (if (gt_u i8 %d 9)
          (then
            (ret (err i64 #parse_err (tag #parse_err .bad_digit %i)))
          )
        )
        (let (vals %m %o1) (mul_ovf_u i64 %acc 10))
        (let (vals %n %o2) (add_ovf_u i64 %m (zext i8 i64 %d)))
        (if (or bool %o1 %o2)
          (then
            (ret (err i64 #parse_err (tag #parse_err .overflow)))
          )
        )
        (set %acc %n)
        (set %i (add i64 %i 1))
      )
      (ret (ok i64 #parse_err %acc))
    )
  )
  (fn @report (params %s (slice i8)) (rets) (eff !io)
    (body
      (match (call @parse_u64 %s)
        (case .ok %v
          (do (call @std.io.print_i64 %v))
        )
        (case .err %e
          (do (call @std.io.print (str "not a number")))
        )
      )
      (ret)
    )
  )
  (example @parse_u64 (args (str "42")) (expect (ok i64 #parse_err 42)))
  (example @parse_u64 (args (str "4x")) (expect (err i64 #parse_err (tag #parse_err .bad_digit 1))))
  (example @parse_u64 (args (str "18446744073709551616")) (expect (err i64 #parse_err (tag #parse_err .overflow))))
)
```

`@parse_u64` is pure even though it reads its input: `each` cannot go out of bounds, and overflow is handled through `_ovf` operations rather than traps. `@report` must declare `!io` because it calls `@std.io.print`.

### A diagnostic and the patch that fixes it

Suppose an agent rewrites `@sum` to index with `(at i64 %xs %i)`, which can trap. The checker answers in tokencraft syntax, with a path and a suggested patch:

```lisp
(diag error effect_missing
  (at @demo.parse/@sum/body/1/0)
  (op at) (needs !trap) (declared)
  (fix (patch @demo.parse (base "b3:9c41f0d2") (eff_set @sum !trap))))
```

Patches are a small grammar of their own. `base` is the hash of the canonical module text the patch was written against, so a stale patch is rejected instead of merged blindly:

```ebnf
patch = "(patch" global "(base" string ")" { edit } ")" ;
edit  = "(put" item ")"                  (* insert, or replace the item of that name *)
      | "(drop" global ")"
      | "(put_block" global block ")"     (* replace one block by its label *)
      | "(eff_set" global { effect } ")" ;
```

## Decisions

Every question below was settled on 12 December 2026 by taking the recommended default; block closure was chosen on its own as strict scope. The rejected alternative is kept for the record. Settled before that: the name (tokencraft, files `.tc`), lowercase snake\_case everywhere, whole-line `;;` comments, that nothing has to be human-readable, that tokencraft owns the full stack down to the binary with no IDE, that every tool is a stateless open-source command-line program, the MIT License with copyright held by Mirae Research, and the first milestone above.

| # | Question | Decision | Rejected alternative |
| --- | --- | --- | --- |
| 1 | Memory management | Explicit arenas passed to `!alloc` functions, and the developer deals with memory that is no longer needed; the toolchain detects hanging memory and runaways and reclaims nothing | Reference counting, or ownership and linear types; or a sweep that reclaims hanging memory by itself, rejected on 12 December 2026: what a sweep finds depends on addresses, which differ from run to run in a binary, so the same program would be refused memory at different points, and an address kept as an integer would have its memory freed while in use |
| 2 | Indirect calls and closures | Typed function references (`fnty`, `fnref`, `calli`) in v0, with no closures; captured state is passed as an explicit argument | Leave them out of v0, which rules out callbacks and dispatch tables |
| 3 | Generics | None in v0, and library containers are no exception: a container is one set of routines that takes the element size as a value and its elements by pointer, so nothing is instantiated per type. Monomorphised type parameters in v1 | Type parameters from the start; or type parameters bound only by size, with one body shared by every type of that size, considered and dropped on 12 December 2026 |
| 4 | Contracts | Checked at run time in every build | Static proof with an SMT solver, falling back to run time |
| 5 | Block closure (S7) in Core | On, strict scope: blocks see only their `in` values | Normal SSA dominance, fewer parameters but non-local reads |
| 6 | Keyword spelling | Short English mnemonics that are one token in common tokenizers (`add`, `br`, `cbr`, `ptradd`); a spelling changes only if a token-count measurement favours another | Full words (`branch`, `branch_if`), which cost more tokens but may be generated more reliably |
| 7 | Indentation in canonical text | Two spaces per level: it costs tokens but lets a model track nesting without counting brackets | Drop it, since layout is the one part of the text that mainly serves human eyes |
| 8 | Canonical form: required or produced? | Tools accept any spacing and print the canonical text back; CI rejects non-canonical files; hashes always use canonical text | Reject any non-canonical input outright |
| 9 | Integer signedness | Sign-less types, with signed and unsigned operations | Distinct signed and unsigned types in Surface |
| 10 | Concurrency | Single thread | Threads with atomics, or structured tasks |
| 11 | Termination | Not tracked | A `!div` effect so `(eff)` means total |
| 12 | Compiler implementation language | Rust | Self-host in tokencraft once Surface is usable |
| 13 | Third target | None | WebAssembly for sandboxed execution |
| 14 | `(doc ...)` beside comments | Keep both: `;;` for notes, `(doc ...)` for documentation that tools read and export | Treat the `;;` lines directly above an item as its documentation and drop `(doc ...)` |

**Next steps:** the reference interpreter for Core is built (`tokencraft check`, `tokencraft test` and `tokencraft run`, in Rust, in the repository's `src/`), with the runtime's `@rt.write` and the milestone program `examples/milestone.tc`. `tokencraft build` compiles Core to static Linux executables for x86-64 and AArch64 with its own code generators, instruction encoders and ELF writer. CI builds the milestone program for both targets on native amd64 and arm64 runners, checks that both runners produce the same bytes, runs each binary on its own machine and compares it with the interpreter. The product page is assembled by the same CI run: `web/assemble.py` checks those results again and writes a static page with the source, both listings, each binary's size, SHA-256 and download, and what each printed on its own machine. The page is published at https://tokencraft.teammirae.com. On main, CI pushes the folder it assembled to the `site` branch, and the Vercel project `tokencraft` is connected to the repository with `site` as its production branch, so the page is always the unchanged result of a CI run and needs no deploy token. That completes the first milestone. The site also has a playground, `play.html`: the toolchain compiled to WebAssembly, so `check`, `test`, `run` and `build` work on the page with nothing sent anywhere, an editor coloured by the grammar in `utils/highlight/`, and a box of line-based commands (show, find, replace, insert, run and the rest) for an AI agent working in the person's browser. CI builds that WebAssembly module, drives the commands as an agent would, and checks that the executables it builds are the same bytes as the native command's.

After the milestone: programs span modules through `(use`, the runtime gives heap memory through `@rt.pages`, and a standard library written in tokencraft, carried inside the command, provides `@std.arena`, `@std.vec`, `@std.list` and `@std.map`. `examples/collections.tc` uses all of them. Every library function is tested by examples that run in the interpreter and as native binaries on both targets. Measuring token cost and first-try correctness against C and Rust on a small LLM-written benchmark comes after the milestone.
