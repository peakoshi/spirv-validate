use crate::binary::{Inst, Module, op::*};
use crate::{Rule, ValidationError};

pub(crate) const UNIFORM_CONSTANT: u32 = 0;
pub(crate) const INPUT: u32 = 1;
pub(crate) const OUTPUT: u32 = 3;
pub(crate) const FUNCTION_STORAGE: u32 = 7;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scalar {
    Bool,
    Int,
    Float,
}

#[derive(Clone, Copy)]
pub(crate) enum Type {
    Void,
    Scalar(Scalar),
    Vector { component: u32, lanes: u32 },
    Image { sampled: u32 },
    SampledImage { image: u32 },
    Pointer { storage: u32, pointee: u32 },
    Function { result: u32 },
}

impl Type {
    pub fn of(inst: Inst<'_>) -> Option<Self> {
        let a = inst.args;
        Some(match inst.op {
            TYPE_VOID => Self::Void,
            TYPE_BOOL => Self::Scalar(Scalar::Bool),
            TYPE_INT => Self::Scalar(Scalar::Int),
            TYPE_FLOAT => Self::Scalar(Scalar::Float),
            TYPE_VECTOR => Self::Vector {
                component: a[1],
                lanes: a[2],
            },
            TYPE_IMAGE => Self::Image { sampled: a[1] },
            TYPE_SAMPLED_IMAGE => Self::SampledImage { image: a[1] },
            TYPE_POINTER => Self::Pointer {
                storage: a[1],
                pointee: a[2],
            },
            TYPE_FUNCTION => Self::Function { result: a[1] },
            _ => return None,
        })
    }
}

pub(crate) fn declared(
    module: &Module<'_>,
    at: Inst<'_>,
    id: u32,
) -> Result<Type, ValidationError> {
    Type::of(module.prior(at, id)?)
        .ok_or_else(|| at.error(Rule::Type, "expected a type ID").with_id(id))
}

pub(crate) fn shape(
    module: &Module<'_>,
    at: Inst<'_>,
    kind: Type,
) -> Result<Option<(Scalar, u32)>, ValidationError> {
    Ok(match kind {
        Type::Scalar(scalar) => Some((scalar, 1)),
        Type::Vector { component, lanes } => match declared(module, at, component)? {
            Type::Scalar(scalar) => Some((scalar, lanes)),
            _ => None,
        },
        _ => None,
    })
}

pub(crate) fn type_declaration(
    module: &Module<'_>,
    at: Inst<'_>,
    kind: Type,
) -> Result<(), ValidationError> {
    let a = at.args;
    let error = |message| at.error(Rule::Type, message).with_id(a[0]);
    let unsupported = |message| at.error(Rule::Unsupported, message).with_id(a[0]);
    match kind {
        Type::Scalar(Scalar::Int) if a[2] > 1 => {
            return Err(error("integer signedness must be zero or one"));
        }
        Type::Scalar(Scalar::Int | Scalar::Float) if a[1] != 32 => {
            return Err(unsupported(
                "only 32-bit integer and floating-point types are supported",
            ));
        }
        Type::Vector { component, lanes } => {
            if !matches!(declared(module, at, component)?, Type::Scalar(_)) {
                return Err(
                    error("vector component must be a scalar type").with_related_id(component)
                );
            }
            if !(2..=4).contains(&lanes) {
                return Err(error("vector must have two to four components"));
            }
        }
        Type::Image { sampled } => {
            if !matches!(declared(module, at, sampled)?, Type::Scalar(Scalar::Float))
                || a[2..] != [1, 0, 0, 0, 1, 0]
            {
                return Err(unsupported(
                    "only non-depth non-arrayed 2D f32 sampled images are supported",
                ));
            }
        }
        Type::SampledImage { image } => {
            if !matches!(declared(module, at, image)?, Type::Image { .. }) {
                return Err(
                    error("sampled-image type must reference an image type").with_related_id(image)
                );
            }
        }
        Type::Pointer { storage, pointee } => {
            let pointee_kind = declared(module, at, pointee)?;
            let pointee_shape = shape(module, at, pointee_kind)?;
            let allowed = match storage {
                UNIFORM_CONSTANT => matches!(pointee_kind, Type::SampledImage { .. }),
                INPUT | OUTPUT => matches!(pointee_shape, Some((Scalar::Int | Scalar::Float, _))),
                FUNCTION_STORAGE => pointee_shape.is_some(),
                _ => return Err(unsupported("pointer storage class is outside the profile")),
            };
            if !allowed {
                return Err(unsupported(
                    "pointee type is outside the profile for this storage class",
                ));
            }
        }
        Type::Function { result } => {
            if !matches!(declared(module, at, result)?, Type::Void) {
                return Err(unsupported("only void entry functions are supported"));
            }
        }
        Type::Void | Type::Scalar(_) => {}
    }
    Ok(())
}

pub(crate) fn is_constant(opcode: u16) -> bool {
    matches!(
        opcode,
        CONSTANT_TRUE | CONSTANT_FALSE | CONSTANT | CONSTANT_COMPOSITE
    )
}

pub(crate) fn constant(module: &Module<'_>, at: Inst<'_>) -> Result<(), ValidationError> {
    let a = at.args;
    let kind = declared(module, at, a[0])?;
    let valid = match at.op {
        CONSTANT_TRUE | CONSTANT_FALSE => matches!(kind, Type::Scalar(Scalar::Bool)),
        CONSTANT => matches!(kind, Type::Scalar(Scalar::Int | Scalar::Float)),
        CONSTANT_COMPOSITE => {
            return construct(at, kind, |id| {
                let def = module.prior(at, id)?;
                if !is_constant(def.op) {
                    return Err(at
                        .error(Rule::Type, "constant constituent must be a constant")
                        .with_id(id));
                }
                Ok(def.args[0])
            });
        }
        _ => false,
    };
    if !valid {
        return Err(at
            .error(Rule::Type, "constant opcode does not match its result type")
            .with_id(a[0]));
    }
    Ok(())
}

fn construct(
    at: Inst<'_>,
    kind: Type,
    type_id: impl Fn(u32) -> Result<u32, ValidationError>,
) -> Result<(), ValidationError> {
    let Type::Vector { component, lanes } = kind else {
        return Err(at
            .error(Rule::Type, "composite result must be a vector")
            .with_id(at.args[0]));
    };
    let constituents = &at.args[2..];
    if constituents.len() != lanes as usize {
        return Err(at
            .error(Rule::Type, "constituent count does not match vector width")
            .with_id(at.args[1]));
    }
    for &id in constituents {
        if type_id(id)? != component {
            return Err(type_mismatch(at, id, component));
        }
    }
    Ok(())
}

pub(crate) fn variable(
    module: &Module<'_>,
    at: Inst<'_>,
    local: bool,
) -> Result<(u32, Type), ValidationError> {
    let [ptr, id, storage] = [at.args[0], at.args[1], at.args[2]];
    if (storage == FUNCTION_STORAGE) != local {
        return Err(at
            .error(
                Rule::Layout,
                "only Function variables belong inside the entry block",
            )
            .with_id(id));
    }
    let Type::Pointer {
        storage: pointer_storage,
        pointee,
    } = declared(module, at, ptr)?
    else {
        return Err(at
            .error(Rule::Type, "variable result type must be a pointer")
            .with_id(id)
            .with_related_id(ptr));
    };
    if storage != pointer_storage {
        return Err(at
            .error(
                Rule::Type,
                "variable storage class disagrees with its pointer type",
            )
            .with_id(id)
            .with_related_id(ptr));
    }
    Ok((storage, declared(module, at, pointee)?))
}

pub(crate) fn value_type(def: Inst<'_>) -> Option<u32> {
    match def.op {
        CONSTANT_TRUE | CONSTANT_FALSE | CONSTANT | CONSTANT_COMPOSITE | VARIABLE | LOAD
        | COMPOSITE_CONSTRUCT | COMPOSITE_EXTRACT | COPY_OBJECT | SAMPLE_EXPLICIT_LOD | I_ADD
        | F_ADD | I_SUB | F_SUB | I_MUL | F_MUL | I_EQUAL | I_NOT_EQUAL | LOGICAL_NOT | PHI => {
            Some(def.args[0])
        }
        _ => None,
    }
}

pub(crate) fn type_mismatch(at: Inst<'_>, id: u32, expected: u32) -> ValidationError {
    at.error(
        Rule::Type,
        "value has a different type from the required type",
    )
    .with_id(id)
    .with_related_id(expected)
}

pub(crate) fn plain_result(module: &Module<'_>, at: Inst<'_>) -> Result<(), ValidationError> {
    if shape(module, at, declared(module, at, at.args[0])?)?.is_none() {
        return Err(at
            .error(
                Rule::Unsupported,
                "only scalar and vector results are supported here",
            )
            .with_id(at.args[0]));
    }
    Ok(())
}

pub(crate) fn operation(
    module: &Module<'_>,
    at: Inst<'_>,
    type_id: impl Fn(u32) -> Result<u32, ValidationError>,
) -> Result<(), ValidationError> {
    let a = at.args;
    let kind = |id| declared(module, at, id);
    let value = |id| kind(type_id(id)?);
    let expect = |id, expected| {
        if type_id(id)? != expected {
            return Err(type_mismatch(at, id, expected));
        }
        Ok(())
    };
    // Integer operands may differ from the expected type in signedness alone.
    let expect_integer = |id, expected| {
        let actual = type_id(id)?;
        if actual == expected {
            return Ok(());
        }
        let wanted = shape(module, at, kind(expected)?)?;
        if matches!(wanted, Some((Scalar::Int, _))) && shape(module, at, kind(actual)?)? == wanted {
            return Err(at
                .error(
                    Rule::Unsupported,
                    "mixed integer signedness is outside the profile",
                )
                .with_id(id));
        }
        Err(type_mismatch(at, id, expected))
    };
    let error = |message| at.error(Rule::Type, message);
    match at.op {
        LOAD => {
            let Type::Pointer { pointee, .. } = value(a[2])? else {
                return Err(error("load operand must be a pointer").with_id(a[2]));
            };
            kind(a[0])?;
            if pointee != a[0] {
                return Err(type_mismatch(at, a[1], pointee));
            }
        }
        STORE => {
            let Type::Pointer { storage, pointee } = value(a[0])? else {
                return Err(error("store operand must be a pointer").with_id(a[0]));
            };
            if !matches!(storage, OUTPUT | FUNCTION_STORAGE) {
                return Err(error("store requires a writable pointer").with_id(a[0]));
            }
            expect(a[1], pointee)?;
        }
        COMPOSITE_CONSTRUCT => {
            let result = kind(a[0])?;
            construct(at, result, &type_id).map_err(|error| {
                // SPIR-V also accepts vectors of the component type as constituents.
                let Type::Vector { component, lanes } = result else {
                    return error;
                };
                let mut vectors = false;
                let total = a[2..].iter().try_fold(0, |total, &id| {
                    let constituent = type_id(id).ok()?;
                    match kind(constituent).ok()? {
                        Type::Vector {
                            component: inner,
                            lanes,
                        } if inner == component => {
                            vectors = true;
                            Some(total + lanes)
                        }
                        _ if constituent == component => Some(total + 1),
                        _ => None,
                    }
                });
                if vectors && a.len() > 3 && total == Some(lanes) {
                    return at
                        .error(
                            Rule::Unsupported,
                            "vector constituents are outside the profile",
                        )
                        .with_id(a[1]);
                }
                error
            })?;
        }
        COMPOSITE_EXTRACT => {
            let Type::Vector { component, lanes } = value(a[2])? else {
                return Err(error("extract operand must be a vector").with_id(a[2]));
            };
            kind(a[0])?;
            if a[0] != component || a[3] >= lanes {
                return Err(
                    error("extract index or result type does not match the vector").with_id(a[2]),
                );
            }
        }
        COPY_OBJECT => {
            plain_result(module, at)?;
            expect(a[2], a[0])?;
        }
        I_ADD | I_SUB | I_MUL | F_ADD | F_SUB | F_MUL | LOGICAL_NOT => {
            let required = match at.op {
                I_ADD | I_SUB | I_MUL => Scalar::Int,
                F_ADD | F_SUB | F_MUL => Scalar::Float,
                _ => Scalar::Bool,
            };
            if !matches!(shape(module, at, kind(a[0])?)?, Some((scalar, _)) if scalar == required) {
                return Err(
                    error("arithmetic or logical result has the wrong component type")
                        .with_id(a[0]),
                );
            }
            for &operand in &a[2..] {
                expect_integer(operand, a[0])?;
            }
        }
        I_EQUAL | I_NOT_EQUAL => {
            let operand_type = type_id(a[2])?;
            expect_integer(a[3], operand_type)?;
            let Some((Scalar::Int, lanes)) = shape(module, at, kind(operand_type)?)? else {
                return Err(error("comparison requires integer operands").with_id(a[2]));
            };
            if shape(module, at, kind(a[0])?)? != Some((Scalar::Bool, lanes)) {
                return Err(
                    error("comparison requires a matching Boolean result shape").with_id(a[0])
                );
            }
        }
        SAMPLE_EXPLICIT_LOD => {
            if a[4] != 2 {
                return Err(at.error(
                    Rule::Unsupported,
                    "explicit sampling requires the Lod image operand only",
                ));
            }
            let Type::SampledImage { image } = value(a[2])? else {
                return Err(error("expected combined sampled image").with_id(a[2]));
            };
            let Type::Image { sampled } = kind(image)? else {
                return Err(error("invalid sampled image type").with_id(image));
            };
            if !matches!(kind(a[0])?, Type::Vector { component, lanes: 4 } if component == sampled)
            {
                return Err(
                    error("sampling requires a four-component result of the sampled type")
                        .with_id(a[0]),
                );
            }
            match shape(module, at, value(a[3])?)? {
                Some((Scalar::Float, 2)) => {}
                Some((Scalar::Float, 3 | 4)) => {
                    return Err(at
                        .error(
                            Rule::Unsupported,
                            "extra coordinate components are outside the profile",
                        )
                        .with_id(a[3]));
                }
                _ => {
                    return Err(
                        error("2D sampling requires a two-component f32 coordinate").with_id(a[3])
                    );
                }
            }
            if !matches!(value(a[5])?, Type::Scalar(Scalar::Float)) {
                return Err(error("Lod must be a scalar f32").with_id(a[5]));
            }
        }
        BRANCH_CONDITIONAL => {
            if !matches!(value(a[0])?, Type::Scalar(Scalar::Bool)) {
                return Err(error("branch condition must be a scalar Boolean").with_id(a[0]));
            }
        }
        _ => {
            return Err(at.error(
                Rule::Layout,
                "instruction is outside the supported block layout",
            ));
        }
    }
    Ok(())
}
