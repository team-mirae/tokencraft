"""Reference recognizer for tokencraft v0 (draft). Lexer is line-local; parser is LL(1) over head tokens."""
import re, sys

KEYWORDS = set()  # filled from spec tables below
PRIM = {"i8","i16","i32","i64","f32","f64","bool","ptr"}
LIT_KW = {"true","false","inf","nan"}
TOKEN_RES = [
    ("HEAD",   r"\((?P<kw>[a-z][a-z0-9]*(?:_[a-z0-9]+)*)"),
    ("CLOSE",  r"\)"),
    ("LOCAL", r"%[a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
    ("GLOBAL", r"@[a-z][a-z0-9]*(?:_[a-z0-9]+)*(?:\.[a-z][a-z0-9]*(?:_[a-z0-9]+)*)*"),
    ("LABEL", r"\^[a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
    ("TNAME", r"#[a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
    ("EFFECT", r"![a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
    ("FIELD", r"\.[a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
    ("FLOAT",  r"-?(?:0|[1-9][0-9]*)\.[0-9]+(?:e-?(?:0|[1-9][0-9]*))?"),
    ("INT",    r"-?(?:0|[1-9][0-9]*)"),
    ("STRING", r'"(?:[\x20-\x21\x23-\x5b\x5d-\x7e]|\\[nt\\"]|\\x[0-9a-f]{2})*"'),
    ("WORD",   r"[a-z][a-z0-9]*(?:_[a-z0-9]+)*"),
]
FIRST = {"(": ["HEAD"], ")": ["CLOSE"], "%": ["LOCAL"], "@": ["GLOBAL"], "^": ["LABEL"],
         "#": ["TNAME"], "!": ["EFFECT"], ".": ["FIELD"], '"': ["STRING"], "-": ["FLOAT","INT"]}
for d in "0123456789": FIRST[d] = ["FLOAT","INT"]
for c in "abcdefghijklmnopqrstuvwxyz": FIRST[c] = ["WORD"]
RX = {k: re.compile(v) for k, v in TOKEN_RES}
ATOMIC = {"LOCAL","GLOBAL","LABEL","TNAME","EFFECT","FIELD","FLOAT","INT","STRING","WORD"}

class Err(Exception): pass

COMMENT = re.compile(r" *;;(?: [\x20-\x7e]*)?$")

def lex_line(line, lineno):
    """S1+S2: class from first byte, each line independently.
    A line whose first non-space bytes are ';;' (then a space or end of line) is a comment line."""
    if not line.isascii(): raise Err(f"{lineno}: source text is ASCII only; write other bytes in strings as \\xNN")
    toks, i = [], 0
    if "\t" in line or "\r" in line: raise Err(f"{lineno}: tab or CR")
    if line.lstrip(" ").startswith(";"):
        if not COMMENT.match(line): raise Err(f"{lineno}: ';' only starts a comment line: ';;' then a space")
        return [("COMMENT", line.strip(), lineno)]
    while i < len(line):
        c = line[i]
        if c == " ": i += 1; continue
        if c not in FIRST: raise Err(f"{lineno}:{i+1}: no token class starts with {c!r}")
        for cls in FIRST[c]:
            m = RX[cls].match(line, i)
            if m: break
        else: raise Err(f"{lineno}:{i+1}: bad {FIRST[c][0]}")
        j = m.end()
        if cls in ATOMIC and j < len(line) and line[j] not in " )":
            raise Err(f"{lineno}:{j+1}: atoms must be followed by space or ')'")
        val = m.group("kw") if cls == "HEAD" else m.group(0)
        toks.append((cls, val, lineno))
        i = j
    return toks

def lex(src):
    out = []
    for n, line in enumerate(src.split("\n"), 1): out += lex_line(line, n)
    return out

class P:
    def __init__(s, toks):
        # comment lines attach to the next form; the grammar proper never sees them
        s.t, s.i = [t for t in toks if t[0] != "COMMENT"], 0
    def peek(s): return s.t[s.i] if s.i < len(s.t) else ("EOF", None, -1)
    def at_head(s, *kws): k = s.peek(); return k[0] == "HEAD" and (not kws or k[1] in kws)
    def take(s, cls, val=None):
        k = s.peek()
        if k[0] != cls or (val is not None and k[1] != val):
            raise Err(f"line {k[2]}: expected {cls} {val or ''}, got {k[0]} {k[1]}")
        s.i += 1; return k
    def head(s, kw): KEYWORDS.add(kw); return s.take("HEAD", kw)
    def close(s): s.take("CLOSE")
    def many(s, cls):
        while s.peek()[0] == cls: s.i += 1
    # ---- module level
    def module(s):
        s.head("module"); s.take("GLOBAL"); s.head("lang"); s.take("INT"); s.close()
        while s.at_head("use"): s.head("use"); s.take("GLOBAL"); s.close()
        while s.at_head(): s.item()
        s.close()
        if s.peek()[0] != "EOF": raise Err("trailing tokens")
    def item(s):
        kw = s.peek()[1]
        {"fn": s.fn, "extern": s.extern, "data": s.data, "const": s.const_,
         "type": s.typedef, "example": s.example}.get(kw, lambda: s.bad("item"))()
    def bad(s, what): k = s.peek(); raise Err(f"line {k[2]}: unexpected {k[1]} in {what}")
    def sig(s):
        s.head("params");
        while s.peek()[0] == "LOCAL": s.take("LOCAL"); s.type()
        s.close()
        s.head("rets")
        while not s.peek()[0] == "CLOSE": s.type()
        s.close()
        s.head("eff"); s.many("EFFECT"); s.close()
    def fn(s):
        s.head("fn"); s.take("GLOBAL"); s.sig()
        while s.at_head("doc", "pre", "post", "export"): s.attr()
        if s.at_head("body"): s.body()
        else:
            s.block()
            while s.at_head("block"): s.block()
        s.close()
    def attr(s):
        kw = s.peek()[1]; s.head(kw)
        if kw == "doc": s.take("STRING")
        elif kw in ("pre", "post"): s.expr()
        s.close()
    def extern(s): s.head("extern"); s.take("GLOBAL"); s.sig(); s.take("STRING"); s.close()
    def data(s):
        s.head("data"); s.take("GLOBAL"); s.take("INT")
        while s.at_head():
            kw = s.peek()[1]; s.head(kw)
            if kw == "bytes": s.take("STRING")
            elif kw == "zero": s.take("INT")
            elif kw == "word": s.type(); s.value()
            else: s.bad("data")
            s.close()
        s.close()
    def const_(s): s.head("const"); s.take("GLOBAL"); s.type(); s.value(); s.close()
    def typedef(s):
        s.head("type"); s.take("TNAME")
        if s.at_head("struct"):
            s.head("struct")
            while s.at_head("field"): s.head("field"); s.take("FIELD"); s.type(); s.close()
            s.close()
        else:
            s.head("enum")
            while s.at_head("variant"):
                s.head("variant"); s.take("FIELD")
                if s.peek()[0] != "CLOSE": s.type()
                s.close()
            s.close()
        s.close()
    def example(s):
        s.head("example"); s.take("GLOBAL")
        s.head("args")
        while s.peek()[0] != "CLOSE": s.expr()
        s.close()
        if s.at_head("stdin"): s.head("stdin"); s.take("STRING"); s.close()
        if s.at_head("expect_trap"): s.head("expect_trap"); s.take("INT")
        else:
            s.head("expect")
            while s.peek()[0] != "CLOSE": s.expr()
        s.close()
        if s.at_head("stdout"): s.head("stdout"); s.take("STRING"); s.close()
        s.close()
    # ---- types
    def type(s):
        k = s.peek()
        if k[0] == "WORD" and k[1] in PRIM: s.i += 1; KEYWORDS.add(k[1]); return
        if k[0] == "TNAME": s.i += 1; return
        if s.at_head("slice"): s.head("slice"); s.type(); s.close(); return
        if s.at_head("array"): s.head("array"); s.take("INT"); s.type(); s.close(); return
        if s.at_head("result"): s.head("result"); s.type(); s.type(); s.close(); return
        if s.at_head("fnty"):
            s.head("fnty")
            while not s.at_head("rets"): s.type()
            s.head("rets")
            while s.peek()[0] != "CLOSE": s.type()
            s.close()
            s.head("eff"); s.many("EFFECT"); s.close()
            s.close(); return
        s.bad("type")
    # ---- Core blocks
    def block(s):
        s.head("block"); s.take("LABEL"); s.inlist()
        while s.at_head("let", "do"): s.inst(flat=True)
        s.term(); s.close()
    def inlist(s):
        s.head("in")
        while s.peek()[0] == "LOCAL": s.take("LOCAL"); s.type()
        s.close()
    def binder(s):
        if s.at_head("vals"):
            s.head("vals"); s.take("LOCAL"); s.take("LOCAL"); s.many("LOCAL"); s.close()
        else: s.take("LOCAL")
    def inst(s, flat):
        if s.at_head("let"): s.head("let"); s.binder(); s.op(flat)
        else: s.head("do"); s.op(flat)
        s.close()
    def value(s):
        k = s.peek()
        if k[0] in ("LOCAL", "INT", "FLOAT"): s.i += 1; return
        if k[0] == "WORD" and k[1] in LIT_KW: s.i += 1; KEYWORDS.add(k[1]); return
        s.bad("value")
    def target(s):
        s.take("LABEL")
        while s.peek()[0] != "CLOSE": s.value()
    def term(s):
        kw = s.peek()[1]
        if kw == "br": s.head("br"); s.target()
        elif kw == "cbr":
            s.head("cbr"); s.value()
            for _ in range(2): s.head("to"); s.target(); s.close()
        elif kw == "switch":
            s.head("switch"); s.type(); s.value()
            while s.at_head("when"): s.head("when"); s.take("INT"); s.target(); s.close()
            s.head("default"); s.target(); s.close()
        elif kw == "ret":
            s.head("ret")
            while s.peek()[0] != "CLOSE": s.value()
        elif kw == "tail":
            s.head("tail"); s.take("GLOBAL")
            while s.peek()[0] != "CLOSE": s.value()
        elif kw == "trap": s.head("trap"); s.take("INT"); s.take("STRING")
        else: s.bad("terminator")
        s.close()
    # ---- operations / expressions
    def op(s, flat):
        k = s.peek()
        if k[0] != "HEAD": s.bad("operation")
        s.head(k[1])
        while s.peek()[0] != "CLOSE":
            k = s.peek()
            if k[0] == "HEAD":
                if k[1] in ("slice", "array", "result", "fnty"): s.type()
                elif flat: s.bad("Core operand (no nesting in Core)")
                else: s.op(False)
            elif k[0] in ATOMIC:
                if k[0] == "WORD": KEYWORDS.add(k[1])
                s.i += 1
            else: s.bad("operand")
        s.close()
    def expr(s):
        if s.peek()[0] == "HEAD": s.op(False)
        elif s.peek()[0] in ("STRING", "GLOBAL", "FIELD"): s.i += 1
        else: s.value()
    # ---- Surface
    def body(s):
        s.head("body")
        while s.at_head(): s.stmt()
        s.close()
    def stmts(s):
        while s.at_head(): s.stmt()
    def stmt(s):
        kw = s.peek()[1]
        if kw in ("let", "do"): s.inst(flat=False); return
        s.head(kw)
        if kw == "var": s.take("LOCAL"); s.type(); s.expr()
        elif kw == "set": s.take("LOCAL"); s.expr()
        elif kw == "if":
            s.expr(); s.head("then"); s.stmts(); s.close()
            if s.at_head("else"): s.head("else"); s.stmts(); s.close()
        elif kw == "loop": s.take("LABEL"); s.stmts()
        elif kw in ("break", "continue"): s.take("LABEL")
        elif kw == "for":
            s.take("LABEL"); s.take("LOCAL")
            if s.at_head("each"): s.head("each"); s.expr(); s.close()
            else: s.head("range"); s.type(); s.expr(); s.expr(); s.close()
            s.stmts()
        elif kw == "match":
            s.expr()
            while s.at_head("case"):
                s.head("case"); s.take("FIELD")
                if s.peek()[0] == "LOCAL": s.take("LOCAL")
                s.stmts(); s.close()
        elif kw == "ret":
            while s.peek()[0] != "CLOSE": s.expr()
        elif kw == "trap": s.take("INT"); s.take("STRING")
        else: s.bad("statement")
        s.close()

def check(path):
    src = open(path).read()
    toks = lex(src)
    s = P(toks)
    if s.at_head() and s.peek()[1] == "patch": s.patch()
    else: s.module()
    return len(toks)


def patch(s):
    s.head("patch"); s.take("GLOBAL"); s.head("base"); s.take("STRING"); s.close()
    while s.at_head():
        kw = s.peek()[1]; s.head(kw)
        if kw == "put": s.item()
        elif kw == "drop": s.take("GLOBAL")
        elif kw == "put_block": s.take("GLOBAL"); s.block()
        elif kw == "eff_set": s.take("GLOBAL"); s.many("EFFECT")
        else: s.bad("edit")
        s.close()
    s.close()
P.patch = patch

if __name__ == "__main__":
    failed = 0
    for p in sys.argv[1:]:
        try: print(p, "OK", check(p), "tokens")
        except Err as e: print(p, "ERROR", e); failed = 1
    print("keywords used:", " ".join(sorted(KEYWORDS)))
    sys.exit(failed)
