#!/bin/sh
# Runs every test of the tokencraft toolchain. Usage: tests/run.sh path/to/tokencraft
set -u
T=${1:-target/release/tokencraft}
fail=0
say() { printf '%s\n' "$*"; }

# 1. files whose examples must all pass
for f in examples/core.tc tests/*.tc; do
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

# 5. the lexer is line-local: lexing the file whole or line by line is the same (S2) and the reference recognizer agrees
python3 reference/tokencraft.py examples/*.tc tests/*.tc > /dev/null || { say "FAIL reference recognizer"; fail=1; }

exit $fail
