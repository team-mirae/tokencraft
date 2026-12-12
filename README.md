<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/tokencraft-lockup-horizontal-on-ink.svg">
    <img src="assets/logos/tokencraft-lockup-horizontal.svg" alt="tokencraft: for agents, by agents" width="400">
  </picture>
</p>

# tokencraft

An agent-first programming language from Mirae Research. Agents write it, read it and patch it; nothing in it has to be human-readable.

> **Status: pre-alpha.** There is no compiler yet. This repository holds the draft language spec and a reference recognizer for its grammar.

## What it is

- **Two layers.** Core is a typed SSA instruction set that lowers straight to x86-64 and AArch64 machine code. Surface adds structured forms (if, loop, for, match, structs, enums, slices), each defined by a rewrite into Core.
- **A stateless grammar.** Parenthesised prefix notation with a closed, versioned keyword set and sigil-typed names. It is LL(1), lexes one line at a time, and has exactly one canonical text per program. The spec defines "stateless" as nine checkable properties, S1 to S9.
- **ASCII only.** Lowercase snake_case for every keyword and name, whole-line `;;` comments, files ending in `.tc`.
- **The whole stack, owned.** No LLVM, no system assembler and no system linker: tokencraft has its own code generator, assembler and ELF and Mach-O writers.
- **Stateless command-line tools only.** No IDE, editor kit or language server. Every tool is a subcommand of one `tokencraft` program that reads only the files it is given, writes only standard output and the files it is told to write, and keeps no cache, daemon or config between runs.

## First milestone

Compile one tokencraft program for amd64 and arm64 (Linux ELF, static, raw system calls) with tokencraft's own toolchain, run both natively in CI against the interpreter's output, and show both builds on the tokencraft product page, a Vercel project in `web/`. See [First milestone](docs/spec.md#first-milestone) in the spec.

## In this repository

| Path | What it is |
| --- | --- |
| [`docs/spec.md`](docs/spec.md) | The draft spec, v0: machine model, Core and Surface, the stateless grammar, the full stack, the first milestone and the open questions. |
| [`reference/tokencraft.py`](reference/tokencraft.py) | A reference recognizer for the lexical and syntactic grammar, in Python 3 with no dependencies. |
| [`examples/`](examples/) | A Core module, a Surface module and a patch, all accepted by the recognizer. |
| [`assets/`](assets/) | The tokencraft mark, lockups, wordmarks and app icons (SVG). |

Check the examples:

```sh
python3 reference/tokencraft.py examples/core.tc examples/surface.tc examples/patch.tc
```

It prints one line per file and exits with status 1 if any file is rejected.

## License

[MIT](LICENSE), copyright 2026 Mirae Research (미래 리서치).
