#!/bin/sh
# Runs every test of the tokencraft toolchain. Usage: tests/run.sh path/to/tokencraft
set -u
T=${1:-target/release/tokencraft}
fail=0
say() { printf '%s\n' "$*"; }

# 1. files whose examples must all pass
for f in examples/core.tc examples/milestone.tc tests/*.tc; do
  if out=$("$T" test "$f"); then say "ok   $f"; else say "FAIL $f"; say "$out"; fail=1; fi
done

# 2. files that must check cleanly, including Surface and patches
if out=$("$T" check examples/*.tc tests/*.tc); then say "ok   check examples and tests"; else say "FAIL check"; say "$out"; fail=1; fi

# 3. files the checker must reject, with the code named on their first line
for f in tests/reject/*.tc; do
  want=$(sed -n '1s/^;; expect-diag //p' "$f")
  out=$("$T" check "$f"); st=$?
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
for f in examples/milestone.tc tests/run/*.tc; do
  want=$(sed -n 's/^;; expect-exit //p' "$f"); want=${want:-0}
  out=$("$T" run "$f" 2> /dev/null); st=$?
  err=$("$T" run "$f" 2>&1 > /dev/null)
  ok=1
  [ "$st" = "$want" ] || ok=0
  if grep -q '^;; expect-stderr ' "$f"; then [ "$err" = "$(sed -n 's/^;; expect-stderr //p' "$f")" ] || ok=0; else [ -z "$err" ] || ok=0; fi
  if grep -q '^;; expect-stdout ' "$f"; then [ "$out" = "$(sed -n 's/^;; expect-stdout //p' "$f")" ] || ok=0; fi
  if [ $ok -eq 1 ]; then say "ok   run $f (exit $st)"; else say "FAIL run $f: want exit $want, got $st: $out $err"; fail=1; fi
done
[ "$("$T" run examples/milestone.tc | tail -n 1)" = "20! = 2432902008176640000" ] || { say "FAIL run examples/milestone.tc: last line"; fail=1; }

# 6. the lexer is line-local: lexing the file whole or line by line is the same (S2) and the reference recognizer agrees
python3 reference/tokencraft.py examples/*.tc tests/*.tc tests/run/*.tc > /dev/null || { say "FAIL reference recognizer"; fail=1; }

exit $fail
