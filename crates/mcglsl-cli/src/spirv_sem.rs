//! Development check: semantic comparison of two optimized SPIR-V modules
//! (`spirv-dis --raw-id` text) that is insensitive to the *placement* of
//! pure instructions.
//!
//! Transformations such as inlining a single-use local change the order in
//! which glslang emits side-effect-free instructions (`a.rgb` is now
//! extracted before a `?:` instead of after it); `spirv-opt -O` does not
//! reschedule them canonically, so byte comparison fails although the
//! programs compute the same values. This module renders each module as:
//!
//! * every *pure* result as an expression tree over its operands (opcode,
//!   result type, decorations, operands), independent of where it is
//!   defined;
//! * every *effect* (stores, calls, loads from writable memory, control
//!   flow, merges, phis, kills, atomics, barriers, any unknown opcode) as a
//!   line in its basic block, in order, with expression operands.
//!
//! Instructions whose result depends on where they execute are not pure
//! here and are pinned to their block (their expression includes the block
//! index): implicit-LOD image operations and derivatives (they depend on
//! the control flow of neighbouring invocations), image fetches and reads,
//! and integer division/remainder (undefined for a zero divisor, so moving
//! one across a branch could introduce undefined behaviour). Loads are pure
//! only from read-only storage (`Input`, `Uniform`, `UniformConstant`,
//! `PushConstant`); other loads are effects.
//!
//! Instructions without a result, unknown opcodes, subgroup operations and
//! extended instructions that write through a pointer (`Modf`, `Frexp`) or
//! come from an instruction set other than `GLSL.std.450` are effects.
//! Loads from `Uniform` storage are effects when the block is a
//! `BufferBlock` (a shader storage buffer in SPIR-V 1.0), and loads from
//! `Volatile` or `HelperInvocation` variables are effects. Pinned
//! instructions are also ordered against the effects of their block that
//! can change their result (calls, image writes, atomics, barriers,
//! demotion, stores outside `Function`/`Private`/`Output` memory, unknown
//! effects): their expression carries the block *and* the number of such
//! effects before them in the block.
//!
//! A rendering that exceeds the depth limits is not a verdict: [`render`]
//! returns an error, which the harness reports as unproven.
//!
//! Equal renderings mean: the same control-flow graph, the same sequence of
//! effects in every block, with operands computing the same expression
//! trees. Pure SPIR-V instructions are total functions of their operands
//! (no traps; floating-point operations are deterministic for given inputs
//! and decorations), so evaluating one earlier or later in the same
//! invocation yields the same value.

use std::collections::HashMap;

struct Inst {
    result: Option<String>,
    op: String,
    operands: Vec<String>,
    block: usize,
    /// Number of effects in this block before the instruction that may
    /// change the result of a pinned instruction.
    seg: usize,
}

fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn pinned(op: &str) -> bool {
    op.contains("ImplicitLod") || op.starts_with("OpDPd") || op.starts_with("OpFwidth") || op == "OpImageQueryLod"
        || op.starts_with("OpImageFetch") || op.starts_with("OpImageRead") || op.starts_with("OpImageSparse")
        || matches!(op, "OpSDiv" | "OpUDiv" | "OpSRem" | "OpSMod" | "OpUMod")
}

const PURE_PREFIXES: &[&str] = &[
    "OpF", "OpI", "OpS", "OpU", "OpVector", "OpComposite", "OpConvert", "OpBitcast", "OpExtInst", "OpSelect", "OpDot",
    "OpMatrix", "OpLogical", "OpNot", "OpAccessChain", "OpInBoundsAccessChain", "OpSampledImage", "OpImage", "OpTranspose",
    "OpOuterProduct", "OpBit", "OpShift", "OpAny", "OpAll", "OpIsNan", "OpIsInf", "OpCopyObject", "OpQuantize", "OpSNegate",
    "OpOrdered", "OpUnordered", "OpLessOrGreater", "OpSign",
];

const EFFECTS: &[&str] = &[
    "OpStore", "OpFunctionCall", "OpKill", "OpTerminateInvocation", "OpDemoteToHelperInvocation", "OpReturn", "OpReturnValue",
    "OpBranch", "OpBranchConditional", "OpSwitch", "OpSelectionMerge", "OpLoopMerge", "OpUnreachable", "OpImageWrite",
    "OpControlBarrier", "OpMemoryBarrier", "OpEmitVertex", "OpEndPrimitive", "OpCopyMemory", "OpPhi", "OpIsHelperInvocationEXT",
];

fn is_pure(op: &str) -> bool {
    !EFFECTS.contains(&op)
        && !op.starts_with("OpAtomic")
        && !op.starts_with("OpSubgroup")
        && PURE_PREFIXES.iter().any(|p| op.starts_with(p))
}

/// Effects that cannot change the value of a pinned instruction (image
/// reads, derivatives, implicit-LOD sampling) executed after them in the
/// same block. Stores qualify only into invocation-private memory (checked
/// by the caller).
fn segment_neutral(op: &str) -> bool {
    matches!(op, "OpLoad" | "OpVariable" | "OpPhi" | "OpSelectionMerge" | "OpLoopMerge" | "OpLabel" | "OpFunction"
        | "OpFunctionParameter")
}

/// Canonical semantic rendering of a disassembled module. `Err` means the
/// module could not be rendered completely (no verdict).
pub fn render(text: &str) -> Result<String, String> {
    let mut globals: HashMap<String, (String, Vec<String>)> = HashMap::new();
    let mut decorations: HashMap<String, Vec<String>> = HashMap::new();
    let mut header: Vec<Vec<String>> = Vec::new();
    let mut functions: Vec<Vec<Inst>> = Vec::new();
    let mut labels: HashMap<String, String> = HashMap::new();
    let mut params: HashMap<String, String> = HashMap::new();
    let mut fn_ids: HashMap<String, String> = HashMap::new();
    let mut var_order: Vec<String> = Vec::new();
    let mut in_fn = false;
    let mut block = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let mut t = tokens(line);
        let result = if t.len() > 2 && t[1] == "=" {
            let r = t.remove(0);
            t.remove(0);
            Some(r)
        } else {
            None
        };
        let op = t.remove(0);
        match op.as_str() {
            "OpFunction" => {
                in_fn = true;
                block = 0;
                fn_ids.insert(result.clone().unwrap_or_default(), format!("fn{}", functions.len()));
                functions.push(vec![Inst { result, op, operands: t, block: 0, seg: 0 }]);
                continue;
            }
            "OpFunctionEnd" => {
                in_fn = false;
                continue;
            }
            _ => {}
        }
        if in_fn {
            let f = functions.last_mut().unwrap();
            match op.as_str() {
                "OpLabel" => {
                    block += 1;
                    labels.insert(result.clone().unwrap(), format!("B{block}"));
                }
                "OpFunctionParameter" => {
                    params.insert(result.clone().unwrap(), format!("param{}", params.len()));
                }
                "OpLine" | "OpNoLine" | "OpNop" => continue,
                _ => {}
            }
            f.push(Inst { result, op, operands: t, block, seg: 0 });
        } else if op == "OpDecorate" || op == "OpMemberDecorate" {
            let target = t.remove(0);
            decorations.entry(target).or_default().push(format!("{op} {}", t.join(" ")));
        } else if let Some(r) = result {
            if op == "OpVariable" {
                var_order.push(r.clone());
            }
            globals.insert(r, (op, t));
        } else if !matches!(op.as_str(), "OpName" | "OpMemberName" | "OpSource" | "OpSourceExtension" | "OpString" | "OpModuleProcessed") {
            header.push(std::iter::once(op).chain(t).collect());
        }
    }
    // Local instruction definitions by result id.
    let mut defs: HashMap<String, (usize, usize)> = HashMap::new();
    for (fi, f) in functions.iter().enumerate() {
        for (ii, inst) in f.iter().enumerate() {
            if let Some(r) = &inst.result {
                defs.insert(r.clone(), (fi, ii));
            }
        }
    }
    // Segments: effects that may change a pinned instruction's result.
    for fi in 0..functions.len() {
        let mut seg = 0;
        let mut cur = usize::MAX;
        for ii in 0..functions[fi].len() {
            let (op, block) = (functions[fi][ii].op.clone(), functions[fi][ii].block);
            if block != cur {
                cur = block;
                seg = 0;
            }
            functions[fi][ii].seg = seg;
            let neutral = if op == "OpStore" || op == "OpCopyMemory" {
                let ptr = functions[fi][ii].operands[0].clone();
                matches!(storage_class(&globals, &functions, &defs, &ptr).as_deref(), Some("Function" | "Private" | "Output"))
            } else {
                segment_neutral(&op) || (is_pure(&op) && functions[fi][ii].result.is_some() && !writes_pointer(&functions[fi][ii]))
            };
            if !neutral {
                seg += 1;
            }
        }
    }
    let mut r = Renderer { globals: &globals, decorations: &decorations, functions: &functions, defs: &defs, labels: &labels,
        params: &params, fn_ids: &fn_ids, memo: HashMap::new(), var_names: HashMap::new(), effects: HashMap::new(),
        incomplete: None };
    // Effect results are numbered in program order within their function.
    for (fi, f) in functions.iter().enumerate() {
        let mut n = 0;
        for inst in f {
            if let Some(res) = &inst.result {
                if inst.op != "OpLabel" && inst.op != "OpFunctionParameter" && inst.op != "OpFunction" && r.is_effect(inst) {
                    r.effects.insert(res.clone(), format!("<{}#f{fi}e{n}>", inst.op));
                    n += 1;
                }
            }
        }
    }
    // Variables with identical renderings are told apart by declaration order.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for v in &var_order {
        let base = r.global(v, 0);
        let k = seen.entry(base.clone()).or_default();
        r.var_names.insert(v.clone(), format!("{base}#{k}"));
        *k += 1;
    }
    let mut out = String::new();
    for h in &header {
        let mut line: Vec<String> = h.iter().map(|x| r.operand(x)).collect();
        // The interface list of an entry point is a set (its order follows
        // the first use of each variable).
        if line[0] == "OpEntryPoint" && line.len() > 4 {
            line[4..].sort();
        }
        out.push_str(&line.join(" "));
        out.push('\n');
    }
    for f in &functions {
        let mut cur = usize::MAX;
        for inst in f {
            if inst.block != cur {
                cur = inst.block;
                out.push_str(&format!("B{cur}:\n"));
            }
            if inst.op == "OpLabel" || inst.op == "OpFunctionParameter" {
                continue;
            }
            let effect = inst.op == "OpFunction" || r.is_effect(inst);
            if effect {
                let ops: Vec<String> = inst.operands.iter().map(|o| r.operand(o)).collect();
                // The result's decorations (RelaxedPrecision on a load or a
                // call, NoContraction, ...) are part of the effect.
                let res = inst.result.as_ref().map_or(String::new(), |x| format!("{}{} = ", r.operand(x), r.decor(x)));
                out.push_str(&format!("  {res}{} {}\n", inst.op, ops.join(" ")));
            }
        }
    }
    match r.incomplete {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// `true` for an extended instruction that writes through a pointer
/// operand or whose semantics are not known here.
fn writes_pointer(inst: &Inst) -> bool {
    inst.op == "OpExtInst" && inst.operands.get(2).is_some_and(|n| matches!(n.as_str(), "Modf" | "Frexp"))
}

/// Base variable of a pointer (through access chains).
fn base_variable<'a>(functions: &'a [Vec<Inst>], defs: &HashMap<String, (usize, usize)>, mut ptr: &'a str) -> &'a str {
    for _ in 0..256 {
        match defs.get(ptr) {
            Some(&(f, i)) if functions[f][i].op.contains("AccessChain") || functions[f][i].op == "OpCopyObject" => {
                ptr = &functions[f][i].operands[1];
            }
            _ => break,
        }
    }
    ptr
}

/// Storage class of a pointer, if it can be determined.
fn storage_class(
    globals: &HashMap<String, (String, Vec<String>)>,
    functions: &[Vec<Inst>],
    defs: &HashMap<String, (usize, usize)>,
    ptr: &str,
) -> Option<String> {
    let base = base_variable(functions, defs, ptr);
    let ty = if let Some((op, ops)) = globals.get(base) {
        if op != "OpVariable" {
            return None;
        }
        ops[0].clone()
    } else if let Some(&(f, i)) = defs.get(base) {
        let inst = &functions[f][i];
        if inst.op != "OpVariable" {
            return None;
        }
        inst.operands[0].clone()
    } else {
        return None;
    };
    match globals.get(&ty) {
        Some((op, ops)) if op == "OpTypePointer" => Some(ops[0].clone()),
        _ => None,
    }
}

struct Renderer<'a> {
    globals: &'a HashMap<String, (String, Vec<String>)>,
    decorations: &'a HashMap<String, Vec<String>>,
    functions: &'a [Vec<Inst>],
    defs: &'a HashMap<String, (usize, usize)>,
    labels: &'a HashMap<String, String>,
    params: &'a HashMap<String, String>,
    fn_ids: &'a HashMap<String, String>,
    memo: HashMap<String, String>,
    var_names: HashMap<String, String>,
    effects: HashMap<String, String>,
    /// Set when a depth limit was hit: the rendering is not a verdict.
    incomplete: Option<String>,
}

impl Renderer<'_> {
    /// Not a pure value: rendered as an ordered line of its block.
    fn is_effect(&mut self, inst: &Inst) -> bool {
        if inst.op == "OpLoad" {
            return !self.readonly_pointer(&inst.operands[1]);
        }
        if inst.result.is_none() || writes_pointer(inst) {
            return true;
        }
        if inst.op == "OpExtInst" {
            // Only GLSL.std.450 is known to be side-effect free (apart
            // from the pointer forms above).
            let set = inst.operands.get(1).and_then(|s| self.globals.get(s));
            if !matches!(set, Some((op, ops)) if op == "OpExtInstImport" && ops.first().map(String::as_str) == Some("\"GLSL.std.450\"")) {
                return true;
            }
        }
        !is_pure(&inst.op)
    }

    fn decor(&self, id: &str) -> String {
        let mut d = self.decorations.get(id).cloned().unwrap_or_default();
        d.sort();
        if d.is_empty() { String::new() } else { format!("{{{}}}", d.join(";")) }
    }

    fn global(&mut self, id: &str, depth: usize) -> String {
        if let Some(n) = self.var_names.get(id) {
            return n.clone();
        }
        if let Some(m) = self.memo.get(id) {
            return m.clone();
        }
        let Some((op, ops)) = self.globals.get(id) else { return id.to_string() };
        if depth > 64 {
            self.incomplete = Some(format!("global {id} nested deeper than 64"));
            return format!("{op}..");
        }
        let ops: Vec<String> = ops.iter().map(|o| if o.starts_with('%') { self.global(o, depth + 1) } else { o.clone() }).collect();
        // Decoration operands may refer to ids too; render them literally
        // except for id-valued decorations (rare in these modules).
        let s = format!("({op} {}{})", ops.join(" "), self.decor(id));
        self.memo.insert(id.to_string(), s.clone());
        s
    }

    fn readonly_pointer(&mut self, ptr: &str) -> bool {
        // The storage class of the pointer's base variable (through access
        // chains); only module-scope variables can be read-only.
        let base = base_variable(self.functions, self.defs, ptr);
        let Some((op, ops)) = self.globals.get(base) else { return false };
        if op != "OpVariable" {
            return false;
        }
        let decorated = |id: &str, what: &str| {
            self.decorations.get(id).is_some_and(|d| d.iter().any(|x| x.split_whitespace().skip(1).any(|w| w == what)))
        };
        if decorated(base, "Volatile") || decorated(base, "HelperInvocation") || decorated(base, "Coherent") {
            return false;
        }
        let Some((pop, pops)) = self.globals.get(&ops[0]) else { return false };
        if pop != "OpTypePointer" {
            return false;
        }
        match pops[0].as_str() {
            "Input" | "UniformConstant" | "PushConstant" => true,
            // A `Uniform` block decorated `BufferBlock` is a shader storage
            // buffer (SPIR-V 1.0): writable.
            "Uniform" => {
                let mut ty = pops[1].clone();
                for _ in 0..64 {
                    match self.globals.get(&ty) {
                        Some((o, a)) if o == "OpTypeArray" || o == "OpTypeRuntimeArray" => ty = a[0].clone(),
                        Some((o, _)) if o == "OpTypeStruct" => return !decorated(&ty, "BufferBlock"),
                        _ => return false,
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn vector_len(&self, id: &str) -> Option<u32> {
        let ty = if let Some(&(f, i)) = self.defs.get(id) {
            self.functions[f][i].operands.first()?
        } else if let Some((_, ops)) = self.globals.get(id) {
            ops.first()?
        } else {
            return None;
        };
        match self.globals.get(ty) {
            Some((op, ops)) if op == "OpTypeVector" && ops.len() == 2 => ops[1].parse().ok(),
            _ => None,
        }
    }

    fn operand(&mut self, o: &str) -> String {
        if !o.starts_with('%') {
            return o.to_string();
        }
        if let Some(l) = self.labels.get(o) {
            return l.clone();
        }
        if let Some(p) = self.params.get(o) {
            return p.clone();
        }
        if let Some(f) = self.fn_ids.get(o) {
            return f.clone();
        }
        if self.globals.contains_key(o) {
            return self.global(o, 0);
        }
        self.local(o, 0)
    }

    fn local(&mut self, id: &str, depth: usize) -> String {
        if let Some(m) = self.memo.get(id) {
            return m.clone();
        }
        if let Some(e) = self.effects.get(id) {
            // Results of effects (phis, calls, writable loads) are leaves.
            return e.clone();
        }
        let Some(&(f, i)) = self.defs.get(id) else { return id.to_string() };
        let (op, block) = (self.functions[f][i].op.clone(), self.functions[f][i].block);
        let s = if depth > 200 {
            self.incomplete = Some(format!("expression {id} nested deeper than 200"));
            format!("<deep {id}>")
        } else {
            let operands = self.functions[f][i].operands.clone();
            let ops: Vec<String> = operands.iter().map(|o| {
                if self.defs.contains_key(o) && !self.labels.contains_key(o) && !self.params.contains_key(o) {
                    self.local(o, depth + 1)
                } else {
                    self.operand(o)
                }
            }).collect();
            let seg = self.functions[f][i].seg;
            let place = if pinned(&op) { format!("@B{block}.{seg}") } else { String::new() };
            let decor = self.decor(id);
            if op == "OpVectorShuffle" && decor.is_empty() && operands.len() >= 4 && operands[1] == operands[2] {
                if let Some((top, tops)) = self.globals.get(&operands[0]) {
                    if top == "OpTypeVector" && tops.len() == 2 {
                        let v_len = self.vector_len(&operands[1]);
                        let comps: Option<Vec<u32>> = operands[3..].iter().map(|c| c.parse::<u32>().ok()).collect();
                        if let (Some(n), Some(comps)) = (v_len, comps) {
                            if comps.iter().all(|&c| c < n) {
                                let elem = self.global(&tops[0], 0);
                                let parts: Vec<String> = comps
                                    .iter()
                                    .map(|c| format!("(OpCompositeExtract {elem} {} {c})", ops[1]))
                                    .collect();
                                let s = format!("(OpCompositeConstruct {} {})", ops[0], parts.join(" "));
                                self.memo.insert(id.to_string(), s.clone());
                                return s;
                            }
                        }
                    }
                }
            }
            format!("({op}{place} {}{decor})", ops.join(" "))
        };
        self.memo.insert(id.to_string(), s.clone());
        s
    }
}

#[cfg(test)]
mod tests {
    use super::render;

    const A: &str = "OpCapability Shader\n%1 = OpExtInstImport \"GLSL.std.450\"\nOpMemoryModel Logical GLSL450\n\
        %2 = OpTypeVoid\n%3 = OpTypeFunction %2\n%6 = OpTypeFloat 32\n%7 = OpTypePointer Input %6\n%8 = OpVariable %7 Input\n\
        %9 = OpTypePointer Output %6\n%10 = OpVariable %9 Output\n%11 = OpConstant %6 2\n%4 = OpFunction %2 None %3\n%5 = OpLabel\n";

    #[test]
    fn pure_placement_does_not_matter_effects_do() {
        let a = format!("{A}%12 = OpLoad %6 %8\n%13 = OpFMul %6 %12 %11\n%14 = OpFAdd %6 %13 %12\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        // Same values, instructions in another order with other ids.
        let b = format!("{A}%20 = OpLoad %6 %8\n%22 = OpFMul %6 %20 %11\n%21 = OpFAdd %6 %22 %20\nOpStore %10 %21\nOpReturn\nOpFunctionEnd\n");
        assert_eq!(render(&a).unwrap(), render(&b).unwrap());
        // Read-only loads are pure: their order does not matter.
        let g = format!("{A}%12 = OpLoad %6 %8\n%13 = OpLoad %6 %8\n%14 = OpFAdd %6 %12 %11\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        let h = format!("{A}%13 = OpLoad %6 %8\n%12 = OpLoad %6 %8\n%14 = OpFAdd %6 %12 %11\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        assert_eq!(render(&g).unwrap(), render(&h).unwrap());
        // Different operation.
        let c = format!("{A}%12 = OpLoad %6 %8\n%13 = OpFMul %6 %12 %11\n%14 = OpFSub %6 %13 %12\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        assert_ne!(render(&a).unwrap(), render(&c).unwrap());
        // Two stores in a different order.
        let d = format!("{A}%12 = OpLoad %6 %8\nOpStore %10 %12\nOpStore %10 %11\nOpReturn\nOpFunctionEnd\n");
        let e = format!("{A}%12 = OpLoad %6 %8\nOpStore %10 %11\nOpStore %10 %12\nOpReturn\nOpFunctionEnd\n");
        assert_ne!(render(&d).unwrap(), render(&e).unwrap());
    }

    /// Module with extra declarations before the function.
    fn module(decls: &str, code: &str) -> String {
        let (head, func) = A.split_at(A.find("%4 = OpFunction").unwrap());
        format!("{head}{decls}{func}{code}OpReturn\nOpFunctionEnd\n")
    }

    // Review (2026-11-29): a `Uniform` block decorated `BufferBlock` is an
    // SSBO in SPIR-V 1.0 (glslang `-G`); a load from it is not read-only and
    // must not move across a store.
    #[test]
    fn buffer_block_loads_are_ordered() {
        let decls = "OpDecorate %30 BufferBlock\n%30 = OpTypeStruct %6\n%31 = OpTypePointer Uniform %30\n%32 = OpVariable %31 Uniform\n\
            %33 = OpTypeInt 32 1\n%34 = OpConstant %33 0\n%35 = OpTypePointer Uniform %6\n";
        let a = module(decls, "%40 = OpAccessChain %35 %32 %34\n%41 = OpLoad %6 %40\nOpStore %40 %11\nOpStore %10 %41\n");
        let b = module(decls, "%40 = OpAccessChain %35 %32 %34\nOpStore %40 %11\n%41 = OpLoad %6 %40\nOpStore %10 %41\n");
        assert_ne!(render(&a).unwrap(), render(&b).unwrap());
        // A plain uniform block (`Block`) stays read-only.
        let decls = decls.replace("BufferBlock", "Block");
        let c = module(&decls, "%40 = OpAccessChain %35 %32 %34\n%41 = OpLoad %6 %40\n%42 = OpLoad %6 %40\nOpStore %10 %41\n");
        let d = module(&decls, "%40 = OpAccessChain %35 %32 %34\n%42 = OpLoad %6 %40\n%41 = OpLoad %6 %40\nOpStore %10 %41\n");
        assert_eq!(render(&c).unwrap(), render(&d).unwrap());
    }

    // Review: an image read and an image write in the same block.
    #[test]
    fn image_reads_are_ordered_against_writes_and_calls() {
        let decls = "%50 = OpTypeImage %6 2D 0 0 0 2 R32f\n%51 = OpTypePointer UniformConstant %50\n%52 = OpVariable %51 UniformConstant\n\
            %53 = OpTypeInt 32 1\n%54 = OpTypeVector %53 2\n%55 = OpConstantNull %54\n%56 = OpTypeVector %6 4\n%57 = OpConstantComposite %56 %11 %11 %11 %11\n";
        let a = module(decls, "%60 = OpLoad %50 %52\n%61 = OpImageRead %56 %60 %55\nOpImageWrite %60 %55 %57\n%62 = OpCompositeExtract %6 %61 0\nOpStore %10 %62\n");
        let b = module(decls, "%60 = OpLoad %50 %52\nOpImageWrite %60 %55 %57\n%61 = OpImageRead %56 %60 %55\n%62 = OpCompositeExtract %6 %61 0\nOpStore %10 %62\n");
        assert_ne!(render(&a).unwrap(), render(&b).unwrap());
        // Moving it across a store to an output is fine.
        let c = module(decls, "%60 = OpLoad %50 %52\n%61 = OpImageRead %56 %60 %55\nOpStore %10 %11\n%62 = OpCompositeExtract %6 %61 0\nOpStore %10 %62\n");
        let d = module(decls, "%60 = OpLoad %50 %52\nOpStore %10 %11\n%61 = OpImageRead %56 %60 %55\n%62 = OpCompositeExtract %6 %61 0\nOpStore %10 %62\n");
        assert_eq!(render(&c).unwrap(), render(&d).unwrap());
    }

    // Review: decorations of effect results (RelaxedPrecision on a load).
    #[test]
    fn effect_result_decorations_count() {
        let decls = "%70 = OpTypePointer Private %6\n%71 = OpVariable %70 Private\n";
        let a = module(decls, "%72 = OpLoad %6 %71\nOpStore %10 %72\n");
        let b = module(&format!("OpDecorate %72 RelaxedPrecision\n{decls}"), "%72 = OpLoad %6 %71\nOpStore %10 %72\n");
        assert_ne!(render(&a).unwrap(), render(&b).unwrap());
    }

    // Review: an instruction without a result is never dropped, a pointer
    // form of `modf` is an effect, unknown instruction sets are effects.
    #[test]
    fn resultless_and_writing_instructions_are_effects() {
        let a = module("", "OpStore %10 %11\n");
        let b = module("", "OpSetMeshOutputsEXT %11 %11\nOpStore %10 %11\n");
        assert_ne!(render(&a).unwrap(), render(&b).unwrap());
        let decls = "%70 = OpTypePointer Private %6\n%71 = OpVariable %70 Private\n";
        let c = module(decls, "%72 = OpLoad %6 %71\n%73 = OpExtInst %6 %1 Modf %11 %71\nOpStore %10 %72\n");
        let d = module(decls, "%73 = OpExtInst %6 %1 Modf %11 %71\n%72 = OpLoad %6 %71\nOpStore %10 %72\n");
        assert_ne!(render(&c).unwrap(), render(&d).unwrap());
    }

    #[test]
    fn vector_shuffle_matches_composite_construct_of_extracts() {
        let decls = "%20 = OpTypeVector %6 4\n%21 = OpTypeVector %6 3\n%22 = OpTypePointer Input %20\n%23 = OpVariable %22 Input\n%24 = OpTypePointer Output %21\n%25 = OpVariable %24 Output\n";
        let shuffle = module(decls, "%30 = OpLoad %20 %23\n%31 = OpVectorShuffle %21 %30 %30 0 1 2\nOpStore %25 %31\n");
        let construct = module(
            decls,
            "%30 = OpLoad %20 %23\n%31 = OpCompositeExtract %6 %30 0\n%32 = OpCompositeExtract %6 %30 1\n%33 = OpCompositeExtract %6 %30 2\n%34 = OpCompositeConstruct %21 %31 %32 %33\nOpStore %25 %34\n",
        );
        assert_eq!(render(&shuffle).unwrap(), render(&construct).unwrap());
        let diff_swizzle = module(decls, "%30 = OpLoad %20 %23\n%31 = OpVectorShuffle %21 %30 %30 0 2 1\nOpStore %25 %31\n");
        assert_ne!(render(&shuffle).unwrap(), render(&diff_swizzle).unwrap());
    }

    #[test]
    fn depth_limit_is_inconclusive() {
        let mut code = String::from("%100 = OpLoad %6 %8\n");
        for k in 0..300 {
            code.push_str(&format!("%{} = OpFAdd %6 %{} %11\n", 101 + k, 100 + k));
        }
        code.push_str("OpStore %10 %400\n");
        assert!(render(&module("", &code)).is_err());
    }
}
