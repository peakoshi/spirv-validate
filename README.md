# spirv-validate

[![crates.io](https://img.shields.io/crates/v/spirv-validate.svg)](https://crates.io/crates/spirv-validate)
[![docs.rs](https://img.shields.io/docsrs/spirv-validate)](https://docs.rs/spirv-validate)
[![CI](https://github.com/peakoshi/spirv-validate/actions/workflows/ci.yml/badge.svg)](https://github.com/peakoshi/spirv-validate/actions/workflows/ci.yml)

Validate a defined Vulkan 1.2 / 1.3 SPIR-V subset in dependency-free, `no_std` + `alloc` safe Rust (`#![forbid(unsafe_code)]`). Constructs outside this subset (such as `OpNop`, structs, loops, or storage buffers) return `Rule::Unsupported`; use Khronos `spirv-val` for full-spec Vulkan validation. All examples and test inputs are assembled from synthetic word streams in Rust.

Run the runnable example first to inspect one valid compute shader, one valid vertex shader, and typed diagnostics for a mutated copy of each:

```sh
cargo run --example validate_shader
```

## Minimal example

```rust
use spirv_validate::{TargetEnv, validate};

let words = [
    0x0723_0203, 0x0001_0500, 0, 5, 0, // SPIR-V 1.5 header
    0x0002_0011, 1,                    // OpCapability Shader
    0x0003_000e, 0, 1,                 // OpMemoryModel Logical GLSL450
    0x0005_000f, 5, 3, 0x6e69_616d, 0, // OpEntryPoint GLCompute %3 "main"
    0x0006_0010, 3, 17, 1, 1, 1,       // OpExecutionMode %3 LocalSize 1 1 1
    0x0002_0013, 1,                    // %1 = OpTypeVoid
    0x0003_0021, 2, 1,                 // %2 = OpTypeFunction %1
    0x0005_0036, 1, 3, 0, 2,           // %3 = OpFunction %1 None %2
    0x0002_00f8, 4,                    // %4 = OpLabel
    0x0001_00fd,                       // OpReturn
    0x0001_0038,                       // OpFunctionEnd
];

validate(&words, TargetEnv::Vulkan12)?;
# Ok::<(), spirv_validate::ValidationError>(())
```

Use `cargo run --example validate_shader` to validate a compute shader and a
vertex shader, then see the diagnostics for a mutation of each.

## API and limits

Pass normalized `u32` words with the SPIR-V magic word `0x0723_0203`. Decode
file bytes using their declared byte order before calling the validator.
`TargetEnv::Vulkan12` supports SPIR-V 1.0 through 1.5, and
`TargetEnv::Vulkan13` supports 1.0 through 1.6.

Errors expose a typed `Rule`, the zero-based word offset, the raw opcode and
zero-based instruction index when applicable, and up to two implicated IDs.
Branch on `Rule`. The display message is for people. The validator reports
the first failure it encounters. `Rule::Unsupported` denotes a construct
outside the implemented profile. A missing header word is located at the first
absent word. Word and input work limits point to the first excluded word.

`validate_with_limits` lets callers set all four limits. The defaults are
1,048,576 words, 131,072 instructions, 8,192 blocks, and 4,194,304 work units.
The work budget charges one unit per word plus steps used to intersect
dominator chains at control-flow joins. Allocation scales with the parsed input,
including when the ID bound is sparse. The header ID bound is capped at 4,194,303.

## Supported Vulkan profile

| Area | Accepted forms |
| --- | --- |
| Module | One `OpCapability Shader`, `OpMemoryModel Logical GLSL450`, one `OpEntryPoint`, stage-appropriate `OpExecutionMode`, and optional `OpName` with one name per ID. Entry and debug names are NUL-terminated UTF-8 with zero padding. |
| Stages | Vertex with no execution mode, Fragment with `OriginUpperLeft`, or GLCompute with literal, positive `LocalSize` dimensions. The entry point is the module's only function, with void return, zero parameters, and `None` function control. |
| Types | `OpTypeVoid`, `OpTypeBool`, 32-bit signed and unsigned `OpTypeInt`, IEEE f32 `OpTypeFloat`, and `OpTypeVector` with 2 to 4 scalar components. `OpTypeFunction` declares a void signature with no parameters. `OpTypePointer` supports Function for scalar and vector types, Input and Output for numeric scalar and vector types, and UniformConstant for combined sampled images. Equivalent type declarations must be unique. |
| Constants and math | `OpConstantTrue`, `OpConstantFalse`, one-word numeric `OpConstant`, vector `OpConstantComposite`, vector `OpCompositeConstruct` from scalars, single-index `OpCompositeExtract`, and scalar or vector `OpCopyObject`. Integer and floating-point add, subtract and multiply (`OpIAdd`, `OpISub`, `OpIMul`, `OpFAdd`, `OpFSub`, `OpFMul`) use identical operand and result types. `OpIEqual` and `OpINotEqual` use identical integer operand types and return a Boolean of matching shape. `OpLogicalNot` supports Boolean scalars and vectors. |
| Variables | `OpVariable` without an initializer, plus `OpLoad` and `OpStore` without memory operands. Stores require Output or Function storage. Function variables lead the entry block. |
| Interfaces | List each Input and Output global exactly once. From SPIR-V 1.4, also list each UniformConstant global exactly once. Vertex and Fragment I/O require `OpDecorate Location` unique within each storage class, or `BuiltIn Position` on a single vertex `vec4<f32>` Output. `Flat` is supported on Fragment inputs and required for integer Fragment inputs. Each combined sampler requires a unique `DescriptorSet` and `Binding` pair. |
| Images | `OpTypeImage` for a 2D f32, non-depth, non-arrayed, single-sampled sampled image with `Unknown` format. `OpTypeSampledImage` combines it with a sampler via a UniformConstant variable. `OpImageSampleExplicitLod` takes that loaded value, a `vec2<f32>` coordinate and only the `Lod` image operand with a scalar f32. It returns `vec4<f32>`. |
| Control flow | `OpFunction`, `OpLabel`, `OpBranch`, unweighted `OpBranchConditional` with distinct labels, `OpSelectionMerge` with `None` selection control, `OpPhi` for scalar or vector values, `OpReturn`, and `OpFunctionEnd`. All blocks are reachable and branches go forward. A conditional must immediately follow its selection merge declaration. An arm goes straight to the merge or through a single block that branches to the merge. Each merge belongs to one selection and accepts only those two incoming edges. Selections may be chained. |

The validator checks instruction framing, logical section order, ID bounds and
uniqueness, reference kinds and declaration order, type consistency, block
termination, and SSA dominance. A phi must have exactly one type-matched
incoming value for each CFG predecessor. Each definition must dominate its
use on the corresponding predecessor edge.

### Outside the profile

Extensions and extended instructions, other capabilities and addressing or
memory models, additional stages or modes, helper functions, loops, switches,
nested selections, unreachable blocks, structs, arrays, matrices, storage
buffers, specialization, other images or sampling operands, and additional
decorations and built-ins are outside this release. Other valid Vulkan SPIR-V
can therefore be rejected. Validation success covers the checks described
here. Use Vulkan validation for device features, resource limits, pipeline
interfaces and other runtime requirements.

## Comparison with SPIRV-Tools

Khronos's C++ `spirv-val` supports a much wider SPIR-V grammar and Vulkan rule
set. Use it for general shader validation. This crate is intended for Rust
and WebAssembly callers who control the modules they generate and want typed
diagnostics without a native tool dependency.

The standalone comparison test runs the same synthetic fixtures through both
validators for Vulkan 1.2 and 1.3. Use `SPIRV_VAL` to select the executable,
then run `cargo test --test validation matches_standalone_spirv_val -- --ignored`.
The local reference binary was SPIRV-Tools v2026.4, revision `ef96ed76`, from
Vulkan SDK 1.4.363.0. The test includes a valid module with `OpNop` that this
profile rejects as unsupported. Agreement within the profile is limited to the
fixtures in that test.

- [SPIR-V specification](https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html)
- [Vulkan environment for SPIR-V](https://docs.vulkan.org/spec/latest/appendices/spirvenv.html)
- [Khronos SPIRV-Tools](https://github.com/KhronosGroup/SPIRV-Tools)

Dual-licensed under MIT or Apache-2.0, at your option. See [LICENSE-MIT](LICENSE-MIT)
and [LICENSE-APACHE](LICENSE-APACHE).
