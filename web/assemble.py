"""Builds the static product page from what CI produced. The page shows only these files.

usage: assemble.py --amd64 DIR --arm64 DIR --wasm FILE --out DIR [--commit SHA] [--run URL]

DIR is the `out/` folder of one CI runner: both binaries and listings as that machine built
them, plus the output and exit status of the binary it ran natively. Every claim the page makes
is checked here first, so a page is only ever assembled from results that hold. FILE is the
toolchain compiled to WebAssembly, which the playground runs; test.js checks it before this.
"""
import argparse, hashlib, html, os, re, shutil, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, os.path.join(ROOT, "utils", "highlight"))
import highlight
REPO = "https://github.com/team-mirae/tokencraft"
RUNNER = {"amd64": "ubuntu-24.04", "arm64": "ubuntu-24.04-arm"}

def read(*parts, mode="r"):
    with open(os.path.join(*parts), mode) as f: return f.read()

def source_html(text):
    """The source as the grammar in utils/highlight classifies it, token by token."""
    return highlight.to_html(text.rstrip("\n"))

def listing_html(text):
    out = []
    for line in text.rstrip("\n").split("\n"):
        e = html.escape(line)
        m = re.match(r"^(  )([0-9a-f]+)(  )((?:[0-9a-f]{2} )*[0-9a-f]{2})( +)(.*)$", line)
        if line.lstrip().startswith(";;"): e = f'<span class="c">{e}</span>'
        elif m: e = f'  <span class="a">{m.group(2)}</span>  <span class="h">{m.group(4)}</span>{m.group(5)}{html.escape(m.group(6))}'
        elif not line.startswith(" "): e = f'<span class="l">{e}</span>'
        out.append(e)
    return "\n".join(out)

def main():
    ap = argparse.ArgumentParser()
    for a in ("--amd64", "--arm64", "--wasm", "--out"): ap.add_argument(a, required=True)
    ap.add_argument("--commit", default=""); ap.add_argument("--run", default="")
    args = ap.parse_args()
    built = {"amd64": args.amd64, "arm64": args.arm64}
    v = {}
    for t in ("amd64", "arm64"):
        for name in (f"milestone-{t}", f"milestone-{t}.s"):
            if read(built["amd64"], name, mode="rb") != read(built["arm64"], name, mode="rb"):
                sys.exit(f"{name} differs between the two build machines")
        out, status = read(built[t], f"output-{t}.txt"), read(built[t], f"status-{t}.txt").strip()
        v[f"out_{t}"], v[f"status_{t}"] = html.escape(out.rstrip("\n")), status
        binary, asm = read(built[t], f"milestone-{t}", mode="rb"), read(built[t], f"milestone-{t}.s")
        v[f"size_{t}"] = f"{len(binary):,}"
        v[f"sha_{t}"] = hashlib.sha256(binary).hexdigest()
        v[f"asm_{t}"], v[f"asm_lines_{t}"] = listing_html(asm), f"{asm.count(chr(10)):,}"
        v[f"runner_{t}"] = RUNNER[t]
    if (v["out_amd64"], v["status_amd64"]) != (v["out_arm64"], v["status_arm64"]):
        sys.exit("the two binaries did not print the same or did not exit the same")
    src = read(ROOT, "examples", "milestone.tc")
    v["source"], v["source_lines"] = source_html(src), str(src.count("\n"))
    v["commit_short"] = args.commit[:7] or "a local build"
    v["commit_url"] = f"{REPO}/commit/{args.commit}" if args.commit else REPO
    v["run_link"] = f' (<a href="{html.escape(args.run)}">run</a>)' if args.run else ""
    os.makedirs(args.out, exist_ok=True)
    for name, to in (("page.html", "index.html"), ("play.html", "play.html")):
        page = re.sub(r"\{\{(\w+)\}\}", lambda m: v[m.group(1)], read(HERE, name))
        with open(os.path.join(args.out, to), "w") as f: f.write(page)
    for t in ("amd64", "arm64"):
        for name in (f"milestone-{t}", f"milestone-{t}.s"): shutil.copy(os.path.join(built[t], name), args.out)
    # the playground: the toolchain, the highlighter with its grammar, the examples and the spec
    for name in ("milestone.tc", "collections.tc", "core.tc"): shutil.copy(os.path.join(ROOT, "examples", name), args.out)
    shutil.copy(args.wasm, os.path.join(args.out, "tokencraft.wasm"))
    for name in ("site.css", "playground.js"): shutil.copy(os.path.join(HERE, name), args.out)
    shutil.copy(os.path.join(ROOT, "utils", "highlight", "highlight.js"), args.out)
    shutil.copy(os.path.join(ROOT, "utils", "highlight", "syntaxes", "tokencraft.tmLanguage.json"), args.out)
    shutil.copy(os.path.join(ROOT, "docs", "spec.md"), args.out)
    shutil.copy(os.path.join(HERE, "vercel.json"), args.out)  # serves the listings and the source as text
    logos = os.path.join(ROOT, "assets", "logos")
    shutil.copy(os.path.join(logos, "tokencraft-lockup-horizontal.svg"), os.path.join(args.out, "tokencraft.svg"))
    shutil.copy(os.path.join(logos, "tokencraft-lockup-horizontal-white.svg"), os.path.join(args.out, "tokencraft-white.svg"))
    shutil.copy(os.path.join(ROOT, "assets", "app-icons", "favicon-32.svg"), os.path.join(args.out, "favicon.svg"))
    print(f"(ok (site {args.out}) (files {len(os.listdir(args.out))}))")

if __name__ == "__main__": main()
