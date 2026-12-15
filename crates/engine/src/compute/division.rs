//! Vulkan compute with the setting off: every f32 division in the module is replaced by a correctly rounded one, and
//! every f32 square root too ([`super::sqrt`], by the same pass).
//!
//! Vulkan's `OpFDiv` is allowed 2.5 ulp of error, and NVIDIA's driver uses it (191 of 256 `(x + 0.5) / 255` differ from
//! the CPU's IEEE quotient). The compile has no strictness switch, so the module is rewritten before wgpu sees it: each
//! `Binary { Divide }` on f32 scalars or vectors becomes a call to `principia_div`, the driver's quotient followed by
//! three exact correction steps.
//!
//! The method, for positive normal `x`, `y` and a candidate `q` within three floats of `x / y`. With significands
//! `X`, `Y`, `Q` (24 bits, the hidden bit set) the residual `x − q·y` is, in units of `2^(eq+ey−46)`, the integer
//! `D = X·2^(23+d) − Q·Y`, `d = ex − eq − ey`. `|D| < 3·Y < 2^26` while `q` is within three floats, so `D` is the
//! wrapped 32-bit difference `(X << (23+d)) − Q·Y`, exactly. `(x/y − q)/ulp(q) = D/Y`, so `q` is the correctly
//! rounded quotient unless the next float up is nearer (`2D > Y`) or the previous one is (`−2D > Y`, and `−4D > Y`
//! when `q` is a power of two, whose gap below is half). A tie is impossible: `x / y` is a
//! midpoint only when `y` is a power of two and `x` needs 25 bits. Each step moves `q` one float toward `x / y`, and
//! leaves the correct float where it is, so three steps reach it from the driver's 2.5 ulp (at most three floats off).
//!
//! The arithmetic is integer, on purpose: the residual by `fma` is exact only on a driver that fuses it (lavapipe
//! lowers `fma` to a multiply and an add), and the splitting forms of the exact product break when a compiler contracts
//! a multiply and an add. Integer products wrap and shifts are exact on every driver. Don't replace the integer
//! residual with `fma` or a split product; don't replace the steps with a reciprocal and one `fma` step (Markstein),
//! which is correctly rounded only for a correctly rounded reciprocal, which the driver's `1 / y` is not.
//!
//! The domain is `x` and `y` normal and the driver's quotient normal with room for three floats (exponent field 4
//! to 252). Outside it (zero, subnormal, infinity, NaN, a quotient near overflow or underflow) the driver's own quotient
//! is returned, unchanged: it is as good as the driver's special-value handling and no better. The domain test reads
//! bit patterns, so NaN and the infinities fall outside it without a float compare. Don't let the helper's own `x / y`
//! be rewritten: it is the starting quotient.

use super::{error, sqrt, ComputeError};

/// The scalar helper, and the step it repeats.
const SCALAR: &str = r"
fn principia_div_step(q: f32, x: f32, y: f32) -> f32 {
    let qb = bitcast<u32>(q);
    let xb = bitcast<u32>(x);
    let yb = bitcast<u32>(y);
    let qm = (qb & 0x7fffffu) | 0x800000u;
    let xm = (xb & 0x7fffffu) | 0x800000u;
    let ym = (yb & 0x7fffffu) | 0x800000u;
    let shift = u32(i32(xb >> 23u) - i32(qb >> 23u) - i32(yb >> 23u) + 150);
    let r = bitcast<i32>((xm << shift) - qm * ym);
    let m = i32(ym);
    let up = 2 * r > m;
    let dn = select(-2 * r > m, -4 * r > m, qm == 0x800000u);
    return select(select(q, bitcast<f32>(qb - 1u), dn), bitcast<f32>(qb + 1u), up);
}

fn principia_div(a: f32, b: f32) -> f32 {
    let ab = bitcast<u32>(a) & 0x7fffffffu;
    let bb = bitcast<u32>(b) & 0x7fffffffu;
    let h = a / b;
    let hb = bitcast<u32>(h) & 0x7fffffffu;
    let inside = ab >= 0x00800000u && ab <= 0x7f7fffffu && bb >= 0x00800000u && bb <= 0x7f7fffffu
        && hb >= 0x02000000u && hb <= 0x7e000000u;
    let x = bitcast<f32>(ab);
    let y = bitcast<f32>(bb);
    var q = bitcast<f32>(hb);
    q = principia_div_step(q, x, y);
    q = principia_div_step(q, x, y);
    q = principia_div_step(q, x, y);
    let sign = (bitcast<u32>(a) ^ bitcast<u32>(b)) & 0x80000000u;
    return select(h, bitcast<f32>(bitcast<u32>(q) | sign), inside);
}
";

/// The helpers' name prefix: a function of the module that starts with it is a helper, and is not rewritten.
const PREFIX: &str = "principia_div";

/// The helpers' WGSL: the scalar one, and for each width `n` of 2 to 4 the vector, vector-by-scalar and
/// scalar-by-vector forms, each component by the scalar helper.
fn helpers() -> String {
    let mut out = String::from(SCALAR);
    for n in 2..=4usize {
        let comps = ["x", "y", "z", "w"];
        let call = |lhs_vec: bool, rhs_vec: bool| {
            (0..n)
                .map(|k| {
                    let a = if lhs_vec {
                        format!("a.{}", comps[k])
                    } else {
                        "a".to_owned()
                    };
                    let b = if rhs_vec {
                        format!("b.{}", comps[k])
                    } else {
                        "b".to_owned()
                    };
                    format!("principia_div({a}, {b})")
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let v = format!("vec{n}<f32>");
        out.push_str(&format!(
            "fn principia_div_vv{n}(a: {v}, b: {v}) -> {v} {{ return {v}({}); }}\n",
            call(true, true)
        ));
        out.push_str(&format!(
            "fn principia_div_vs{n}(a: {v}, b: f32) -> {v} {{ return {v}({}); }}\n",
            call(true, false)
        ));
        out.push_str(&format!(
            "fn principia_div_sv{n}(a: f32, b: {v}) -> {v} {{ return {v}({}); }}\n",
            call(false, true)
        ));
    }
    out
}

/// A module with its f32 divisions and square roots replaced, and how many of each were.
#[derive(Debug)]
pub(super) struct Strict {
    pub module: naga::Module,
    pub info: naga::valid::ModuleInfo,
    #[cfg_attr(not(test), allow(dead_code))]
    pub divisions: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub roots: usize,
}

/// Whether `f` is one of the helpers, whose own division and root are the driver's starting values.
fn is_helper(f: &naga::Function) -> bool {
    f.name
        .as_deref()
        .is_some_and(|n| n.starts_with(PREFIX) || n.starts_with(sqrt::PREFIX))
}

/// How an f32 division's operands are shaped: the width of each, 1 for a scalar.
fn float_shape(inner: &naga::TypeInner) -> Option<usize> {
    match *inner {
        naga::TypeInner::Scalar(s) if s.kind == naga::ScalarKind::Float && s.width == 4 => Some(1),
        naga::TypeInner::Vector { size, scalar }
            if scalar.kind == naga::ScalarKind::Float && scalar.width == 4 =>
        {
            Some(size as usize)
        }
        _ => None,
    }
}

/// `wgsl` parsed, its f32 divisions and square roots replaced by calls to the correctly rounded helpers, and
/// validated again.
pub(super) fn strict(wgsl: &str) -> Result<Strict, ComputeError> {
    for prefix in [PREFIX, sqrt::PREFIX] {
        if wgsl.contains(prefix) {
            return Err(error(format!(
                "the module uses the name `{prefix}`, which the correctly rounded arithmetic reserves"
            )));
        }
    }
    // The helpers come first: naga allows a function to call only the ones before it.
    let source = format!("{}{}\n{wgsl}", helpers(), sqrt::helpers());
    let mut module =
        naga::front::wgsl::parse_str(&source).map_err(|e| error(e.emit_to_string(&source)))?;
    let validator = || {
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
    };
    let info = validator()
        .validate(&module)
        .map_err(|e| error(e.emit_to_string(&source)))?;
    let helper = |name: &str| {
        module
            .functions
            .iter()
            .find(|(_, f)| f.name.as_deref() == Some(name))
            .map(|(h, _)| h)
            .ok_or_else(|| error(format!("the helper `{name}` is missing")))
    };
    let mut table = Helpers::new();
    for (lhs, rhs, width) in std::iter::once((false, false, 1))
        .chain((2..=4).flat_map(|n| [(true, true, n), (true, false, n), (false, true, n)]))
    {
        let name = match (width, lhs, rhs) {
            (1, ..) => PREFIX.to_owned(),
            (n, true, true) => format!("{PREFIX}_vv{n}"),
            (n, true, false) => format!("{PREFIX}_vs{n}"),
            (n, false, true) => format!("{PREFIX}_sv{n}"),
            _ => unreachable!("a vector division has a vector operand"),
        };
        table.insert(Op::Divide(lhs, rhs, width), helper(&name)?);
    }
    for width in 1..=4 {
        table.insert(Op::Sqrt(width), helper(&sqrt::helper_name(width))?);
    }
    let (mut divisions, mut roots) = (0, 0);
    let mut count = |n: (usize, usize)| {
        divisions += n.0;
        roots += n.1;
    };
    let handles: Vec<_> = module.functions.iter().map(|(h, _)| h).collect();
    for h in handles {
        if is_helper(&module.functions[h]) {
            continue;
        }
        let mut function = std::mem::take(&mut module.functions[h]);
        count(rewrite_function(&module, &mut function, &info[h], &table));
        module.functions[h] = function;
    }
    for i in 0..module.entry_points.len() {
        let mut function = std::mem::take(&mut module.entry_points[i].function);
        count(rewrite_function(
            &module,
            &mut function,
            info.get_entry_point(i),
            &table,
        ));
        module.entry_points[i].function = function;
    }
    let info = validator().validate(&module).map_err(|e| {
        error(format!(
            "the module with its divisions and square roots replaced: {e:?}"
        ))
    })?;
    Ok(Strict {
        module,
        info,
        divisions,
        roots,
    })
}

/// An operation a helper replaces: a division by whether each operand is a vector and the width, or a square root by
/// the width.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Op {
    Divide(bool, bool, usize),
    Sqrt(usize),
}

type Helpers = std::collections::HashMap<Op, naga::Handle<naga::Function>>;

/// Replaces each f32 division and square root of `function` with a call to the helper of its shape, and returns how
/// many of each.
///
/// The operation's expression becomes the call's result, and the call goes where the operation was evaluated: an
/// `Emit` range is split at it, so every expression before it is emitted before the call, and every expression after
/// it, which may use the result, after.
fn rewrite_function(
    module: &naga::Module,
    function: &mut naga::Function,
    info: &naga::valid::FunctionInfo,
    helpers: &Helpers,
) -> (usize, usize) {
    let mut calls = Calls::new();
    let (mut divisions, mut roots) = (0, 0);
    let shape =
        |e: naga::Handle<naga::Expression>| float_shape(info[e].ty.inner_with(&module.types));
    for (handle, expression) in function.expressions.iter() {
        let (op, arguments) = match *expression {
            naga::Expression::Binary {
                op: naga::BinaryOperator::Divide,
                left,
                right,
            } => {
                let (Some(l), Some(r)) = (shape(left), shape(right)) else {
                    continue;
                };
                (Op::Divide(l > 1, r > 1, l.max(r)), vec![left, right])
            }
            naga::Expression::Math {
                fun: naga::MathFunction::Sqrt,
                arg,
                ..
            } => {
                let Some(n) = shape(arg) else {
                    continue;
                };
                (Op::Sqrt(n), vec![arg])
            }
            _ => continue,
        };
        if let Some(&callee) = helpers.get(&op) {
            match op {
                Op::Divide(..) => divisions += 1,
                Op::Sqrt(_) => roots += 1,
            }
            calls.insert(handle, (callee, arguments));
        }
    }
    for (&handle, &(callee, _)) in &calls {
        function.expressions[handle] = naga::Expression::CallResult(callee);
    }
    let body = std::mem::take(&mut function.body);
    function.body = rewrite_block(body, &calls);
    (divisions, roots)
}

type Calls = std::collections::HashMap<
    naga::Handle<naga::Expression>,
    (
        naga::Handle<naga::Function>,
        Vec<naga::Handle<naga::Expression>>,
    ),
>;

fn rewrite_block(block: naga::Block, calls: &Calls) -> naga::Block {
    let mut out = naga::Block::new();
    for (statement, span) in block.span_into_iter() {
        match statement {
            naga::Statement::Emit(range) => {
                let mut run: Option<(
                    naga::Handle<naga::Expression>,
                    naga::Handle<naga::Expression>,
                )> = None;
                let flush = |out: &mut naga::Block, run: &mut Option<_>| {
                    if let Some((first, last)) = run.take() {
                        out.push(
                            naga::Statement::Emit(naga::Range::new_from_bounds(first, last)),
                            span,
                        );
                    }
                };
                for handle in range {
                    if let Some((callee, arguments)) = calls.get(&handle) {
                        flush(&mut out, &mut run);
                        out.push(
                            naga::Statement::Call {
                                function: *callee,
                                arguments: arguments.clone(),
                                result: Some(handle),
                            },
                            span,
                        );
                    } else {
                        run = Some(match run {
                            Some((first, _)) => (first, handle),
                            None => (handle, handle),
                        });
                    }
                }
                flush(&mut out, &mut run);
            }
            naga::Statement::Block(b) => {
                out.push(naga::Statement::Block(rewrite_block(b, calls)), span)
            }
            naga::Statement::If {
                condition,
                accept,
                reject,
            } => out.push(
                naga::Statement::If {
                    condition,
                    accept: rewrite_block(accept, calls),
                    reject: rewrite_block(reject, calls),
                },
                span,
            ),
            naga::Statement::Switch { selector, cases } => out.push(
                naga::Statement::Switch {
                    selector,
                    cases: cases
                        .into_iter()
                        .map(|mut case| {
                            case.body = rewrite_block(case.body, calls);
                            case
                        })
                        .collect(),
                },
                span,
            ),
            naga::Statement::Loop {
                body,
                continuing,
                break_if,
            } => out.push(
                naga::Statement::Loop {
                    body: rewrite_block(body, calls),
                    continuing: rewrite_block(continuing, calls),
                    break_if,
                },
                span,
            ),
            other => out.push(other, span),
        }
    }
    out
}

/// The module's f32 divisions and square roots that a function other than a helper still evaluates, for a test of
/// the rewrite.
#[cfg(test)]
pub(super) fn float_ops_left(module: &naga::Module) -> (usize, usize) {
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(module)
    .expect("the module validates");
    let count = |f: &naga::Function, fi: &naga::valid::FunctionInfo| {
        let float = |h: naga::Handle<naga::Expression>| {
            float_shape(fi[h].ty.inner_with(&module.types)).is_some()
        };
        f.expressions.iter().fold((0, 0), |(d, r), (h, e)| match e {
            naga::Expression::Binary {
                op: naga::BinaryOperator::Divide,
                ..
            } if float(h) => (d + 1, r),
            naga::Expression::Math {
                fun: naga::MathFunction::Sqrt,
                ..
            } if float(h) => (d, r + 1),
            _ => (d, r),
        })
    };
    let sum = |(a, b): (usize, usize), (c, d): (usize, usize)| (a + c, b + d);
    let functions = module
        .functions
        .iter()
        .filter(|(_, f)| !is_helper(f))
        .map(|(h, f)| count(f, &info[h]))
        .fold((0, 0), sum);
    module
        .entry_points
        .iter()
        .enumerate()
        .map(|(i, e)| count(&e.function, info.get_entry_point(i)))
        .fold(functions, sum)
}
