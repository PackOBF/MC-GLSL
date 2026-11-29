#!/usr/bin/env python3
"""Numerical equivalence on the real OpenGL driver (development check).

For each `cases/*.comp`, runs the original and its `mcglsl obfuscate`
output for every profile on the GPU (glrun.c: EGL + OpenGL 4.3 compute,
fixed inputs including signed zero, infinities, NaN, subnormals and large
integers) and compares the 4096 output words bit for bit. NaN outputs are
compared by bits too (no NaN-producing case is expected to differ).

Usage: tools/review/gl_exec/run.py [glrun-binary]   (from the repository root)
"""
import os, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
glrun = sys.argv[1] if len(sys.argv) > 1 else os.path.join(here, "glrun")
if not os.path.exists(glrun):
    subprocess.run(["cc", "-O2", "-o", glrun, os.path.join(here, "glrun.c"), "-lEGL", "-lGL", "-lm"], check=True)
mcglsl = os.path.abspath("target/release/mcglsl")
fail = 0
for name in sorted(os.listdir(os.path.join(here, "cases"))):
    src = os.path.join(here, "cases", name)
    base = subprocess.run([glrun, src], capture_output=True, text=True)
    if base.returncode:
        print(f"{name}: original does not run: {base.stderr.strip()}")
        fail += 1
        continue
    renderer = base.stdout.splitlines()[-1]
    for prof in ("conservative", "balanced", "aggressive"):
        with tempfile.TemporaryDirectory() as td:
            out = os.path.join(td, name)
            r = subprocess.run([mcglsl, "obfuscate", src, "--profile", prof, "-o", out], capture_output=True, text=True)
            if r.returncode:
                print(f"{name} {prof}: obfuscate failed: {r.stderr.strip()}")
                fail += 1
                continue
            t = subprocess.run([glrun, out], capture_output=True, text=True)
            if t.returncode:
                print(f"{name} {prof}: transformed does not run: {t.stderr.strip()}")
                fail += 1
                continue
            a, b = base.stdout.splitlines()[:-1], t.stdout.splitlines()[:-1]
            diff = [k for k in range(len(a)) if a[k] != b[k]]
            size = (os.path.getsize(src), os.path.getsize(out))
            print(f"{name} {prof}: {'identical' if not diff else f'{len(diff)} words differ, first at {diff[0]}'} ({size[0]} -> {size[1]} B)")
            fail += bool(diff)
print(renderer)
sys.exit(1 if fail else 0)
