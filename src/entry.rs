use alloc::collections::{BTreeMap, BTreeSet};

use crate::binary::{Inst, Module, op::*};
use crate::types::{self, INPUT, OUTPUT, Scalar, UNIFORM_CONSTANT};
use crate::{Rule, ValidationError};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    Vertex,
    Fragment,
    Compute,
}

#[derive(Default)]
struct Decorations<'a> {
    location: Option<Inst<'a>>,
    position: Option<Inst<'a>>,
    binding: Option<Inst<'a>>,
    descriptor_set: Option<Inst<'a>>,
    flat: Option<Inst<'a>>,
}

fn decoration<'a>(
    at: Inst<'a>,
    on_variable: bool,
    decorations: &mut Decorations<'a>,
) -> Result<(), ValidationError> {
    let a = at.args;
    let (slot, operands) = match a[1] {
        11 => (&mut decorations.position, 3), // BuiltIn
        14 => (&mut decorations.flat, 2),
        30 => (&mut decorations.location, 3),
        33 => (&mut decorations.binding, 3),
        34 => (&mut decorations.descriptor_set, 3),
        _ => {
            return Err(at
                .error(Rule::Unsupported, "decoration is outside the profile")
                .with_id(a[0]));
        }
    };
    if a.len() != operands {
        return Err(at.error(
            Rule::InvalidInstruction,
            "incorrect decoration operand count",
        ));
    }
    if a[1] == 11 && a[2] != 0 {
        return Err(at
            .error(Rule::Unsupported, "Position is the only supported built-in")
            .with_id(a[0]));
    }
    if !on_variable {
        return Err(at
            .error(Rule::Decoration, "decoration requires a global variable")
            .with_id(a[0]));
    }
    if slot.replace(at).is_some() {
        return Err(at
            .error(
                Rule::Decoration,
                "duplicate decoration on the same variable",
            )
            .with_id(a[0]));
    }
    Ok(())
}

fn section(at: Inst<'_>) -> Result<u8, ValidationError> {
    Ok(match at.op {
        CAPABILITY => 0,
        MEMORY_MODEL => 1,
        ENTRY_POINT => 2,
        EXECUTION_MODE => 3,
        NAME => 4,
        DECORATE => 5,
        VARIABLE => 6,
        op if types::is_constant(op) || types::Type::of(at).is_some() => 6,
        _ => return Err(at.error(Rule::Layout, "instruction cannot appear at module scope")),
    })
}

pub(crate) fn validate(module: &Module<'_>) -> Result<usize, ValidationError> {
    let mut capability = None;
    let mut memory_model = None;
    let mut entry = None;
    let mut mode = None;
    let mut names = BTreeSet::new();
    let mut annotations = BTreeMap::<u32, Decorations<'_>>::new();
    let mut distinct_types = BTreeSet::new();
    let mut globals = BTreeMap::new();
    let mut last_section = 0;
    let mut function = None;
    for &at in &module.instructions {
        if at.op == FUNCTION {
            function = Some(at);
            break;
        }
        let current_section = section(at)?;
        if current_section < last_section {
            return Err(at.error(Rule::Layout, "module sections appear out of order"));
        }
        last_section = current_section;
        let a = at.args;
        match at.op {
            CAPABILITY => {
                if a[0] != 1 {
                    return Err(
                        at.error(Rule::Unsupported, "Shader is the only supported capability")
                    );
                }
                unique(&mut capability, at, "duplicate Shader capability")?;
            }
            MEMORY_MODEL => {
                if a != [0, 1] {
                    return Err(at.error(
                        Rule::Unsupported,
                        "only Logical GLSL450 memory model is supported",
                    ));
                }
                unique(&mut memory_model, at, "duplicate memory model")?;
            }
            ENTRY_POINT => unique(&mut entry, at, "only one entry point is supported")?,
            EXECUTION_MODE => unique(&mut mode, at, "only one execution mode is supported")?,
            NAME => {
                module.definition(at, a[0])?;
                if at.string_end(1)? != a.len() {
                    return Err(at.error(
                        Rule::InvalidInstruction,
                        "unexpected operands after debug name",
                    ));
                }
                if !names.insert(a[0]) {
                    return Err(at
                        .error(Rule::Unsupported, "only one debug name per ID is supported")
                        .with_id(a[0]));
                }
            }
            DECORATE => {
                let on_variable = module.definition(at, a[0])?.op == VARIABLE;
                decoration(at, on_variable, annotations.entry(a[0]).or_default())?;
            }
            VARIABLE => {
                globals.insert(a[1], (at, types::variable(module, at, false)?));
            }
            op if types::is_constant(op) => types::constant(module, at)?,
            _ => {
                if let Some(kind) = types::Type::of(at) {
                    types::type_declaration(module, at, kind)?;
                    if !distinct_types.insert((at.op, &a[1..])) {
                        // Pointers are the only types in this profile that SPIR-V lets a module repeat.
                        let rule = match at.op {
                            TYPE_POINTER => Rule::Unsupported,
                            _ => Rule::Type,
                        };
                        return Err(at
                            .error(rule, "duplicate equivalent type declaration")
                            .with_id(a[0]));
                    }
                }
            }
        }
    }

    let missing = |rule, message| match module.instructions.last() {
        Some(at) => at.error(rule, message),
        None => ValidationError::at_header(rule, 5, message),
    };
    if capability.is_none() || memory_model.is_none() {
        return Err(missing(
            Rule::Layout,
            "module requires Shader capability and a memory model",
        ));
    }
    let entry = entry.ok_or_else(|| missing(Rule::EntryPoint, "module has no entry point"))?;
    let function =
        function.ok_or_else(|| entry.error(Rule::EntryPoint, "missing entry function"))?;
    let function_id = entry.args[1];
    if module.definition(entry, function_id)?.index != function.index {
        return Err(entry
            .error(
                Rule::EntryPoint,
                "entry point must reference the module function",
            )
            .with_id(function_id));
    }
    let stage = match entry.args[0] {
        0 => Stage::Vertex,
        4 => Stage::Fragment,
        5 => Stage::Compute,
        _ => return Err(entry.error(Rule::Unsupported, "execution model is outside the profile")),
    };
    let interfaces = &entry.args[entry.string_end(2)?..];
    execution_mode(entry, stage, mode)?;
    let mut listed = BTreeSet::new();
    for &id in interfaces {
        module.definition(entry, id)?;
        if !listed.insert(id) {
            return Err(entry
                .error(Rule::EntryPoint, "duplicate interface ID")
                .with_id(id));
        }
        match globals.get(&id) {
            Some((_, (UNIFORM_CONSTANT, _))) if module.minor < 4 => {
                return Err(entry
                    .error(
                        Rule::EntryPoint,
                        "before SPIR-V 1.4 the interface is limited to Input and Output",
                    )
                    .with_id(id));
            }
            Some(_) => {}
            None => {
                return Err(entry
                    .error(
                        Rule::EntryPoint,
                        "interface ID must reference a global variable",
                    )
                    .with_id(id));
            }
        }
    }

    let mut locations = BTreeSet::new();
    let mut has_position = false;
    let mut descriptors = BTreeSet::new();
    for (id, (at, (storage, kind))) in globals {
        let requires_interface = storage != UNIFORM_CONSTANT || module.minor >= 4;
        if requires_interface && !listed.contains(&id) {
            return Err(entry
                .error(
                    Rule::EntryPoint,
                    "global variable is missing from the interface",
                )
                .with_id(id));
        }
        let decor = annotations.remove(&id).unwrap_or_default();
        let error = |message| at.error(Rule::Decoration, message).with_id(id);
        if storage == UNIFORM_CONSTANT {
            let (Some(set), Some(binding)) = (decor.descriptor_set, decor.binding) else {
                return Err(error("combined sampler requires DescriptorSet and Binding"));
            };
            if let Some(wrong) = decor.location.or(decor.position).or(decor.flat) {
                return Err(wrong
                    .error(Rule::Decoration, "I/O decoration on a combined sampler")
                    .with_id(id));
            }
            if !descriptors.insert((set.args[2], binding.args[2])) {
                return Err(binding
                    .error(Rule::Decoration, "duplicate descriptor set and binding")
                    .with_id(id));
            }
            continue;
        }

        if let Some(wrong) = decor.binding.or(decor.descriptor_set) {
            return Err(wrong
                .error(
                    Rule::Decoration,
                    "descriptor decoration on a stage I/O variable",
                )
                .with_id(id));
        }
        let shape = types::shape(module, at, kind)?;
        if let Some(position) = decor.position {
            if stage != Stage::Vertex || storage != OUTPUT || shape != Some((Scalar::Float, 4)) {
                return Err(position
                    .error(
                        Rule::Decoration,
                        "Position requires a vertex Output of type vec4<f32>",
                    )
                    .with_id(id));
            }
            if decor.location.is_some() || decor.flat.is_some() || has_position {
                return Err(position
                    .error(
                        Rule::Decoration,
                        "Position must be unique and carry no Location or Flat",
                    )
                    .with_id(id));
            }
            has_position = true;
            continue;
        }

        let Some(location) = decor.location else {
            return Err(error("stage I/O requires Location or BuiltIn Position"));
        };
        if stage == Stage::Compute {
            return Err(location
                .error(
                    Rule::Decoration,
                    "compute does not accept user-defined stage I/O",
                )
                .with_id(id));
        }
        if !locations.insert((storage, location.args[2])) {
            return Err(location
                .error(Rule::Decoration, "duplicate stage I/O Location")
                .with_id(id));
        }
        let fragment_input = stage == Stage::Fragment && storage == INPUT;
        if let Some(flat) = decor.flat {
            if !fragment_input {
                return Err(flat
                    .error(
                        Rule::Unsupported,
                        "Flat is supported on fragment inputs only",
                    )
                    .with_id(id));
            }
        } else if fragment_input && matches!(shape, Some((Scalar::Int, _))) {
            return Err(error("integer fragment inputs require Flat"));
        }
    }
    if let Some((&id, _)) = annotations.first_key_value() {
        return Err(entry
            .error(Rule::Decoration, "decoration must target a global variable")
            .with_id(id));
    }
    Ok(function.index)
}

fn unique<'a>(
    slot: &mut Option<Inst<'a>>,
    at: Inst<'a>,
    message: &'static str,
) -> Result<(), ValidationError> {
    if slot.replace(at).is_some() {
        let rule = match at.op {
            CAPABILITY | ENTRY_POINT | EXECUTION_MODE => Rule::Unsupported,
            _ => Rule::Layout,
        };
        return Err(at.error(rule, message));
    }
    Ok(())
}

fn execution_mode(
    entry: Inst<'_>,
    stage: Stage,
    mode: Option<Inst<'_>>,
) -> Result<(), ValidationError> {
    let id = entry.args[1];
    let Some(at) = mode else {
        if stage == Stage::Vertex {
            return Ok(());
        }
        return Err(entry
            .error(Rule::EntryPoint, "entry point requires an execution mode")
            .with_id(id));
    };
    let a = at.args;
    if a[0] != id {
        return Err(at
            .error(
                Rule::EntryPoint,
                "execution mode targets a different function",
            )
            .with_id(a[0])
            .with_related_id(id));
    }
    let valid = match (stage, a[1]) {
        (Stage::Compute, 17) if a.len() == 5 => a[2..].iter().all(|&size| size != 0),
        (Stage::Fragment, 7) if a.len() == 2 => true,
        (Stage::Compute, 17) | (Stage::Fragment, 7) => {
            return Err(at.error(
                Rule::InvalidInstruction,
                "incorrect execution mode operand count",
            ));
        }
        _ => {
            return Err(at.error(
                Rule::Unsupported,
                "execution mode is outside the profile for this stage",
            ));
        }
    };
    if !valid {
        return Err(at
            .error(Rule::EntryPoint, "LocalSize dimensions must be positive")
            .with_id(id));
    }
    Ok(())
}
