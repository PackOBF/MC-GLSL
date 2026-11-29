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
    !EFFECTS.contains(&op) && !op.starts_with("OpAtomic") && PURE_PREFIXES.iter().any(|p| op.starts_with(p))
}

/// Canonical semantic rendering of a disassembled module.
pub fn render(text: &str) -> String {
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
                functions.push(vec![Inst { result, op, operands: t, block: 0 }]);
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
            f.push(Inst { result, op, operands: t, block });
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
    let mut r = Renderer { globals: &globals, decorations: &decorations, functions: &functions, defs: &defs, labels: &labels,
        params: &params, fn_ids: &fn_ids, memo: HashMap::new(), var_names: HashMap::new(), effects: HashMap::new() };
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
                let res = inst.result.as_ref().map_or(String::new(), |x| format!("{} = ", r.operand(x)));
                out.push_str(&format!("  {res}{} {}\n", inst.op, ops.join(" ")));
            }
        }
    }
    out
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
}

impl Renderer<'_> {
    /// Not a pure value: rendered as an ordered line of its block.
    fn is_effect(&mut self, inst: &Inst) -> bool {
        if inst.op == "OpLoad" {
            return !self.readonly_pointer(&inst.operands[1]);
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
        // The pointer's type: a global variable's type, or the result type of
        // an access chain.
        let ty = if let Some((op, ops)) = self.globals.get(ptr) {
            if op != "OpVariable" { return false; }
            ops[0].clone()
        } else if let Some(&(f, i)) = self.defs.get(ptr) {
            let inst = &self.functions[f][i];
            if !inst.op.contains("AccessChain") { return false; }
            inst.operands[0].clone()
        } else {
            return false;
        };
        match self.globals.get(&ty) {
            Some((op, ops)) if op == "OpTypePointer" => matches!(ops[0].as_str(), "Input" | "Uniform" | "UniformConstant" | "PushConstant"),
            _ => false,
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
            let place = if pinned(&op) { format!("@B{block}") } else { String::new() };
            format!("({op}{place} {}{})", ops.join(" "), self.decor(id))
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
        assert_eq!(render(&a), render(&b));
        // Read-only loads are pure: their order does not matter.
        let g = format!("{A}%12 = OpLoad %6 %8\n%13 = OpLoad %6 %8\n%14 = OpFAdd %6 %12 %11\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        let h = format!("{A}%13 = OpLoad %6 %8\n%12 = OpLoad %6 %8\n%14 = OpFAdd %6 %12 %11\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        assert_eq!(render(&g), render(&h));
        // Different operation.
        let c = format!("{A}%12 = OpLoad %6 %8\n%13 = OpFMul %6 %12 %11\n%14 = OpFSub %6 %13 %12\nOpStore %10 %14\nOpReturn\nOpFunctionEnd\n");
        assert_ne!(render(&a), render(&c));
        // Two stores in a different order.
        let d = format!("{A}%12 = OpLoad %6 %8\nOpStore %10 %12\nOpStore %10 %11\nOpReturn\nOpFunctionEnd\n");
        let e = format!("{A}%12 = OpLoad %6 %8\nOpStore %10 %11\nOpStore %10 %12\nOpReturn\nOpFunctionEnd\n");
        assert_ne!(render(&d), render(&e));
    }
}
