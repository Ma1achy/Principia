//! The bound on loops: a check on the parsed module, so a node's source cannot hang the GPU by looping for ever.
//!
//! A loop is **bounded** when all of these hold, each read off naga's IR of the assembled module:
//!
//! 1. its first statement is the exit test, `if cond { break }` (a `for`, a `while`, or a `loop` that begins so), or
//!    it has a `break if` (a do-while);
//! 2. the test compares a local integer counter with a literal (or a module `const`), `<`, `<=`, `>` or `>=`;
//! 3. the counter is stored exactly once inside the loop, by `counter ± literal` with a positive literal, in the
//!    `continuing` block, or at the top of the body where no `continue` can skip it; every other store to it is a
//!    literal outside the loop, and its pointer is used for nothing but loads and stores;
//! 4. the step goes toward the bound, and the counter cannot wrap past the type's range on the way;
//! 5. the trip count that follows, worst case over every literal the counter may start at, is at most [`MAX_TRIPS`].
//!
//! Loops and calls multiply: a loop's trip count times what its body costs, a call costing what its callee does, and
//! no function may cost more than [`MAX_WORK`] iterations in all.
//!
//! Only a node's own functions are checked (`n<number>_…`): the prelude and the read side are ours, and have loops
//! bounded by data the kernel writes (the payload unpack), which no literal could bound.
//!
//! Don't rewrite an unbounded loop into a bounded one: the source is refused, as it was written. A counter stored
//! twice (two loops sharing one `var`) is refused too, though each may be fine alone: one store cannot be proved to
//! run once.
// The plan is unclear here; chose a trip count of at most 1024 for one loop and 65536 for a function, because a
// colour node runs once per pixel and a ray march of a few hundred steps is the longest honest use; the owner may
// move both.

use std::collections::HashMap;

use naga::{
    BinaryOperator as Op, Block, Expression, Function, Handle, Literal, LocalVariable, Module,
    Statement,
};

/// The most iterations one loop may run.
pub const MAX_TRIPS: u64 = 1024;

/// The most loop iterations one function may run, its loops and the functions it calls together.
pub const MAX_WORK: u64 = 1 << 16;

/// A loop that is not bounded, or a call or loop that takes a function past [`MAX_WORK`]: where it starts in the
/// source naga parsed (a byte offset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unbounded {
    pub at: usize,
}

/// Whether `name` is a function of a node: `n<number>_<name>`.
pub fn is_node_function(name: &str) -> bool {
    let Some(rest) = name.strip_prefix('n') else {
        return false;
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && rest[digits..].starts_with('_')
}

/// A fault a test's control injects into [`check`], on this thread only.
#[cfg(feature = "controls")]
pub mod probe {
    use std::cell::Cell;

    /// What the check does instead of its work.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Fault {
        /// It finds every loop bounded.
        Removed,
        /// It finds every loop unbounded.
        RefusesAll,
    }

    thread_local! {
        static FAULT: Cell<Option<Fault>> = const { Cell::new(None) };
    }

    /// `f` run with `fault` injected.
    pub fn with<T>(fault: Fault, f: impl FnOnce() -> T) -> T {
        let before = FAULT.with(|l| l.replace(Some(fault)));
        let out = f();
        FAULT.with(|l| l.set(before));
        out
    }

    pub(super) fn injected() -> Option<Fault> {
        FAULT.with(Cell::get)
    }
}

/// `module`'s node functions, each checked: the first loop found that is not bounded.
pub fn check(module: &Module) -> Result<(), Unbounded> {
    #[cfg(feature = "controls")]
    match probe::injected() {
        Some(probe::Fault::Removed) => return Ok(()),
        Some(probe::Fault::RefusesAll) => return Err(Unbounded { at: 0 }),
        None => {}
    }
    let mut cost: HashMap<Handle<Function>, u64> = HashMap::new();
    // A callee is defined before its caller, so each cost is known when a call to it is met.
    for (handle, f) in module.functions.iter() {
        if !f.name.as_deref().is_some_and(is_node_function) {
            continue;
        }
        let c = Walk {
            module,
            f,
            cost: &cost,
        }
        .block(&f.body)?;
        cost.insert(handle, c.max(1));
    }
    Ok(())
}

struct Walk<'a> {
    module: &'a Module,
    f: &'a Function,
    cost: &'a HashMap<Handle<Function>, u64>,
}

fn start(span: &naga::Span) -> usize {
    span.to_range().map_or(0, |r| r.start)
}

impl Walk<'_> {
    /// What `block` costs in iterations, or the first loop in it that is not bounded.
    fn block(&self, block: &Block) -> Result<u64, Unbounded> {
        let mut sum = 0u64;
        for (statement, span) in block.span_iter() {
            let here = Unbounded { at: start(span) };
            let c = match statement {
                Statement::Block(b) => self.block(b)?,
                Statement::If { accept, reject, .. } => {
                    self.block(accept)?.max(self.block(reject)?)
                }
                Statement::Switch { cases, .. } => {
                    let mut worst = 0;
                    for case in cases {
                        worst = worst.max(self.block(&case.body)?);
                    }
                    worst
                }
                Statement::Call { function, .. } => self.cost.get(function).copied().unwrap_or(1),
                Statement::Loop {
                    body,
                    continuing,
                    break_if,
                } => {
                    let trips = self
                        .trips(body, continuing, *break_if)
                        .filter(|&t| t <= MAX_TRIPS)
                        .ok_or(here)?;
                    let inner = (self.block(body)? + self.block(continuing)?).max(1);
                    trips.saturating_mul(inner)
                }
                _ => 0,
            };
            if c > MAX_WORK {
                return Err(here);
            }
            sum = sum.saturating_add(c);
            if sum > MAX_WORK {
                return Err(here);
            }
        }
        Ok(sum)
    }

    /// How many times the loop's body runs at most, if its exit test, its counter and its step are as the module
    /// docs say.
    fn trips(
        &self,
        body: &Block,
        continuing: &Block,
        break_if: Option<Handle<Expression>>,
    ) -> Option<u64> {
        // The condition under which the loop goes on, and whether it is tested before the body.
        let (stay, tested_first) = match exit_test(body) {
            Some(test) => (test, true),
            None => (Stay::Not(break_if?), false),
        };
        let (op, counter, bound) = self.comparison(stay)?;
        let ptrs = self.pointers(counter);
        // The counter's stores, inside the loop and out.
        let mut inside = Vec::new();
        let mut outside = Vec::new();
        stores(
            &self.f.body,
            &ptrs,
            &mut |value, in_loop| {
                if in_loop {
                    inside.push(value);
                } else {
                    outside.push(value);
                }
            },
            &|b| std::ptr::eq(b, body) || std::ptr::eq(b, continuing),
            false,
        );
        let [step] = inside[..] else { return None };
        let step = self.step(step, &ptrs)?;
        // The step runs once per iteration: in `continuing`, or at the top of the body where no `continue` skips it.
        // At the top of `continuing`, not under an `if` or a loop there: a step that may not run is no step.
        let in_continuing = stores_at_top(continuing, &ptrs) == 1;
        if !in_continuing && (has_continue(body) || stores_at_top(body, &ptrs) != 1) {
            return None;
        }
        if self.pointer_escapes(&ptrs) {
            return None;
        }
        // Where the counter may start.
        let local = &self.f.local_variables[self.local_of(counter)?];
        let mut starts: Vec<i128> = Vec::new();
        for value in outside {
            starts.push(self.int(value)?.0);
        }
        // A counter declared without a value starts at zero, whatever a store later in the function says: the store
        // may sit under a branch that is not taken.
        match local.init {
            Some(init) => starts.push(self.int(init)?.0),
            None => starts.push(0),
        }
        let kind = self.int(bound)?.1;
        let (n, k) = (self.int(bound)?.0, step.0);
        if step.1 != kind {
            return None;
        }
        let (lo, hi) = range_of(kind);
        let mut worst = 0i128;
        for from in starts {
            if !(lo..=hi).contains(&from) {
                return None;
            }
            // A do-while steps before its first test: that stepped value is the first one tested, and it may wrap.
            let from = if tested_first {
                from
            } else {
                match step.2 {
                    Up => from + k,
                    Down => from - k,
                }
            };
            if !(lo..=hi).contains(&from) {
                return None;
            }
            let count = match (op, step.2) {
                (Op::Less, Up) => {
                    (n + k - 1 <= hi).then_some(())?;
                    if from >= n {
                        0
                    } else {
                        (n - from + k - 1) / k
                    }
                }
                (Op::LessEqual, Up) => {
                    (n + k <= hi).then_some(())?;
                    if from > n {
                        0
                    } else {
                        (n - from) / k + 1
                    }
                }
                (Op::Greater, Down) => {
                    (n - k + 1 >= lo).then_some(())?;
                    if from <= n {
                        0
                    } else {
                        (from - n + k - 1) / k
                    }
                }
                (Op::GreaterEqual, Down) => {
                    (n - k >= lo).then_some(())?;
                    if from < n {
                        0
                    } else {
                        (from - n) / k + 1
                    }
                }
                _ => return None,
            };
            worst = worst.max(count);
        }
        // A do-while runs its body once before its first test.
        let worst = worst + i128::from(!tested_first);
        u64::try_from(worst).ok()
    }

    /// The comparison `stay` is, as `(op, counter pointer, bound)` with the loop going on while it holds.
    fn comparison(&self, stay: Stay) -> Option<(Op, Handle<Expression>, Handle<Expression>)> {
        let (cond, negate) = match stay {
            Stay::While(c) => (c, false),
            Stay::Not(c) => (c, true),
        };
        let Expression::Binary { op, left, right } = self.f.expressions[cond] else {
            return None;
        };
        let op = match (op, negate) {
            (Op::Less | Op::LessEqual | Op::Greater | Op::GreaterEqual, false) => op,
            (Op::Less, true) => Op::GreaterEqual,
            (Op::LessEqual, true) => Op::Greater,
            (Op::Greater, true) => Op::LessEqual,
            (Op::GreaterEqual, true) => Op::Less,
            _ => return None,
        };
        let Expression::Load { pointer } = self.f.expressions[left] else {
            return None;
        };
        self.local_of(pointer)?;
        Some((op, pointer, right))
    }

    /// The local variable a pointer expression is.
    fn local_of(&self, pointer: Handle<Expression>) -> Option<Handle<LocalVariable>> {
        match self.f.expressions[pointer] {
            Expression::LocalVariable(v) => Some(v),
            _ => None,
        }
    }

    /// Every expression that is the pointer to the local `counter` is.
    fn pointers(&self, counter: Handle<Expression>) -> Vec<Handle<Expression>> {
        let Some(local) = self.local_of(counter) else {
            return Vec::new();
        };
        self.f
            .expressions
            .iter()
            .filter(|(_, e)| matches!(e, Expression::LocalVariable(v) if *v == local))
            .map(|(h, _)| h)
            .collect()
    }

    /// `value`, which a store writes, as `counter ± k`: `(k, type, direction)`.
    fn step(
        &self,
        value: Handle<Expression>,
        ptrs: &[Handle<Expression>],
    ) -> Option<(i128, IntKind, Dir)> {
        let Expression::Binary { op, left, right } = self.f.expressions[value] else {
            return None;
        };
        let is_counter = |e: Handle<Expression>| matches!(self.f.expressions[e], Expression::Load { pointer } if ptrs.contains(&pointer));
        let (k, dir) = match (op, is_counter(left), is_counter(right)) {
            (Op::Add, true, _) => (right, Up),
            (Op::Add, false, true) => (left, Up),
            (Op::Subtract, true, _) => (right, Down),
            _ => return None,
        };
        let (k, kind) = self.int(k)?;
        (k > 0).then_some((k, kind, dir))
    }

    /// Whether the counter's pointer is used for more than loads and stores: indexed, passed to a call, made atomic.
    fn pointer_escapes(&self, ptrs: &[Handle<Expression>]) -> bool {
        let uses = |e: &Handle<Expression>| ptrs.contains(e);
        let in_expressions = self.f.expressions.iter().any(|(_, e)| match e {
            Expression::Access { base, .. } | Expression::AccessIndex { base, .. } => uses(base),
            Expression::ArrayLength(a) => uses(a),
            _ => false,
        });
        in_expressions || escapes(&self.f.body, &uses)
    }

    /// `e` as an integer: its value and type, from a literal or a module constant.
    fn int(&self, e: Handle<Expression>) -> Option<(i128, IntKind)> {
        match self.f.expressions[e] {
            Expression::Literal(l) => literal(l),
            Expression::Constant(c) => self.global_int(self.module.constants[c].init),
            _ => None,
        }
    }

    /// A module-level (constant) expression as an integer.
    fn global_int(&self, e: Handle<Expression>) -> Option<(i128, IntKind)> {
        match self.module.global_expressions[e] {
            Expression::Literal(l) => literal(l),
            Expression::Constant(c) => self.global_int(self.module.constants[c].init),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IntKind {
    U32,
    I32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dir {
    Up,
    Down,
}
use Dir::{Down, Up};

/// What the exit test says: the loop goes on while the condition holds, or while it does not.
#[derive(Clone, Copy)]
enum Stay {
    While(Handle<Expression>),
    Not(Handle<Expression>),
}

fn literal(l: Literal) -> Option<(i128, IntKind)> {
    match l {
        Literal::U32(v) => Some((i128::from(v), IntKind::U32)),
        Literal::I32(v) => Some((i128::from(v), IntKind::I32)),
        _ => None,
    }
}

fn range_of(kind: IntKind) -> (i128, i128) {
    match kind {
        IntKind::U32 => (0, i128::from(u32::MAX)),
        IntKind::I32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
    }
}

/// The loop body's first statement, past `Emit`s, if it is `if c { break }` or `if c {} else { break }`.
fn exit_test(body: &Block) -> Option<Stay> {
    let first = body.iter().find(|s| !matches!(s, Statement::Emit(_)))?;
    let Statement::If {
        condition,
        accept,
        reject,
    } = first
    else {
        return None;
    };
    let only_break = |b: &Block| matches!(&b[..], [Statement::Break]);
    match (only_break(accept), only_break(reject)) {
        (true, false) if reject.is_empty() => Some(Stay::Not(*condition)),
        (false, true) if accept.is_empty() => Some(Stay::While(*condition)),
        _ => None,
    }
}

/// Each store to a pointer in `ptrs` under `block`, with whether it is under a block `inside` holds.
fn stores(
    block: &Block,
    ptrs: &[Handle<Expression>],
    found: &mut dyn FnMut(Handle<Expression>, bool),
    inside: &dyn Fn(&Block) -> bool,
    within: bool,
) {
    let within = within || inside(block);
    for s in block.iter() {
        match s {
            Statement::Store { pointer, value } if ptrs.contains(pointer) => found(*value, within),
            Statement::Block(b) => stores(b, ptrs, found, inside, within),
            Statement::If { accept, reject, .. } => {
                stores(accept, ptrs, found, inside, within);
                stores(reject, ptrs, found, inside, within);
            }
            Statement::Switch { cases, .. } => {
                for c in cases {
                    stores(&c.body, ptrs, found, inside, within);
                }
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                stores(body, ptrs, found, inside, within);
                stores(continuing, ptrs, found, inside, within);
            }
            _ => {}
        }
    }
}

/// How many stores to `ptrs` are at the top of `block`: directly in it, or in plain blocks in it, never under an `if`,
/// a `switch` or another loop.
fn stores_at_top(block: &Block, ptrs: &[Handle<Expression>]) -> usize {
    block
        .iter()
        .map(|s| match s {
            Statement::Store { pointer, .. } if ptrs.contains(pointer) => 1,
            Statement::Block(b) => stores_at_top(b, ptrs),
            _ => 0,
        })
        .sum()
}

/// Whether a `continue` of this loop is in `block`: a `continue` in a nested loop is that loop's.
fn has_continue(block: &Block) -> bool {
    block.iter().any(|s| match s {
        Statement::Continue => true,
        Statement::Block(b) => has_continue(b),
        Statement::If { accept, reject, .. } => has_continue(accept) || has_continue(reject),
        Statement::Switch { cases, .. } => cases.iter().any(|c| has_continue(&c.body)),
        _ => false,
    })
}

/// Whether a call or atomic in `block` is handed a pointer `uses` holds.
fn escapes(block: &Block, uses: &dyn Fn(&Handle<Expression>) -> bool) -> bool {
    block.iter().any(|s| match s {
        Statement::Call { arguments, .. } => arguments.iter().any(uses),
        Statement::Atomic { pointer, .. } => uses(pointer),
        Statement::Block(b) => escapes(b, uses),
        Statement::If { accept, reject, .. } => escapes(accept, uses) || escapes(reject, uses),
        Statement::Switch { cases, .. } => cases.iter().any(|c| escapes(&c.body, uses)),
        Statement::Loop {
            body, continuing, ..
        } => escapes(body, uses) || escapes(continuing, uses),
        _ => false,
    })
}
