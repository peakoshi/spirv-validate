use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::Range;

use crate::binary::{Inst, Module, op::*};
use crate::types::{self, Type};
use crate::{Limits, Rule, ValidationError};

struct Block<'a> {
    label: Inst<'a>,
    terminator: Inst<'a>,
    predecessors: Vec<usize>,
}

struct Function<'m, 'a> {
    module: &'m Module<'a>,
    blocks: Vec<Block<'a>>,
    header: Inst<'a>,
    work: Cell<usize>,
}

pub(crate) fn validate(
    module: &Module<'_>,
    start: usize,
    limits: Limits,
    remaining_work: usize,
) -> Result<(), ValidationError> {
    let at = module.instructions[start];
    let a = at.args;
    let result = types::declared(module, at, a[0])?;
    let signature = types::declared(module, at, a[3])?;
    if !matches!(result, Type::Void)
        || !matches!(signature, Type::Function { result } if result == a[0])
    {
        return Err(at
            .error(Rule::Type, "entry function must match a void function type")
            .with_id(a[1])
            .with_related_id(a[3]));
    }
    if a[2] != 0 {
        return Err(at
            .error(Rule::Unsupported, "only None function control is supported")
            .with_id(a[1]));
    }

    let mut function = Function {
        module,
        blocks: blocks(module, at, limits.max_blocks)?,
        header: at,
        work: Cell::new(remaining_work),
    };
    function.connect()?;
    let dominance = dominance_ranges(&function.dominators()?);
    let mut merges = BTreeSet::new();
    for (index, block) in function.blocks.iter().enumerate() {
        function.selection(index, block, &mut merges)?;
        function.validate_block(index, block, &dominance)?;
    }
    Ok(())
}

fn dominance_ranges(idoms: &[usize]) -> Vec<Range<usize>> {
    // An entry's preorder interval contains exactly the blocks it dominates.
    let mut links = vec![[0; 2]; idoms.len()];
    for (child, &parent) in idoms.iter().enumerate().skip(1) {
        links[child][1] = core::mem::replace(&mut links[parent][0], child);
    }
    let mut ranges = vec![0..0; idoms.len()];
    let mut at = 0;
    for start in 0..idoms.len() {
        ranges[at].start = start;
        let [child, _] = links[at];
        if child != 0 {
            at = child;
            continue;
        }
        loop {
            ranges[at].end = start + 1;
            if at == 0 {
                return ranges;
            }
            let [_, sibling] = links[at];
            if sibling != 0 {
                at = sibling;
                break;
            }
            at = idoms[at];
        }
    }
    ranges
}

fn blocks<'a>(
    module: &Module<'a>,
    function: Inst<'a>,
    max_blocks: usize,
) -> Result<Vec<Block<'a>>, ValidationError> {
    let mut result: Vec<Block<'a>> = Vec::new();
    let mut label = None;
    for &at in &module.instructions[function.index + 1..] {
        match at.op {
            LABEL => {
                if label.is_some() {
                    return Err(at.error(Rule::ControlFlow, "previous block has no terminator"));
                }
                if result.len() >= max_blocks {
                    return Err(at.error(Rule::LimitExceeded, "block limit exceeded"));
                }
                label = Some(at);
            }
            FUNCTION_END => {
                if label.is_some() || result.is_empty() {
                    return Err(at.error(
                        Rule::ControlFlow,
                        "function requires at least one terminated block",
                    ));
                }
                if let Some(next) = module.instructions.get(at.index + 1) {
                    return Err(next.error(
                        Rule::Unsupported,
                        "only one function is supported; nothing may follow it",
                    ));
                }
                return Ok(result);
            }
            BRANCH | BRANCH_CONDITIONAL | RETURN => {
                let begin = label
                    .take()
                    .ok_or_else(|| at.error(Rule::Layout, "terminator must be inside a block"))?;
                result.push(Block {
                    label: begin,
                    terminator: at,
                    predecessors: Vec::new(),
                });
            }
            _ if label.is_none() => {
                return Err(at.error(Rule::Layout, "instruction must be inside a block"));
            }
            _ => {}
        }
    }
    let at = module.instructions.last().copied().unwrap_or(function);
    Err(at.error(Rule::Layout, "missing OpFunctionEnd"))
}

impl Function<'_, '_> {
    fn target(&self, at: Inst<'_>, id: u32) -> Result<usize, ValidationError> {
        let def = self.module.definition(at, id)?;
        self.blocks
            .binary_search_by_key(&def.index, |block| block.label.index)
            .map_err(|_| {
                at.error(Rule::ControlFlow, "target must be a block label")
                    .with_id(id)
            })
    }

    fn connect(&mut self) -> Result<(), ValidationError> {
        for index in 0..self.blocks.len() {
            let at = self.blocks[index].terminator;
            let targets = match at.op {
                BRANCH => at.args,
                BRANCH_CONDITIONAL => {
                    if at.args[1] == at.args[2] {
                        let rule = if self.module.minor >= 6 {
                            Rule::ControlFlow
                        } else {
                            Rule::Unsupported
                        };
                        return Err(at
                            .error(rule, "conditional branch requires distinct targets")
                            .with_id(at.args[1]));
                    }
                    &at.args[1..]
                }
                _ => &[],
            };
            for &id in targets {
                let target = self.target(at, id)?;
                if target == 0 {
                    return Err(at
                        .error(Rule::ControlFlow, "a branch cannot target the entry block")
                        .with_id(id));
                }
                if target <= index {
                    return Err(at
                        .error(
                            Rule::Unsupported,
                            "branches must target later blocks in the acyclic profile",
                        )
                        .with_id(id));
                }
                self.blocks[target].predecessors.push(index);
            }
        }
        Ok(())
    }

    fn selection(
        &self,
        index: usize,
        block: &Block<'_>,
        merges: &mut BTreeSet<usize>,
    ) -> Result<(), ValidationError> {
        let term = block.terminator;
        let prior = self.module.instructions[term.index - 1];
        let conditional = term.op == BRANCH_CONDITIONAL;
        if prior.op != SELECTION_MERGE {
            if conditional {
                return Err(term.error(
                    Rule::ControlFlow,
                    "conditional branch requires an immediately preceding OpSelectionMerge",
                ));
            }
            return Ok(());
        }
        if !conditional {
            return Err(prior.error(
                Rule::ControlFlow,
                "OpSelectionMerge must immediately precede a conditional branch",
            ));
        }
        if prior.args[1] != 0 {
            return Err(prior.error(
                Rule::Unsupported,
                "only None selection control is supported",
            ));
        }
        let merge = self.target(prior, prior.args[0])?;
        if merge <= index || !merges.insert(merge) {
            return Err(prior
                .error(
                    Rule::ControlFlow,
                    "selection requires a unique later merge block",
                )
                .with_id(prior.args[0]));
        }
        let merge_block = &self.blocks[merge];
        let mut incoming = [index; 2];
        for (position, &id) in term.args[1..].iter().enumerate() {
            let arm = self.target(term, id)?;
            if arm == merge {
                continue;
            }
            let other = &self.blocks[arm];
            if arm > merge
                || other.predecessors != [index]
                || other.terminator.op != BRANCH
                || other.terminator.args[0] != prior.args[0]
            {
                return Err(prior
                    .error(
                        Rule::Unsupported,
                        "each selection arm must branch directly to the merge",
                    )
                    .with_id(id)
                    .with_related_id(prior.args[0]));
            }
            incoming[position] = arm;
        }
        incoming.sort_unstable();
        if merge_block.predecessors != incoming {
            return Err(prior
                .error(
                    Rule::ControlFlow,
                    "selection merge has an incoming edge outside its arms",
                )
                .with_id(prior.args[0]));
        }
        Ok(())
    }

    fn spend(&self, at: Inst<'_>) -> Result<(), ValidationError> {
        let left = self.work.get();
        if left == 0 {
            return Err(at.error(
                Rule::LimitExceeded,
                "work limit exceeded during dominance analysis",
            ));
        }
        self.work.set(left - 1);
        Ok(())
    }

    fn dominators(&self) -> Result<Vec<usize>, ValidationError> {
        let mut idoms = Vec::with_capacity(self.blocks.len());
        idoms.push(0);
        // The forward-only edges give a topological order. All predecessors
        // already have immediate dominators when their trees are intersected.
        for block in &self.blocks[1..] {
            let Some((&first, rest)) = block.predecessors.split_first() else {
                return Err(block
                    .label
                    .error(Rule::Unsupported, "all blocks must be reachable")
                    .with_id(block.label.args[0]));
            };
            let mut parent = first;
            for &incoming in rest {
                let mut other = incoming;
                while parent != other {
                    self.spend(block.label)?;
                    if parent > other {
                        parent = idoms[parent];
                    } else {
                        other = idoms[other];
                    }
                }
            }
            idoms.push(parent);
        }
        Ok(idoms)
    }

    fn value_type(
        &self,
        at: Inst<'_>,
        site: (usize, usize),
        dominance: &[Range<usize>],
        id: u32,
    ) -> Result<u32, ValidationError> {
        let def = self.module.definition(at, id)?;
        let type_id = types::value_type(def)
            .ok_or_else(|| at.error(Rule::Type, "expected a value ID").with_id(id))?;
        if def.index < self.header.index {
            return Ok(type_id);
        }

        let defining_block = self
            .blocks
            .partition_point(|block| block.label.index <= def.index)
            - 1;
        let (block, before) = site;
        let visible = if defining_block == block {
            def.index < before
        } else {
            dominance[defining_block].contains(&dominance[block].start)
        };
        if !visible {
            return Err(at
                .error(
                    Rule::Dominance,
                    "value definition does not dominate this use",
                )
                .with_id(id));
        }
        Ok(type_id)
    }

    fn validate_block(
        &self,
        index: usize,
        block: &Block<'_>,
        dominance: &[Range<usize>],
    ) -> Result<(), ValidationError> {
        let mut phi_section = true;
        let mut variable_section = index == 0;
        let start = block.label.index + 1;
        let end = block.terminator.index;
        for &at in &self.module.instructions[start..=end] {
            if at.op == PHI {
                if !phi_section {
                    return Err(at.error(Rule::Layout, "OpPhi must precede non-phi instructions"));
                }
                self.phi(at, block, dominance)?;
                continue;
            }
            phi_section = false;

            if at.op == VARIABLE {
                if !variable_section {
                    return Err(
                        at.error(Rule::Layout, "Function variables must lead the entry block")
                    );
                }
                types::variable(self.module, at, true)?;
                continue;
            }
            variable_section = false;

            match at.op {
                SELECTION_MERGE if at.index + 1 == end => {}
                SELECTION_MERGE => {
                    return Err(at.error(
                        Rule::ControlFlow,
                        "OpSelectionMerge must be the penultimate block instruction",
                    ));
                }
                BRANCH | RETURN => {}
                _ => types::operation(self.module, at, |id| {
                    self.value_type(at, (index, at.index), dominance, id)
                })?,
            }
        }
        Ok(())
    }

    fn phi(
        &self,
        at: Inst<'_>,
        block: &Block<'_>,
        dominance: &[Range<usize>],
    ) -> Result<(), ValidationError> {
        let result_type = at.args[0];
        let (incoming, _) = at.args[2..].as_chunks::<2>();
        let error = |message| at.error(Rule::Phi, message).with_id(at.args[1]);
        if incoming.len() != block.predecessors.len() {
            return Err(error("phi must have one incoming pair per predecessor"));
        }
        types::plain_result(self.module, at)?;
        let mut seen = BTreeSet::new();
        for pair in incoming {
            let id = pair[0];
            let label = pair[1];
            let pred = self.target(at, label)?;
            if block.predecessors.binary_search(&pred).is_err() || !seen.insert(pred) {
                return Err(
                    error("phi predecessor label is repeated or is not a CFG predecessor")
                        .with_related_id(label),
                );
            }
            let before = self.blocks[pred].terminator.index;
            if self.value_type(at, (pred, before), dominance, id)? != result_type {
                return Err(types::type_mismatch(at, id, result_type));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preorder_matches_ancestor_walk_for_small_dominator_trees() {
        for blocks in 1..=7 {
            for mut shape in 0..(1..blocks).product::<usize>() {
                let mut parents = vec![0];
                for node in 1..blocks {
                    parents.push(shape % node);
                    shape /= node;
                }
                let ranges = dominance_ranges(&parents);
                for block in 0..blocks {
                    for (defining_block, range) in ranges.iter().enumerate() {
                        let mut ancestor = block;
                        while ancestor > defining_block {
                            ancestor = parents[ancestor];
                        }
                        assert_eq!(
                            range.contains(&ranges[block].start),
                            ancestor == defining_block,
                            "{parents:?}, block {block}, definition {defining_block}"
                        );
                    }
                }
            }
        }
    }
}
