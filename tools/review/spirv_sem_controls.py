#!/usr/bin/env python3
"""Positive and negative controls for the semantic SPIR-V comparison
(`crates/mcglsl-cli/src/spirv_sem.rs`, corpus status `pass_semantic`).

For contexts whose Aggressive output was accepted only by the semantic
comparison, this script recompiles the obfuscated stages exactly like the
corpus harness (desktop: `glslangValidator -G --amb --aml -g0`, then
`spirv-opt -O --compact-ids`) and checks that

* the unmodified obfuscated stages compare *equal* to the original
  (positive control: the harness result is reproducible), and
* each of several one-token mutations of the obfuscated `main` (an
  operator swapped, a literal changed) compares *different* (negative
  control: the comparison detects real changes). A mutation that the
  compiler rejects, or that lands in code the optimizer removes, is
  reported as skipped.

Usage: tools/review/spirv_sem_controls.py [--limit N] [reports/corpus.json]
Requires glslangValidator, spirv-opt, spirv-dis and target/release/mcglsl.
"""
import json, os, re, shutil, subprocess, sys, tempfile

MCGLSL = os.path.abspath("target/release/mcglsl")

MUTATIONS = [
    ("op * -> +", lambda s: re.sub(r"(?<=[\w)\]])\*(?=[\w(.])", "+", s, count=1)),
    ("op + -> -", lambda s: re.sub(r"(?<=[\w)\]])\+(?=[\w(.])", "-", s, count=1)),
    ("literal 1 -> 3", lambda s: re.sub(r"(?<![\w.])1(?![\w.])", "3", s, count=1)),
    ("swizzle .x -> .y", lambda s: s.replace(".x", ".y", 1)),
]


def run(cmd, cwd):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)


def build(d, vert, frag):
    """Compile, optimize and disassemble; returns the two listings or None."""
    with open(os.path.join(d, "stage.vert"), "w") as f:
        f.write(vert)
    with open(os.path.join(d, "stage.frag"), "w") as f:
        f.write(frag)
    if run(["glslangValidator", "-G", "--amb", "--aml", "-g0", "stage.vert", "stage.frag"], d).returncode:
        return None
    out = []
    for st in ("vert", "frag"):
        if run(["spirv-opt", "-O", "--compact-ids", f"{st}.spv", "-o", f"{st}.opt.spv"], d).returncode:
            return None
        dis = run(["spirv-dis", "--raw-id", "--no-header", f"{st}.opt.spv"], d)
        if dis.returncode:
            return None
        path = os.path.join(d, f"{st}.spvasm")
        with open(path, "w") as f:
            f.write(dis.stdout)
        out.append(path)
    return out


def same(a, b):
    return all(subprocess.run([MCGLSL, "spirv-sem", x, y], capture_output=True).returncode == 0 for x, y in zip(a, b))


def main():
    args = sys.argv[1:]
    limit = 40
    if "--limit" in args:
        i = args.index("--limit")
        limit = int(args[i + 1])
        del args[i : i + 2]
    report = json.load(open(args[0] if args else "reports/corpus.json"))
    ctxs = [c for v in report["versions"] if v["version"] != "26.3" for c in v["compile"]["contexts"]
            if c.get("obfuscated-aggressive", {}).get("status") == "pass_semantic"][:limit]
    pos = neg_detected = neg_missed = skipped = 0
    missed = []
    for c in ctxs:
        base = os.path.join(c["dir"], "original", "spirv")
        obf = os.path.join(c["dir"], "obfuscated-aggressive", "spirv")
        vert = open(os.path.join(obf, "stage.vert")).read()
        frag = open(os.path.join(obf, "stage.frag")).read()
        with tempfile.TemporaryDirectory() as td:
            os.makedirs(os.path.join(td, "o"))
            os.makedirs(os.path.join(td, "m"))
            o = build(os.path.join(td, "o"), open(os.path.join(base, "stage.vert")).read(), open(os.path.join(base, "stage.frag")).read())
            m = build(os.path.join(td, "m"), vert, frag)
            if o is None or m is None:
                skipped += 1
                continue
            if same(o, m):
                pos += 1
            else:
                print(f"POSITIVE CONTROL FAILED: {c['dir']}")
            for name, mut in MUTATIONS:
                main_at = frag.find("void main")
                mf = frag[:main_at] + mut(frag[main_at:])
                if mf == frag:
                    continue
                k = os.path.join(td, "k" + str(abs(hash(name))))
                os.makedirs(k)
                r = build(k, vert, mf)
                if r is None:
                    skipped += 1
                    continue
                # A mutation the optimizer erases leaves the optimized
                # module byte-identical to the unmutated one: not a test.
                if open(r[1].replace(".spvasm", ".opt.spv"), "rb").read() == open(m[1].replace(".spvasm", ".opt.spv"), "rb").read():
                    skipped += 1
                    continue
                if same(o, r):
                    neg_missed += 1
                    missed.append((c["dir"], name))
                else:
                    neg_detected += 1
    print(f"contexts {len(ctxs)} | positive controls equal {pos} | mutations detected {neg_detected}, missed {neg_missed}, skipped {skipped}")
    for d, n in missed:
        print(f"  MISSED: {d}: {n}")
    sys.exit(1 if neg_missed or pos + skipped < len(ctxs) else 0)


if __name__ == "__main__":
    main()
