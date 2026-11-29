//! Names provided by the GLSL implementation that user code may reference
//! without declaring them. The obfuscator never renames these and never
//! generates them as new names.
//!
//! The list covers the built-in functions of GLSL 4.60 (core and
//! compatibility), GLSL ES 3.20 and widely used extensions. Built-in
//! variables and constants all start with `gl_` and are covered by
//! [`crate::keywords::is_reserved_identifier`]. Built-in macros (`__LINE__`,
//! `GL_ES`, extension macros `GL_*`) are covered by [`is_builtin_macro`].
//! An identifier that is referenced but never declared anywhere in a group is
//! preserved by the obfuscator anyway, so an incomplete list only matters for
//! user functions that overload a built-in name.

/// Names of recognized GLSL built-in functions.
pub const BUILTIN_FUNCTIONS: &[&str] = &[
    // 8.1 angle and trigonometry
    "radians", "degrees", "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh",
    "acosh", "atanh",
    // 8.2 exponential
    "pow", "exp", "log", "exp2", "log2", "sqrt", "inversesqrt",
    // 8.3 common
    "abs", "sign", "floor", "trunc", "round", "roundEven", "ceil", "fract", "mod", "modf", "min", "max",
    "clamp", "mix", "step", "smoothstep", "isnan", "isinf", "floatBitsToInt", "floatBitsToUint",
    "intBitsToFloat", "uintBitsToFloat", "fma", "frexp", "ldexp",
    // 8.4 packing
    "packUnorm2x16", "packSnorm2x16", "packUnorm4x8", "packSnorm4x8", "unpackUnorm2x16", "unpackSnorm2x16",
    "unpackUnorm4x8", "unpackSnorm4x8", "packHalf2x16", "unpackHalf2x16", "packDouble2x32",
    "unpackDouble2x32",
    // 8.5 geometric
    "length", "distance", "dot", "cross", "normalize", "ftransform", "faceforward", "reflect", "refract",
    // 8.6 matrix
    "matrixCompMult", "outerProduct", "transpose", "determinant", "inverse",
    // 8.7 vector relational
    "lessThan", "lessThanEqual", "greaterThan", "greaterThanEqual", "equal", "notEqual", "any", "all", "not",
    // 8.8 integer
    "uaddCarry", "usubBorrow", "umulExtended", "imulExtended", "bitfieldExtract", "bitfieldInsert",
    "bitfieldReverse", "bitCount", "findLSB", "findMSB",
    // 8.9 texture
    "textureSize", "textureQueryLod", "textureQueryLevels", "textureSamples", "texture", "textureProj",
    "textureLod", "textureOffset", "texelFetch", "texelFetchOffset", "textureProjOffset", "textureLodOffset",
    "textureProjLod", "textureProjLodOffset", "textureGrad", "textureGradOffset", "textureProjGrad",
    "textureProjGradOffset", "textureGather", "textureGatherOffset", "textureGatherOffsets",
    // compatibility / legacy texture functions
    "texture1D", "texture1DProj", "texture1DLod", "texture1DProjLod", "texture2D", "texture2DProj",
    "texture2DLod", "texture2DProjLod", "texture3D", "texture3DProj", "texture3DLod", "texture3DProjLod",
    "textureCube", "textureCubeLod", "shadow1D", "shadow2D", "shadow1DProj", "shadow2DProj", "shadow1DLod",
    "shadow2DLod", "shadow1DProjLod", "shadow2DProjLod", "texture2DRect", "texture2DRectProj",
    "texture2DLodEXT", "texture2DProjLodEXT", "textureCubeLodEXT", "texture2DGradEXT", "texture2DProjGradEXT",
    "textureCubeGradEXT", "shadow2DEXT", "shadow2DProjEXT",
    // sparse texture (ARB_sparse_texture2)
    "sparseTextureARB", "sparseTextureLodARB", "sparseTextureOffsetARB", "sparseTexelFetchARB",
    "sparseTexelFetchOffsetARB", "sparseTextureLodOffsetARB", "sparseTextureGradARB",
    "sparseTextureGradOffsetARB", "sparseTextureGatherARB", "sparseTextureGatherOffsetARB",
    "sparseTextureGatherOffsetsARB", "sparseImageLoadARB", "sparseTexelsResidentARB", "sparseTextureClampARB",
    "textureClampARB",
    // 8.10 atomic counters
    "atomicCounterIncrement", "atomicCounterDecrement", "atomicCounter", "atomicCounterAdd",
    "atomicCounterSubtract", "atomicCounterMin", "atomicCounterMax", "atomicCounterAnd", "atomicCounterOr",
    "atomicCounterXor", "atomicCounterExchange", "atomicCounterCompSwap",
    // 8.11 atomic memory
    "atomicAdd", "atomicMin", "atomicMax", "atomicAnd", "atomicOr", "atomicXor", "atomicExchange",
    "atomicCompSwap",
    // 8.12 image
    "imageSize", "imageSamples", "imageLoad", "imageStore", "imageAtomicAdd", "imageAtomicMin",
    "imageAtomicMax", "imageAtomicAnd", "imageAtomicOr", "imageAtomicXor", "imageAtomicExchange",
    "imageAtomicCompSwap",
    // 8.13 geometry
    "EmitStreamVertex", "EndStreamPrimitive", "EmitVertex", "EndPrimitive",
    // 8.14 fragment processing
    "dFdx", "dFdy", "dFdxFine", "dFdyFine", "dFdxCoarse", "dFdyCoarse", "fwidth", "fwidthFine",
    "fwidthCoarse", "interpolateAtCentroid", "interpolateAtSample", "interpolateAtOffset",
    // 8.15 noise (deprecated)
    "noise1", "noise2", "noise3", "noise4",
    // 8.16 / 8.17 shader invocation control and memory barriers
    "barrier", "memoryBarrier", "memoryBarrierAtomicCounter", "memoryBarrierBuffer", "memoryBarrierShared",
    "memoryBarrierImage", "groupMemoryBarrier",
    // 8.18 subpass inputs (Vulkan)
    "subpassLoad",
    // 8.19 shader invocation group
    "anyInvocation", "allInvocations", "allInvocationsEqual",
    // common extensions
    "anyInvocationARB", "allInvocationsARB", "allInvocationsEqualARB", "ballotARB", "readInvocationARB",
    "readFirstInvocationARB", "shadowCubeArray", "beginInvocationInterlockARB", "endInvocationInterlockARB",
    "beginInvocationInterlockNV", "endInvocationInterlockNV", "demote", "helperInvocationEXT",
    "nonuniformEXT", "debugPrintfEXT", "subgroupBarrier", "subgroupElect", "subgroupAll", "subgroupAny",
    "subgroupBroadcast", "subgroupBroadcastFirst", "subgroupBallot", "subgroupAdd", "subgroupMul",
    "subgroupMin", "subgroupMax", "subgroupAnd", "subgroupOr", "subgroupXor", "subgroupShuffle",
    "subgroupShuffleXor", "subgroupInclusiveAdd", "subgroupExclusiveAdd", "subgroupQuadBroadcast",
    "subgroupQuadSwapHorizontal", "subgroupQuadSwapVertical", "subgroupQuadSwapDiagonal",
    "subgroupMemoryBarrier", "subgroupMemoryBarrierBuffer", "subgroupMemoryBarrierShared",
    "subgroupMemoryBarrierImage", "subgroupAllEqual", "subgroupInverseBallot", "subgroupBallotBitExtract",
    "subgroupBallotBitCount", "subgroupBallotInclusiveBitCount", "subgroupBallotExclusiveBitCount",
    "subgroupBallotFindLSB", "subgroupBallotFindMSB", "subgroupShuffleUp", "subgroupShuffleDown",
    "subgroupInclusiveMul", "subgroupInclusiveMin", "subgroupInclusiveMax", "subgroupInclusiveAnd",
    "subgroupInclusiveOr", "subgroupInclusiveXor", "subgroupExclusiveMul", "subgroupExclusiveMin",
    "subgroupExclusiveMax", "subgroupExclusiveAnd", "subgroupExclusiveOr", "subgroupExclusiveXor",
    "packInt2x32", "unpackInt2x32", "packUint2x32", "unpackUint2x32", "packFloat2x16", "unpackFloat2x16",
    "doubleBitsToInt64", "doubleBitsToUint64", "int64BitsToDouble", "uint64BitsToDouble", "clock2x32ARB",
    "clockARB", "clockRealtimeEXT", "clockRealtime2x32EXT", "timeAMD", "minInvocationsAMD",
    "maxInvocationsAMD", "addInvocationsAMD", "swizzleInvocationsAMD", "mbcntAMD", "cubeFaceIndexAMD",
    "cubeFaceCoordAMD", "textureFootprintNV", "executeCallableEXT", "traceRayEXT", "reportIntersectionEXT",
    "ignoreIntersectionEXT", "terminateRayEXT", "rayQueryInitializeEXT", "rayQueryProceedEXT",
    "SetMeshOutputsEXT", "EmitMeshTasksEXT",
];

/// True for built-in function names.
pub fn is_builtin_function(w: &str) -> bool {
    BUILTIN_FUNCTIONS.contains(&w)
}

/// True for predefined and extension macros (`__LINE__`, `__FILE__`,
/// `__VERSION__`, `GL_ES`, `GL_core_profile`, `GL_ARB_*`, ...).
pub fn is_builtin_macro(w: &str) -> bool {
    w.starts_with("GL_") || (w.starts_with("__") && w.ends_with("__")) || w == "defined" || w == "VULKAN"
}

/// True if `w` is a name the implementation provides (functions, variables,
/// macros) or reserves: never renamed, never generated.
pub fn is_implementation_name(w: &str) -> bool {
    is_builtin_function(w) || is_builtin_macro(w) || crate::keywords::is_reserved_identifier(w)
}
