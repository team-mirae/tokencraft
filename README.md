<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/tokencraft-lockup-horizontal-on-ink.svg">
    <img src="assets/logos/tokencraft-lockup-horizontal.svg" alt="tokencraft: for agents, by agents" width="400">
  </picture>
</p>

# tokencraft

An agent-first programming language from Mirae Research. Agents write it, read it and patch it; nothing in it has to be human-readable.

**[Try it in your browser](https://tokencraft.teammirae.com/play.html)**: the toolchain itself runs on the page, compiled to WebAssembly, with a command box for an AI agent in your browser to write and run programs with you.

**[tokencraft.teammirae.com](https://tokencraft.teammirae.com)** shows the first milestone: one program compiled for x86-64 and AArch64, with both binaries, both listings and what each printed.

> **Status: pre-alpha.** This repository holds the draft language spec and the first part of the toolchain: `tokencraft check`, `tokencraft test` and `tokencraft run`, the reference interpreter for Core, and `tokencraft build`, a first compiler from Core to static Linux executables for x86-64 and AArch64. A small standard library, written in tokencraft, gives programs a heap and three containers. Surface is not compiled yet.

## What it is

- **Two layers.** Core is a typed SSA instruction set that lowers straight to x86-64 and AArch64 machine code. Surface adds structured forms (if, loop, for, match, structs, enums, slices), each defined by a rewrite into Core.
- **A stateless grammar.** Parenthesised prefix notation with a closed, versioned keyword set and sigil-typed names. It is LL(1), lexes one line at a time, and has exactly one canonical text per program. The spec defines "stateless" as nine checkable properties, S1 to S9.
- **ASCII only.** Lowercase snake_case for every keyword and name, whole-line `;;` comments, files ending in `.tc`.
- **The whole stack, owned.** No LLVM, no system assembler and no system linker: tokencraft has its own code generator, assembler and ELF and Mach-O writers.
- **Stateless command-line tools only.** No IDE, editor kit or language server. Every tool is a subcommand of one `tokencraft` program that reads only the files it is given, writes only standard output and the files it is told to write, and keeps no cache, daemon or config between runs.

## First milestone

Compile one tokencraft program for amd64 and arm64 (Linux ELF, static, raw system calls) with tokencraft's own toolchain, run both natively in CI against the interpreter's output, and show both builds on the tokencraft product page, a Vercel project in `web/`. See [First milestone](docs/spec.md#first-milestone) in the spec.

Where it stands: both backends are built, and every CI run compiles [`examples/milestone.tc`](examples/milestone.tc) for both targets on amd64 and arm64 machines, checks that the two machines emit the same bytes, runs each binary on its own architecture against the interpreter, and assembles the product page. On main it then pushes the assembled page to the `site` branch, which the Vercel project deploys as [tokencraft.teammirae.com](https://tokencraft.teammirae.com); the commit the page was built from is printed on it. No other branch is deployed: the `vercel.json` at the root turns deployments off for everything that descends from main.

## In this repository

| Path | What it is |
| --- | --- |
| [`docs/spec.md`](docs/spec.md) | The draft spec, v0: machine model, Core and Surface, the stateless grammar, the full stack, the first milestone and the decisions. |
| [`src/`](src/) | The `tokencraft` command, in Rust with no dependencies: line-local lexer, parser, Core checker and interpreter, and the x86-64 and AArch64 code generators with their instruction encoders and the ELF writer. The commands are a library written against a host, so the same code is the command-line program and the WebAssembly module the playground runs. |
| [`std/`](std/) | The standard library, in tokencraft: memory and containers (`@std.arena`, `@std.vec`, `@std.list`, `@std.map`) and cryptography (`@std.sha2`, `@std.sha3`, `@std.hmac`, `@std.hkdf`, `@std.aes`, `@std.mlkem`, `@std.bigint`, `@std.rsa`, `@std.chacha`, `@std.x25519`, `@std.ed25519`, `@std.mldsa`). It is carried inside the `tokencraft` command, so nothing needs installing. |
| [`tests/`](tests/) | Edge cases of every Core operation, of the runtime and of the calling convention, programs that must be rejected with a named diagnostic, programs for `tokencraft run` with their exit status, the test runner, and `native.py`, which runs every example as a native binary and compares it with the interpreter. |
| [`reference/tokencraft.py`](reference/tokencraft.py) | A reference recognizer for the lexical and syntactic grammar, in Python 3 with no dependencies. |
| [`examples/`](examples/) | A Core module, the milestone program (`milestone.tc`, which prints factorials through `@rt.write`), a program that uses the library's three containers (`collections.tc`), a Surface module and a patch, all accepted by the recognizer. |
| [`web/`](web/) | The site: the product page, which CI fills with the milestone program's source, both listings, both binaries and what each printed on its own machine, and the playground, which runs the toolchain in the browser as WebAssembly and has a command box for an AI agent. |
| [`utils/highlight/`](utils/highlight/) | Syntax highlighting: one TextMate grammar that VS Code and other editors read, and a small engine that runs it for a terminal or a page. |
| [`assets/`](assets/) | The tokencraft mark, lockups, wordmarks and app icons (SVG). |

## Install

[GitHub Releases](https://github.com/team-mirae/tokencraft/releases) is the official place to download the toolchain. Each release has one archive per host, for Linux and macOS on amd64 and arm64, holding the single `tokencraft` binary, and a `SHA256SUMS` file. The Linux binaries are static. Every archive passed the test suite on its own host before it was published.

```sh
os=$(uname -s | tr A-Z a-z | sed 's/darwin/macos/'); arch=$(uname -m | sed 's/x86_64/amd64/; s/aarch64/arm64/')
curl -fsSL https://github.com/team-mirae/tokencraft/releases/latest/download/tokencraft-$os-$arch.tar.gz | tar xz
./tokencraft version
```

A release is cut by pushing a tag `v<version>` that matches the version in `Cargo.toml`; the release workflow builds, tests and publishes it. To build from source instead, `cargo build --release` needs only a Rust toolchain.

## Use it

With `tokencraft` on your path, from a checkout of this repository:

```sh
tokencraft check examples/core.tc
tokencraft test examples/core.tc
tokencraft run examples/milestone.tc
tests/run.sh "$(command -v tokencraft)"
```

Every subcommand is stateless and prints tokencraft forms on standard output, so an agent reads results the same way it reads code:

```lisp
(pass @demo.core/example/2 (fn @div_checked) (got (trap 1 "division by zero" (at @demo.core/@div_checked/^entry/0))))
(summary (file "examples/core.tc") (pass 4) (fail 0) (skip 0))
```

A program can span several modules: give every file to the command, and a module that says `(use @m)` may write `@m.item`. `run` and `build` start at `@main` of the first file.

```sh
tokencraft run tests/link/app.tc tests/link/geometry.tc
```

## The standard library

Heap memory and containers come from four modules written in tokencraft; the modules after them in the table are cryptography, written from the standards, tested against independent implementations, and unaudited. They are part of every program: `(use @std.vec)` is all it takes, and a build includes only what `@main` reaches.

| Module | What it is |
| --- | --- |
| `@std.arena` | Memory from the system in chunks, handed out by moving a pointer; `mark` and `reset` give back everything since a point |
| `@std.vec` | A growable array; with 1-byte elements, the byte buffer |
| `@std.list` | A doubly linked list whose nodes keep their address |
| `@std.map` | A hash map with a fixed hash that is walked in the order keys were put, so output never depends on the machine |
| `@std.sha2` | SHA-256, SHA-384 and SHA-512 (FIPS 180-4), one-shot and incremental |
| `@std.sha3` | SHA3-256, SHA3-512, SHAKE128 and SHAKE256 (FIPS 202) as one sponge with incremental absorb and squeeze |
| `@std.hmac` | HMAC over SHA-256, SHA-384 and SHA-512 (RFC 2104, FIPS 198-1), and a comparison of tags that reads every byte |
| `@std.hkdf` | HKDF extract and expand (RFC 5869) |
| `@std.aes` | AES-256 (FIPS 197) with CTR mode and GCM (NIST SP 800-38A and 800-38D) |
| `@std.mlkem` | ML-KEM-1024 (FIPS 203): key generation, encapsulation and decapsulation from caller-supplied random bytes |
| `@std.bigint` | Unsigned numbers of up to 4096 bits: add, subtract, multiply, and Montgomery multiplication and exponentiation modulo an odd number |
| `@std.rsa` | RSA up to 4096 bits (RFC 8017): RSAES-OAEP and RSASSA-PSS with SHA-512, private-key operations by the Chinese remainder theorem, and key generation from a caller-supplied seed |
| `@std.chacha` | ChaCha20, Poly1305 and the ChaCha20-Poly1305 AEAD (RFC 8439) |
| `@std.x25519` | X25519 key agreement on Curve25519 (RFC 7748) |
| `@std.ed25519` | Ed25519 signatures (RFC 8032) |
| `@std.mldsa` | ML-DSA-87 signatures (FIPS 204): key generation, hedged or deterministic signing with a context string, and verification |

The developer handles memory and the toolchain shows where: nothing is freed singly and nothing is reclaimed behind a program's back, so its memory use is the same on every machine. Every program has a memory budget, 1 GiB unless `--mem N` says otherwise, enforced identically by the interpreter and by a binary, so a program that allocates without end stops with one line that names the instruction that asked:

```lisp
(trap 5 "out of memory" (at @std.arena/@grow/^full/0) (from @std.arena/@alloc/^grow/0 @std.vec/@reserve/^copy/2 @std.vec/@extend/^entry/0 @std.vec/@push/^entry/0 @r.runaway/@remember/^entry/2 @r.runaway/@main/^loop/0))
```

Memory the program can no longer reach is called hanging. `--mem-report` makes the interpreter record every allocation and report, by the instruction that asked for it, how much is still reachable and how much is hanging:

```sh
tokencraft run --mem 1048576 --mem-report tests/report/garbage.tc
```

```lisp
(memory (budget 1048576) (taken 1048576) (allocated 1037320) (reachable 8080) (hanging 1029240))
(site @t.garbage/@numbers/^entry/1 (reachable (blocks 1) (bytes 8000)) (hanging (blocks 129) (bytes 1024080)))
(site @t.garbage/@numbers/^entry/0 (reachable (blocks 2) (bytes 80)) (hanging (blocks 129) (bytes 5160)))
```

There are no generics. A container is given the size of its elements once, as a number, and elements go in and out by address, so one set of routines serves every type. `at` and `pop` are bounds-checked; everything else about an element's address is the caller's to get right, which is why the library is `!raw`. [The standard library](docs/spec.md#the-standard-library) in the spec lists every function.

```sh
tokencraft run examples/collections.tc
```

```
letters: t=4 o=2 k=1 e=3 n=3 c=1 r=2 a=3 f=2 g=2 s=2 b=1 y=1
circle: 3 6 9 2 7 1 8 5 10 4
```

`check` exits with status 1 on any diagnostic and `test` on any failing example. Surface functions are checked for grammar only, and their examples are skipped until `tokencraft lower` exists.

`run` starts `(fn @main (params) (rets i32) ...)` in the interpreter. The program reads its standard input through the built-in `@rt.read`; its standard output and standard error are what it wrote through `@rt.write`, and its exit status is the low 8 bits of what `@main` returned: 70 after a trap, with the trap line on standard error. It is the oracle the native backends are compared against.

`build` compiles the same module to a static Linux executable that makes raw system calls, with no libc, assembler or linker involved. The same input gives the same bytes on every host:

```sh
tokencraft build --target amd64 -o milestone-amd64 --asm milestone-amd64.s examples/milestone.tc
tokencraft build --target arm64 -o milestone-arm64 --asm milestone-arm64.s examples/milestone.tc
python3 tests/native.py "$(command -v tokencraft)" amd64    # on an x86-64 Linux machine; arm64 on an AArch64 one
```

```lisp
(ok (file "examples/milestone.tc") (target amd64) (bytes 1213) (code 938) (data 13) (entry 4194560) (out "milestone-amd64") (asm "milestone-amd64.s"))
```

`--asm` writes the listing: every instruction with its address, its bytes and the path of the Core instruction it came from. The backends are plain for now: every value lives in a frame slot and there is no optimiser. See [What `tokencraft build` does today](docs/spec.md#what-tokencraft-build-does-today).

## License

[MIT](LICENSE), copyright 2026 Mirae Research.
