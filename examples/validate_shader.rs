mod support;

use spirv_validate::{Rule, TargetEnv, validate};
use support::{compute, vertex};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut compute, mode) = compute();
    validate(&compute.words, TargetEnv::Vulkan12)?;
    println!("Accepted the synthetic Vulkan 1.2 compute shader.");

    compute.words[mode + 3] = 0;
    let error = validate(&compute.words, TargetEnv::Vulkan12).expect_err("zero LocalSize");
    assert_eq!(
        (error.rule, error.word_offset, error.opcode),
        (Rule::EntryPoint, mode, Some(16))
    );
    println!("{error}");

    let (mut vertex, store) = vertex();
    validate(&vertex.words, TargetEnv::Vulkan13)?;
    println!("Accepted the synthetic Vulkan 1.3 vertex shader.");

    vertex.words[store + 2] = 6; // Replace the vec4 with the scalar %6.
    let error = validate(&vertex.words, TargetEnv::Vulkan13).expect_err("wrong store type");
    assert_eq!(
        (error.rule, error.word_offset, error.opcode),
        (Rule::Type, store, Some(62))
    );
    println!("{error}");
    Ok(())
}
