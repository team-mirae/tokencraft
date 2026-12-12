// The same engine as highlight.py, for a browser or Node: it runs the part of the TextMate format
// that syntaxes/tokencraft.tmLanguage.json uses. test.py checks the two give the same tokens.
//
//   const hl = tokencraftHighlight(grammarJson);   // or require('./highlight.js')(grammarJson)
//   hl.tokens(text)   -> per line, a list of [text, scope], scope null for plain text
//   hl.html(text)     -> the text with <span class="tc-..."> around each token
//
// With Node: node highlight.js --scopes FILE...
(function (root) {
  // the class a page styles; the first entry whose prefix the scope starts with applies
  const STYLES = [
    ['comment', 'c'], ['invalid', 'x'], ['constant.character.escape', 'e'], ['string', 's'],
    ['constant.numeric', 'n'], ['constant.language', 'n'], ['storage.type', 'k'], ['keyword.control', 'kc'],
    ['keyword.other', 'ko'], ['support.function.operation', 'op'], ['support.function.library', 'lib'],
    ['support.type', 't'], ['storage.modifier', 'ef'], ['entity.name.function.definition', 'def'],
    ['entity.name.namespace', 'def'], ['entity.name.type', 't'], ['entity.name.label', 'lb'],
    ['entity.name.function', 'g'], ['variable.other.constant', 'g'], ['variable.other.member', 'f'],
    ['variable.other.local', 'v'], ['punctuation', 'p'],
  ];
  function style(scope) {
    for (const [prefix, cls] of STYLES) if (scope.startsWith(prefix)) return cls;
    return null;
  }
  function make(g) {
    const cache = new Map();
    const rx = (source) => {
      if (!cache.has(source)) cache.set(source, new RegExp(source, 'g'));
      return cache.get(source);
    };
    // a pattern's first match at or after `at`; ^ and $ mean the line's ends, as a line is the string
    const search = (source, line, at) => { const r = rx(source); r.lastIndex = at; return r.exec(line); };
    const flat = (patterns) => {
      let out = [];
      for (const p of patterns) {
        if (p.include) out = out.concat(flat([g.repository[p.include.slice(1)]]));
        else if (p.match || p.begin) out.push(p);
        else out = out.concat(flat(p.patterns));
      }
      return out;
    };
    const top = flat(g.patterns);
    const first = (rules, line, at) => {
      let best = null;
      for (const r of rules) {
        const m = search(r.match || r.begin, line, at);
        if (m && (best === null || m.index < best[1].index)) best = [r, m];
      }
      return best;
    };
    const pieces = (m, rule, line) => {
      const caps = rule.captures;
      if (!caps) return [[m[0], rule.name || null]];
      // where each capture starts: they follow one another, so each is found after the last
      const out = []; let at = m.index;
      for (const k of Object.keys(caps).map(Number).sort((a, b) => a - b)) {
        if (m[k] === undefined) continue;
        const start = line.indexOf(m[k], at);
        if (start > at) out.push([line.slice(at, start), rule.name || null]);
        out.push([m[k], caps[k].name]);
        at = start + m[k].length;
      }
      const end = m.index + m[0].length;
      if (at < end) out.push([line.slice(at, end), rule.name || null]);
      return out;
    };
    const lineTokens = (line) => {
      let out = [], at = 0;
      while (at < line.length) {
        const hit = first(top, line, at);
        if (!hit) break;
        const [rule, m] = hit;
        if (m.index > at) out.push([line.slice(at, m.index), null]);
        const end = m.index + m[0].length;
        if (rule.match) {
          out = out.concat(pieces(m, rule, line));
          at = end > m.index ? end : end + 1;
          continue;
        }
        // a begin/end rule: everything up to its end has the rule's scope, inner rules refine it
        const name = rule.name, inner = flat(rule.patterns || []);
        out.push([m[0], name]);
        at = end;
        for (;;) {
          const e = search(rule.end, line, at), i = first(inner, line, at);
          if (i && (e === null || i[1].index < e.index)) {
            if (i[1].index > at) out.push([line.slice(at, i[1].index), name]);
            out = out.concat(pieces(i[1], i[0], line));
            const iend = i[1].index + i[1][0].length;
            at = iend > i[1].index ? iend : iend + 1;
            continue;
          }
          const stop = e ? e.index : line.length;
          if (stop > at) out.push([line.slice(at, stop), name]);
          if (e && e[0].length > 0) out.push([e[0], name]);
          at = e ? e.index + e[0].length : line.length;
          break;
        }
      }
      if (at < line.length) out.push([line.slice(at), null]);
      return out;
    };
    const tokens = (text) => text.split('\n').map(lineTokens);
    const esc = (t) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
    const html = (text) => tokens(text).map((line) => line.map(([t, scope]) => {
      const cls = scope ? style(scope) : null;
      return cls ? `<span class="tc-${cls}">${esc(t)}</span>` : esc(t);
    }).join('')).join('\n');
    return { tokens, html, style };
  }
  if (typeof module !== 'undefined' && module.exports) {
    module.exports = make;
    if (require.main === module) {
      const fs = require('fs'), path = require('path');
      const hl = make(JSON.parse(fs.readFileSync(path.join(__dirname, 'syntaxes', 'tokencraft.tmLanguage.json'), 'utf8')));
      const out = [];
      for (const file of process.argv.slice(2).filter((a) => !a.startsWith('--'))) {
        hl.tokens(fs.readFileSync(file, 'latin1')).forEach((line, n) => {
          let col = 1;
          for (const [t, scope] of line) { if (scope) out.push(`${file}\t${n + 1}:${col}\t${scope}\t${t}`); col += t.length; }
        });
      }
      // bytes out as they came in: a file may hold bytes that are not ASCII, which is what gets marked
      process.stdout.write(Buffer.from(out.join('\n') + (out.length ? '\n' : ''), 'latin1'));
    }
  } else {
    root.tokencraftHighlight = make;
  }
})(typeof self !== 'undefined' ? self : this);
