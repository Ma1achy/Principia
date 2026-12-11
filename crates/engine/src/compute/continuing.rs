//! A loop's continuing block, made safe for naga's MSL and HLSL writers.
//!
//! Both writers print `loop { body; continuing { c; break if x } }` as
//! `while (true) { if (!init) { c; if (x) break; } init = false; body }`: the continuing block is printed above the
//! body, before the body's statements have named the values they emit. So every body value the continuing block or
//! `break if` reads is printed again as its whole expression, down to the variables it loaded, and those loads then
//! run where the continuing block runs: after the body's later stores and after the continuing block's own. In WGSL
//! (and in naga's IR, and in its SPIR-V) the value is the one the body computed: a `break if !(_e)` whose `_e` loads a
//! phi variable the continuing block advances leaves one pass early, and a loop that copies out of that pass loses it.
//!
//! [`pin`] stores each such body value into a fresh local right after the body statement that computes it, and has
//! the continuing block read the local instead. The local is stored only there, so reading it anywhere in the
//! continuing block gives the body's value. Don't move the reads into the continuing block's own temporaries or
//! re-emit the body's expressions there instead: the writers still expand them in place, after the stores.
//!
//! The continuing block's own expressions that read a body value can't be repointed at the new loads (naga refuses an
//! expression whose operand is a later handle), so each is appended again with the new operands and emitted right
//! after the original's `Emit`; the continuing block's statements and `break if` then read the copies.
//!
//! The `break if` condition is then stored into a local of its own at the end of the continuing block ([`take_break`]):
//! the MSL writer prints the condition after leaving the block, when it no longer names the block's own values.
//!
//! SPIR-V keeps a continuing block's values the body's, so the Vulkan path is not rewritten.

use std::collections::{BTreeMap, HashMap, HashSet};

use naga::{Block, Expression, Function, Handle, Span, Statement};

use super::{error, ComputeError};

type Expr = Handle<Expression>;

/// `module` with every loop's continuing block reading the body's values through locals (the module's note), and its
/// validation. Fails on a continuing block naga's writers would still misprint: one reading a body pointer, or holding
/// a statement or expression this rewrite doesn't follow (images, ray queries, cooperative matrices).
pub(super) fn pin(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    let mut out = module.clone();
    {
        let naga::Module {
            types,
            functions,
            entry_points,
            ..
        } = &mut out;
        for (h, f) in functions.iter_mut() {
            pin_function(f, &info[h], types)?;
        }
        for (i, ep) in entry_points.iter_mut().enumerate() {
            pin_function(&mut ep.function, info.get_entry_point(i), types)?;
        }
    }
    let left = hazards(&out)?;
    if let Some(first) = left.first() {
        return Err(error(format!(
            "{} continuing blocks still read a body value after pinning, the first {first}",
            left.len()
        )));
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&out)
    .map_err(|e| {
        error(format!(
            "the module with its continuing blocks pinned: {e:?}"
        ))
    })?;
    Ok((out, info))
}

/// Each loop of `module` whose continuing block (its statements, its own expressions, or `break if`) reads a value the
/// loop's body computes, or whose `break if` is not [`take_break`]'s: the function and the loop's place, a line each.
/// Empty after [`pin`].
pub(super) fn hazards(module: &naga::Module) -> Result<Vec<String>, ComputeError> {
    let mut out = Vec::new();
    let functions = module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|ep| &ep.function));
    for f in functions {
        let mut loops = 0;
        find_hazards(&f.body, f, &mut loops, &mut out)?;
    }
    Ok(out)
}

fn find_hazards(
    block: &Block,
    f: &Function,
    loops: &mut usize,
    out: &mut Vec<String>,
) -> Result<(), ComputeError> {
    for s in block.iter() {
        for b in blocks(s) {
            find_hazards(b, f, loops, out)?;
        }
        if let Statement::Loop {
            body,
            continuing,
            break_if,
        } = s
        {
            *loops += 1;
            if break_if.is_some_and(|b| !break_taken(continuing, b, f)) {
                out.push(format!(
                    "`{}` loop {}: the `break if` is evaluated after the continuing block",
                    f.name.as_deref().unwrap_or("?"),
                    *loops
                ));
            }
            let reads = body_reads(body, continuing, *break_if, f)?;
            if !reads.pins.is_empty() {
                out.push(format!(
                    "`{}` loop {}: {} body values read by the continuing block",
                    f.name.as_deref().unwrap_or("?"),
                    *loops,
                    reads.pins.len()
                ));
            }
        }
    }
    Ok(())
}

/// The blocks nested directly in `s`.
fn blocks(s: &Statement) -> Vec<&Block> {
    match s {
        Statement::Block(b) => vec![b],
        Statement::If { accept, reject, .. } => vec![accept, reject],
        Statement::Switch { cases, .. } => cases.iter().map(|c| &c.body).collect(),
        Statement::Loop {
            body, continuing, ..
        } => vec![body, continuing],
        _ => Vec::new(),
    }
}

fn pin_function(
    f: &mut Function,
    fi: &naga::valid::FunctionInfo,
    types: &mut naga::UniqueArena<naga::Type>,
) -> Result<(), ComputeError> {
    let mut body = std::mem::take(&mut f.body);
    let pinned = pin_loops(&mut body, f, fi, types);
    f.body = body;
    pinned
}

/// Pins every loop in `block`, inner loops first.
fn pin_loops(
    block: &mut Block,
    f: &mut Function,
    fi: &naga::valid::FunctionInfo,
    types: &mut naga::UniqueArena<naga::Type>,
) -> Result<(), ComputeError> {
    for s in block.iter_mut() {
        match s {
            Statement::Block(b) => pin_loops(b, f, fi, types)?,
            Statement::If { accept, reject, .. } => {
                pin_loops(accept, f, fi, types)?;
                pin_loops(reject, f, fi, types)?;
            }
            Statement::Switch { cases, .. } => {
                for c in cases {
                    pin_loops(&mut c.body, f, fi, types)?;
                }
            }
            Statement::Loop {
                body,
                continuing,
                break_if,
            } => {
                pin_loops(body, f, fi, types)?;
                pin_loops(continuing, f, fi, types)?;
                pin_loop(body, continuing, break_if, f, fi, types)?;
                if let Some(condition) = break_if {
                    *condition = take_break(continuing, *condition, f, types);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Stores the `break if` condition into a fresh local as the continuing block's last statement, and returns a load of
/// it for the `break if` to read. The MSL writer forgets the continuing block's own named values when it leaves the
/// block, before it prints the `break if`, so a condition naming one (`let a = x; x = a + 1u; break if a >= 3u;`) would
/// be printed as its expression again and read `x` after the store. A store is a statement of the block, printed while
/// the names stand.
fn take_break(
    continuing: &mut Block,
    condition: Expr,
    f: &mut Function,
    types: &mut naga::UniqueArena<naga::Type>,
) -> Expr {
    let ty = types.insert(
        naga::Type {
            name: None,
            inner: naga::TypeInner::Scalar(naga::Scalar::BOOL),
        },
        Span::UNDEFINED,
    );
    let local = f.local_variables.append(
        naga::LocalVariable {
            name: Some("continuing_break".to_owned()),
            ty,
            init: None,
        },
        Span::UNDEFINED,
    );
    let pointer = f
        .expressions
        .append(Expression::LocalVariable(local), Span::UNDEFINED);
    continuing.push(
        Statement::Store {
            pointer,
            value: condition,
        },
        Span::UNDEFINED,
    );
    let first = f.expressions.len();
    let load = f
        .expressions
        .append(Expression::Load { pointer }, Span::UNDEFINED);
    continuing.push(
        Statement::Emit(f.expressions.range_from(first)),
        Span::UNDEFINED,
    );
    load
}

/// Whether `break_if` is [`take_break`]'s: a load, emitted last in `continuing`, of the local its statement before
/// stores.
fn break_taken(continuing: &Block, break_if: Expr, f: &Function) -> bool {
    let n = continuing.len();
    if n < 2 {
        return false;
    }
    match (
        &continuing[n - 2],
        &continuing[n - 1],
        &f.expressions[break_if],
    ) {
        (Statement::Store { pointer, .. }, Statement::Emit(r), Expression::Load { pointer: p }) => {
            p == pointer
                && r.clone().eq([break_if])
                && matches!(f.expressions[*p], Expression::LocalVariable(_))
        }
        _ => false,
    }
}

/// What a loop's continuing block reads of its body.
struct BodyReads {
    /// Each body value read, and the index of the body's top-level statement that computes it. Only those are in scope
    /// in the continuing block: a value computed in a nested block is not.
    pins: BTreeMap<Expr, usize>,
    /// The continuing block's own expressions that read a body value, directly or through another of them.
    copies: HashSet<Expr>,
}

fn body_reads(
    body: &Block,
    continuing: &Block,
    break_if: Option<Expr>,
    f: &Function,
) -> Result<BodyReads, ComputeError> {
    let mut defined = HashMap::new();
    for (i, s) in body.iter().enumerate() {
        match s {
            Statement::Emit(r) => defined.extend(r.clone().map(|h| (h, i))),
            Statement::Call {
                result: Some(h), ..
            }
            | Statement::Atomic {
                result: Some(h), ..
            }
            | Statement::WorkGroupUniformLoad { result: h, .. }
            | Statement::SubgroupBallot { result: h, .. }
            | Statement::SubgroupGather { result: h, .. }
            | Statement::SubgroupCollectiveOperation { result: h, .. } => {
                defined.insert(*h, i);
            }
            _ => {}
        }
    }
    let mut pins = BTreeMap::new();
    let mut copies = HashSet::new();
    let mut own = Vec::new();
    emitted(continuing, &mut own);
    own.sort();
    for e in own {
        let mut x = f.expressions[e].clone();
        each_operand(&mut x, &mut |op| {
            if let Some(&i) = defined.get(op) {
                pins.insert(*op, i);
                copies.insert(e);
            } else if copies.contains(op) {
                copies.insert(e);
            }
        })?;
    }
    let mut statements = continuing.clone();
    let mut read = break_if;
    each_statement_operand(&mut statements, &mut read, &mut |op| {
        if let Some(&i) = defined.get(op) {
            pins.insert(*op, i);
        }
    })?;
    Ok(BodyReads { pins, copies })
}

fn pin_loop(
    body: &mut Block,
    continuing: &mut Block,
    break_if: &mut Option<Expr>,
    f: &mut Function,
    fi: &naga::valid::FunctionInfo,
    types: &mut naga::UniqueArena<naga::Type>,
) -> Result<(), ComputeError> {
    let BodyReads { pins, copies } = body_reads(body, continuing, *break_if, f)?;
    if pins.is_empty() {
        return Ok(());
    }
    // WGSL forbids a `continue` that skips a declaration the continuing block reads, but naga accepts it; the value
    // the continuing block would read is then undefined, and a pinned local would hold the last pass's. Refused.
    if let Some(first) = body.iter().position(continues) {
        if pins.values().any(|&at| at > first) {
            return Err(error(format!(
                "`{}`: a `continue` skips a value the loop's continuing block reads",
                f.name.as_deref().unwrap_or("?")
            )));
        }
    }
    // A local for each body value, stored right after the body statement that computes it.
    let mut stores: HashMap<usize, Vec<Statement>> = HashMap::new();
    let mut pointers = Vec::new();
    for (&h, &at) in &pins {
        let inner = fi[h].ty.inner_with(types);
        if inner.pointer_space().is_some() {
            return Err(error(format!(
                "a continuing block reads a pointer its loop's body computes ({h:?}), which naga's MSL and HLSL \
                 writers would evaluate after the continuing block's stores"
            )));
        }
        let ty = match &fi[h].ty {
            naga::proc::TypeResolution::Handle(t) => *t,
            naga::proc::TypeResolution::Value(inner) => types.insert(
                naga::Type {
                    name: None,
                    inner: inner.clone(),
                },
                Span::UNDEFINED,
            ),
        };
        let local = f.local_variables.append(
            naga::LocalVariable {
                name: Some("continuing_in".to_owned()),
                ty,
                init: None,
            },
            Span::UNDEFINED,
        );
        let pointer = f
            .expressions
            .append(Expression::LocalVariable(local), Span::UNDEFINED);
        pointers.push((h, pointer));
        stores
            .entry(at)
            .or_default()
            .push(Statement::Store { pointer, value: h });
    }
    insert_after(body, &mut stores);
    // The continuing block loads them first.
    let first = f.expressions.len();
    let mut map = HashMap::new();
    for (h, pointer) in pointers {
        let load = f
            .expressions
            .append(Expression::Load { pointer }, Span::UNDEFINED);
        map.insert(h, load);
    }
    let loads = Statement::Emit(f.expressions.range_from(first));
    copy_reads(continuing, &copies, &mut map, f)?;
    let mut statements = std::mem::take(continuing);
    each_statement_operand(&mut statements, break_if, &mut |op| {
        if let Some(&n) = map.get(op) {
            *op = n;
        }
    })?;
    *continuing = Block::from_vec(vec![loads]);
    continuing.append(&mut statements);
    Ok(())
}

/// `block` with each statement of `after[i]` put right after its statement `i`.
fn insert_after(block: &mut Block, after: &mut HashMap<usize, Vec<Statement>>) {
    let old = std::mem::take(block);
    for (i, (s, span)) in old.span_into_iter().enumerate() {
        block.push(s, span);
        for extra in after.remove(&i).unwrap_or_default() {
            block.push(extra, Span::UNDEFINED);
        }
    }
}

/// `block` with its statement `i` replaced by the statements of `with[i]`.
fn replace(block: &mut Block, with: &mut HashMap<usize, Vec<Statement>>) {
    let old = std::mem::take(block);
    for (i, (s, span)) in old.span_into_iter().enumerate() {
        match with.remove(&i) {
            Some(new) => new.into_iter().for_each(|n| block.push(n, span)),
            None => block.push(s, span),
        }
    }
}

/// Appends a copy of each of `block`'s own expressions in `copies`, its operands through `map`, emitted in the original's
/// place, after the rest of the original's `Emit` (none of which reads a copied expression, or it would be copied
/// too); `map` then takes the original to the copy, and the copy takes the original's name.
fn copy_reads(
    block: &mut Block,
    copies: &HashSet<Expr>,
    map: &mut HashMap<Expr, Expr>,
    f: &mut Function,
) -> Result<(), ComputeError> {
    let mut with = HashMap::new();
    for (i, s) in block.iter_mut().enumerate() {
        match s {
            Statement::Emit(r) => {
                if !r.clone().any(|e| copies.contains(&e)) {
                    continue;
                }
                let mut kept: Vec<Statement> = Vec::new();
                let mut run: Option<(Expr, Expr)> = None;
                for e in r.clone() {
                    if copies.contains(&e) {
                        kept.extend(
                            run.take()
                                .map(|(a, b)| Statement::Emit(naga::Range::new_from_bounds(a, b))),
                        );
                    } else {
                        run = Some(run.map_or((e, e), |(a, _)| (a, e)));
                    }
                }
                kept.extend(run.map(|(a, b)| Statement::Emit(naga::Range::new_from_bounds(a, b))));
                let first = f.expressions.len();
                for e in r.clone().filter(|e| copies.contains(e)) {
                    let mut x = f.expressions[e].clone();
                    each_operand(&mut x, &mut |op| {
                        if let Some(&n) = map.get(op) {
                            *op = n;
                        }
                    })?;
                    let n = f.expressions.append(x, f.expressions.get_span(e));
                    map.insert(e, n);
                    if let Some(name) = f.named_expressions.shift_remove(&e) {
                        f.named_expressions.insert(n, name);
                    }
                }
                kept.push(Statement::Emit(f.expressions.range_from(first)));
                with.insert(i, kept);
            }
            Statement::Block(b) => copy_reads(b, copies, map, f)?,
            Statement::If { accept, reject, .. } => {
                copy_reads(accept, copies, map, f)?;
                copy_reads(reject, copies, map, f)?;
            }
            Statement::Switch { cases, .. } => {
                for c in cases {
                    copy_reads(&mut c.body, copies, map, f)?;
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                copy_reads(body, copies, map, f)?;
                copy_reads(continuing, copies, map, f)?;
            }
            _ => {}
        }
    }
    replace(block, &mut with);
    Ok(())
}

/// Whether `s` continues its loop: is a `continue`, or holds one outside a loop of its own.
fn continues(s: &Statement) -> bool {
    match s {
        Statement::Continue => true,
        Statement::Loop { .. } => false,
        _ => blocks(s).into_iter().any(|b| b.iter().any(continues)),
    }
}

/// The expressions `block`'s `Emit`s cover, at any depth.
fn emitted(block: &Block, out: &mut Vec<Expr>) {
    for s in block.iter() {
        if let Statement::Emit(r) = s {
            out.extend(r.clone());
        }
        for b in blocks(s) {
            emitted(b, out);
        }
    }
}

fn unfollowed(what: &str) -> ComputeError {
    error(format!(
        "a loop's continuing block holds {what}, which the continuing-block rewrite for naga's MSL and HLSL writers \
         doesn't follow"
    ))
}

/// Calls `f` on each expression `block`'s statements read, at any depth, and on `break_if`; not on the expressions an
/// `Emit` covers or a statement's result.
fn each_statement_operand(
    block: &mut Block,
    break_if: &mut Option<Expr>,
    f: &mut dyn FnMut(&mut Expr),
) -> Result<(), ComputeError> {
    if let Some(b) = break_if {
        f(b);
    }
    for s in block.iter_mut() {
        match s {
            Statement::Emit(_)
            | Statement::Break
            | Statement::Continue
            | Statement::Kill
            | Statement::ControlBarrier(_)
            | Statement::MemoryBarrier(_) => {}
            Statement::Block(b) => each_statement_operand(b, &mut None, f)?,
            Statement::If {
                condition,
                accept,
                reject,
            } => {
                f(condition);
                each_statement_operand(accept, &mut None, f)?;
                each_statement_operand(reject, &mut None, f)?;
            }
            Statement::Switch { selector, cases } => {
                f(selector);
                for c in cases {
                    each_statement_operand(&mut c.body, &mut None, f)?;
                }
            }
            Statement::Loop {
                body,
                continuing,
                break_if,
            } => {
                each_statement_operand(body, &mut None, f)?;
                each_statement_operand(continuing, break_if, f)?;
            }
            Statement::Return { value } => {
                if let Some(v) = value {
                    f(v);
                }
            }
            Statement::Store { pointer, value } => {
                f(pointer);
                f(value);
            }
            Statement::Atomic {
                pointer,
                fun,
                value,
                ..
            } => {
                f(pointer);
                if let naga::AtomicFunction::Exchange { compare: Some(c) } = fun {
                    f(c);
                }
                f(value);
            }
            Statement::WorkGroupUniformLoad { pointer, .. } => f(pointer),
            Statement::Call { arguments, .. } => arguments.iter_mut().for_each(&mut *f),
            Statement::SubgroupBallot { predicate, .. } => {
                if let Some(p) = predicate {
                    f(p);
                }
            }
            Statement::SubgroupGather { mode, argument, .. } => {
                match mode {
                    naga::GatherMode::Broadcast(i)
                    | naga::GatherMode::Shuffle(i)
                    | naga::GatherMode::ShuffleDown(i)
                    | naga::GatherMode::ShuffleUp(i)
                    | naga::GatherMode::ShuffleXor(i)
                    | naga::GatherMode::QuadBroadcast(i) => f(i),
                    naga::GatherMode::BroadcastFirst | naga::GatherMode::QuadSwap(_) => {}
                }
                f(argument);
            }
            Statement::SubgroupCollectiveOperation { argument, .. } => f(argument),
            Statement::ImageStore { .. } | Statement::ImageAtomic { .. } => {
                return Err(unfollowed("an image store"))
            }
            Statement::RayQuery { .. } | Statement::RayPipelineFunction(_) => {
                return Err(unfollowed("a ray query"))
            }
            Statement::CooperativeStore { .. } => return Err(unfollowed("a cooperative store")),
        }
    }
    Ok(())
}

/// Calls `f` on each operand of `e`.
fn each_operand(e: &mut Expression, f: &mut dyn FnMut(&mut Expr)) -> Result<(), ComputeError> {
    match e {
        Expression::Literal(_)
        | Expression::Constant(_)
        | Expression::Override(_)
        | Expression::ZeroValue(_)
        | Expression::FunctionArgument(_)
        | Expression::GlobalVariable(_)
        | Expression::LocalVariable(_)
        | Expression::CallResult(_)
        | Expression::AtomicResult { .. }
        | Expression::WorkGroupUniformLoadResult { .. }
        | Expression::SubgroupBallotResult
        | Expression::SubgroupOperationResult { .. } => {}
        Expression::Compose { components, .. } => components.iter_mut().for_each(f),
        Expression::Access { base, index } => {
            f(base);
            f(index);
        }
        Expression::AccessIndex { base, .. } => f(base),
        Expression::Splat { value, .. } => f(value),
        Expression::Swizzle { vector, .. } => f(vector),
        Expression::Load { pointer } => f(pointer),
        Expression::Unary { expr, .. }
        | Expression::Derivative { expr, .. }
        | Expression::As { expr, .. } => f(expr),
        Expression::Binary { left, right, .. } => {
            f(left);
            f(right);
        }
        Expression::Select {
            condition,
            accept,
            reject,
        } => {
            f(condition);
            f(accept);
            f(reject);
        }
        Expression::Relational { argument, .. } => f(argument),
        Expression::Math {
            arg,
            arg1,
            arg2,
            arg3,
            ..
        } => {
            f(arg);
            for a in [arg1, arg2, arg3].into_iter().flatten() {
                f(a);
            }
        }
        Expression::ArrayLength(e) => f(e),
        Expression::ImageSample { .. }
        | Expression::ImageLoad { .. }
        | Expression::ImageQuery { .. } => return Err(unfollowed("an image read")),
        Expression::RayQueryVertexPositions { .. }
        | Expression::RayQueryProceedResult
        | Expression::RayQueryGetIntersection { .. } => return Err(unfollowed("a ray query")),
        Expression::CooperativeLoad { .. } | Expression::CooperativeMultiplyAdd { .. } => {
            return Err(unfollowed("a cooperative matrix"))
        }
    }
    Ok(())
}
