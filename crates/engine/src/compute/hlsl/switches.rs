//! Every `switch` of the module made an `if`/`else` chain, for DXC.
//!
//! DXC before 1.10 turns a switch over a dense range whose cases only set constants (rust-gpu's phi stores,
//! `case 0: { a = true; b = false; }` for each of `0..=7`) into a bitmap lookup: eight one-bit entries are an `i8`,
//! indexed by `trunc i32 to i8`, and DXIL refuses `i8` there ("I8 can only be used as immediate value for intrinsic").
//! Its `[branch]`, `[forcecase]`, `[call]` and `[flatten]` attributes don't stop it. The same cases as a chain of
//! `selector == value` tests are compiled.
//!
//! [`chain`] rewrites each switch into `if (s == v0 || s == v1) { body } else if … else { default }`: a group is a
//! run of cases falling through with empty bodies into the next, and the group holding `default` is the final `else`
//! whatever its place in the list, as a value no case names reaches it. A switch it cannot rewrite exactly is left
//! as it is: one whose case falls through out of a non-empty body, or that a `break` inside a case body leaves (in an
//! `if` it would leave the enclosing loop instead). The selector is evaluated once, before the switch, in both forms.

use naga::{
    BinaryOperator, Block, Expression, Function, Handle, Literal, Span, Statement, SwitchValue,
};

use super::super::{error, ComputeError};

/// `module` with every switch it can rewrite exactly made an `if` chain (the module's note), and its validation.
pub(super) fn chain(
    module: &naga::Module,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    chain_with(module, true)
}

/// [`chain`], for a test.
#[cfg(test)]
pub(in crate::compute) fn chain_with_groups(
    module: &naga::Module,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    chain_with(module, true)
}

/// [`chain`], each case its own group unless `grouped`: a case falling through into the next then tests its value for
/// its own empty body, the rewrite a control breaks.
pub(in crate::compute) fn chain_with(
    module: &naga::Module,
    grouped: bool,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    let mut out = module.clone();
    for (_, f) in out.functions.iter_mut() {
        chain_function(f, grouped);
    }
    for ep in &mut out.entry_points {
        chain_function(&mut ep.function, grouped);
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&out)
    .map_err(|e| error(format!("the module with its switches chained: {e:?}")))?;
    Ok((out, info))
}

/// The switches `module` holds at any depth, for a test to count before and after [`chain`].
#[cfg(test)]
pub(in crate::compute) fn count(module: &naga::Module) -> usize {
    fn in_block(b: &Block) -> usize {
        b.iter()
            .map(|s| match s {
                Statement::Block(b) => in_block(b),
                Statement::If { accept, reject, .. } => in_block(accept) + in_block(reject),
                Statement::Switch { cases, .. } => {
                    1 + cases.iter().map(|c| in_block(&c.body)).sum::<usize>()
                }
                Statement::Loop {
                    body, continuing, ..
                } => in_block(body) + in_block(continuing),
                _ => 0,
            })
            .sum()
    }
    module
        .functions
        .iter()
        .map(|(_, f)| &f.body)
        .chain(module.entry_points.iter().map(|ep| &ep.function.body))
        .map(in_block)
        .sum()
}

fn chain_function(f: &mut Function, grouped: bool) {
    let mut body = std::mem::take(&mut f.body);
    chain_block(&mut body, f, grouped);
    f.body = body;
}

/// Rewrites the switches of `block`, inner ones first.
fn chain_block(block: &mut Block, f: &mut Function, grouped: bool) {
    let old = std::mem::take(block);
    for (mut s, span) in old.span_into_iter() {
        match &mut s {
            Statement::Block(b) => chain_block(b, f, grouped),
            Statement::If { accept, reject, .. } => {
                chain_block(accept, f, grouped);
                chain_block(reject, f, grouped);
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                chain_block(body, f, grouped);
                chain_block(continuing, f, grouped);
            }
            Statement::Switch { cases, .. } => {
                for c in cases.iter_mut() {
                    chain_block(&mut c.body, f, grouped);
                    end_break(c);
                }
            }
            _ => {}
        }
        match s {
            Statement::Switch { selector, cases } if rewritable(&cases) => {
                for n in if_chain(selector, cases, f, grouped) {
                    block.push(n, span);
                }
            }
            s => block.push(s, span),
        }
    }
}

/// A case body's last statement, a `break`, dropped: it leaves the switch as the end of the body does, and the case
/// no longer falls through.
fn end_break(c: &mut naga::SwitchCase) {
    if matches!(c.body.last(), Some(Statement::Break)) {
        let old = std::mem::take(&mut c.body);
        let n = old.len();
        for (s, span) in old.span_into_iter().take(n - 1) {
            c.body.push(s, span);
        }
        c.fall_through = false;
    }
}

/// Whether the switch with `cases` reads the same as an `if` chain: every case that falls through has an empty body,
/// the last case does not fall through, and no case body leaves the switch by `break`.
fn rewritable(cases: &[naga::SwitchCase]) -> bool {
    let Some(last) = cases.last() else {
        return false;
    };
    !last.fall_through
        && cases
            .iter()
            .all(|c| (!c.fall_through || c.body.is_empty()) && !breaks(&c.body))
}

/// Whether `block` holds a `break` that leaves the switch it is a case of: not one inside a nested loop or switch,
/// which leaves that.
fn breaks(block: &Block) -> bool {
    block.iter().any(|s| match s {
        Statement::Break => true,
        Statement::Block(b) => breaks(b),
        Statement::If { accept, reject, .. } => breaks(accept) || breaks(reject),
        _ => false,
    })
}

/// The statements replacing the switch on `selector` with `cases` ([`rewritable`]): one `Emit` of the comparisons (the
/// literals they read are not emitted), then the chain.
fn if_chain(
    selector: Handle<Expression>,
    cases: Vec<naga::SwitchCase>,
    f: &mut Function,
    grouped: bool,
) -> Vec<Statement> {
    // Groups of case values, each with the body its run of cases ends in; `None` among the values is `default`.
    let mut groups: Vec<(Vec<Option<Literal>>, Block)> = Vec::new();
    let mut values = Vec::new();
    for c in cases {
        values.push(match c.value {
            SwitchValue::I32(v) => Some(Literal::I32(v)),
            SwitchValue::U32(v) => Some(Literal::U32(v)),
            SwitchValue::Default => None,
        });
        if !c.fall_through || !grouped {
            groups.push((std::mem::take(&mut values), c.body));
        }
    }
    // Literals are not emitted; the comparisons are, all in one range, before the chain.
    let literals: Vec<Vec<Option<Handle<Expression>>>> = groups
        .iter()
        .map(|(vs, _)| {
            vs.iter()
                .map(|v| {
                    v.map(|v| {
                        f.expressions
                            .append(Expression::Literal(v), Span::UNDEFINED)
                    })
                })
                .collect()
        })
        .collect();
    let first = f.expressions.len();
    let mut tests = Vec::new();
    let mut default = None;
    for ((_, body), lits) in groups.into_iter().zip(literals) {
        if lits.iter().any(Option::is_none) {
            default = Some(body);
            continue;
        }
        let mut test = None;
        for lit in lits.into_iter().flatten() {
            let eq = f.expressions.append(
                Expression::Binary {
                    op: BinaryOperator::Equal,
                    left: selector,
                    right: lit,
                },
                Span::UNDEFINED,
            );
            test = Some(test.map_or(eq, |t| {
                f.expressions.append(
                    Expression::Binary {
                        op: BinaryOperator::LogicalOr,
                        left: t,
                        right: eq,
                    },
                    Span::UNDEFINED,
                )
            }));
        }
        if let Some(test) = test {
            tests.push((test, body));
        }
    }
    let mut out = Vec::new();
    if f.expressions.len() > first {
        let range = f.expressions.range_from(first);
        out.push(Statement::Emit(range));
    }
    // Built from the last test back: each `else` holds the rest of the chain, the innermost the default body.
    let mut rest = default.unwrap_or_default();
    for (condition, accept) in tests.into_iter().rev() {
        let mut reject = Block::new();
        std::mem::swap(&mut reject, &mut rest);
        let mut wrapped = Block::new();
        wrapped.push(
            Statement::If {
                condition,
                accept,
                reject,
            },
            Span::UNDEFINED,
        );
        rest = wrapped;
    }
    out.push(Statement::Block(rest));
    out
}
