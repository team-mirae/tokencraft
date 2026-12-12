"""Tests the grammar against the toolchain and against every tokencraft file in the repository.

usage: test.py   (from the repository root)
"""
import glob, json, os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import highlight

fails = []
def check(ok, what):
    if not ok: fails.append(what)

# 1. the grammar's keywords are exactly the closed set the toolchain knows (S3)
src = open("src/syntax.rs").read()
start = src.index("pub const KEYWORDS")
toolchain = set(re.findall(r'"([a-z0-9_]+)"', src[start:src.index("];", start)]))
g = json.load(open(highlight.GRAMMAR))
heads = set()
for rule in g["repository"]["head"]["patterns"][:-1]:
    words = re.match(r"\(\\\(\)\((.*)\)\(\?=", rule["match"]).group(1).split("|")
    check(not (heads & set(words)), f"a keyword is in two groups: {sorted(heads & set(words))}")
    heads |= set(words)
bare = set()
for rule in g["repository"]["word"]["patterns"]:
    bare |= set(re.match(r"\(\?:(.*)\)\(\?=", rule["match"]).group(1).split("|"))
check(heads | bare == toolchain, f"keywords differ from src/syntax.rs: {sorted((heads | bare) ^ toolchain)}")

# 2. in every file the toolchain accepts, every token is recognised and nothing is left plain
valid = [f for pat in ("examples/*.tc", "std/*.tc", "tests/*.tc", "tests/*/*.tc", "tests/link/reject/*.tc")
         for f in sorted(glob.glob(pat))]
lexical = {"tests/reject/ascii.tc", "tests/reject/dotted_keyword.tc", "tests/reject/double_underscore.tc",
           "tests/reject/trailing_comment.tc", "tests/reject/unknown_keyword.tc"}
count = 0
for path in valid:
    text = open(path, encoding="latin-1").read()
    bad = []
    for n, line in enumerate(highlight.tokens(text), 1):
        for t, scope in line:
            count += scope is not None
            if scope is None and t.strip(" "): bad.append(f"{path}:{n}: no rule for {t!r}")
            if scope and scope.startswith("invalid"): bad.append(f"{path}:{n}: {t!r} marked invalid")
    # 3. a file the lexer rejects has something marked invalid; every other file has nothing
    if path in lexical: check(bad, f"{path}: the lexer rejects it but nothing is marked invalid")
    else: fails.extend(bad[:3])

# 4. one line, token by token
want = [("(", "punctuation.section.parens.begin"), ("let", "keyword.other.binding"), ("%s", "variable.other.local"),
        ("(", "punctuation.section.parens.begin"), ("add", "support.function.operation"),
        ("i32", "support.type.primitive"), ("%a", "variable.other.local"), ("-1", "constant.numeric.integer"),
        (")", "punctuation.section.parens.end"), (")", "punctuation.section.parens.end")]
got = [(t, s.rsplit(".", 1)[0]) for t, s in highlight.tokens("      (let %s (add i32 %a -1))")[0] if s]
check(got == want, f"a let line: {got}")
got = [(t, s.rsplit(".", 1)[0]) for t, s in highlight.tokens('(fn @put_u64 (params %x i64) (rets) (eff !io !raw))')[0] if s]
check(("@put_u64", "entity.name.function.definition") in got and ("!io", "storage.modifier.effect") in got, f"a fn line: {got}")
got = [(t, s.rsplit(".", 1)[0]) for t, s in highlight.tokens(r'(data @m 1 (bytes "a\n\x00\q"))')[0] if s]
check(("\\n", "constant.character.escape") in got and ("\\x00", "constant.character.escape") in got
      and ("\\q", "invalid.illegal.escape") in got, f"a string: {got}")
got = [s for t, s in highlight.tokens("  ;; a note")[0] if s]
check(got == ["comment.line.double-semicolon.tokencraft"], f"a comment line: {got}")
got = [s.split(".")[0] for t, s in highlight.tokens("(ret %x) ;; not allowed")[0] if s and t.startswith(";")]
check(got == ["invalid"], f"a comment after code: {got}")
check("tc-k" in highlight.to_html("(fn @f"), "html classes")

# 5. the JavaScript engine, which a web page uses, gives the same tokens as this one on every file
import shutil, subprocess
if shutil.which("node"):
    js = subprocess.run(["node", os.path.join(os.path.dirname(highlight.GRAMMAR), "..", "highlight.js"), "--scopes"] + valid,
                        capture_output=True, text=True, encoding="latin-1")
    mine = []
    for path in valid:
        for n, line in enumerate(highlight.tokens(open(path, encoding="latin-1").read()), 1):
            col = 1
            for t, scope in line:
                if scope: mine.append(f"{path}\t{n}:{col}\t{scope}\t{t}")
                col += len(t)
    theirs = js.stdout.split("\n")[:-1]
    check(js.returncode == 0, f"highlight.js failed: {js.stderr[:200]}")
    differ = [f"{a!r} vs {b!r}" for a, b in zip(mine, theirs) if a != b]
    check(len(mine) == len(theirs) and not differ, f"highlight.js and highlight.py differ: {len(mine)} and {len(theirs)} tokens; {differ[:2]}")
    engines = "both engines agree" if len(mine) == len(theirs) and not differ else "the engines differ"
else:
    engines = "node not found, so highlight.js was not compared"

for f in fails: print("FAIL", f)
print(f"highlight: {len(toolchain)} keywords, {len(valid)} files, {count} tokens, {engines}, {len(fails)} failures")
sys.exit(1 if fails else 0)
