#!/bin/sh
# Runs every test of the tokencraft toolchain. Usage: tests/run.sh path/to/tokencraft
set -u
T=${1:-target/release/tokencraft}
fail=0
say() { printf '%s\n' "$*"; }
# a file may name the other modules of its program on a line `;; with FILE...`
with() { sed -n 's/^;; with //p' "$1"; }
# and a memory budget on a line `;; mem N`
mem() { sed -n 's/^;; mem \(.*\)/--mem \1/p' "$1"; }
# and the line its @main reads from standard input on a line `;; stdin TEXT`; without one, nothing
input() { sed -n 's/^;; stdin //p' "$1"; }
# and a step budget above the default on a line `;; fuel N`
fuel() { sed -n 's/^;; fuel \(.*\)/--fuel \1/p' "$1"; }

# 1. files whose examples must all pass
for f in examples/core.tc examples/milestone.tc examples/collections.tc tests/*.tc tests/link/*.tc tests/report/hanging.tc; do
  if out=$("$T" test $(fuel "$f") "$f" $(with "$f")); then say "ok   $f"; else say "FAIL $f"; say "$out"; fail=1; fi
done

# 2. files that must check cleanly, including Surface and patches
if out=$("$T" check examples/*.tc tests/*.tc tests/link/*.tc tests/report/*.tc std/*.tc); then say "ok   check examples and tests"; else say "FAIL check"; say "$out"; fail=1; fi

# 3. files the checker must reject, with the code named on their first line
for f in tests/reject/*.tc tests/link/reject/*.tc; do
  want=$(sed -n '1s/^;; expect-diag //p' "$f")
  out=$("$T" check "$f" $(with "$f")); st=$?
  got=$(printf '%s\n' "$out" | sed -n '1s/^(diag error \([a-z_]*\) .*/\1/p')
  if [ $st -eq 1 ] && [ "$got" = "$want" ]; then say "ok   $f ($got)"; else say "FAIL $f: want $want, got status $st: $out"; fail=1; fi
done

# 4. files whose examples must each fail in the named way
for f in tests/fail/*.tc; do
  want=$(sed -n '1s/^;; expect-got //p' "$f")
  out=$("$T" test --fuel 1000000 "$f")
  got=$(printf '%s\n' "$out" | sed -n 's/^(fail .* (got (\([a-z]*\) .*/\1/p' | tr '\n' ' ' | sed 's/ $//')
  if [ "$got" = "$want" ]; then say "ok   $f ($got)"; else say "FAIL $f: want '$want', got '$got'"; say "$out"; fail=1; fi
done

# 5. tokencraft run: the exit status, standard output and standard error named on the first lines
for f in examples/milestone.tc examples/collections.tc tests/run/*.tc tests/link/app.tc; do
  want=$(sed -n 's/^;; expect-exit //p' "$f"); want=${want:-0}
  out=$(input "$f" | "$T" run $(mem "$f") "$f" $(with "$f") 2> /dev/null); st=$?
  err=$(input "$f" | "$T" run $(mem "$f") "$f" $(with "$f") 2>&1 > /dev/null)
  ok=1
  [ "$st" = "$want" ] || ok=0
  if grep -q '^;; expect-stderr ' "$f"; then [ "$err" = "$(sed -n 's/^;; expect-stderr //p' "$f")" ] || ok=0; else [ -z "$err" ] || ok=0; fi
  if grep -q '^;; expect-stdout ' "$f"; then [ "$out" = "$(sed -n 's/^;; expect-stdout //p' "$f")" ] || ok=0; fi
  if [ $ok -eq 1 ]; then say "ok   run $f (exit $st)"; else say "FAIL run $f: want exit $want, got $st: $out $err"; fail=1; fi
done
[ "$("$T" run examples/milestone.tc | tail -n 1)" = "20! = 2432902008176640000" ] || { say "FAIL run examples/milestone.tc: last line"; fail=1; }

# 6. the memory report: what is reachable and what is hanging, by the instruction that asked for
#    the memory, compared with the report kept beside each file
for f in tests/report/*.tc; do
  want=$(cat "${f%.tc}.expect")
  if grep -q '(fn @main ' "$f"; then got=$("$T" run $(mem "$f") --mem-report "$f" 2>&1 > /dev/null < /dev/null); else got=$("$T" test --mem-report "$f"); fi
  if [ "$got" = "$want" ]; then say "ok   report $f"; else say "FAIL report $f"; say "$got"; fail=1; fi
done

# 7. tokencraft build: both targets build, the same input gives the same bytes, and what a
#    backend cannot build yet is refused with the code named on the first line
tmp=$(mktemp -d)
for t in amd64 arm64; do
  if "$T" build --target $t -o "$tmp/a" --asm "$tmp/a.s" examples/milestone.tc > /dev/null \
    && "$T" build --target $t -o "$tmp/b" --asm "$tmp/b.s" examples/milestone.tc > /dev/null \
    && cmp -s "$tmp/a" "$tmp/b" && cmp -s "$tmp/a.s" "$tmp/b.s"; then say "ok   build $t examples/milestone.tc"; else say "FAIL build $t examples/milestone.tc"; fail=1; fi
  for f in tests/build/*.tc; do
    want=$(sed -n '1s/^;; expect-diag //p' "$f")
    out=$("$T" build --target $t "$f"); st=$?
    got=$(printf '%s\n' "$out" | sed -n '1s/^(diag error \([a-z_]*\) .*/\1/p')
    if [ $st -eq 1 ] && [ "$got" = "$want" ]; then say "ok   build $t $f ($got)"; else say "FAIL build $t $f: want $want, got status $st: $out"; fail=1; fi
  done
done
rm -rf "$tmp"

# 8. the lexer is line-local: lexing the file whole or line by line is the same (S2) and the reference recognizer agrees
python3 reference/tokencraft.py examples/*.tc tests/*.tc tests/run/*.tc tests/build/*.tc tests/link/*.tc tests/link/reject/*.tc tests/report/*.tc std/*.tc > /dev/null || { say "FAIL reference recognizer"; fail=1; }

# 9. the syntax highlighting grammar: its keywords are the toolchain's, and it recognises every token here
if out=$(python3 utils/highlight/test.py); then say "ok   $out"; else say "FAIL highlight"; say "$out"; fail=1; fi

exit $fail
