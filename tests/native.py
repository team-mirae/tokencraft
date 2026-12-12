"""Differential test of a backend: every program must behave natively as it does under `tokencraft run`.

usage: native.py TOKENCRAFT TARGET [--via COMMAND] [--keep DIR] [FILE...]

A file may name the other modules of its program on a line `;; with FILE...`, and a memory
budget for the interpreter and the build alike on a line `;; mem N`, and a step budget for the
interpreter on a line `;; fuel N`. Standard input is the
line after `;; stdin ` for a file with an @main, and the example's (stdin clause for an example.
A file with an @main is one case. In a file without one, every example becomes a case: a copy
of the module with a generated @main that makes the example's call, writes the raw results to
standard output and returns 0. Each case is run by the interpreter and built for TARGET; the
binaries then run (through COMMAND if given, in which {dir} is the directory holding them) and
standard output, standard error and the exit status must all match.
"""
import glob, os, shlex, subprocess, sys, tempfile

DEFAULT = ["examples/core.tc", "examples/milestone.tc", "examples/collections.tc", "tests/*.tc", "tests/run/*.tc",
           "tests/link/*.tc", "tests/report/*.tc"]

def read(src):
    """A small reader for the bracket tree: a list is [keyword, child...], an atom is its text."""
    stack, top = [[]], None
    for line in src.split("\n"):
        if line.lstrip(" ").startswith(";"): continue
        i = 0
        while i < len(line):
            c = line[i]
            if c == " ": i += 1
            elif c == ")":
                done = stack.pop(); stack[-1].append(done); i += 1
            elif c == '"':
                j = i + 1
                while line[j] != '"': j += 2 if line[j] == "\\" else 1
                stack[-1].append(line[i:j + 1]); i = j + 1
            else:
                j = i
                while j < len(line) and line[j] not in " )": j += 1
                if c == "(": stack.append([line[i + 1:j]])
                else: stack[-1].append(line[i:j])
                i = j
    return stack[0][0]

def text(lit):
    """The bytes of a string literal as the lexer reads it."""
    out, i, s = bytearray(), 1, lit
    while i < len(s) - 1:
        if s[i] != "\\": out.append(ord(s[i])); i += 1
        elif s[i + 1] == "x": out.append(int(s[i + 2:i + 4], 16)); i += 4
        else: out.append({"n": 10, "t": 9, "\\": 92, '"': 34}[s[i + 1]]); i += 2
    return bytes(out)

def show(n):
    return n if isinstance(n, str) else "(" + " ".join([n[0]] + [show(k) for k in n[1:]]) + ")"

def cases(path):
    src = open(path).read()
    mod = read(src)
    fns = {it[1]: it for it in mod[1:] if isinstance(it, list) and it[0] == "fn"}
    stem = os.path.splitext(os.path.basename(path))[0]
    if "@main" in fns:
        line = [l[9:] + "\n" for l in src.split("\n") if l.startswith(";; stdin ")]
        yield stem, src, "".join(line).encode()
        return
    k = -1
    for it in mod[1:]:
        if not (isinstance(it, list) and it[0] == "example"): continue
        k += 1
        name = f"{stem}_{k}"
        f = fns.get(it[1])
        if f is None or any(isinstance(x, list) and x[0] == "body" for x in f):
            yield name, None, None; continue
        rets = f[3][1:]
        if any(t == "ptr" or isinstance(t, list) for t in rets):
            yield name, None, None; continue
        effs = sorted(set(f[4][1:]) | {"!io", "!raw"})
        body, args = [], []
        for i, a in enumerate(it[2][1:]):
            if isinstance(a, list):
                body.append(f"(let %a{i} {show(a)})"); args.append(f"%a{i}")
            else: args.append(a)
        call = " ".join(["(call", it[1]] + args) + ")"
        if rets: body.append(f"(let %buf (stack {8 * len(rets)} 8))")
        names = [f"%r{i}" for i in range(len(rets))]
        if len(rets) == 0: body.append(f"(do {call})")
        elif len(rets) == 1: body.append(f"(let %r0 {call})")
        else: body.append(f"(let (vals {' '.join(names)}) {call})")
        for i, t in enumerate(rets):
            body.append(f"(let %q{i} (ptradd %buf {8 * i}))")
            body.append(f"(do (store {t} %q{i} %r{i}))")
        if rets: body.append(f"(do (call @rt.write 1 %buf {8 * len(rets)}))")
        body.append("(ret 0)")
        main = (f"  (fn @main (params) (rets i32) (eff {' '.join(effs)})\n    (block ^entry (in)\n"
                + "".join(f"      {l}\n" for l in body) + "    )\n  )\n")
        end = src.rstrip().rfind(")")
        stdin = [text(x[1]) for x in it[3:] if isinstance(x, list) and x[0] == "stdin"]
        yield name, src[:end] + main + ")\n", stdin[0] if stdin else b""

def main():
    argv = sys.argv[1:]
    via = keep = None
    while "--via" in argv: i = argv.index("--via"); via = argv[i + 1]; del argv[i:i + 2]
    while "--keep" in argv: i = argv.index("--keep"); keep = argv[i + 1]; del argv[i:i + 2]
    tool, target, files = os.path.abspath(argv[0]), argv[1], argv[2:]
    files = [f for pat in (files or DEFAULT) for f in sorted(glob.glob(pat))]
    work = keep or tempfile.mkdtemp(prefix="tokencraft-native-")
    os.makedirs(work, exist_ok=True)
    want, skipped, failed = {}, 0, []
    for path in files:
        more = [os.path.abspath(f) for line in open(path) if line.startswith(";; with ") for f in line.split()[2:]]
        mem = [a for line in open(path) if line.startswith(";; mem ") for a in ("--mem", line.split()[2])]
        fuel = [a for line in open(path) if line.startswith(";; fuel ") for a in ("--fuel", line.split()[2])]
        for name, src, stdin in cases(path):
            if src is None: skipped += 1; continue
            tc = os.path.join(work, name + ".tc")
            open(tc, "w").write(src)
            open(os.path.join(work, name + ".in"), "wb").write(stdin)
            r = subprocess.run([tool, "run"] + mem + fuel + [name + ".tc"] + more, cwd=work, capture_output=True, input=stdin)
            if r.returncode in (1, 3) and (b"(diag " in r.stderr or b"(undefined " in r.stderr or b"(limit " in r.stderr):
                skipped += 1; continue  # only the interpreter can see these outcomes
            b = subprocess.run([tool, "build", "--target", target] + mem + ["-o", name, name + ".tc"] + more, cwd=work, capture_output=True)
            if b.returncode != 0:
                failed.append(f"{name}: build: {b.stdout.decode().strip()}"); continue
            want[name] = (r.stdout, r.stderr, r.returncode)
    script = "".join(f"./{n} < {n}.in > {n}.out 2> {n}.err; echo $? > {n}.code\n" for n in sorted(want))
    open(os.path.join(work, "runall.sh"), "w").write(script)
    cmd = (shlex.split(via.replace("{dir}", work)) if via else []) + ["sh", "runall.sh"]
    subprocess.run(cmd, cwd=work, check=True)
    for n in sorted(want):
        got = tuple(open(os.path.join(work, f"{n}.{e}"), "rb").read() for e in ("out", "err"))
        code = int(open(os.path.join(work, n + ".code")).read())
        if (got[0], got[1], code) != want[n]:
            failed.append(f"{n}: want {want[n]!r}, got {(got[0], got[1], code)!r}")
    for f in failed: print("FAIL", f)
    print(f"native {target}: {len(want) - sum(1 for f in failed if 'build:' not in f)} of {len(want)} cases match the interpreter, "
          f"{skipped} skipped, {len(failed)} failed" + (f" (kept in {work})" if keep else ""))
    sys.exit(1 if failed else 0)

if __name__ == "__main__": main()
