# Syntax highlighting for tokencraft

One grammar, [`syntaxes/tokencraft.tmLanguage.json`](syntaxes/tokencraft.tmLanguage.json), in the TextMate format that VS Code and most editors read, and a small engine, [`highlight.py`](highlight.py), that runs the same grammar for a terminal or a web page. It is outside the toolchain: no `tokencraft` command reads it.

tokencraft is easy to colour exactly. A token's class is fixed by its first byte (S1) and no token spans a line (S2), so the grammar is a list of patterns with no state carried between lines. It marks as invalid what the lexer rejects: a comment after code, a tab, a byte that is not ASCII, a name that is not snake\_case, a keyword outside the closed set.

## In VS Code

This folder is a VS Code extension as it stands. Link it into your extensions folder and reload the window; `.tc` files are then highlighted, `;;` toggles comments and brackets match.

```sh
ln -s "$PWD/utils/highlight" ~/.vscode/extensions/mirae-research.tokencraft-0.1.0
```

## In a terminal or a page

```sh
python3 utils/highlight/highlight.py examples/milestone.tc            # coloured, for a terminal
python3 utils/highlight/highlight.py --html examples/milestone.tc     # <span class="tc-..."> for a page to style
python3 utils/highlight/highlight.py --scopes examples/milestone.tc   # one token per line with its scope
```

The product page's source pane is made with `--html`'s function.

## What is coloured

| Token | Scope |
| --- | --- |
| `;;` comment line | `comment.line` |
| `(module` `(fn` `(data` `(block` ... | `storage.type` |
| `(params` `(rets` `(eff` `(in` `(expect` ... | `keyword.other.clause` |
| `(let` `(do` `(vals` | `keyword.other.binding` |
| `(br` `(cbr` `(ret` `(tail` `(trap` ... | `keyword.control` |
| `(add` `(load` `(call` ... every operation | `support.function.operation` |
| `i64` `ptr` `(fnty` ... | `support.type` |
| `%local` | `variable.other.local` |
| `@global`, and `@rt.` and `@std.` names apart | `entity.name.function`, `support.function.library` |
| `^label` | `entity.name.label` |
| `#type` | `entity.name.type` |
| `!effect` | `storage.modifier.effect` |
| `.field` | `variable.other.member` |
| numbers, `true` `false` `inf` `nan` | `constant.numeric`, `constant.language` |
| strings and their escapes | `string.quoted.double`, `constant.character.escape` |

A name being defined has its own scope: `entity.name.function.definition` after `(fn`, `entity.name.label.definition` after `(block`, and so on.

## Test

```sh
python3 utils/highlight/test.py
```

It checks that the grammar's keywords are exactly the closed set in `src/syntax.rs`, that every token of every tokencraft file in the repository is recognised, and that files the lexer rejects have something marked invalid. `tests/run.sh` runs it. The engine has also been compared, token for token on every file here, with the TextMate engine VS Code itself uses.
