#[path = "../examples/support/mod.rs"]
mod support;

use spirv_validate::{Limits, Rule, TargetEnv, ValidationError, validate, validate_with_limits};
use support::{Fixture, compute, vertex};

const VULKAN12: TargetEnv = TargetEnv::Vulkan12;
const VULKAN13: TargetEnv = TargetEnv::Vulkan13;
const SPIRV15: u32 = 0x0001_0500;

fn instruction(words: &[u32], opcode: u16) -> usize {
    let mut index = 5;
    while let Some(&word) = words.get(index) {
        if word as u16 == opcode {
            return index;
        }
        index += (word >> 16) as usize;
    }
    panic!("no opcode {opcode} in fixture");
}

fn assert_diagnostic(
    words: &[u32],
    error: ValidationError,
    rule: Rule,
    offset: usize,
    opcode: u16,
) {
    let (mut index, mut cursor) = (0, 5);
    while cursor < offset {
        cursor += (words[cursor] >> 16) as usize;
        index += 1;
    }
    assert_eq!(cursor, offset);
    assert_eq!(
        (
            error.rule,
            error.word_offset,
            error.opcode,
            error.instruction_index
        ),
        (rule, offset, Some(opcode), Some(index)),
        "{error}"
    );
}

fn reject(words: &[u32], rule: Rule, offset: usize, opcode: u16) -> ValidationError {
    let error = validate(words, VULKAN13).unwrap_err();
    assert_diagnostic(words, error, rule, offset, opcode);
    error
}

fn entry(m: &mut Fixture, function: u32) {
    m.emit(15, &[5, function, 0x6e69_616d, 0]);
    m.emit(16, &[function, 17, 1, 1, 1]);
    m.emit(19, &[1]);
    m.emit(33, &[2, 1]);
}

fn diamond(direct_arm: bool) -> (Fixture, usize) {
    let mut m = Fixture::new(SPIRV15, 24);
    entry(&mut m, 8);
    m.emit(20, &[3]);
    m.emit(21, &[4, 32, 0]);
    m.emit(32, &[5, 7, 4]);
    m.emit(41, &[3, 6]);
    m.emit(43, &[4, 7, 5]);
    m.emit(54, &[1, 8, 0, 2]);
    m.emit(248, &[9]);
    m.emit(59, &[5, 20, 7]);
    m.emit(62, &[20, 7]);
    m.emit(61, &[4, 21, 20]);
    m.emit(170, &[3, 22, 21, 7]);
    m.emit(168, &[3, 23, 22]);
    m.emit(247, &[14, 0]);
    m.emit(250, &[23, 10, if direct_arm { 14 } else { 12 }]);
    m.emit(248, &[10]);
    m.emit(128, &[4, 11, 7, 21]);
    m.emit(249, &[14]);
    if !direct_arm {
        m.emit(248, &[12]);
        m.emit(130, &[4, 13, 7, 21]);
        m.emit(249, &[14]);
    }
    m.emit(248, &[14]);
    let other = if direct_arm { [21, 9] } else { [13, 12] };
    let phi = m.emit(245, &[4, 15, 11, 10, other[0], other[1]]);
    m.emit(132, &[4, 16, 15, 21]);
    m.emit(83, &[4, 17, 16]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    (m, phi)
}

fn sampled(version: u32) -> (Fixture, usize) {
    let mut m = Fixture::new(version, 18);
    let io = [4, 14, 0x6e69_616d, 0, 13, 12];
    m.emit(
        15,
        if version >= 0x0001_0400 {
            &io
        } else {
            &io[..5]
        },
    );
    m.emit(16, &[14, 7]); // OriginUpperLeft
    m.emit(5, &[14, 0x6e69_616d, 0]);
    m.emit(71, &[12, 34, 0]); // DescriptorSet
    m.emit(71, &[12, 33, 0]); // Binding
    m.emit(71, &[13, 30, 0]); // Location
    m.emit(19, &[1]);
    m.emit(33, &[2, 1]);
    m.emit(22, &[3, 32]);
    m.emit(23, &[4, 3, 2]);
    m.emit(23, &[5, 3, 4]);
    m.emit(25, &[6, 3, 1, 0, 0, 0, 1, 0]);
    m.emit(27, &[7, 6]);
    m.emit(32, &[8, 0, 7]);
    m.emit(32, &[9, 3, 5]);
    m.emit(43, &[3, 10, 0.5f32.to_bits()]);
    m.emit(44, &[4, 11, 10, 10]);
    m.emit(59, &[8, 12, 0]);
    m.emit(59, &[9, 13, 3]);
    m.emit(54, &[1, 14, 0, 2]);
    m.emit(248, &[15]);
    m.emit(61, &[7, 16, 12]);
    let sample = m.emit(88, &[5, 17, 16, 11, 2, 10]); // Lod
    m.emit(62, &[13, 17]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    (m, sample)
}

fn fragment_arithmetic() -> (Fixture, usize) {
    let mut m = Fixture::new(SPIRV15, 21);
    m.emit(15, &[4, 9, 0x6e69_616d, 0, 7, 8]);
    m.emit(16, &[9, 7]);
    m.emit(71, &[7, 30, 0]); // Input Location 0
    let flat = m.emit(71, &[7, 14]);
    m.emit(71, &[8, 30, 0]); // Output Location 0
    m.emit(19, &[1]);
    m.emit(33, &[2, 1]);
    m.emit(21, &[3, 32, 1]);
    m.emit(22, &[4, 32]);
    m.emit(32, &[5, 1, 3]);
    m.emit(32, &[6, 3, 4]);
    m.emit(59, &[5, 7, 1]);
    m.emit(59, &[6, 8, 3]);
    m.emit(23, &[15, 4, 2]);
    m.emit(43, &[4, 16, 0.5f32.to_bits()]);
    m.emit(20, &[17]);
    m.emit(54, &[1, 9, 0, 2]);
    m.emit(248, &[10]);
    m.emit(61, &[3, 11, 7]);
    m.emit(171, &[17, 18, 11, 11]);
    m.emit(80, &[15, 12, 16, 16]);
    m.emit(129, &[15, 13, 12, 12]);
    m.emit(131, &[15, 14, 13, 12]);
    m.emit(133, &[15, 19, 14, 12]);
    m.emit(81, &[4, 20, 19, 0]);
    m.emit(62, &[8, 20]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    (m, flat)
}

#[test]
fn checks_fragment_decorations_and_vector_operations() {
    let (m, flat) = fragment_arithmetic();
    assert_eq!(validate(&m.words, VULKAN13), Ok(()));
    let mut words = m.words.clone();
    words[flat + 1] = 8;
    let input = instruction(&words, 59);
    reject(&words, Rule::Decoration, input, 59);
    words[flat + 1] = 7;
    let extract = instruction(&words, 81);
    words[extract + 4] = 2;
    reject(&words, Rule::Type, extract, 81);

    let mut words = m.words;
    let decoration = words[flat..flat + 3].to_vec();
    words.splice(flat..flat, decoration);
    reject(&words, Rule::Decoration, flat + 3, 71);
}

#[test]
fn accepts_each_stage_and_control_flow_shape() {
    for words in [
        compute().0.words,
        sampled(SPIRV15).0.words,
        diamond(false).0.words,
        diamond(true).0.words,
    ] {
        assert_eq!(validate(&words, VULKAN12), Ok(()));
        assert_eq!(validate(&words, VULKAN13), Ok(()));
    }
    assert_eq!(validate(&vertex().0.words, VULKAN13), Ok(()));
}

#[test]
fn checks_all_target_version_ceilings() {
    for minor in 0..=6 {
        let (mut m, _) = compute();
        m.words[1] = 0x0001_0000 | (minor << 8);
        assert_eq!(validate(&m.words, VULKAN13), Ok(()));
        if minor < 6 {
            assert_eq!(validate(&m.words, VULKAN12), Ok(()));
        } else {
            let error = validate(&m.words, VULKAN12).unwrap_err();
            assert_eq!(
                (error.rule, error.word_offset, error.opcode),
                (Rule::Version, 1, None)
            );
        }
    }
    let (mut m, _) = compute();
    for version in [0, 0x0101_0500, 0x0001_0501, 0x0001_0700, 0x0002_0000] {
        m.words[1] = version;
        assert_eq!(
            validate(&m.words, VULKAN13).unwrap_err().rule,
            Rule::Version
        );
    }
}

#[test]
fn diagnoses_header_and_instruction_boundaries() {
    let (m, _) = compute();
    for size in 0..5 {
        let error = validate(&m.words[..size], VULKAN13).unwrap_err();
        assert_eq!(
            (error.rule, error.word_offset, error.opcode),
            (Rule::InvalidHeader, size, None)
        );
    }
    for (offset, value) in [(0, 0x0302_2307), (3, 0), (3, 0x0040_0000), (4, 1)] {
        let mut words = m.words.clone();
        words[offset] = value;
        let error = validate(&words, VULKAN13).unwrap_err();
        assert_eq!(
            (error.rule, error.word_offset, error.opcode),
            (Rule::InvalidHeader, offset, None)
        );
    }
    for word in [17, 0xffff_0011, 0x0001_0011] {
        let mut words = m.words.clone();
        words[5] = word;
        reject(&words, Rule::InvalidInstruction, 5, 17);
    }
    let mut words = m.words;
    words[5] = 0x0002_ffff;
    reject(&words, Rule::Unsupported, 5, u16::MAX);
}

#[test]
fn checks_sparse_ids_bounds_duplicates_and_reference_kinds() {
    let (mut m, _) = compute();
    let label = instruction(&m.words, 248);
    m.words[3] = 0x003f_ffff;
    m.words[label + 1] = 0x003f_fffe;
    assert_eq!(validate(&m.words, VULKAN13), Ok(()));
    for id in [0, m.words[3]] {
        m.words[label + 1] = id;
        assert_eq!(reject(&m.words, Rule::InvalidId, label, 248).id, Some(id));
    }
    m.words[label + 1] = 1;
    assert_eq!(reject(&m.words, Rule::DuplicateId, label, 248).id, Some(1));
    m.words[label + 1] = 4;
    let at = instruction(&m.words, 54);
    m.words[at + 4] = 5;
    assert_eq!(reject(&m.words, Rule::UndefinedId, at, 54).id, Some(5));
    m.words[at + 4] = 1;
    reject(&m.words, Rule::Type, at, 54);
}

#[test]
fn rejects_bad_execution_modes_and_interfaces() {
    let (mut m, mode) = compute();
    m.words[mode + 3] = 0;
    reject(&m.words, Rule::EntryPoint, mode, 16);
    m.words.drain(mode..mode + 6);
    let at = instruction(&m.words, 15);
    reject(&m.words, Rule::EntryPoint, at, 15);

    let (mut m, _) = vertex();
    let at = instruction(&m.words, 15);
    m.words[at + 5] = 9;
    reject(&m.words, Rule::EntryPoint, at, 15);
    m.words[at + 5] = 7;
    let decoration = instruction(&m.words, 71);
    m.words[decoration + 3] = 1;
    reject(&m.words, Rule::Unsupported, decoration, 71);
    m.words[decoration + 3] = 0;
    m.words[at + 4] = 0x6100;
    reject(&m.words, Rule::InvalidInstruction, at, 15);
}

#[test]
fn verifies_modules_are_sectioned_and_typed() {
    let (mut m, store) = vertex();
    m.words[store + 2] = 6;
    let error = reject(&m.words, Rule::Type, store, 62);
    assert_eq!((error.id, error.related_id), (Some(6), Some(4)));
    m.words[store + 2] = 11;
    let ty = instruction(&m.words, 22);
    m.words[ty + 2] = 16;
    reject(&m.words, Rule::Unsupported, ty, 22);
    m.words[ty + 2] = 32;
    let entry_at = instruction(&m.words, 15);
    let words: Vec<_> = m.words.drain(entry_at..entry_at + 6).collect();
    m.words.splice(5..5, words);
    reject(&m.words, Rule::Layout, 11, 17);

    let (mut m, _) = compute();
    let ty = instruction(&m.words, 19);
    m.words[ty + 1] = 10;
    m.words[3] = 12;
    let signature = instruction(&m.words, 33);
    m.words[signature + 2] = 4;
    reject(&m.words, Rule::Layout, signature, 33);
}

#[test]
fn checks_block_targets_terminators_and_selection_shape() {
    let (m, _) = diamond(false);
    let conditional = instruction(&m.words, 250);
    let merge = instruction(&m.words, 247);
    let branch = instruction(&m.words, 249);
    let mut words = m.words.clone();
    words[conditional + 2] = 9;
    reject(&words, Rule::ControlFlow, conditional, 250);
    words[conditional + 2] = 10;
    words[branch + 1] = 21;
    reject(&words, Rule::ControlFlow, branch, 249);
    words[branch + 1] = 12;
    reject(&words, Rule::Unsupported, merge, 247);

    let mut words = m.words.clone();
    words[conditional + 2] = 12;
    reject(&words, Rule::Unsupported, conditional, 250);
    words[1] = 0x0001_0600;
    reject(&words, Rule::ControlFlow, conditional, 250);
    words[conditional + 2] = 10;
    words[conditional + 1] = 7;
    reject(&words, Rule::Type, conditional, 250);

    let mut words = m.words;
    words.drain(merge..merge + 3);
    reject(&words, Rule::ControlFlow, conditional - 3, 250);
    words.drain(conditional - 3..conditional + 1);
    reject(&words, Rule::ControlFlow, conditional - 3, 248);
}

#[test]
fn phi_validates_all_predecessors_and_edge_dominance() {
    let (m, phi) = diamond(false);
    let mut words = m.words.clone();
    words.swap(phi + 3, phi + 5);
    words.swap(phi + 4, phi + 6);
    assert_eq!(validate(&words, VULKAN13), Ok(()));

    let mut words = m.words.clone();
    words.drain(phi + 5..phi + 7);
    words[phi] -= 2 << 16;
    assert_eq!(reject(&words, Rule::Phi, phi, 245).id, Some(15));

    let mut words = m.words.clone();
    words[phi + 6] = 10;
    assert_eq!(reject(&words, Rule::Phi, phi, 245).related_id, Some(10));
    words[phi + 6] = 9;
    reject(&words, Rule::Phi, phi, 245);
    words[phi + 6] = 12;
    words[phi + 5] = 11;
    assert_eq!(reject(&words, Rule::Dominance, phi, 245).id, Some(11));
    words[phi + 5] = 6;
    reject(&words, Rule::Type, phi, 245);
}

#[test]
fn rejects_forward_and_non_dominating_ordinary_uses() {
    let (mut m, _) = diamond(false);
    let add = instruction(&m.words, 128);
    m.words[add + 3] = 11;
    reject(&m.words, Rule::Dominance, add, 128);
    m.words[add + 3] = 7;
    let multiply = instruction(&m.words, 132);
    m.words[multiply + 3] = 13;
    reject(&m.words, Rule::Dominance, multiply, 132);
    m.words[multiply + 3] = 17;
    reject(&m.words, Rule::Dominance, multiply, 132);
    m.words[multiply + 3] = 4;
    reject(&m.words, Rule::Type, multiply, 132);
}

#[test]
fn checks_explicit_lod_and_versioned_sampler_interface() {
    let (mut m, sample) = sampled(SPIRV15);
    for (operand, replacement, rule) in [
        (1, 4, Rule::Type),
        (3, 11, Rule::Type),
        (4, 10, Rule::Type),
        (5, 4, Rule::Unsupported),
        (6, 11, Rule::Type),
    ] {
        let original = m.words[sample + operand];
        m.words[sample + operand] = replacement;
        reject(&m.words, rule, sample, 88);
        m.words[sample + operand] = original;
    }
    let at = instruction(&m.words, 15);
    m.words[1] = 0x0001_0300;
    reject(&m.words, Rule::EntryPoint, at, 15);
    m.words.remove(at + 6);
    m.words[at] -= 1 << 16;
    assert_eq!(validate(&m.words, VULKAN12), Ok(()));
    m.words[1] = 0x0001_0400;
    assert_eq!(reject(&m.words, Rule::EntryPoint, at, 15).id, Some(12));
}

fn repeated_capability() -> Vec<u32> {
    let mut words = compute().0.words;
    words.splice(5..5, [0x0002_0011, 1]);
    words
}

#[test]
fn repeated_shader_capability_is_outside_the_profile() {
    reject(&repeated_capability(), Rule::Unsupported, 7, 17);
    let mut words = compute().0.words;
    words.splice(7..7, [0x0003_000e, 0, 1]);
    reject(&words, Rule::Layout, 10, 14);
}

fn repeated_type(words: [u32; 4]) -> (Vec<u32>, usize) {
    let mut m = vertex().0;
    let at = instruction(&m.words, 32) + 4;
    m.words[3] = 13;
    m.words.splice(at..at, words);
    (m.words, at)
}

#[test]
fn repeated_pointer_type_is_outside_the_profile() {
    let (words, at) = repeated_type([0x0004_0020, 12, 3, 4]);
    assert_eq!(reject(&words, Rule::Unsupported, at, 32).id, Some(12));
    let (words, at) = repeated_type([0x0004_0017, 12, 3, 4]);
    assert_eq!(reject(&words, Rule::Type, at, 23).id, Some(12));
}

fn decorated_value(decoration: &[u32]) -> (Vec<u32>, usize) {
    let (mut m, flat) = fragment_arithmetic();
    let header = ((decoration.len() as u32 + 1) << 16) | 71;
    m.words.splice(flat..flat, [&[header], decoration].concat());
    (m.words, flat)
}

#[test]
fn unsupported_decoration_on_a_value_is_outside_the_profile() {
    let (words, at) = decorated_value(&[13, 0]); // RelaxedPrecision
    assert_eq!(reject(&words, Rule::Unsupported, at, 71).id, Some(13));
    let (words, at) = decorated_value(&[13, 30, 1]); // Location 1
    assert_eq!(reject(&words, Rule::Decoration, at, 71).id, Some(13));
}

fn mixed_signedness(opcode: u32, result_type: u32, operand: u32) -> (Vec<u32>, usize) {
    let mut m = fragment_arithmetic().0;
    m.words[3] = 24;
    let function = instruction(&m.words, 54);
    let unsigned = [0x0004_0015, 21, 32, 0, 0x0004_002b, 21, 22, 1];
    m.words.splice(function..function, unsigned);
    let at = instruction(&m.words, 253);
    let operation = [0x0005_0000 | opcode, result_type, 23, 11, operand];
    m.words.splice(at..at, operation);
    (m.words, at)
}

#[test]
fn mixed_integer_signedness_is_outside_the_profile() {
    for (opcode, result_type) in [(128, 3), (130, 3), (132, 3), (170, 17), (171, 17)] {
        let (words, at) = mixed_signedness(opcode, result_type, 22);
        let error = reject(&words, Rule::Unsupported, at, opcode as u16);
        assert_eq!(error.id, Some(22));
        let (words, at) = mixed_signedness(opcode, result_type, 16);
        reject(&words, Rule::Type, at, opcode as u16);
    }
}

fn concatenated_vectors(constituents: [u32; 2]) -> (Vec<u32>, usize) {
    let mut m = fragment_arithmetic().0;
    m.words[3] = 23;
    let function = instruction(&m.words, 54);
    m.words.splice(function..function, [0x0004_0017, 21, 4, 4]);
    let at = instruction(&m.words, 253);
    let [first, second] = constituents;
    m.words.splice(at..at, [0x0005_0050, 21, 22, first, second]);
    (m.words, at)
}

#[test]
fn vector_constituents_are_outside_the_profile() {
    let (words, at) = concatenated_vectors([12, 13]);
    assert_eq!(reject(&words, Rule::Unsupported, at, 80).id, Some(22));
    let (words, at) = concatenated_vectors([12, 16]);
    reject(&words, Rule::Type, at, 80);
}

fn wide_coordinate(lanes: u32) -> (Vec<u32>, usize) {
    let (mut m, sample) = sampled(SPIRV15);
    m.words[3] = 20;
    m.words[sample + 4] = 19;
    let function = instruction(&m.words, 54);
    // The fixture already declares vec4<f32> as %5.
    let (mut coordinate, vector) = match lanes {
        4 => (vec![], 5),
        _ => (vec![0x0004_0017, 18, 3, lanes], 18),
    };
    coordinate.extend([((3 + lanes) << 16) | 44, vector, 19]);
    coordinate.extend((0..lanes).map(|_| 10));
    let at = sample + coordinate.len();
    m.words.splice(function..function, coordinate);
    (m.words, at)
}

#[test]
fn extra_coordinate_components_are_outside_the_profile() {
    for lanes in [3, 4] {
        let (words, at) = wide_coordinate(lanes);
        assert_eq!(reject(&words, Rule::Unsupported, at, 88).id, Some(19));
    }
}

#[test]
fn all_limits_have_negative_controls() {
    let (m, _) = diamond(false);
    let words = m.words;
    let defaults = Limits::default();
    let label = instruction(&words, 248);
    for (limits, offset, opcode) in [
        (
            Limits {
                max_words: words.len() - 1,
                ..defaults
            },
            words.len() - 1,
            None,
        ),
        (
            Limits {
                max_instructions: 1,
                ..defaults
            },
            7,
            Some(14),
        ),
        (
            Limits {
                max_blocks: 0,
                ..defaults
            },
            label,
            Some(248),
        ),
        (
            Limits {
                max_work: 4,
                ..defaults
            },
            4,
            None,
        ),
        (
            Limits {
                max_work: words.len(),
                ..defaults
            },
            instruction(&words, 245) - 2,
            Some(248),
        ),
    ] {
        let error = validate_with_limits(&words, VULKAN13, limits).unwrap_err();
        assert_eq!(
            (error.rule, error.word_offset, error.opcode),
            (Rule::LimitExceeded, offset, opcode)
        );
    }
    assert_eq!(validate_with_limits(&words, VULKAN13, defaults), Ok(()));
}

#[test]
fn bounds_dominance_on_deep_graphs_without_recursion() {
    const LAST: u32 = 8190;
    let mut m = Fixture::new(SPIRV15, LAST + 1);
    entry(&mut m, 3);
    m.emit(21, &[LAST - 1, 32, 0]);
    m.emit(43, &[LAST - 1, LAST - 2, 0]);
    m.emit(54, &[1, 3, 0, 2]);
    m.emit(248, &[4]);
    m.emit(83, &[LAST - 1, 5, LAST - 2]);
    for id in 6..LAST - 2 {
        m.emit(249, &[id]);
        m.emit(248, &[id]);
    }
    m.emit(83, &[LAST - 1, LAST, 5]);
    m.emit(253, &[]);
    m.emit(56, &[]);
    assert_eq!(validate(&m.words, VULKAN13), Ok(()));
    let limits = Limits {
        max_work: m.words.len(),
        ..Limits::default()
    };
    assert_eq!(validate_with_limits(&m.words, VULKAN13, limits), Ok(()));
}

#[test]
fn mutated_and_arbitrary_words_do_not_panic() {
    let seeds = [
        compute().0.words,
        vertex().0.words,
        diamond(false).0.words,
        sampled(SPIRV15).0.words,
    ];
    let mut state = 0x73ab_5e19u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let inspect = |words: &[u32]| {
        if let Err(error) = validate(words, VULKAN13) {
            assert!(error.word_offset <= words.len());
            if let Some(opcode) = error.opcode {
                assert_eq!(words[error.word_offset] as u16, opcode);
            }
        }
    };
    for i in 0..4096 {
        let mut words = seeds[i % seeds.len()].clone();
        let index = random() as usize % words.len();
        match random() % 4 {
            0 => words.truncate(index),
            1 => {
                words.remove(index);
            }
            2 => words[index] ^= 1 << (random() % 32),
            _ => words.insert(index, random()),
        }
        inspect(&words);

        let mut words: Vec<_> = (0..i % 48).map(|_| random()).collect();
        if i % 2 == 0 {
            words.splice(..0, [0x0723_0203, SPIRV15, 0, 32, 0]);
        }
        inspect(&words);
    }
}

#[test]
#[ignore = "requires the standalone Khronos spirv-val executable via SPIRV_VAL"]
fn matches_standalone_spirv_val_on_synthetic_fixtures() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let validator = std::env::var_os("SPIRV_VAL").expect("set SPIRV_VAL to the executable");
    let (mut bad_compute, mode) = compute();
    bad_compute.words[mode + 2] = 7; // A fragment-only mode on a compute entry point.
    bad_compute.words.drain(mode + 3..mode + 6);
    bad_compute.words[mode] -= 3 << 16;
    let (mut bad_vertex, store) = vertex();
    bad_vertex.words[store + 2] = 6;
    let (mut bad_phi, phi) = diamond(false);
    bad_phi.words.drain(phi + 5..phi + 7);
    bad_phi.words[phi] -= 2 << 16;
    let (mut bad_sample, sample) = sampled(SPIRV15);
    bad_sample.words[sample + 6] = 11;
    let mut nop = compute().0.words;
    let return_at = instruction(&nop, 253);
    nop.insert(return_at, 0x0001_0000);
    reject(&nop, Rule::Unsupported, return_at, 0);
    for (name, words, in_profile, valid) in [
        ("compute", compute().0.words, true, true),
        ("vertex", vertex().0.words, true, true),
        (
            "fragment arithmetic",
            fragment_arithmetic().0.words,
            true,
            true,
        ),
        ("diamond", diamond(false).0.words, true, true),
        ("direct arm", diamond(true).0.words, true, true),
        ("legacy sampled", sampled(0x0001_0300).0.words, true, true),
        ("sampled", sampled(SPIRV15).0.words, true, true),
        ("wrong stage mode", bad_compute.words, true, false),
        ("store type", bad_vertex.words, true, false),
        ("incomplete phi", bad_phi.words, true, false),
        ("Lod type", bad_sample.words, true, false),
        ("repeated capability", repeated_capability(), false, true),
        (
            "repeated pointer type",
            repeated_type([0x0004_0020, 12, 3, 4]).0,
            false,
            true,
        ),
        (
            "repeated vector type",
            repeated_type([0x0004_0017, 12, 3, 4]).0,
            true,
            false,
        ),
        (
            "RelaxedPrecision on a value",
            decorated_value(&[13, 0]).0,
            false,
            true,
        ),
        (
            "Location on a value",
            decorated_value(&[13, 30, 1]).0,
            true,
            false,
        ),
        (
            "mixed signedness add",
            mixed_signedness(128, 3, 22).0,
            false,
            true,
        ),
        (
            "mixed signedness comparison",
            mixed_signedness(171, 17, 22).0,
            false,
            true,
        ),
        (
            "float operand add",
            mixed_signedness(128, 3, 16).0,
            true,
            false,
        ),
        (
            "concatenated vectors",
            concatenated_vectors([12, 13]).0,
            false,
            true,
        ),
        (
            "short concatenation",
            concatenated_vectors([12, 16]).0,
            true,
            false,
        ),
        ("vec3 coordinate", wide_coordinate(3).0, false, true),
        ("vec4 coordinate", wide_coordinate(4).0, false, true),
        ("OpNop outside the profile", nop, false, true),
    ] {
        for (target, flag) in [(VULKAN12, "vulkan1.2"), (VULKAN13, "vulkan1.3")] {
            let expected = valid && (target != VULKAN12 || words[1] <= SPIRV15);
            let bytes: Vec<_> = words.iter().flat_map(|&word| word.to_le_bytes()).collect();
            let mut child = Command::new(&validator)
                .args(["--target-env", flag, "-"])
                .stdin(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("start spirv-val");
            child.stdin.take().unwrap().write_all(&bytes).unwrap();
            let output = child.wait_with_output().unwrap();
            let local = validate(&words, target);
            assert_eq!(
                output.status.success(),
                expected,
                "{name} {flag}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                local.is_ok(),
                expected && in_profile,
                "{name} {flag}: {local:?}"
            );
        }
    }
}
