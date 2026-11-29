# Printer and obfuscator correctness review

The full findings list, including the finding added after this sweep
(compound assignment whose right operand writes its destination), is in
[`docs/REVIEW.md`](../../docs/REVIEW.md).

High severity means a valid shader can change behavior, cease to compile, or
lose a name used by the engine. Medium severity covers loss of a structural
guarantee or excessive resource use.

| Severity | Reproduction | Correction |
|---|---|---|
| High | With `#define SCALE(x) x*2`, printing `SCALE((2+3))` produced `SCALE(2+3)`. Both compiled, with different results. Removing parentheses around an object macro had the same problem. | Retain explicit preprocessing-sensitive grouping and argument literal spellings, including across known importers. Include both in normalized comparison. |
| High | Pretty-printing two uses of `__LINE__` on one line moved one onto a later line. Minifying a multiline macro call moved its closing parenthesis. Collapsing a backslash-newline before `__LINE__` in a conditional changed the selected branch. | Honor source lines in both styles, including the closing delimiter and physical lines of directive tokens. Protect import spelling when source filenames are observable. |
| High | The upstream abort-message test used `#define MSG "macro: %d"`. Minification changed the emitted string constant to `"macro:%d"`. | Lex quoted strings and escapes as one preprocessing token. Preserve whitespace and comment-like text inside them. Preserve the end of an unterminated string in raw branches. |
| High | A nameless uniform block introduced `a`. Renaming a struct to `a` then caused a global redeclaration. A private-looking struct nested inside a uniform lost its member names, changing reflection paths. A generated field could also take an injected macro name. | Model nameless block members as global declarations, preserve member types reachable through nested declarations, and reserve injected macros in the field allocator. |
| High | `#define PARAM uniform float` followed by `PARAM engineValue;` lost the external uniform name. Removing unused extension-typed globals also removed SPIR-V capabilities in two upstream files. | Preserve declarations that use an unclassified type token. A token can expand to a storage-qualified type or require an extension capability. |
| High | Aggressive mode deleted a helper invoked solely through `x ## y`, a caller-designated external entry point, and public functions in an include with no known importer. | Protect opaque units from structural passes. Include externally supplied names in liveness roots. Treat an include with unknown callers as incomplete. |
| High | Deleting `int unused = ++counter;` at global scope changed the value seen by `main`. Deleting the unreferenced `const bool gl_EnableOpacityMicromapEXT=true;` flipped `OpExecutionModeId` from true to false. | Preserve effectful initializers and compiler-consumed built-in redeclarations. Subroutine declarations and implementations also retain their API names. |
| High | A macro standing for `values[nextIndex()]` was evaluated fewer times after compound assignment. A right operand macro expanding to a ternary could reassociate with the assignment. Removing braces around a two-statement macro made its second statement unconditional. | Check macro references in the affected expressions and statements across the unit. Retain indexed assignment when the right operand may change the destination. |
| High | A legacy quoted import of `sub/wrapper.glsl` containing an angle import of `leaf.glsl` resolved under the wrong directory. A 26.3 quoted operand instead resolves from the include root. | Carry the legacy quoted directory through recursive lookup, reset it after an angle operand, and use independent resource names for Shaderc. Test the group and the expander. |
| Medium | The shortest-decimal printer constructed one complete string per possible decimal-point position. A 180,000-digit mantissa made that approach impractical. Exponents above the internal cap also collapsed to one normalized value. | Compare candidate lengths before allocation and keep oversized exponents verbatim. Test exact reparse and fixed points for both styles. |

## Independent compiler evidence

The sweep used glslang Test commit `291d83913ac47c8103daf7138d16bc8072efdce3`,
glslangValidator 16.6.0 and SPIRV-Tools 2026.4. It considered all 1,712
top-level files with one of the six conventional stage extensions, including
negative tests and files requiring other flags. The Aggressive CLI processed
only files accepted by at least one baseline configuration. See the
[per-file results](glslang.jsonl) and the
[reproduction tool](../../tools/review/glslang_differential.py).

| Outcome | Files |
|---|---:|
| Baseline rejected under the tested configurations | 784 |
| Baseline accepted, crate rejected | 135 |
| Desktop compilation only | 135 |
| Identical debug-free module | 640 |
| Identical after optimization and ID compaction | 17 |
| Optimizer rejected baseline module | 1 |
| Transformed compiler rejection | 0 |

The inconclusive optimizer result is `spv.specConstantOp.logical.comp`.
The original OpenGL module references an undefined ID. A raw-ID disassembly
comparison found only `OpName` differences. This case receives no optimized
equivalence credit. The 135 parser rejections include extension syntax and
code that requires macro expansion before parsing. Per-case diagnostics,
compiler inputs, and modules are under `out/review/glslang/`.

The handcrafted review shaders also exercise the two printer policies,
shadowing, pre-declaration lookup, loop scope, overloads, constructors,
swizzles, array length, matrix order, indexed side effects and literal
spellings. The CLI integration test compares optimized SPIR-V for pretty,
minified and all three obfuscation profiles. Minecraft runtime measurements,
frame comparisons and GPU timing were outside this review run. Existing
client coverage is recorded in `reports/runtime/summary.md`.
