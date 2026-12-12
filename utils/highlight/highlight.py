"""A small engine that runs the tokencraft grammar: source text in, classified tokens out.

usage: highlight.py [--ansi | --html | --scopes] FILE...

The grammar is syntaxes/tokencraft.tmLanguage.json, the TextMate format editors read. This engine
runs the part of that format the grammar uses, so a terminal, a web page and an editor all colour
tokencraft from the one file. It needs nothing but Python 3.

  --ansi    coloured text for a terminal (the default)
  --html    the text with <span class="tc-..."> around each token, for a page to style
  --scopes  one line per token: line, column, scope, text

As a module: tokens(text) gives, per line, a list of (text, scope); scope is None for plain text.
"""
import html, json, os, re, sys

GRAMMAR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "syntaxes", "tokencraft.tmLanguage.json")

# what a scope looks like: the class a page styles, and the colour a terminal shows.
# The first entry whose prefix the scope starts with applies.
STYLES = [
    ("comment", "c", "2;3"),
    ("invalid", "x", "97;41"),
    ("constant.character.escape", "e", "36;1"),
    ("string", "s", "32"),
    ("constant.numeric", "n", "36"),
    ("constant.language", "n", "36"),
    ("storage.type", "k", "35;1"),
    ("keyword.control", "kc", "31;1"),
    ("keyword.other", "ko", "35"),
    ("support.function.operation", "op", "34"),
    ("support.function.library", "lib", "33;1"),
    ("support.type", "t", "36;1"),
    ("storage.modifier", "ef", "33"),
    ("entity.name.function.definition", "def", "1;4"),
    ("entity.name.namespace", "def", "1;4"),
    ("entity.name.type", "t", "36;1"),
    ("entity.name.label", "lb", "31"),
    ("entity.name.function", "g", "1"),
    ("variable.other.constant", "g", "1"),
    ("variable.other.member", "f", "33"),
    ("variable.other.local", "v", "0"),
    ("punctuation", "p", "2"),
]

def style(scope):
    for prefix, cls, ansi in STYLES:
        if scope.startswith(prefix): return cls, ansi
    return None, "0"

class Grammar:
    """The subset of a TextMate grammar this one uses: match rules with captures, begin/end rules
    with inner patterns, and includes of the repository."""
    def __init__(self, path=GRAMMAR):
        self.g = json.load(open(path))
        self.cache = {}
        self.top = self.flat(self.g["patterns"])

    def rx(self, source):
        if source not in self.cache: self.cache[source] = re.compile(source)
        return self.cache[source]

    def flat(self, patterns):
        """Rules in order, with includes and groups of patterns opened up."""
        out = []
        for p in patterns:
            if "include" in p: out += self.flat([self.g["repository"][p["include"][1:]]])
            elif "match" in p or "begin" in p: out.append(p)
            else: out += self.flat(p["patterns"])
        return out

    def first(self, rules, line, at):
        """The rule that matches earliest from `at`; the earlier rule wins a tie."""
        best = None
        for r in rules:
            m = self.rx(r.get("match") or r["begin"]).search(line, at)
            if m and (best is None or m.start() < best[1].start()): best = (r, m)
        return best

    def pieces(self, m, rule):
        """A match as (text, scope) pieces: by its captures if the rule names any, else whole."""
        caps = rule.get("captures")
        if not caps: return [(m.group(0), rule.get("name"))]
        out, at = [], m.start()
        for k in sorted(caps, key=int):
            if m.group(int(k)) is None: continue
            if m.start(int(k)) > at: out.append((m.string[at:m.start(int(k))], rule.get("name")))
            out.append((m.group(int(k)), caps[k]["name"]))
            at = m.end(int(k))
        if at < m.end(): out.append((m.string[at:m.end()], rule.get("name")))
        return out

    def line(self, line):
        """One line as (text, scope) pieces. No rule spans lines, so a line stands alone."""
        out, at = [], 0
        def plain(to):
            if to > at: out.append((line[at:to], None))
        while at < len(line):
            hit = self.first(self.top, line, at)
            if not hit: break
            rule, m = hit
            plain(m.start())
            if "match" in rule:
                out += self.pieces(m, rule)
                at = m.end() if m.end() > m.start() else m.end() + 1
                continue
            # a begin/end rule: everything up to its end has the rule's scope, inner rules refine it
            name, inner, end = rule["name"], self.flat(rule.get("patterns", [])), self.rx(rule["end"])
            out.append((m.group(0), name))
            at = m.end()
            while True:
                e, i = end.search(line, at), self.first(inner, line, at)
                if i and (e is None or i[1].start() < e.start()):
                    if i[1].start() > at: out.append((line[at:i[1].start()], name))
                    out += self.pieces(i[1], i[0])
                    at = i[1].end() if i[1].end() > i[1].start() else i[1].end() + 1
                    continue
                stop = e.start() if e else len(line)
                if stop > at: out.append((line[at:stop], name))
                if e and e.end() > e.start(): out.append((e.group(0), name))
                at = e.end() if e else len(line)
                break
        plain(len(line))
        return out

_grammar = None

def tokens(text):
    """The lines of `text`, each a list of (text, scope) with scope None for plain text."""
    global _grammar
    if _grammar is None: _grammar = Grammar()
    return [_grammar.line(l) for l in text.split("\n")]

def to_html(text):
    out = []
    for line in tokens(text):
        row = []
        for t, scope in line:
            cls = style(scope)[0] if scope else None
            row.append(f'<span class="tc-{cls}">{html.escape(t)}</span>' if cls else html.escape(t))
        out.append("".join(row))
    return "\n".join(out)

def to_ansi(text):
    out = []
    for line in tokens(text):
        out.append("".join(f"\x1b[{style(scope)[1]}m{t}\x1b[0m" if scope else t for t, scope in line))
    return "\n".join(out)

def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    mode = ([a for a in sys.argv[1:] if a.startswith("--")] or ["--ansi"])[0]
    if not args or mode not in ("--ansi", "--html", "--scopes"):
        sys.exit(__doc__.strip())
    for path in args:
        text = open(path, encoding="latin-1").read()
        if mode == "--html": sys.stdout.write(to_html(text))
        elif mode == "--ansi": sys.stdout.write(to_ansi(text))
        else:
            for n, line in enumerate(tokens(text), 1):
                col = 1
                for t, scope in line:
                    if scope: print(f"{n}:{col}\t{scope}\t{t}")
                    col += len(t)

if __name__ == "__main__": main()
