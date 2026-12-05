//! The tunable link parameters (R-481; dd_generation_root §3.9, "Tunable parameters"): the table's rows and its check
//! (REQ-GEN-037, with R-482 C1's control), each declared range admissible at its ends and interior (REQ-GEN-041, C4),
//! the declarations hashed into the schema version and the active values not (REQ-GEN-042), and the codomain's bounds
//! at the active value (REQ-DEC-048).

use ledger::constants::{Citation, MU_MAX, Q_MAX};
use ledger::gen;
use ledger::gen::links::generate;
use ledger::layout;
use ledger::links::{
    builders, check, check_with, eval, range_values, registered, slots, tunables, Codomain, Expr,
    LinkBuilder, Op, Param, Slot, Tunable, Values, CHART_CONSTANTS,
};
use ledger::payload;
use ledger::version::{canonical, fnv1a64, Hashed};
use validation::negative_control;

/// The table as `(entry, parameter)` pairs, sorted.
fn rows(t: &[Tunable]) -> Vec<(&'static str, &'static str)> {
    let mut v: Vec<_> = t.iter().map(|t| (t.entry, t.param)).collect();
    v.sort_unstable();
    v
}

// ── REQ-GEN-037: the declarations ───────────────────────────────────────────────────────────────────────────────

/// The table lists exactly `mu_max` on `softmax_tanh` and `q_max` on the three momentum links, each default its chart
/// constant's value (5, 2), inside its closed range, each citing REQ-GEN-038; `alpha_min` is in no row.
fn check_declared(t: &[Tunable]) {
    assert_eq!(
        rows(t),
        [
            ("sigmoid_q", "q_max"),
            ("softmax_tanh", "mu_max"),
            ("softsign_q", "q_max"),
            ("tanh_q", "q_max"),
        ],
        "the tunable rows"
    );
    assert!(
        t.iter().all(|t| t.param != "alpha_min"),
        "alpha_min is in a row (R-518)"
    );
    for r in t {
        let want = if r.param == "mu_max" {
            MU_MAX.number()
        } else {
            Q_MAX.number()
        };
        assert_eq!(r.default, want, "`{}`'s default", r.param);
        assert!(
            r.lo <= r.default && r.default <= r.hi,
            "`{}`'s range",
            r.param
        );
        assert_eq!(r.citation, Citation::Calibration("REQ-GEN-038"));
    }
    assert_eq!(
        (MU_MAX.number(), Q_MAX.number()),
        (5.0, 2.0),
        "R-10's defaults"
    );
}

/// `check` refuses `broken`, a line naming `naming`.
fn check_refused(broken: Result<Vec<(ledger::links::Link, Codomain)>, Vec<String>>, naming: &str) {
    match broken {
        Ok(_) => panic!("the registry was not refused, though it should name {naming:?}"),
        Err(lines) => assert!(
            lines.iter().any(|l| l.contains(naming)),
            "the refusal names no {naming:?}: {lines:?}"
        ),
    }
}

/// A complete momentum entry whose forward is `2·q_max·tanh x`, which leaves `[−q_max, q_max]` (R-482 C1).
fn escaping() -> LinkBuilder {
    let tanh_q = *builders().iter().find(|b| b.name == "tanh_q").unwrap();
    let f = tanh_q.forward.unwrap()[0];
    let doubled: &'static [Expr] = Box::leak(Box::new([Expr::Op(
        Op::Mul,
        Box::leak(Box::new([Expr::Num(2.0), f])),
    )]));
    LinkBuilder {
        name: "escaping_q",
        forward: Some(doubled),
        sampling_note: Some("leaves its codomain"),
        ..tanh_q
    }
}

/// The slots with `q0`'s link an entry onto `α`.
fn mismatched_slots() -> Vec<Slot> {
    let mut s = slots().to_vec();
    s[3].default = "sigmoid_alpha";
    s
}

#[test]
fn link_params_declared() {
    check_declared(tunables());
    assert!(check(builders()).is_ok(), "the registry is refused");
    let mut injected = builders().to_vec();
    injected.push(escaping());
    check_refused(
        check(&injected),
        "link `escaping_q`: constraint-preserving fails at f64: its forward leaves codomain `momentum`",
    );
    check_refused(
        check_with(builders(), &mismatched_slots(), tunables()),
        "slot `q0`: its default `sigmoid_alpha` is not an entry onto `momentum`",
    );
}

negative_control!(
    link_params_declared,
    "a table with a row on alpha_min is not the declared table",
    expected = "the tunable rows",
    {
        let mut t = tunables().to_vec();
        t.push(Tunable {
            entry: "sigmoid_alpha",
            param: "alpha_min",
            ..t[0]
        });
        check_declared(&t)
    }
);

negative_control!(
    link_params_declared_c1,
    "the registry without the injection is not refused, so the refusal's arm fails",
    expected = "was not refused",
    check_refused(check(builders()), "link `escaping_q`")
);

/// Each edit of the table and the line `check` refuses it with.
fn table_edits() -> Vec<(&'static str, Vec<Tunable>)> {
    let t = tunables();
    let mu = *t.iter().find(|r| r.param == "mu_max").unwrap();
    let with = |r: Tunable| {
        let mut v = t.to_vec();
        v.push(r);
        v
    };
    let mut changed_default = t.to_vec();
    changed_default[0].default = 4.0;
    let mut reversed = t.to_vec();
    reversed[0].lo = changed_default[0].hi + 1.0;
    let mut infinite = t.to_vec();
    infinite[0].hi = f64::INFINITY;
    let mut below = t.to_vec();
    below[0].lo = f64::NEG_INFINITY;
    vec![
        ("declared twice", with(mu)),
        (
            "`alpha_min` stays fixed",
            with(Tunable {
                entry: "sigmoid_alpha",
                param: "alpha_min",
                default: 0.0,
                ..mu
            }),
        ),
        (
            "names no entry",
            with(Tunable {
                entry: "no_such_link",
                ..mu
            }),
        ),
        (
            "declares no parameter `mu_max`",
            with(Tunable {
                entry: "sigmoid_q",
                ..mu
            }),
        ),
        ("is not the chart constant's value", changed_default),
        ("is not finite with lo ≤ default", reversed),
        ("is not finite with lo ≤ default", infinite),
        ("is not finite with lo ≤ default", below),
    ]
}

#[test]
fn link_params_declared_table_refused() {
    for (naming, t) in table_edits() {
        check_refused(check_with(builders(), &slots(), &t), naming);
    }
    // A range closed onto its default, `[default, default]`, is a range: lo ≤ default ≤ hi holds at both ends.
    let mut point = tunables().to_vec();
    for r in &mut point {
        (r.lo, r.hi) = (r.default, r.default);
    }
    if let Err(lines) = check_with(builders(), &slots(), &point) {
        panic!("a range closed onto its default is refused: {lines:?}");
    }
}

negative_control!(
    link_params_declared_table_refused,
    "the declared table is not refused",
    expected = "was not refused",
    check_refused(
        check_with(builders(), &slots(), tunables()),
        "declared twice"
    )
);

// ── REQ-GEN-041: each range admissible ──────────────────────────────────────────────────────────────────────────

/// Each range's sample: its two ends, then 16 interior values strictly inside, uniform over it; and the check accepts
/// the table, so the three requirements hold at f32 and f64 at every one.
fn check_admissible(t: &[Tunable]) {
    for r in t {
        let v = range_values(r.lo, r.hi);
        assert_eq!(
            v.len(),
            18,
            "`{}`: the ends and 16 interior values",
            r.param
        );
        assert_eq!((v[0], v[1]), (r.lo, r.hi), "`{}`'s ends", r.param);
        assert!(
            v[2..].iter().all(|&x| x > r.lo && x < r.hi),
            "`{}`'s interior",
            r.param
        );
        let lower_half = v[2..].iter().filter(|&&x| x < 0.5 * (r.lo + r.hi)).count();
        assert!(
            (4..=12).contains(&lower_half),
            "`{}`'s interior is not spread",
            r.param
        );
    }
    if let Err(lines) = check_with(builders(), &slots(), t) {
        panic!("a declared range is refused: {lines:?}");
    }
}

#[test]
fn link_range_admissible() {
    check_admissible(tunables());
    // A range widened past a value that breaks a requirement is refused, naming the entry, the parameter, the value
    // and the requirement: μ_max = 0 divides the inverse by 0, and q_max = −1 inverts the momenta's range.
    let mut t = tunables().to_vec();
    t[0].lo = 0.0;
    check_refused(
        check_with(builders(), &slots(), &t),
        "link `softmax_tanh`: with `mu_max` = 0, a conditioned inverse fails",
    );
    let mut t = tunables().to_vec();
    let i = t.iter().position(|r| r.entry == "tanh_q").unwrap();
    t[i].lo = -1.0;
    check_refused(
        check_with(builders(), &slots(), &t),
        "link `tanh_q`: with `q_max` = -1, constraint-preserving fails",
    );
}

negative_control!(
    link_range_admissible,
    "μ_max's range widened to 0 is refused",
    expected = "a declared range is refused",
    {
        let mut t = tunables().to_vec();
        t[0].lo = 0.0;
        check_admissible(&t)
    }
);

// ── REQ-GEN-042: the hash ───────────────────────────────────────────────────────────────────────────────────────

/// The canonical bytes of the ledger with the declarations `t`.
fn bytes(t: &[Tunable]) -> Vec<u8> {
    let ledger = layout();
    let entries = gen::validate(&ledger).expect("the payload ledger validates");
    let structs = payload::structs();
    canonical(&Hashed {
        tunables: t,
        ..Hashed::payload(&ledger.words, &entries, &structs)
    })
    .expect("the ledger is canonicalised")
}

fn version(t: &[Tunable]) -> u64 {
    fnv1a64(&bytes(t))
}

/// The bytes with `t` are those without, the empty block's count replaced by `t`'s block: the entries' and chart
/// constants' bytes are today's, and the declarations follow them, each its entry, name, default, lo and hi.
fn check_block(t: &[Tunable]) {
    let (with, without) = (bytes(t), bytes(&[]));
    let n = without.len() - 4;
    assert_eq!(&without[n..], &[0, 0, 0, 0], "the empty block is not last");
    assert_eq!(
        with[..n],
        without[..n],
        "the bytes before the block changed"
    );
    let mut sorted: Vec<&Tunable> = t.iter().collect();
    sorted.sort_by_key(|r| (r.entry, r.param));
    let mut block = (sorted.len() as u32).to_be_bytes().to_vec();
    let str = |b: &mut Vec<u8>, s: &str| {
        b.extend((s.len() as u32).to_be_bytes());
        b.extend(s.as_bytes());
    };
    for r in sorted {
        str(&mut block, r.entry);
        str(&mut block, r.param);
        for v in [r.default, r.lo, r.hi] {
            block.extend(v.to_bits().to_be_bytes());
        }
    }
    assert_eq!(with[n..], block[..], "the declarations' block");
}

#[test]
fn link_params_hashed() {
    check_block(tunables());
    let base = version(tunables());
    let edits: [fn(&mut Tunable); 3] = [|r| r.default = 4.0, |r| r.lo = 1.5, |r| r.hi = 9.0];
    for edit in edits {
        let mut t = tunables().to_vec();
        edit(&mut t[0]);
        assert_ne!(version(&t), base, "a changed declaration left the version");
    }
    let mut t = tunables().to_vec();
    t[0].citation = Citation::Calibration("REQ-GEN-999");
    assert_eq!(version(&t), base, "a changed citation changed the version");
    let mut t = tunables().to_vec();
    t.reverse();
    assert_eq!(version(&t), base, "the rows' order changed the version");
    // A view's active value is the view's state: the momenta's bounds move with an active `q_max`, the version does
    // not, since nothing the hash reads holds an active value.
    let active = [Param {
        name: "mu_max",
        value: 4.0,
    }];
    assert_eq!(Codomain::Mass.range_with(&active), None);
    assert_eq!(
        version(tunables()),
        base,
        "an active value changed the version"
    );
}

negative_control!(
    link_params_hashed,
    "a declaration that held the active value 4 as its default would change the version",
    expected = "an active value changed the version",
    {
        let base = version(tunables());
        let mut t = tunables().to_vec();
        t[0].default = 4.0;
        assert_eq!(version(&t), base, "an active value changed the version")
    }
);

negative_control!(
    link_params_hashed_block,
    "a block without its defaults is not the declarations' block",
    expected = "the declarations' block",
    {
        let mut t = tunables().to_vec();
        t.truncate(1);
        let with = bytes(&t);
        let without = bytes(&[]);
        let n = without.len() - 4;
        let mut block = 1u32.to_be_bytes().to_vec();
        for s in [t[0].entry, t[0].param] {
            block.extend((s.len() as u32).to_be_bytes());
            block.extend(s.as_bytes());
        }
        for v in [t[0].lo, t[0].hi] {
            block.extend(v.to_bits().to_be_bytes());
        }
        assert_eq!(with[n..], block[..], "the declarations' block")
    }
);

// ── REQ-DEC-048: the codomain's bounds at the active value ──────────────────────────────────────────────────────

/// The momenta's bounds at `q_max` = 1.5, and every other codomain's unchanged by it.
fn check_active_range(active: &[Param]) {
    assert_eq!(
        Codomain::Momentum.range_with(active),
        Some((-1.5, 1.5)),
        "the momenta's bounds"
    );
    for c in Codomain::ALL {
        if c != Codomain::Momentum {
            assert_eq!(c.range_with(active), c.range(), "codomain `{}`", c.name());
        }
    }
    assert_eq!(
        Codomain::Momentum.range(),
        Some((-2.0, 2.0)),
        "the default bounds"
    );
    assert_eq!(
        Codomain::Momentum.range_with(&[]),
        Codomain::Momentum.range()
    );
}

#[test]
fn link_params_active_range() {
    check_active_range(&[Param {
        name: "q_max",
        value: 1.5,
    }]);
}

negative_control!(
    link_params_active_range,
    "the bounds at the default q_max are not those at 1.5",
    expected = "the momenta's bounds",
    check_active_range(&[Param {
        name: "mu_max",
        value: 1.5,
    }])
);

// ── The check's evaluator: each operator as the emitter's code evaluates it ─────────────────────────────────────

fn leak(args: Vec<Expr>) -> &'static [Expr] {
    Vec::leak(args)
}

fn op(o: Op, args: Vec<Expr>) -> Expr {
    Expr::Op(o, leak(args))
}

const X: Expr = Expr::Input(0);
const Y: Expr = Expr::Input(1);

/// Each case: a tree over `(x, y)`, and its value by the host's own functions at f64 and at f32, as the emitter's code
/// computes it (dd_generation_root §3.9's operators; the helpers' forms).
fn cases(x: f64, y: f64) -> Vec<(Expr, f64, f32)> {
    let (xf, yf) = (x as f32, y as f32);
    vec![
        (
            op(Op::Add, vec![X, Y, Expr::Num(2.0)]),
            x + y + 2.0,
            xf + yf + 2.0,
        ),
        (
            op(Op::Mul, vec![X, Y, Expr::Num(3.0)]),
            x * y * 3.0,
            xf * yf * 3.0,
        ),
        (op(Op::Sub, vec![X, Y]), x - y, xf - yf),
        (op(Op::Div, vec![X, Y]), x / y, xf / yf),
        (op(Op::Neg, vec![X]), -x, -xf),
        (op(Op::Exp, vec![X]), libm::exp(x), libm::expf(xf)),
        (op(Op::Log, vec![Y]), libm::log(y), libm::logf(yf)),
        (op(Op::Tanh, vec![X]), libm::tanh(x), libm::tanhf(xf)),
        (
            op(Op::Artanh, vec![Expr::Num(0.3)]),
            libm::atanh(0.3),
            libm::atanhf(0.3f32),
        ),
        (
            op(Op::Sigmoid, vec![X]),
            1.0 / (1.0 + libm::exp(-x)),
            1.0 / (1.0 + libm::expf(-xf)),
        ),
        (
            op(Op::Logit, vec![Expr::Num(0.3)]),
            libm::log(0.3f64 / 0.7),
            libm::logf(0.3f32 / (1.0 - 0.3f32)),
        ),
        (
            op(Op::Softplus, vec![X]),
            x.max(0.0) + libm::log1p(libm::exp(-x.abs())),
            xf.max(0.0) + libm::log1pf(libm::expf(-xf.abs())),
        ),
        (
            op(Op::InvSoftplus, vec![Y]),
            y + libm::log(-libm::expm1(-y)),
            yf + libm::logf(-libm::expm1f(-yf)),
        ),
        (
            op(Op::Sech2, vec![X]),
            1.0 / (libm::cosh(x) * libm::cosh(x)),
            1.0 / (libm::coshf(xf) * libm::coshf(xf)),
        ),
        (
            op(Op::Clamp, vec![X, Y, Expr::Num(5.0)]),
            x.max(y).min(5.0),
            xf.max(yf).min(5.0),
        ),
        (
            op(Op::Clamp, vec![X, Expr::Num(-5.0), Y]),
            x.max(-5.0).min(y),
            xf.max(-5.0).min(yf),
        ),
        (
            Expr::Num(std::f64::consts::PI),
            std::f64::consts::PI,
            f32::from_bits(0x4049_0FDA),
        ),
        (
            Expr::Num(std::f64::consts::FRAC_PI_2),
            std::f64::consts::FRAC_PI_2,
            f32::from_bits(0x3FC9_0FDA),
        ),
        (Expr::Num(0.1), 0.1, 0.1f32),
    ]
}

/// Each case of `cases` at `(x, y)` is its value, bit for bit, at f64 and f32.
fn check_eval(cases: &[(Expr, f64, f32)], x: f64, y: f64) {
    let values = Values {
        declared: &[],
        active: &[],
    };
    for (i, (e, want64, want32)) in cases.iter().enumerate() {
        let got64 = eval::<f64>(e, &[x, y], &values);
        let got32 = eval::<f32>(e, &[x as f32, y as f32], &values);
        assert_eq!(
            got64.to_bits(),
            want64.to_bits(),
            "case {i} at f64: {got64} against {want64}"
        );
        assert_eq!(
            got32.to_bits(),
            want32.to_bits(),
            "case {i} at f32: {got32} against {want32}"
        );
    }
}

/// A parameter reads its active value over its declared one, and NaN where neither holds it; an input past the
/// argument, and an operator missing an argument, read NaN.
fn check_eval_edges() {
    let declared = [Param {
        name: "a",
        value: 2.0,
    }];
    let active = [Param {
        name: "a",
        value: 3.0,
    }];
    let at = |active: &[Param], e: &Expr| {
        eval::<f64>(
            e,
            &[1.0],
            &Values {
                declared: &declared,
                active,
            },
        )
    };
    assert_eq!(at(&active, &Expr::Param("a")), 3.0, "the active value");
    assert_eq!(at(&[], &Expr::Param("a")), 2.0, "the declared value");
    assert_eq!(
        declared[0].value,
        Values {
            declared: &declared,
            active: &[]
        }
        .get("a")
    );
    for e in [
        Expr::Param("b"),
        Expr::Input(1),
        op(Op::Add, vec![]),
        op(Op::Mul, vec![]),
        op(Op::Sub, vec![X]),
    ] {
        assert!(at(&[], &e).is_nan(), "{e:?} is not NaN");
    }
    assert_eq!(at(&[], &op(Op::Add, vec![X])), 1.0, "a one-argument sum");
}

#[test]
fn link_params_eval() {
    for (x, y) in [(0.7, 1.3), (-0.7, 1.3), (6.5, 0.25), (-2.0, -1.0)] {
        check_eval(&cases(x, y), x, y);
    }
    check_eval_edges();
}

negative_control!(
    link_params_eval,
    "a sum given another value is not the evaluator's",
    expected = "case 0 at f64",
    {
        let mut c = cases(0.7, 1.3);
        c[0].1 = 0.7 + 1.3;
        check_eval(&c, 0.7, 1.3)
    }
);

// ── The table by rows, the range check by refusal, the hash by every row ──

/// The chart constant `name`'s value.
fn chart(name: &str) -> f64 {
    CHART_CONSTANTS
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no chart constant `{name}`"))
        .value
}

/// Whether the tree `e` reads `param(name)`.
fn reads(e: &Expr, name: &str) -> bool {
    match e {
        Expr::Param(n) => *n == name,
        Expr::Op(_, args) => args.iter().any(|a| reads(a, name)),
        _ => false,
    }
}

/// Whether the registered entry `entry` declares `name` among its parameters and any of its trees reads it.
fn entry_reads(entry: &str, name: &str) -> bool {
    let (l, _) = registered()
        .iter()
        .find(|(l, _)| l.name == entry)
        .unwrap_or_else(|| panic!("no entry `{entry}`"));
    let declared = l.params.iter().chain(l.clamps).any(|p| p.name == name);
    let read = l
        .forward
        .iter()
        .chain(l.inverse)
        .chain([&l.log_det])
        .any(|t| reads(t, name));
    declared && read
}

// ── The table, its range check, its hash, by rows ──

/// The table `t` is exactly the four rows, each default the chart constant by bits (5, 2), each range
/// finite and closed around it, each parameter declared and read by its entry, no row on `alpha_min`.
fn check_declared_rows(t: &[Tunable]) {
    let mut rows: Vec<(&str, &str)> = t.iter().map(|r| (r.entry, r.param)).collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            ("sigmoid_q", "q_max"),
            ("softmax_tanh", "mu_max"),
            ("softsign_q", "q_max"),
            ("tanh_q", "q_max"),
        ],
        "the tunable table is not the declared table (rows)"
    );
    assert_eq!(chart("mu_max"), 5.0, "the chart's mu_max (rows)");
    assert_eq!(chart("q_max"), 2.0, "the chart's q_max (rows)");
    for r in t {
        assert_eq!(
            r.default.to_bits(),
            chart(r.param).to_bits(),
            "`{}` on `{}`: the default is not the chart constant (rows)",
            r.param,
            r.entry
        );
        assert!(
            r.lo.is_finite() && r.hi.is_finite() && r.lo <= r.default && r.default <= r.hi,
            "`{}` on `{}`: [{}, {}] is not a finite closed range around {} (rows)",
            r.param,
            r.entry,
            r.lo,
            r.hi,
            r.default
        );
        assert!(
            entry_reads(r.entry, r.param),
            "`{}` is not a chart constant `{}` declares and reads (rows)",
            r.param,
            r.entry
        );
    }
    assert!(
        t.iter().all(|r| r.param != "alpha_min"),
        "alpha_min is tunable (rows)"
    );
}

#[test]
fn declared() {
    // alpha_min is a chart constant the α entries declare and read, so its absence from the table is a choice,
    // not an accident of the table's shape.
    assert!(
        entry_reads("sigmoid_alpha", "alpha_min"),
        "sigmoid_alpha does not read alpha_min"
    );
    check_declared_rows(tunables());
}

negative_control!(
    declared,
    "a table whose q_max default on tanh_q is 2.5, not the chart constant, is not the declared table",
    expected = "(rows)",
    {
        let mut t = tunables().to_vec();
        let i = t.iter().position(|r| r.entry == "tanh_q").unwrap();
        t[i].default = 2.5;
        check_declared_rows(&t)
    }
);

/// `exp` with its forward negated: `−eˣ`, which leaves `half_line` everywhere, injected under a new name.
fn negative_exp() -> LinkBuilder {
    let exp = *builders().iter().find(|b| b.name == "exp").unwrap();
    let f = exp.forward.unwrap()[0];
    let negated: &'static [Expr] =
        Box::leak(Box::new([Expr::Op(Op::Neg, Box::leak(Box::new([f])))]));
    LinkBuilder {
        name: "negative_exp_entry",
        forward: Some(negated),
        sampling_note: Some("qa: leaves its codomain"),
        ..exp
    }
}

/// `result` is a refusal with a line naming `naming`.
fn check_refused_naming<T>(result: Result<T, Vec<String>>, naming: &str) {
    match result {
        Ok(_) => panic!("not refused, though a line should name {naming:?} (accepted)"),
        Err(lines) => assert!(
            lines.iter().any(|l| l.contains(naming)),
            "the refusal names no {naming:?}: {lines:?}"
        ),
    }
}

/// C1's arms: the injected entry is refused by `check` and by generation, which writes nothing; the β slot given an
/// α entry is refused naming the slot. The registry `base` must pass.
fn check_c1(base: &[LinkBuilder]) {
    assert!(check(base).is_ok(), "the registry as written is refused");
    assert!(
        generate(base).is_ok(),
        "the registry as written does not generate"
    );
    let mut injected = base.to_vec();
    injected.push(negative_exp());
    check_refused_naming(check(&injected), "negative_exp_entry");
    check_refused_naming(generate(&injected), "negative_exp_entry");
    let mut s: Vec<Slot> = slots().to_vec();
    let beta = s.iter().position(|s| s.name == "beta").unwrap();
    s[beta].default = "sigmoid_alpha";
    check_refused_naming(check_with(base, &s, tunables()), "slot `beta`");
}

#[test]
fn c1_injected_refused() {
    check_c1(builders());
}

negative_control!(
    c1_injected_refused,
    "the injection's refusal arm, run on the registry without the injection, is not refused",
    expected = "(accepted)",
    check_refused_naming(check(builders()), "negative_exp_entry")
);

/// The table with `entry`'s row's range replaced by `[lo, hi]`.
fn widened(entry: &str, lo: f64, hi: f64) -> Vec<Tunable> {
    let mut t = tunables().to_vec();
    let i = t.iter().position(|r| r.entry == entry).unwrap();
    t[i].lo = lo;
    t[i].hi = hi;
    t
}

/// The three requirements on a registered link, one of which a refusal must name.
const REQUIREMENTS: [&str; 3] = ["constraint-preserving", "a conditioned inverse", "C¹"];

/// The value a refusal line of `entry` gives for `param`, if the line is one: the number after "`param` = ".
fn refused_value(line: &str, entry: &str, param: &str) -> Option<f64> {
    if !line.contains(&format!("`{entry}`")) {
        return None;
    }
    let key = format!("`{param}` = ");
    let at = line.find(&key)? + key.len();
    let rest = &line[at..];
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == '+'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// `check_with` refuses `builders` under `t` with a line naming `entry`, `param`, a value `pick` accepts and one of the
/// three requirements.
fn check_range_refused(
    builders: &[LinkBuilder],
    t: &[Tunable],
    entry: &str,
    param: &str,
    pick: impl Fn(f64) -> bool,
) {
    let lines = match check_with(builders, &slots(), t) {
        Ok(_) => panic!("`{param}` on `{entry}`: the range was admitted (admitted)"),
        Err(lines) => lines,
    };
    let named = lines.iter().any(|l| {
        refused_value(l, entry, param).is_some_and(&pick)
            && REQUIREMENTS.iter().any(|r| l.contains(r))
    });
    assert!(
        named,
        "no refusal names `{entry}`, `{param}`, the value and the requirement: {lines:?}"
    );
}

#[test]
fn range_widened_refused() {
    assert!(
        check_with(builders(), &slots(), tunables()).is_ok(),
        "the declared ranges are refused"
    );
    // q_max ≤ 0 and mu_max ≤ 0 (the verify's examples), each the lower end, the upper end kept.
    let q_hi = tunables().iter().find(|r| r.entry == "tanh_q").unwrap().hi;
    let mu_hi = tunables()
        .iter()
        .find(|r| r.entry == "softmax_tanh")
        .unwrap()
        .hi;
    for (entry, param, lo, hi) in [
        ("tanh_q", "q_max", 0.0, q_hi),
        ("sigmoid_q", "q_max", -1.0, q_hi),
        ("softsign_q", "q_max", 0.0, q_hi),
        ("softmax_tanh", "mu_max", 0.0, mu_hi),
    ] {
        check_range_refused(builders(), &widened(entry, lo, hi), entry, param, |v| {
            v <= 0.0
        });
    }
    // Only the upper end breaks: at mu_max = 1000 the forward's exp(±mu_max) overflows, so its masses are no simplex
    // point; the lower end is the declared one.
    let mu_lo = tunables()
        .iter()
        .find(|r| r.entry == "softmax_tanh")
        .unwrap()
        .lo;
    check_range_refused(
        builders(),
        &widened("softmax_tanh", mu_lo, 1000.0),
        "softmax_tanh",
        "mu_max",
        |v| v > mu_hi,
    );
}

negative_control!(
    range_widened_refused,
    "the declared range itself is admitted, so the refusal's arm fails on it",
    expected = "(admitted)",
    check_range_refused(builders(), tunables(), "tanh_q", "q_max", |_| true)
);

/// `tanh_q` with its forward multiplied by `1 + clamp((q_max − a)(b − q_max), 0, 1)`: today's forward wherever `q_max`
/// lies outside `(a, b)`, bit for bit (the factor is exactly 1), and up to twice the bound, past `q_max`, inside it.
fn bulging(a: f64, b: f64) -> Vec<LinkBuilder> {
    let mut v = builders().to_vec();
    let i = v.iter().position(|b| b.name == "tanh_q").unwrap();
    let f = v[i].forward.unwrap()[0];
    let leak = |e: Vec<Expr>| -> &'static [Expr] { Vec::leak(e) };
    let q = Expr::Param("q_max");
    let window = Expr::Op(
        Op::Mul,
        leak(vec![
            Expr::Op(Op::Sub, leak(vec![q, Expr::Num(a)])),
            Expr::Op(Op::Sub, leak(vec![Expr::Num(b), q])),
        ]),
    );
    let factor = Expr::Op(
        Op::Add,
        leak(vec![
            Expr::Num(1.0),
            Expr::Op(
                Op::Clamp,
                leak(vec![window, Expr::Num(0.0), Expr::Num(1.0)]),
            ),
        ]),
    );
    v[i].forward = Some(leak(vec![Expr::Op(Op::Mul, leak(vec![factor, f]))]));
    v
}

#[test]
fn range_interior_sampled() {
    let row = *tunables().iter().find(|r| r.entry == "tanh_q").unwrap();
    // The bulge spans all but a sliver at each end of the declared range: both ends admissible, every interior value
    // a failure, so a check of the ends alone admits it and a check that samples the interior cannot.
    let (a, b) = (
        row.lo + (row.hi - row.lo) / 64.0,
        row.hi - (row.hi - row.lo) / 64.0,
    );
    let ends_only = [
        Tunable {
            lo: row.lo,
            hi: row.lo,
            ..row
        },
        Tunable {
            lo: row.hi,
            hi: row.hi,
            ..row
        },
    ];
    for end in ends_only {
        let mut t = tunables().to_vec();
        let i = t.iter().position(|r| r.entry == "tanh_q").unwrap();
        t[i] = Tunable {
            default: end.lo,
            ..end
        };
        // A one-point range at an end: its default moved there, which the declarations check refuses as no chart
        // constant, so only that line may appear, no requirement's.
        if let Err(lines) = check_with(&bulging(a, b), &slots(), &t) {
            assert!(
                lines
                    .iter()
                    .all(|l| !REQUIREMENTS.iter().any(|r| l.contains(r))),
                "the bulge breaks a requirement at the end {}: {lines:?}",
                end.lo
            );
        }
    }
    check_range_refused(&bulging(a, b), tunables(), "tanh_q", "q_max", |v| {
        v > row.lo && v < row.hi
    });
}

negative_control!(
    range_interior_sampled,
    "a bulge outside the declared range is admitted, so the interior arm can fail",
    expected = "(admitted)",
    {
        let row = *tunables().iter().find(|r| r.entry == "tanh_q").unwrap();
        check_range_refused(
            &bulging(row.hi + 1.0, row.hi + 2.0),
            tunables(),
            "tanh_q",
            "q_max",
            |_| true,
        )
    }
);

/// An edit of one declaration.
type Edit = fn(&mut Tunable);

/// Each row's default (through `default_edit`), lo and hi moves the version, and its citation does not.
fn check_hash(default_edit: Edit) {
    let base = fnv1a64(&bytes(tunables()));
    for i in 0..tunables().len() {
        let edits: [(&str, Edit); 3] = [
            ("default", default_edit),
            ("lo", |r| r.lo = r.lo * 0.5 + r.default * 0.5),
            ("hi", |r| r.hi = r.hi * 0.5 + r.default * 0.5),
        ];
        for (what, edit) in edits {
            let mut t = tunables().to_vec();
            edit(&mut t[i]);
            assert_ne!(
                fnv1a64(&bytes(&t)),
                base,
                "row {i}'s {what} changed and the version did not (hash)"
            );
        }
        let mut t = tunables().to_vec();
        t[i].citation = Citation::Calibration("REQ-QA-000");
        assert_eq!(
            fnv1a64(&bytes(&t)),
            base,
            "row {i}'s citation changed the version (hash)"
        );
    }
}

#[test]
fn hash() {
    check_hash(|r| r.default = r.default * 0.5 + r.lo * 0.5);
    // An active value is the view's state and no input of the hash: evaluating the codomain's bounds at an active
    // mu_max = 4 and q_max = 1.5 leaves the version the ledger's.
    let base = fnv1a64(&bytes(tunables()));
    let active = [
        Param {
            name: "mu_max",
            value: 4.0,
        },
        Param {
            name: "q_max",
            value: 1.5,
        },
    ];
    let _ = Codomain::Momentum.range_with(&active);
    assert_eq!(
        fnv1a64(&bytes(tunables())),
        base,
        "an active value moved the version"
    );
}

negative_control!(
    hash,
    "an edit that leaves a row's default alone does not move the version",
    expected = "(hash)",
    check_hash(|_| {})
);

fn check_range_with(q: f64) {
    let active = [Param {
        name: "q_max",
        value: q,
    }];
    assert_eq!(
        Codomain::Momentum.range_with(&active),
        Some((-1.5, 1.5)),
        "the momenta's bounds at the active q_max (active)"
    );
    for c in [
        Codomain::Alpha,
        Codomain::Beta,
        Codomain::Mass,
        Codomain::HalfLine,
        Codomain::RealLine,
    ] {
        assert_eq!(
            c.range_with(&active),
            c.range(),
            "{c:?}'s bounds moved with q_max"
        );
    }
    assert_eq!(
        Codomain::Momentum.range(),
        Some((-chart("q_max"), chart("q_max"))),
        "the momenta's bounds at the default"
    );
}

#[test]
fn range_with_active() {
    check_range_with(1.5);
}

negative_control!(
    range_with_active,
    "at the default q_max the bounds are not ±1.5",
    expected = "(active)",
    check_range_with(2.0)
);
