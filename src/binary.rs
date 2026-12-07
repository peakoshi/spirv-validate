use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{Limits, Rule, TargetEnv, ValidationError};

pub(crate) const MAGIC: u32 = 0x0723_0203;
const ID_BOUND_LIMIT: u32 = 0x003f_ffff;

pub(crate) mod op {
    pub const NAME: u16 = 5;
    pub const MEMORY_MODEL: u16 = 14;
    pub const ENTRY_POINT: u16 = 15;
    pub const EXECUTION_MODE: u16 = 16;
    pub const CAPABILITY: u16 = 17;
    pub const TYPE_VOID: u16 = 19;
    pub const TYPE_BOOL: u16 = 20;
    pub const TYPE_INT: u16 = 21;
    pub const TYPE_FLOAT: u16 = 22;
    pub const TYPE_VECTOR: u16 = 23;
    pub const TYPE_IMAGE: u16 = 25;
    pub const TYPE_SAMPLED_IMAGE: u16 = 27;
    pub const TYPE_POINTER: u16 = 32;
    pub const TYPE_FUNCTION: u16 = 33;
    pub const CONSTANT_TRUE: u16 = 41;
    pub const CONSTANT_FALSE: u16 = 42;
    pub const CONSTANT: u16 = 43;
    pub const CONSTANT_COMPOSITE: u16 = 44;
    pub const FUNCTION: u16 = 54;
    pub const FUNCTION_END: u16 = 56;
    pub const VARIABLE: u16 = 59;
    pub const LOAD: u16 = 61;
    pub const STORE: u16 = 62;
    pub const DECORATE: u16 = 71;
    pub const COMPOSITE_CONSTRUCT: u16 = 80;
    pub const COMPOSITE_EXTRACT: u16 = 81;
    pub const COPY_OBJECT: u16 = 83;
    pub const SAMPLE_EXPLICIT_LOD: u16 = 88;
    pub const I_ADD: u16 = 128;
    pub const F_ADD: u16 = 129;
    pub const I_SUB: u16 = 130;
    pub const F_SUB: u16 = 131;
    pub const I_MUL: u16 = 132;
    pub const F_MUL: u16 = 133;
    pub const LOGICAL_NOT: u16 = 168;
    pub const I_EQUAL: u16 = 170;
    pub const I_NOT_EQUAL: u16 = 171;
    pub const PHI: u16 = 245;
    pub const SELECTION_MERGE: u16 = 247;
    pub const LABEL: u16 = 248;
    pub const BRANCH: u16 = 249;
    pub const BRANCH_CONDITIONAL: u16 = 250;
    pub const RETURN: u16 = 253;
}

use op::*;

#[derive(Clone, Copy)]
pub(crate) struct Inst<'a> {
    pub op: u16,
    pub args: &'a [u32],
    pub offset: usize,
    pub index: usize,
}

impl Inst<'_> {
    pub fn error(self, rule: Rule, message: &'static str) -> ValidationError {
        ValidationError {
            rule,
            word_offset: self.offset,
            opcode: Some(self.op),
            instruction_index: Some(self.index),
            id: None,
            related_id: None,
            message,
        }
    }

    fn check_shape(self) -> Result<(), ValidationError> {
        let count = self.args.len();
        let valid = match self.op {
            FUNCTION_END | RETURN => count == 0,
            CAPABILITY | TYPE_VOID | TYPE_BOOL | LABEL | BRANCH => count == 1,
            NAME | EXECUTION_MODE | DECORATE => count >= 2,
            MEMORY_MODEL | TYPE_SAMPLED_IMAGE | CONSTANT_TRUE | CONSTANT_FALSE
            | SELECTION_MERGE => count == 2,
            TYPE_FLOAT | TYPE_FUNCTION | STORE => self.base_operands(2)?,
            ENTRY_POINT | CONSTANT_COMPOSITE | COMPOSITE_CONSTRUCT => count >= 3,
            TYPE_INT | TYPE_VECTOR | TYPE_POINTER | CONSTANT | COPY_OBJECT | LOGICAL_NOT => {
                count == 3
            }
            VARIABLE | LOAD | BRANCH_CONDITIONAL => self.base_operands(3)?,
            FUNCTION | I_ADD | F_ADD | I_SUB | F_SUB | I_MUL | F_MUL | I_EQUAL | I_NOT_EQUAL => {
                count == 4
            }
            COMPOSITE_EXTRACT => self.base_operands(4)?,
            PHI => count >= 4 && count.is_multiple_of(2),
            SAMPLE_EXPLICIT_LOD => self.base_operands(6)?,
            TYPE_IMAGE => self.base_operands(8)?,
            _ => return Err(self.error(Rule::Unsupported, "opcode is outside the profile")),
        };
        if !valid {
            return Err(self.error(Rule::InvalidInstruction, "incorrect operand count"));
        }
        Ok(())
    }

    fn base_operands(self, count: usize) -> Result<bool, ValidationError> {
        if self.args.len() > count {
            return Err(self.error(
                Rule::Unsupported,
                "additional operands are outside the profile",
            ));
        }
        Ok(self.args.len() == count)
    }

    fn result_id(self) -> Option<u32> {
        match self.op {
            TYPE_VOID | TYPE_BOOL | TYPE_INT | TYPE_FLOAT | TYPE_VECTOR | TYPE_IMAGE
            | TYPE_SAMPLED_IMAGE | TYPE_POINTER | TYPE_FUNCTION | LABEL => Some(self.args[0]),
            CONSTANT_TRUE | CONSTANT_FALSE | CONSTANT | CONSTANT_COMPOSITE | FUNCTION
            | VARIABLE | LOAD | COMPOSITE_CONSTRUCT | COMPOSITE_EXTRACT | COPY_OBJECT
            | SAMPLE_EXPLICIT_LOD | I_ADD | F_ADD | I_SUB | F_SUB | I_MUL | F_MUL | LOGICAL_NOT
            | I_EQUAL | I_NOT_EQUAL | PHI => Some(self.args[1]),
            _ => None,
        }
    }

    pub fn string_end(self, start: usize) -> Result<usize, ValidationError> {
        let mut bytes = Vec::new();
        for (index, word) in self.args.iter().enumerate().skip(start) {
            let part = word.to_le_bytes();
            if let Some(zero) = part.iter().position(|&byte| byte == 0) {
                bytes.extend_from_slice(&part[..zero]);
                if part[zero..].iter().all(|&byte| byte == 0)
                    && core::str::from_utf8(&bytes).is_ok()
                {
                    return Ok(index + 1);
                }
                break;
            }
            bytes.extend_from_slice(&part);
        }
        Err(self.error(
            Rule::InvalidInstruction,
            "invalid UTF-8 literal string, terminator, or padding",
        ))
    }
}

pub(crate) struct Module<'a> {
    pub instructions: Vec<Inst<'a>>,
    pub minor: u32,
    bound: u32,
    definitions: BTreeMap<u32, usize>,
}

impl<'a> Module<'a> {
    pub fn decode(
        words: &'a [u32],
        target: TargetEnv,
        limits: Limits,
    ) -> Result<Self, ValidationError> {
        if words.len() > limits.max_words {
            return Err(ValidationError::at_header(
                Rule::LimitExceeded,
                limits.max_words,
                "word limit exceeded",
            ));
        }
        if words.len() > limits.max_work {
            return Err(ValidationError::at_header(
                Rule::LimitExceeded,
                limits.max_work,
                "work limit exceeded while accounting for input words",
            ));
        }
        let [magic, version, _, bound, schema, ..] = *words else {
            return Err(ValidationError::at_header(
                Rule::InvalidHeader,
                words.len(),
                "truncated five-word header",
            ));
        };
        if magic != MAGIC {
            return Err(ValidationError::at_header(
                Rule::InvalidHeader,
                0,
                "incorrect SPIR-V magic word",
            ));
        }
        let minor = (version >> 8) & 0xff;
        let max_minor = match target {
            TargetEnv::Vulkan12 => 5,
            TargetEnv::Vulkan13 => 6,
        };
        if version & 0xffff_00ff != 0x0001_0000 || minor > max_minor {
            return Err(ValidationError::at_header(
                Rule::Version,
                1,
                "SPIR-V version is outside the target range",
            ));
        }
        if bound == 0 || bound > ID_BOUND_LIMIT {
            return Err(ValidationError::at_header(
                Rule::InvalidHeader,
                3,
                "invalid SPIR-V ID bound",
            ));
        }
        if schema != 0 {
            return Err(ValidationError::at_header(
                Rule::InvalidHeader,
                4,
                "reserved schema word must be zero",
            ));
        }

        let mut module = Self {
            instructions: Vec::new(),
            minor,
            bound,
            definitions: BTreeMap::new(),
        };
        let mut offset = 5;
        while offset < words.len() {
            let header = words[offset];
            let op = (header & 0xffff) as u16;
            let count = (header >> 16) as usize;
            let mut inst = Inst {
                op,
                args: &[],
                offset,
                index: module.instructions.len(),
            };
            if inst.index >= limits.max_instructions {
                return Err(inst.error(Rule::LimitExceeded, "instruction limit exceeded"));
            }
            if count == 0 || count > words.len() - offset {
                return Err(inst.error(
                    Rule::InvalidInstruction,
                    "zero or truncated instruction word count",
                ));
            }
            inst.args = &words[offset + 1..offset + count];
            inst.check_shape()?;
            if let Some(id) = inst.result_id() {
                module.check_id(inst, id)?;
                if module.definitions.insert(id, inst.index).is_some() {
                    return Err(inst
                        .error(Rule::DuplicateId, "result ID already defined")
                        .with_id(id));
                }
            }
            module.instructions.push(inst);
            offset += count;
        }
        Ok(module)
    }

    fn check_id(&self, at: Inst<'_>, id: u32) -> Result<(), ValidationError> {
        if id == 0 || id >= self.bound {
            return Err(at
                .error(
                    Rule::InvalidId,
                    "ID must be nonzero and below the header bound",
                )
                .with_id(id));
        }
        Ok(())
    }

    pub fn definition(&self, at: Inst<'_>, id: u32) -> Result<Inst<'a>, ValidationError> {
        self.check_id(at, id)?;
        let index = self.definitions.get(&id).ok_or_else(|| {
            at.error(Rule::UndefinedId, "ID has no definition")
                .with_id(id)
        })?;
        Ok(self.instructions[*index])
    }

    pub fn prior(&self, at: Inst<'_>, id: u32) -> Result<Inst<'a>, ValidationError> {
        let definition = self.definition(at, id)?;
        if definition.index >= at.index {
            return Err(at
                .error(Rule::Layout, "ID must be declared before its use")
                .with_id(id));
        }
        Ok(definition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_strings_across_words_and_checks_final_padding() {
        fn inst(args: &[u32]) -> Inst<'_> {
            Inst {
                op: NAME,
                args,
                offset: 5,
                index: 0,
            }
        }
        assert_eq!(inst(&[1, 0xa9c3_6261, 0]).string_end(1), Ok(3));
        for args in [[1, 0x0100_6261], [1, 0x0000_00ff], [1, 0x6161_6161]] {
            assert_eq!(
                inst(&args).string_end(1).unwrap_err().rule,
                Rule::InvalidInstruction
            );
        }
    }
}
