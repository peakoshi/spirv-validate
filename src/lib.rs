#![no_std]
#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

extern crate alloc;

mod binary;
mod entry;
mod flow;
mod types;

use core::fmt;

use binary::Module;

/// Selects the Vulkan environment and its SPIR-V version ceiling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetEnv {
    /// Vulkan 1.2: SPIR-V 1.0 through 1.5.
    Vulkan12,
    /// Vulkan 1.3: SPIR-V 1.0 through 1.6.
    Vulkan13,
}

/// Maximum input sizes and work budget for one validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_words: usize,
    pub max_instructions: usize,
    pub max_blocks: usize,
    pub max_work: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_words: 1_048_576,
            max_instructions: 131_072,
            max_blocks: 8_192,
            max_work: 4_194_304,
        }
    }
}

/// The check that failed. Use this field for programmatic handling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Rule {
    InvalidHeader,
    Version,
    InvalidInstruction,
    InvalidId,
    DuplicateId,
    UndefinedId,
    Layout,
    Type,
    ControlFlow,
    Dominance,
    Phi,
    EntryPoint,
    Decoration,
    Unsupported,
    LimitExceeded,
}

/// First failure in validation order, with its location in the input words.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ValidationError {
    pub rule: Rule,
    /// Zero-based offset from the start of the module, in 32-bit words.
    pub word_offset: usize,
    /// Raw opcode of the instruction, if the failure is instruction-specific.
    pub opcode: Option<u16>,
    /// Zero-based instruction index after the five-word header.
    pub instruction_index: Option<usize>,
    pub id: Option<u32>,
    pub related_id: Option<u32>,
    pub message: &'static str,
}

impl ValidationError {
    fn at_header(rule: Rule, word_offset: usize, message: &'static str) -> Self {
        Self {
            rule,
            word_offset,
            opcode: None,
            instruction_index: None,
            id: None,
            related_id: None,
            message,
        }
    }

    fn with_id(mut self, id: u32) -> Self {
        self.id = Some(id);
        self
    }

    fn with_related_id(mut self, id: u32) -> Self {
        self.related_id = Some(id);
        self
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} at word {}", self.rule, self.word_offset)?;
        if let Some(opcode) = self.opcode {
            write!(f, " (opcode {opcode})")?;
        }
        write!(f, ": {}", self.message)?;
        if let Some(id) = self.id {
            write!(f, " [ID %{id}")?;
            if let Some(related) = self.related_id {
                write!(f, ", related ID %{related}")?;
            }
            f.write_str("]")?;
        }
        Ok(())
    }
}

impl core::error::Error for ValidationError {}

/// Validates normalized SPIR-V words with the documented default limits.
pub fn validate(words: &[u32], target: TargetEnv) -> Result<(), ValidationError> {
    validate_with_limits(words, target, Limits::default())
}

/// Validates normalized SPIR-V words with caller-supplied limits.
///
/// The work budget charges one unit per input word plus steps used to intersect
/// dominator chains at control-flow joins.
pub fn validate_with_limits(
    words: &[u32],
    target: TargetEnv,
    limits: Limits,
) -> Result<(), ValidationError> {
    let module = Module::decode(words, target, limits)?;
    let function = entry::validate(&module)?;
    flow::validate(&module, function, limits, limits.max_work - words.len())
}
