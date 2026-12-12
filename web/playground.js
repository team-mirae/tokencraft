// The playground apart from its page: the toolchain as a WebAssembly module, and a session that
// holds one program and carries out commands on it. play.html and test.js both use this file, so
// what an agent types into the page is what the test types.
//
//   const call = tokencraftPlayground.toolchain(module);        // module: a WebAssembly.Module
//   const s = tokencraftPlayground.session(call, { milestone: '...' });
//   await s.do('example milestone\nrun')                        // -> the result, as text
(function (root) {
  const enc = new TextEncoder(), dec = new TextDecoder();
  const NAME = 'main.tc';
  const TARGETS = ['amd64', 'arm64'];
  // what a run on a page may take unless a command says otherwise; the toolchain's own default is 1 GiB
  const MEM = 64 * 1024 * 1024;
  // how much of one stream a result shows before the middle is left out
  const CLIP = 12000, CLIP_HEAD = 8000, CLIP_TAIL = 3000;

  const HELP = `tokencraft playground: commands for an agent

Type commands in the box, one per line, and press "Run commands". The result comes back here
as text. Several commands may go in one box; they run in order and stop at the first error.
The page holds one program, the file main.tc. Lines are numbered from 1.

Reading
  show [FROM [TO]]      the program with line numbers: all of it, or lines FROM to TO
  find TEXT             every line that holds TEXT

Changing: a body is the lines after the command, up to a line that holds only ---
  replace               the old text must occur exactly once; write it exactly as it is in
    OLD TEXT            the program, without the "12| " that show puts before a line
    --- with
    NEW TEXT
    ---
  replace all           the same, for every place the old text occurs
  lines FROM TO         the body takes the place of lines FROM to TO
  insert N              the body goes in before line N; N one past the last line adds at the end
  delete FROM [TO]      takes out lines FROM to TO
  set                   the body takes the place of the whole program
  example [NAME]        loads an example over the program; without a name, lists them
  undo                  takes back the last change

Running: this is the real toolchain, compiled to WebAssembly; nothing leaves the page
  check                 types, effects and scope; diagnostics name a path and a line
  test [report]         runs every (example ...) in the program
  run [report]          runs @main: standard output, standard error and the exit status
  stdin                 the body becomes standard input for run and test
  build amd64|arm64     compiles to a static Linux executable, which the page then offers
  listing amd64|arm64 [FROM [TO]]   the assembly listing of the last build
  fuel N | fuel default steps a run may take (default 100000000)
  mem N | mem default   bytes of memory a program may take (default here 67108864)
  "report" adds the memory report: what is still reachable and what is hanging

After a box that changes the program and does not check, test, run or build it, check runs.

An example of one box, between the rows of dots:
........
replace
    (let %n2 (add i64 %n 1))
--- with
    (let %n2 (add i64 %n 2))
---
test
........

The language: spec.md on this site is the whole specification as plain text, and
"example milestone" then "show" is a short complete program. With JavaScript, the same
commands are: await tokencraft.do("show")`;

  function pack(args, files, stdin) {
    const parts = [];
    const u32 = (n) => { const b = new Uint8Array(4); new DataView(b.buffer).setUint32(0, n, true); parts.push(b); };
    const bytes = (b) => { u32(b.length); parts.push(b); };
    u32(args.length); args.forEach((a) => bytes(enc.encode(a)));
    u32(files.length); files.forEach(([n, c]) => { bytes(enc.encode(n)); bytes(c); });
    bytes(stdin);
    const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of parts) { out.set(p, at); at += p.length; }
    return out;
  }

  // One command of the toolchain. Each call gets a new instance, so a call starts from nothing
  // and gives its memory back, as the command-line program does.
  function toolchain(module) {
    return async function (args, files, stdin) {
      const x = (await WebAssembly.instantiate(module, {})).exports;
      const req = pack(args, files || [], stdin || new Uint8Array());
      let r;
      try {
        const p = x.tc_alloc(req.length);
        new Uint8Array(x.memory.buffer, p, req.length).set(req);
        r = x.tc_command(p, req.length);
      } catch (e) {
        return { status: 70, out: '', err: `the toolchain itself stopped: ${e.message}\n`, written: [], stopped: true };
      }
      const v = new DataView(x.memory.buffer);
      let at = r + 4;
      const status = v.getInt32(at, true); at += 4;
      const take = () => {
        const n = v.getUint32(at, true); at += 4;
        const b = new Uint8Array(x.memory.buffer.slice(at, at + n)); at += n;
        return b;
      };
      const out = take(), err = take(), written = [];
      const k = v.getUint32(at, true); at += 4;
      for (let i = 0; i < k; i++) written.push([dec.decode(take()), take()]);
      return { status, out: dec.decode(out), err: dec.decode(err), written };
    };
  }

  async function sha256(bytes) {
    const d = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    return Array.from(d, (b) => b.toString(16).padStart(2, '0')).join('');
  }

  function clip(text) {
    if (text.length <= CLIP) return text;
    const left = text.length - CLIP_HEAD - CLIP_TAIL;
    return `${text.slice(0, CLIP_HEAD)}\n[... ${left} characters left out here ...]\n${text.slice(-CLIP_TAIL)}`;
  }

  class Stop extends Error {}
  const stop = (msg) => { throw new Stop(msg); };

  function session(call, examples) {
    const s = { source: '', stdin: '', fuel: null, mem: null, last: null, built: {}, undo: [], examples: examples || {} };
    const lines = () => (s.source === '' ? [] : s.source.replace(/\n$/, '').split('\n'));
    const numbered = (ls, from) => {
      const w = String(from + ls.length - 1).length;
      return ls.map((l, k) => `${String(from + k).padStart(w)}| ${l}`);
    };
    // lines a to b as show prints them, the middle left out when there are many
    const excerpt = (a, b) => {
      const all = lines();
      a = Math.max(1, a); b = Math.min(all.length, b);
      if (b < a) return [];
      const got = numbered(all.slice(a - 1, b), a);
      return got.length <= 14 ? got : [...got.slice(0, 6), `   ... ${got.length - 12} more lines ...`, ...got.slice(-6)];
    };
    const change = (text) => {
      if (text === s.source) return false;
      s.undo.push(s.source);
      if (s.undo.length > 200) s.undo.shift();
      s.source = text;
      return true;
    };
    const put = (ls) => change(ls.length ? ls.join('\n') + '\n' : '');
    const number = (word, what, lo, hi) => {
      if (!/^\d+$/.test(word || '')) stop(`${what} is a line number, got ${word === undefined ? 'nothing' : JSON.stringify(word)}`);
      const n = Number(word);
      if (n < lo || n > hi) stop(`${what} is ${n}, and must be from ${lo} to ${hi}; the program has ${lines().length} lines`);
      return n;
    };
    const count = (text, piece) => {
      const at = [];
      for (let i = text.indexOf(piece); i !== -1; i = text.indexOf(piece, i + piece.length)) at.push(i);
      return at;
    };
    const lineOf = (text, index) => text.slice(0, index).split('\n').length;

    async function tool(kind, words, say) {
      const args = [kind];
      let target = null;
      if (kind === 'build') {
        target = words[1];
        if (!TARGETS.includes(target)) stop(`build takes a target: build amd64, or build arm64`);
        args.push('--target', target, '-o', 'out', '--asm', 'out.s');
        if (s.mem !== null) args.push('--mem', String(s.mem));
      }
      if (kind === 'test' || kind === 'run') {
        if (words[1] !== undefined && words[1] !== 'report') stop(`${kind} takes nothing, or the word report; got ${JSON.stringify(words[1])}`);
        if (s.fuel !== null) args.push('--fuel', String(s.fuel));
        args.push('--mem', String(s.mem === null ? MEM : s.mem));
        if (words[1] === 'report') args.push('--mem-report');
      }
      args.push(NAME);
      const r = await call(args, [[NAME, enc.encode(s.source)]], enc.encode(s.stdin));
      s.last = { command: target ? `${kind} ${target}` : kind, status: r.status, out: r.out, err: r.err, source: s.source };
      say(`exit ${r.status}`);
      if (r.out !== '') say('stdout:', clip(r.out).replace(/\n$/, ''));
      if (r.err !== '') say('stderr:', clip(r.err).replace(/\n$/, ''));
      if (target && r.status === 0) {
        const file = (name) => r.written.find(([n]) => n === name)[1];
        const bytes = file('out'), listing = dec.decode(file('out.s'));
        s.built[target] = { bytes, listing, sha256: await sha256(bytes), source: s.source };
        say(`the executable is ${bytes.length} bytes, sha256 ${s.built[target].sha256}; the page offers it under Output.`,
          `"listing ${target}" prints its listing, ${listing.replace(/\n$/, '').split('\n').length} lines.`);
      }
    }

    // Carries out a box of commands and gives the result as text.
    s.do = async function (text) {
      const input = String(text).replace(/\r\n?/g, '\n').split('\n');
      const out = [];
      const say = (...t) => out.push(...t);
      let i = 0, unchecked = false;
      const body = (ends, cmd) => {
        const got = [];
        while (i < input.length) {
          const l = input[i++];
          if (ends.includes(l.trim())) return [got, l.trim()];
          got.push(l);
        }
        say(`note: no --- line closed the body of ${cmd}, so it ran to the end of the box`);
        while (got.length && got[got.length - 1].trim() === '') got.pop();
        return [got, null];
      };
      const changed = (did, what, a, b) => {
        if (!did) { say('ok: the program is the same as before'); return; }
        unchecked = true;
        say(`ok: ${what}; the program is now ${lines().length} lines`, ...excerpt(a - 2, b + 2));
      };
      try {
        while (i < input.length) {
          const line = input[i++].trim();
          if (line === '') continue;
          const words = line.split(/\s+/), cmd = words[0], n = lines().length;
          say(`> ${line}`);
          if (cmd === 'help') {
            say(HELP);
          } else if (cmd === 'show') {
            if (n === 0) { say('the program is empty'); continue; }
            const a = words[1] === undefined ? 1 : number(words[1], 'FROM', 1, n);
            const b = words[2] === undefined ? (words[1] === undefined ? n : a) : number(words[2], 'TO', a, n);
            say(...numbered(lines().slice(a - 1, b), a));
          } else if (cmd === 'find') {
            const what = line.slice(4).trim();
            if (what === '') stop('find takes the text to look for: find TEXT');
            const hits = numbered(lines(), 1).filter((l, k) => lines()[k].includes(what));
            if (!hits.length) say(`no line holds ${JSON.stringify(what)}`);
            else say(`${hits.length} line${hits.length === 1 ? '' : 's'}:`, ...hits.slice(0, 60), ...(hits.length > 60 ? [`   ... and ${hits.length - 60} more`] : []));
          } else if (cmd === 'replace') {
            const all = words[1] === 'all';
            if (words[1] !== undefined && !all) stop(`replace takes nothing, or the word all; got ${JSON.stringify(words[1])}`);
            const [old, end] = body(['--- with', '---'], 'replace');
            if (end !== '--- with') stop('replace takes the old text, then a line "--- with", then the new text, then a line "---"');
            const [neu] = body(['---'], 'replace');
            const oldText = old.join('\n'), newText = neu.join('\n');
            if (oldText.trim() === '') stop('the old text is empty; to add lines use insert N');
            const at = count(s.source, oldText);
            if (at.length === 0) {
              if (old.every((l) => /^\s*\d+\| ?/.test(l))) stop('the old text is not in the program, and nothing changed. Leave out the line numbers: write each line as it is after the "| "');
              const first = old.find((l) => l.trim() !== '').trim();
              const near = lines().map((l, k) => [k + 1, l]).filter(([, l]) => l.trim() === first || l.includes(first)).map(([k]) => k);
              stop(near.length
                ? `the old text is not in the program, and nothing changed. Its first line is at line ${near.slice(0, 8).join(', ')}, so the spacing or a later line differs: "show ${near[0]} ${Math.min(n, near[0] + old.length - 1)}" prints those lines exactly`
                : `the old text is not in the program, and nothing changed. No line holds ${JSON.stringify(first)}; "show" prints the program as it is`);
            }
            if (at.length > 1 && !all) {
              stop(`the old text occurs ${at.length} times, at lines ${at.map((k) => lineOf(s.source, k)).join(', ')}, and nothing changed. Add a line before or after it to the old text, or use "lines FROM TO", or "replace all"`);
            }
            const where = lineOf(s.source, at[0]);
            const did = change(s.source.split(oldText).join(newText));
            changed(did, `replaced ${at.length} place${at.length === 1 ? '' : 's'}, the first at line ${where}`, where, where + neu.length - 1);
          } else if (cmd === 'lines') {
            const a = number(words[1], 'FROM', 1, n), b = number(words[2], 'TO', a, n);
            const [neu] = body(['---'], 'lines');
            const ls = lines();
            ls.splice(a - 1, b - a + 1, ...neu);
            changed(put(ls), `lines ${a} to ${b} gave way to ${neu.length} line${neu.length === 1 ? '' : 's'}`, a, a + neu.length - 1);
          } else if (cmd === 'insert') {
            const a = number(words[1], 'N', 1, n + 1);
            const [neu] = body(['---'], 'insert');
            const ls = lines();
            ls.splice(a - 1, 0, ...neu);
            changed(put(ls), `${neu.length} line${neu.length === 1 ? '' : 's'} went in before line ${a}`, a, a + neu.length - 1);
          } else if (cmd === 'delete') {
            const a = number(words[1], 'FROM', 1, n), b = words[2] === undefined ? a : number(words[2], 'TO', a, n);
            const ls = lines();
            ls.splice(a - 1, b - a + 1);
            changed(put(ls), `${b - a + 1} line${b === a ? '' : 's'} came out`, a, a - 1);
          } else if (cmd === 'set') {
            const [neu] = body(['---'], 'set');
            const did = put(neu);
            if (did) unchecked = true;
            say(did ? `ok: the program is now ${lines().length} lines` : 'ok: the program is the same as before');
          } else if (cmd === 'example') {
            const names = Object.keys(s.examples);
            if (words[1] === undefined) { say(`examples: ${names.join(', ')}`); continue; }
            if (!names.includes(words[1])) stop(`there is no example ${JSON.stringify(words[1])}; there are: ${names.join(', ')}`);
            const did = change(s.examples[words[1]]);
            if (did) unchecked = true;
            say(`ok: the program is now the example ${words[1]}, ${lines().length} lines`);
          } else if (cmd === 'undo') {
            if (!s.undo.length) stop('there is no change to take back');
            s.source = s.undo.pop();
            unchecked = true;
            say(`ok: the last change is taken back; the program is now ${lines().length} lines`);
          } else if (cmd === 'stdin') {
            const [neu] = body(['---'], 'stdin');
            s.stdin = neu.length ? neu.join('\n') + '\n' : '';
            say(`ok: standard input is ${enc.encode(s.stdin).length} bytes`);
          } else if (cmd === 'fuel' || cmd === 'mem') {
            if (words[1] === 'default') s[cmd] = null;
            else if (/^\d+$/.test(words[1] || '') && Number(words[1]) > 0 && Number.isSafeInteger(Number(words[1]))) s[cmd] = Number(words[1]);
            else stop(`${cmd} takes a whole number above 0, or the word default`);
            say(`ok: ${cmd} is ${s[cmd] === null ? 'the default' : s[cmd]}`);
          } else if (cmd === 'check' || cmd === 'test' || cmd === 'run' || cmd === 'build') {
            await tool(cmd, words, say);
            unchecked = false;
          } else if (cmd === 'listing') {
            if (!TARGETS.includes(words[1])) stop('listing takes a target: listing amd64, or listing arm64');
            const b = s.built[words[1]];
            if (!b) stop(`nothing is built for ${words[1]} yet; "build ${words[1]}" comes first`);
            const ls = b.listing.replace(/\n$/, '').split('\n');
            if (b.source !== s.source) say('note: the program has changed since this was built');
            if (words[2] === undefined) { say(clip(ls.join('\n'))); continue; }
            const a = number(words[2], 'FROM', 1, ls.length), z = words[3] === undefined ? a : number(words[3], 'TO', a, ls.length);
            say(...ls.slice(a - 1, z));
          } else {
            stop(`${JSON.stringify(cmd)} is not a command. The commands: help show find replace lines insert delete set example undo check test run stdin build listing fuel mem. A line of program text belongs in the body of set, replace, lines or insert`);
          }
        }
        if (unchecked) {
          say('> check    (by itself, because the program changed)');
          await tool('check', ['check'], say);
        }
      } catch (e) {
        if (!(e instanceof Stop)) throw e;
        say(`error: ${e.message}`);
        if (input.slice(i).some((l) => l.trim() !== '')) say('nothing after that line of the box was carried out');
      }
      return out.join('\n');
    };
    return s;
  }

  const api = { toolchain, session, HELP, NAME, MEM };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.tokencraftPlayground = api;
})(typeof self !== 'undefined' ? self : this);
