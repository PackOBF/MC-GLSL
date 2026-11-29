#!/bin/bash
# Soundness probes for the semantic SPIR-V comparison (spirv_sem.rs).
# Each pair tools/review/spirv_sem_probes/<name>_a.frag / <name>_b.frag is
# compiled like the corpus harness (glslangValidator -G --amb --aml -g0,
# spirv-opt -O --compact-ids, spirv-dis --raw-id) and compared with
# `mcglsl spirv-sem`. Pairs named equal_* must compare equal; all others
# behave differently and must not. Run from the repository root.
set -u
M=target/release/mcglsl
dir=tools/review/spirv_sem_probes
fail=0
for a in $dir/*_a.frag; do
  n=$(basename "$a" _a.frag); b=$dir/${n}_b.frag
  t=$(mktemp -d)
  for x in a b; do
    f=$a; [ $x = b ] && f=$b
    cp "$f" $t/$x.frag
    glslangValidator -G --amb --aml -g0 $t/$x.frag -o $t/$x.spv >/dev/null 2>&1 || { echo "$n: compile failed"; fail=1; continue 2; }
    spirv-opt -O --compact-ids $t/$x.spv -o $t/$x.opt.spv && spirv-dis --raw-id --no-header $t/$x.opt.spv > $t/$x.s
  done
  r=$($M spirv-sem $t/a.s $t/b.s)
  want=different; [[ $n == equal_* ]] && want=equal
  if [ "$r" = "$want" ]; then echo "ok   $n: $r"; else echo "FAIL $n: $r (want $want)"; fail=1; fi
  rm -rf $t
done
exit $fail
