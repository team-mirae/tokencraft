// Tests the playground the way an agent uses it: boxes of commands in, text out.
//
//   node web/test.js WASM [--built DIR]
//
// WASM is the toolchain compiled for wasm32-unknown-unknown. DIR, if given, holds milestone-amd64,
// milestone-arm64 and their .s listings as the native command built them; the ones built here in
// WebAssembly must be the same bytes.
const fs = require('fs'), path = require('path');
const play = require('./playground.js');
const ROOT = path.dirname(__dirname);
const read = (...p) => fs.readFileSync(path.join(ROOT, ...p), 'utf8');

let fails = 0, checks = 0;
function check(ok, what) { checks++; if (!ok) { fails++; console.log('FAIL', what); } }
const has = (text, piece, what) => check(text.includes(piece), `${what}: wanted ${JSON.stringify(piece)} in\n${text.slice(0, 600)}`);

(async () => {
  const wasm = process.argv[2], built = process.argv[3] === '--built' ? process.argv[4] : null;
  const module = new WebAssembly.Module(fs.readFileSync(wasm));
  check(WebAssembly.Module.imports(module).length === 0, 'the module imports nothing');
  const call = play.toolchain(module);
  const examples = { milestone: read('examples', 'milestone.tc'), collections: read('examples', 'collections.tc'), core: read('examples', 'core.tc') };
  const fresh = () => play.session(call, examples);
  let s = fresh(), r;

  // the toolchain answers, and says the version in Cargo.toml
  r = await call(['version']);
  const version = /^version = "(.*)"$/m.exec(read('Cargo.toml'))[1];
  check(r.status === 0 && r.out === `(tokencraft ${version} (lang 0))\n`, `version: ${r.out}`);

  // every example checks, passes its own examples, and the two with @main run
  for (const name of Object.keys(examples)) {
    r = await s.do(`example ${name}\ncheck\ntest`);
    has(r, `ok: the program is now the example ${name}`, name);
    check(r.split('exit 0').length === 3, `${name} checks and tests with exit 0:\n${r.slice(-300)}`);
    has(r, '(fail 0)', name);
  }
  r = await s.do('example milestone\nrun');
  has(r, '20! = 2432902008176640000', 'milestone runs');
  r = await s.do('example collections\nrun report');
  has(r, 'exit 0', 'collections runs'); has(r, '(memory (budget 67108864)', 'the report shows the playground budget');

  // builds: the bytes the native command gives
  r = await s.do('example milestone\nbuild amd64\nbuild arm64\nlisting amd64 1 3');
  has(r, '(target amd64)', 'build amd64'); has(r, '(target arm64)', 'build arm64'); has(r, 'sha256 ', 'build');
  check(s.built.amd64.bytes[0] === 0x7f && dec(s.built.amd64.bytes.slice(1, 4)) === 'ELF', 'the build is an ELF file');
  if (built) {
    for (const t of ['amd64', 'arm64']) {
      check(Buffer.compare(Buffer.from(s.built[t].bytes), fs.readFileSync(path.join(built, `milestone-${t}`))) === 0, `milestone-${t} is the same bytes as the native build`);
      check(s.built[t].listing === fs.readFileSync(path.join(built, `milestone-${t}.s`), 'utf8'), `milestone-${t}.s is the same as the native build`);
    }
  }
  r = await s.do('build mips'); has(r, 'error: build takes a target', 'a wrong target');
  r = await s.do('listing arm64 1 1\nundo\nlisting arm64 1 1'); has(r, 'note: the program has changed since this was built', 'a stale listing says so');

  // reading and changing
  s = fresh();
  const prog = [
    '(module @demo.play', '  (lang 0)', '  (data @hello 1 (bytes "hello\\n"))',
    '  (fn @main (params) (rets i32) (eff !io !raw)', '    (block ^entry (in)',
    '      (let %p (addr @hello))', '      (let %r (call @rt.write 1 %p 6))', '      (ret 0)', '    )', '  )', ')'];
  r = await s.do(`set\n${prog.join('\n')}\n---\nrun`);
  has(r, 'ok: the program is now 11 lines', 'set'); has(r, 'exit 0\nstdout:\nhello', 'run after set');
  check(!r.includes('by itself'), 'no extra check when the box ran the program');
  r = await s.do('show 3 4'); check(r === `> show 3 4\n3| ${prog[2]}\n4| ${prog[3]}`, `show: ${r}`);
  r = await s.do('show'); check(r.split('\n').length === 12 && r.endsWith('11| )'), `show all: ${r}`);
  r = await s.do('find @hello'); has(r, '2 lines:', 'find'); has(r, ' 6|       (let %p (addr @hello))', 'find');
  r = await s.do('find @nothing'); has(r, 'no line holds "@nothing"', 'find nothing');

  r = await s.do('replace\n(bytes "hello\\n")\n--- with\n(bytes "HELLO\\n")\n---\nrun');
  has(r, 'ok: replaced 1 place, the first at line 3', 'replace'); has(r, 'stdout:\nHELLO', 'replace then run');
  r = await s.do('replace\n@hello\n--- with\n@greeting\n---\nrun');
  has(r, 'error: the old text occurs 2 times, at lines 3, 6, and nothing changed', 'replace wants one place');
  has(r, 'nothing after that line of the box was carried out', 'a box stops at its first error');
  check(s.source.includes('@hello') && !r.includes('stdout'), 'an error leaves the program alone and runs nothing more');
  r = await s.do('replace all\n@hello\n--- with\n@greeting\n---');
  has(r, 'ok: replaced 2 places', 'replace all'); has(r, '(by itself, because the program changed)\nexit 0', 'check runs by itself after a change');
  r = await s.do('replace\n(let %p (addr @greeting))\n   (let %r (call @rt.write 1 %p 6))\n--- with\nx\n---');
  has(r, 'Its first line is at line 6', 'a near miss names the line'); has(r, '"show 6 7"', 'a near miss says what to read');
  r = await s.do('replace\n 6|       (let %p (addr @greeting))\n--- with\nx\n---'); has(r, 'Leave out the line numbers', 'line numbers in the old text');
  r = await s.do('replace\n(no such text)\n--- with\nx\n---'); has(r, 'No line holds "(no such text)"', 'text that is nowhere');
  r = await s.do('replace\nold\n---'); has(r, 'error: replace takes the old text, then a line "--- with"', 'replace without its second body');
  r = await s.do('undo\nundo\nfind HELLO\nfind @hello'); has(r, 'no line holds "HELLO"', 'undo twice'); has(r, '2 lines:', 'undo twice');

  r = await s.do('lines 8 8\n      (ret 7)\n---\nrun'); has(r, 'ok: lines 8 to 8 gave way to 1 line', 'lines'); has(r, 'exit 7', 'lines then run');
  r = await s.do('insert 7\n      (let %q (call @rt.write 1 %p 6))\n---\nrun'); has(r, 'stdout:\nhello\nhello', 'insert then run');
  r = await s.do('delete 7\nrun'); has(r, 'ok: 1 line came out', 'delete'); check(r.endsWith('exit 7\nstdout:\nhello'), `delete then run: ${r}`);
  r = await s.do('insert 12\n;; a comment at the end\n---'); has(r, '12| ;; a comment at the end', 'insert after the last line');
  r = await s.do('insert 14\nx\n---'); has(r, 'error: N is 14, and must be from 1 to 13; the program has 12 lines', 'a line number out of range');
  r = await s.do('lines 3\nx\n---'); has(r, 'error: TO is a line number, got nothing', 'a missing line number');
  r = await s.do('(let %x 1)'); has(r, 'is not a command', 'program text outside a body');
  r = await s.do('set\n(module @demo.open (lang 0))'); has(r, 'note: no --- line closed the body of set', 'a body left open');
  r = await s.do('example'); has(r, 'examples: milestone, collections, core', 'example without a name');
  r = await s.do('example nope'); has(r, 'error: there is no example "nope"', 'an example that is not there');
  r = await s.do('help'); has(r, 'replace all', 'help');

  // diagnostics carry the line, and a failing box says so
  s = fresh();
  r = await s.do('set\n(module @demo.bad\n  (lang 0)\n  (fn @f (params) (rets i64) (eff)\n    (block ^e (in)\n      (let %q (div_s i64 1 2))\n      (ret %q))))\n---');
  has(r, 'exit 1', 'check fails'); has(r, '(diag error effect_missing', 'the diagnostic'); has(r, '(line 5)', 'the diagnostic names the line');

  // standard input
  s = fresh();
  r = await s.do(`set\n${read('tests', 'run', 'input.tc')}\n---\nstdin\nthree words here\n---\nrun`);
  has(r, 'ok: standard input is 17 bytes', 'stdin'); has(r, 'THREE WORDS HERE', 'run reads standard input');

  // a program that never ends stops at its fuel, one that takes memory without end at its budget
  s = fresh();
  r = await s.do('set\n(module @demo.spin\n  (lang 0)\n  (fn @main (params) (rets i32) (eff)\n    (block ^entry (in)\n      (br ^entry))))\n---\nfuel 2000000\nrun');
  has(r, 'ok: fuel is 2000000', 'fuel'); has(r, 'exit 3', 'a spin stops'); has(r, '(limit ', 'a spin stops at its fuel');
  r = await s.do('fuel default\nfuel 0'); has(r, 'ok: fuel is the default', 'fuel default'); has(r, 'error: fuel takes a whole number above 0', 'fuel 0');
  s = fresh();
  r = await s.do(`set\n${read('tests', 'run', 'runaway.tc')}\n---\nmem 1048576\nrun`);
  has(r, 'exit 70', 'a runaway stops'); has(r, 'out of memory', 'a runaway stops at its budget');
  r = await s.do('example milestone\nrun'); has(r, '20! = 2432902008176640000', 'the session goes on after a stop');

  // long output keeps its start and its end
  s = fresh();
  r = await s.do('example collections\nbuild amd64\nlisting amd64');
  has(r, 'characters left out here', 'a long result leaves out its middle'); check(r.length < 16000, `a long result is short: ${r.length}`);

  console.log(`playground: ${checks} checks, ${fails} failures${built ? ', builds compared with the native ones' : ''}`);
  process.exit(fails ? 1 : 0);
})();
function dec(b) { return Buffer.from(b).toString('latin1'); }
