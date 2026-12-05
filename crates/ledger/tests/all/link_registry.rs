//! The link registry (`ledger::links`; dd_generation_root §3.9; chart_decoder_contract Part 2.5):
//! - `link_registry_complete_*`: the registry generates and enumerates §3.9's six rows and its R-72 rows, each entry
//!   with forward, inverse, log-det, ε clamps and sampling note; deleting any member of any entry, or any entry, fails
//!   generation, naming it; a malformed entry is refused; each block holds two links whose sampling notes differ; the
//!   checked-in generated files are the generator's (REQ-CHART-032, REQ-GEN-014, REQ-GEN-015, REQ-GEN-026).
//! - `link_codomain_compat_*`: a link whose codomain is not the block control's is refused; each default resolves to
//!   the named entry (REQ-GEN-013).
//! - `link_registry_chart_constants`: the registry's chart constants are REQ-DEC-009's values, register entries.
//! - `link_registry_emitted_*`: the generator driver runs the registry's emitter and refuses a registry with problems;
//!   the emitted literals, doc lines and codomain bounds are the registry's.
//! - `link_f32_pi_toward_zero`: the f32 literals of π/2 and π are emitted rounded toward zero, below their exact
//!   values, and the f64 ones are the nearest values (R-417; REQ-GEN-034).

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use ledger::constants::{Admissibility, Value, REGISTER};
use ledger::gen::links::{generate, refused, LINKS_PATH};
use ledger::links::{
    builders, check, registered, registry, rows, select, select_from, slots, Codomain, Constraint,
    Expr, Link, LinkBuilder, Op, Param, Slot, CHART_CONSTANTS, ONE_LINK,
};
use validation::negative_control;

/// The registry's builders, owned, to edit.
fn owned() -> Vec<LinkBuilder> {
    builders().to_vec()
}

/// `builders` with the entry `name` edited by `edit`.
fn edited(name: &str, edit: impl Fn(&mut LinkBuilder)) -> Vec<LinkBuilder> {
    let mut b = owned();
    edit(b.iter_mut().find(|e| e.name == name).expect("the entry"));
    b
}

// ── Complete ────────────────────────────────────────────────────────────────────────────────────────────────────

/// `builders` generates, and holds every entry of each of §3.9's rows, each with all five members.
fn check_complete(builders: &[LinkBuilder]) {
    let files = generate(builders);
    assert!(
        files.is_ok(),
        "the registry does not generate: {:?}",
        files.err()
    );
    for (row, names) in rows() {
        for name in names {
            let b = builders.iter().find(|b| b.name == *name);
            let whole = b.is_some_and(|b| {
                b.codomain.is_some()
                    && b.forward.is_some_and(|f| !f.is_empty())
                    && b.inverse.is_some_and(|i| !i.is_empty())
                    && b.log_det.is_some()
                    && b.clamps.is_some()
                    && b.sampling_note.is_some_and(|n| !n.is_empty())
            });
            assert!(whole, "§3.9's row \"{row}\" lacks a whole entry `{name}`");
        }
    }
}

#[test]
fn link_registry_complete_six_rows() {
    let labels: Vec<&str> = rows().iter().map(|r| r.0).collect();
    for (i, prefix) in [
        "Simplex Δ²: softmax",
        "Bounded (a,b)",
        "Bounded alt",
        "Positive",
        "Symmetric",
        "Unbounded",
    ]
    .iter()
    .enumerate()
    {
        assert!(labels[i].starts_with(prefix), "row {i} is not §3.9's");
    }
    check_complete(builders());
}

negative_control!(
    link_registry_complete_six_rows,
    "a registry without the symmetric row's c·tanh must not generate",
    expected = "the registry does not generate",
    check_complete(
        &owned()
            .into_iter()
            .filter(|b| b.name != "tanh_q")
            .collect::<Vec<_>>()
    )
);

/// Generating `builders` is refused with a line containing `naming`.
fn check_refused(builders: &[LinkBuilder], naming: &str) {
    match generate(builders) {
        Ok(_) => panic!("generation was not refused, though it should name {naming:?}"),
        Err(lines) => assert!(
            lines.iter().any(|l| l.contains(naming)),
            "generation was refused, but no line names {naming:?}: {lines:?}"
        ),
    }
}

/// An edit of an entry.
type Edit = fn(&mut LinkBuilder);

/// Each member's deletion, by its name in the refusal.
fn deletions() -> Vec<(&'static str, Edit)> {
    vec![
        ("codomain", |b| b.codomain = None),
        ("forward", |b| b.forward = None),
        ("inverse", |b| b.inverse = None),
        ("log-det", |b| b.log_det = None),
        ("ε clamps", |b| b.clamps = None),
        ("sampling note", |b| b.sampling_note = None),
        ("sampling note", |b| b.sampling_note = Some("  ")),
    ]
}

#[test]
fn link_registry_complete_deleting_a_member_fails_generation() {
    for b in builders() {
        for (member, delete) in deletions() {
            let naming = format!("link `{}` has no {member}", b.name);
            check_refused(&edited(b.name, delete), &naming);
        }
    }
}

negative_control!(
    link_registry_complete_deleting_a_member_fails_generation,
    "the whole registry generates, so it must fail the refusal check",
    expected = "generation was not refused",
    check_refused(&owned(), "has no forward")
);

#[test]
fn link_registry_complete_deleting_an_entry_fails_generation() {
    for b in builders() {
        let without: Vec<LinkBuilder> = owned().into_iter().filter(|e| e.name != b.name).collect();
        check_refused(&without, &format!("`{}`", b.name));
    }
}

negative_control!(
    link_registry_complete_deleting_an_entry_fails_generation,
    "a registry with every entry generates, so it must fail the refusal check",
    expected = "generation was not refused",
    check_refused(&owned(), "`exp`")
);

/// A malformed edit of an entry, and the problem its refusal names.
type Malformed = (&'static str, Edit, &'static str);

const X0: Expr = Expr::Input(0);
const X1: Expr = Expr::Input(1);
const X3: Expr = Expr::Input(3);

/// Edits each check of an entry refuses.
fn malformed() -> Vec<Malformed> {
    vec![
        (
            "sigmoid_alpha",
            |b| b.forward = Some(&[X0, X0]),
            "its forward has 2 trees, codomain `alpha` needs 1",
        ),
        (
            "softmax_tanh",
            |b| b.inverse = Some(&[X0]),
            "its inverse has 1 trees, codomain `mass` needs 2",
        ),
        (
            "sigmoid_alpha",
            |b| b.forward = Some(&[X1]),
            "its forward reads input(1) of an argument of 1 components",
        ),
        (
            "softmax_tanh",
            |b| b.inverse = Some(&[X3, X0]),
            "its inverse reads input(3) of an argument of 3 components",
        ),
        (
            "softmax_tanh",
            |b| b.log_det = Some(Expr::Input(2)),
            "its log-det reads input(2) of an argument of 2 components",
        ),
        (
            "exp",
            |b| {
                b.params = &[Param {
                    name: "mu_max",
                    value: 4.0,
                }]
            },
            "declares `mu_max` = 4, not the chart constant",
        ),
        (
            "exp",
            |b| {
                b.params = &[Param {
                    name: "mu_max",
                    value: 5.0,
                }]
            },
            "declares `mu_max`, which none of its trees reads",
        ),
        (
            "identity",
            |b| b.log_det = Some(Expr::Param("q_max")),
            "reads `q_max`, which is not among its ε clamps or parameters",
        ),
        (
            "tanh_q",
            |b| b.name = "sigmoid_q",
            "two link registry entries are named `sigmoid_q`",
        ),
        (
            "sigmoid_q",
            |b| b.codomain = Some(Codomain::Alpha),
            "slot `q0`: its default `sigmoid_q` is not an entry onto `momentum`",
        ),
    ]
}

#[test]
fn link_registry_complete_refuses_malformed_entries() {
    for (name, edit, naming) in malformed() {
        check_refused(&edited(name, edit), naming);
    }
    // Momentum's three links with one sampling note.
    let mut b = owned();
    for e in b
        .iter_mut()
        .filter(|e| e.codomain == Some(Codomain::Momentum))
    {
        e.sampling_note = Some("as bounded");
    }
    check_refused(
        &b,
        "codomain `momentum` has fewer than two links whose sampling notes differ",
    );
}

negative_control!(
    link_registry_complete_refuses_malformed_entries,
    "a well-formed entry generates, so it must fail the refusal check",
    expected = "generation was not refused",
    check_refused(&edited("exp", |_| {}), "declares")
);

/// `builders` passes the registry's checks.
fn check_accepted(builders: &[LinkBuilder]) {
    assert!(
        check(builders).is_ok(),
        "an entry reading only its last input was refused: {:?}",
        check(builders).err()
    );
}

/// The edge-reaching simplex link with its log-det also reading `input(1)`, the last of its two controls. It declares
/// no tunable parameter, so the check tests its forward's codomain alone, not the log-det against the forward (R-481
/// G3), which the added term would break.
fn reading_last(i: u32) -> Vec<LinkBuilder> {
    edited("stick_breaking", |b| {
        let ld = b.log_det.expect("a log-det");
        b.log_det = Some(Expr::Op(Op::Add, Vec::leak(vec![ld, Expr::Input(i)])));
    })
}

#[test]
fn link_registry_complete_accepts_the_last_input() {
    check_accepted(&reading_last(1));
}

negative_control!(
    link_registry_complete_accepts_the_last_input,
    "a log-det reading input(2) of two controls must fail the acceptance check",
    expected = "an entry reading only its last input was refused",
    check_accepted(&reading_last(2))
);

/// Each slot's codomain holds at least two links whose sampling notes differ (REQ-GEN-014), in `registered`, but for
/// the codomains of `ONE_LINK`, `β`'s, which hold one (R-919 Q1 (c); R-519).
fn check_two_notes(registered: &[(Link, Codomain)]) {
    for slot in slots() {
        if ONE_LINK.contains(&slot.codomain) {
            let n = registered
                .iter()
                .filter(|(_, c)| *c == slot.codomain)
                .count();
            assert_eq!(
                n, 1,
                "block control `{}` has {n} links, not its one",
                slot.name
            );
            continue;
        }
        let mut notes: Vec<&str> = registered
            .iter()
            .filter(|(_, c)| *c == slot.codomain)
            .map(|(l, _)| l.sampling_note)
            .collect();
        notes.sort_unstable();
        notes.dedup();
        assert!(
            notes.len() >= 2,
            "block control `{}` has {} distinct sampling notes, not two (REQ-GEN-014)",
            slot.name,
            notes.len()
        );
    }
}

#[test]
fn link_registry_complete_two_notes_per_block() {
    check_two_notes(&check(builders()).expect("the registry checks"));
}

negative_control!(
    link_registry_complete_two_notes_per_block,
    "the defaults alone are one link per block",
    expected = "distinct sampling notes, not two",
    {
        let registered = check(builders()).expect("the registry checks");
        let defaults: Vec<(Link, Codomain)> = registered
            .into_iter()
            .filter(|(l, _)| slots().iter().any(|s| s.default == l.name))
            .collect();
        check_two_notes(&defaults)
    }
);

mod beta_one_link {
    use super::*;
    negative_control!(
        link_registry_complete_two_notes_per_block,
        "a second link onto β's codomain, which takes one, must fail",
        expected = "links, not its one",
        {
            let mut registered = check(builders()).expect("the registry checks");
            let (mut second, c) = *registered
                .iter()
                .find(|(_, c)| *c == Codomain::Beta)
                .expect("β's link");
            second.name = "second_beta";
            registered.push((second, c));
            check_two_notes(&registered)
        }
    );
}

/// The registry's generated files, by path.
fn generated() -> Vec<(String, String)> {
    generate(builders())
        .expect("the registry generates")
        .into_iter()
        .map(|g| (g.path.display().to_string(), g.contents))
        .collect()
}

// ── Codomain compatibility ──────────────────────────────────────────────────────────────────────────────────────

/// `select` refuses every link whose codomain is not the slot's, and accepts every one whose codomain is, naming the
/// constraints in its refusal; a name the registry lacks is refused.
fn check_compat(select: impl Fn(&Slot, &str) -> Result<&'static Link, String>) {
    let registered = check(builders()).expect("the registry checks");
    for slot in slots() {
        for (l, c) in &registered {
            match (select(&slot, l.name), *c == slot.codomain) {
                (Ok(got), true) => assert_eq!(got.name, l.name, "the wrong link was selected"),
                (Err(e), false) => assert!(
                    e.contains(slot.codomain.constraint().spelling())
                        && e.contains(l.constraint.spelling()),
                    "the refusal does not name the constraints: {e}"
                ),
                (Ok(_), false) => panic!(
                    "`{}` onto `{}` was not rejected for slot `{}` onto `{}`",
                    l.name,
                    c.name(),
                    slot.name,
                    slot.codomain.name()
                ),
                (Err(e), true) => panic!("`{}` was refused for slot `{}`: {e}", l.name, slot.name),
            }
        }
        assert!(
            select(&slot, "no_such_link").is_err(),
            "a link the registry lacks was not rejected"
        );
    }
}

#[test]
fn link_codomain_compat_rejects_a_mismatched_link() {
    check_compat(select);
    let alpha = slots()[1];
    let e = select(&alpha, "softplus").expect_err("a positive link onto α");
    assert!(
        e.contains("slot `alpha` takes a bounded link onto `alpha`; `softplus` is a positive link"),
        "{e}"
    );
    assert!(
        select(&alpha, "sigmoid_beta").is_err(),
        "a link the registry does not hold was selected for α"
    );
}

negative_control!(
    link_codomain_compat_rejects_a_mismatched_link,
    "a selection by name alone must fail the compatibility check",
    expected = "was not rejected",
    check_compat(|_, name| ledger::links::registry()
        .iter()
        .find(|l| l.name == name)
        .ok_or_else(|| "absent".to_owned()))
);

/// Each slot's default is dd_decoder §3's, and selecting it by name gives that entry.
fn check_defaults(slots: &[Slot]) {
    for slot in slots {
        let want = match slot.block {
            "mass" => "softmax_tanh",
            "config" => ["sigmoid_alpha", "periodic_beta"][slot.z as usize],
            _ => "sigmoid_q",
        };
        assert_eq!(
            slot.default, want,
            "slot `{}`'s default is not dd_decoder §3's",
            slot.name
        );
        let got = select(slot, slot.default).expect("the default is selectable");
        assert_eq!(got.name, want, "the default does not resolve by name");
    }
}

#[test]
fn link_codomain_compat_defaults_resolve_by_name() {
    let s = slots();
    let blocks: Vec<(&str, &str, u32)> = s.iter().map(|s| (s.name, s.block, s.z)).collect();
    assert_eq!(
        blocks,
        [
            ("mass", "mass", 6),
            ("alpha", "config", 0),
            ("beta", "config", 1),
            ("q0", "momentum", 2),
            ("q1", "momentum", 3),
            ("q2", "momentum", 4),
            ("q3", "momentum", 5),
        ],
        "the slots are not chart_decoder Part 2's controls in decode order"
    );
    check_defaults(&s);
    let registered = check(builders()).expect("the registry checks");
    assert!(
        select_from(&registered[1..], &s[0], "softmax_tanh").is_err(),
        "a default absent from the registry resolved"
    );
}

negative_control!(
    link_codomain_compat_defaults_resolve_by_name,
    "a config default of tanh is not dd_decoder §3's sigmoid",
    expected = "default is not dd_decoder §3's",
    {
        let mut s = slots();
        s[1].default = "tanh_alpha";
        check_defaults(&s)
    }
);

// ── The chart constants ─────────────────────────────────────────────────────────────────────────────────────────

/// `chart` is REQ-DEC-009's constants, each a register entry of its value, in canonical units: exact, but for `ε_M01`,
/// the M01_TINY threshold, which is a threshold set in a measured gap (REQ-DEC-039's provisional proposal); and
/// `tanh_sat`, the `tanh` operator's argument bound (REQ-DEC-047's provisional proposal), exact.
fn check_chart_constants(chart: &[Param]) {
    let want = [
        ("mu_max", 5.0),
        ("q_max", 2.0),
        ("alpha_min", 0.0),
        ("eps_mu", 1e-6),
        ("eps_z", 1e-6),
        ("eps_q", 1e-6),
        ("delta_lambda", 1e-12),
        ("eps_w", 1e-10),
        ("eps_m01", 1e-5),
        ("tanh_sat", 20.0),
    ];
    let got: Vec<(&str, f64)> = chart.iter().map(|p| (p.name, p.value)).collect();
    assert_eq!(got, want, "the chart constants are not REQ-DEC-009's");
    for p in chart {
        let k = REGISTER
            .iter()
            .find(|k| k.name == p.name)
            .unwrap_or_else(|| panic!("`{}` is not a register entry", p.name));
        let want = if p.name == "eps_m01" {
            Value::Threshold(p.value)
        } else {
            Value::Exact(p.value)
        };
        assert_eq!(k.value, Some(want), "`{}`", p.name);
        assert_eq!(k.class, Some(Admissibility::CanonicalUnits), "`{}`", p.name);
    }
}

#[test]
fn link_registry_chart_constants() {
    check_chart_constants(CHART_CONSTANTS);
}

negative_control!(
    link_registry_chart_constants,
    "μ_max = 4 must fail the check",
    expected = "the chart constants are not REQ-DEC-009's",
    {
        let mut c = CHART_CONSTANTS.to_vec();
        c[0].value = 4.0;
        check_chart_constants(&c)
    }
);

// ── What is emitted ─────────────────────────────────────────────────────────────────────────────────────────────

/// The driver's files (`ledger::gen::generate` over `EMITTERS`, as `cargo xtask codegen` runs it) include `files`.
fn check_driver_emits(files: &[(String, String)]) {
    let all = ledger::gen::generate(&ledger::layout(), ledger::gen::EMITTERS)
        .expect("the ledger generates");
    for (path, contents) in files {
        assert!(
            all.iter()
                .any(|g| g.path.display().to_string() == *path && g.contents == *contents),
            "the driver does not emit the registry's {path}"
        );
    }
}

#[test]
fn link_registry_emitted_by_the_driver() {
    check_driver_emits(&generated());
}

negative_control!(
    link_registry_emitted_by_the_driver,
    "a registry with another sampling note is not what the driver emits",
    expected = "the driver does not emit",
    check_driver_emits(
        &generate(&edited("exp", |b| b.sampling_note = Some("heavy-tailed")))
            .expect("the edited registry generates")
            .into_iter()
            .map(|g| (g.path.display().to_string(), g.contents))
            .collect::<Vec<_>>()
    )
);

/// `refused` is empty for the registry and names the problem of `broken`.
fn check_refused_lines(broken: &[LinkBuilder], naming: &str) {
    assert!(
        refused(builders()).is_empty(),
        "the registry itself is refused"
    );
    assert!(
        refused(broken).iter().any(|l| l.contains(naming)),
        "the broken registry's refusal does not name {naming:?}"
    );
}

#[test]
fn link_registry_emitted_refuses_a_broken_registry() {
    check_refused_lines(
        &edited("exp", |b| b.forward = None),
        "link `exp` has no forward",
    );
}

negative_control!(
    link_registry_emitted_refuses_a_broken_registry,
    "a whole registry has no problem to name",
    expected = "does not name",
    check_refused_lines(&owned(), "link `exp` has no forward")
);

/// The generated links file of `builders`.
fn links_rs(builders: &[LinkBuilder]) -> String {
    generate(builders)
        .expect("the registry generates")
        .into_iter()
        .find(|g| g.path.display().to_string() == LINKS_PATH)
        .expect("the links file")
        .contents
}

/// A literal is emitted at each float type as the shortest that reads back at that type: ⅓ is `0.33333334` in the
/// `f32` impl of `Literals` and `0.3333333333333333` in the `f64` one.
fn check_literals(text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let has = |ty: &str, lit: &str| {
        lines.iter().any(|l| {
            let l = l.trim();
            l.starts_with("const LIT_") && l.ends_with(&format!(": {ty} = {lit};"))
        })
    };
    assert!(
        has("f32", "0.33333334") && has("f64", "0.3333333333333333"),
        "⅓ is not emitted at both f32 and f64"
    );
}

#[test]
fn link_registry_emitted_literals_per_float_type() {
    check_literals(&links_rs(&edited("identity", |b| {
        b.log_det = Some(Expr::Num(1.0 / 3.0))
    })));
}

negative_control!(
    link_registry_emitted_literals_per_float_type,
    "the registry as it is has no ⅓",
    expected = "is not emitted at both",
    check_literals(&links_rs(builders()))
);

/// The right-hand side of `const LIT_i: {ty} = …;` in `text`, for the literal whose doc is `` `num({v:?})` ``.
fn emitted(text: &str, v: f64, ty: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let doc = format!("/// `num({v:?})`.");
    let at = lines
        .iter()
        .position(|l| *l == doc)
        .unwrap_or_else(|| panic!("no literal num({v:?})"));
    let name = lines[at + 1]
        .strip_prefix("const ")
        .and_then(|l| l.strip_suffix(": Self;"))
        .expect("the literal's declaration follows its doc");
    let head = format!("const {name}: {ty} = ");
    lines
        .iter()
        .find_map(|l| l.strip_prefix(&head)?.strip_suffix(';'))
        .unwrap_or_else(|| panic!("no {ty} value of {name}"))
        .to_string()
}

/// The f32 value of the emitted expression `e`: `f32::from_bits(0x…)` or `core::f32::consts`'s π or π/2.
fn f32_of(e: &str) -> f32 {
    if let Some(hex) = e
        .strip_prefix("f32::from_bits(0x")
        .and_then(|h| h.strip_suffix(')'))
    {
        return f32::from_bits(u32::from_str_radix(&hex.replace('_', ""), 16).expect("hex bits"));
    }
    match e {
        "core::f32::consts::PI" => std::f32::consts::PI,
        "core::f32::consts::FRAC_PI_2" => std::f32::consts::FRAC_PI_2,
        _ => panic!("not an f32 image of π or π/2: {e}"),
    }
}

/// The right-hand side of `const PI_IMAGE: {ty} = …;` in `text`: π's image, which no tree holds.
fn pi_image(text: &str, ty: &str) -> String {
    let head = format!("const PI_IMAGE: {ty} = ");
    text.lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix(&head)?.strip_suffix(';'))
        .unwrap_or_else(|| panic!("no {ty} value of PI_IMAGE"))
        .to_string()
}

/// R-417: in `text`, the f32 literals of π/2 and π are `fl↓(π/2)` (bits `0x3FC9_0FDA`) and `fl↓(π)` (`0x4049_0FDA`),
/// each below its exact value (checked below the f64 nearest value, which itself lies below the exact one), and the
/// f64 literals are the nearest values, `core::f64::consts`'s.
fn check_pi_toward_zero(text: &str) {
    use std::f64::consts::{FRAC_PI_2, PI};
    for (v, name, bits) in [
        (FRAC_PI_2, "FRAC_PI_2", 0x3FC9_0FDA_u32),
        (PI, "PI", 0x4049_0FDA),
    ] {
        let (at32, at64) = if name == "PI" {
            (pi_image(text, "f32"), pi_image(text, "f64"))
        } else {
            (emitted(text, v, "f32"), emitted(text, v, "f64"))
        };
        let x = f32_of(&at32);
        assert!(
            x.to_bits() == bits && (x as f64) < v,
            "the f32 literal of {name} has bits {:#010X}, not fl↓({name}) = {bits:#010X} below it (R-417)",
            x.to_bits()
        );
        assert_eq!(
            at64,
            format!("core::f64::consts::{name}"),
            "the f64 literal of {name} is not the nearest value"
        );
    }
}

#[test]
fn link_f32_pi_toward_zero() {
    check_pi_toward_zero(&links_rs(builders()));
}

negative_control!(
    link_f32_pi_toward_zero,
    "the round-to-nearest f32 images of π/2 and π lie above them and must fail",
    expected = "not fl↓(FRAC_PI_2)",
    check_pi_toward_zero(
        &links_rs(builders())
            .replace(
                "f32::from_bits(0x3FC9_0FDA)",
                "core::f32::consts::FRAC_PI_2"
            )
            .replace("f32::from_bits(0x4049_0FDA)", "core::f32::consts::PI")
    )
);

/// `identity`'s doc, with a sampling note of `n` columns, ending in a full stop, and whether the generated file holds
/// it on one line.
fn note_on_one_line(n: usize) -> bool {
    let head = "/// `identity`, onto `real_line` (unbounded). Sampling:";
    let note: &'static str = Box::leak("n".repeat(n - 1).into_boxed_str());
    let text = links_rs(&edited("identity", |b| b.sampling_note = Some(note)));
    text.lines().any(|l| l == format!("{head} {note}."))
}

/// Doc lines run to 100 columns and break past them.
fn check_doc_width(fits: usize, breaks: usize) {
    let head = "/// `identity`, onto `real_line` (unbounded). Sampling:"
        .chars()
        .count();
    assert!(
        note_on_one_line(fits - head - 1),
        "a doc line of {fits} columns was broken"
    );
    assert!(
        !note_on_one_line(breaks - head - 1),
        "a doc line of {breaks} columns was not broken"
    );
}

#[test]
fn link_registry_emitted_doc_lines_run_to_100_columns() {
    check_doc_width(100, 101);
}

negative_control!(
    link_registry_emitted_doc_lines_run_to_100_columns,
    "a doc line of 101 columns must be broken",
    expected = "was broken",
    check_doc_width(101, 102)
);

/// An entry whose name is longer than a doc line keeps it on the doc's first line, after `///`, with no empty line.
fn check_long_name(name: &'static str) {
    let mut b = owned();
    let mut long = *b.iter().find(|e| e.name == "identity").expect("identity");
    long.name = name;
    b.push(long);
    let text = links_rs(&b);
    assert!(
        text.contains(&format!("\n/// `{name}`,")),
        "the long name is not on the doc's first line"
    );
    assert!(
        !text.contains(&format!("///\n/// `{name}`,")),
        "an empty doc line precedes the long name"
    );
}

#[test]
fn link_registry_emitted_doc_lines_keep_a_long_first_word() {
    check_long_name(Box::leak("x".repeat(120).into_boxed_str()));
}

negative_control!(
    link_registry_emitted_doc_lines_keep_a_long_first_word,
    "an entry absent from the file is not on its first line",
    expected = "is not on the doc's first line",
    {
        let text = links_rs(builders());
        assert!(
            text.contains("\n/// `no_such_link`,"),
            "the long name is not on the doc's first line"
        )
    }
);

/// Each codomain's bounds at the chart constants `alpha_min` = 0.25 and `q_max` = 3, so that no bound reads one as 0.
fn check_ranges(range: impl Fn(Codomain) -> Option<(f64, f64)>) {
    use std::f64::consts::FRAC_PI_2;
    let want = [
        (Codomain::Mass, None),
        (Codomain::Alpha, Some((0.25, FRAC_PI_2 - 0.25))),
        // `β` on the circle, no bounds on the line.
        (Codomain::Beta, None),
        (Codomain::Momentum, Some((-3.0, 3.0))),
        (Codomain::HalfLine, None),
        (Codomain::RealLine, None),
    ];
    for (c, r) in want {
        assert_eq!(range(c), r, "codomain `{}`'s bounds", c.name());
    }
}

#[test]
fn link_registry_emitted_codomain_bounds() {
    check_ranges(|c| c.range_at(0.25, 3.0));
    assert_eq!(
        Codomain::Alpha.range(),
        Codomain::Alpha.range_at(0.0, 2.0),
        "α's bounds are not at the chart constants"
    );
    assert_eq!(
        Codomain::Momentum.range(),
        Some((-2.0, 2.0)),
        "the momenta's bounds are not at q_max"
    );
}

negative_control!(
    link_registry_emitted_codomain_bounds,
    "α's bounds at α_min = 0 are not those at 0.25",
    expected = "codomain `alpha`'s bounds",
    check_ranges(|c| c.range_at(0.0, 3.0))
);

// ── The docs' values ────────────────────────────────────────────────────────────────────────────────────

/// The chart constants by §3.9's names; `eps_m01` at its provisional proposal (dd_decoder §3.1).
const CHART: [(&str, f64); 10] = [
    ("mu_max", 5.0),
    ("q_max", 2.0),
    ("alpha_min", 0.0),
    ("eps_mu", 1e-6),
    ("eps_z", 1e-6),
    ("eps_q", 1e-6),
    ("delta_lambda", 1e-12),
    ("eps_w", 1e-10),
    ("eps_m01", 1e-5),
    ("tanh_sat", 20.0),
];

fn chart(name: &str) -> f64 {
    CHART
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| *v)
        .unwrap_or_else(|| panic!("`{name}` is not a chart constant"))
}

// ── §3.9's node semantics ───────────────────────────────────────────────────────────────────────────────────────

/// §3.9's arity of each operator: `None` for "two or more".
fn arity(op: Op) -> Option<usize> {
    match op {
        Op::Add | Op::Mul => None,
        Op::Sub | Op::Div => Some(2),
        Op::Clamp => Some(3),
        Op::Neg
        | Op::Exp
        | Op::Log
        | Op::Tanh
        | Op::Artanh
        | Op::Sigmoid
        | Op::Logit
        | Op::Softplus
        | Op::InvSoftplus
        | Op::Sech2 => Some(1),
    }
}

fn sigma(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// `e` at the argument `x`, each `param(name)` read through `param`, by §3.9's definitions: `clamp(a, b, c)` is
/// `min(max(a, b), c)`, `sigmoid` `1/(1 + e⁻ˣ)`, `logit` `log(x/(1 − x))`, `softplus` `log(1 + eˣ)`, `inv_softplus`
/// `log(eˣ − 1)`, `sech2` `1/cosh² x`.
fn eval(e: &Expr, x: &[f64], param: &dyn Fn(&str) -> f64) -> f64 {
    match e {
        Expr::Input(i) => x[*i as usize],
        Expr::Param(name) => param(name),
        Expr::Num(v) => *v,
        Expr::Op(op, args) => {
            let a: Vec<f64> = args.iter().map(|t| eval(t, x, param)).collect();
            match op {
                Op::Add => a.iter().sum(),
                Op::Mul => a.iter().product(),
                Op::Sub => a[0] - a[1],
                Op::Div => a[0] / a[1],
                Op::Clamp => a[0].max(a[1]).min(a[2]),
                Op::Neg => -a[0],
                Op::Exp => a[0].exp(),
                Op::Log => a[0].ln(),
                Op::Tanh => a[0].tanh(),
                Op::Artanh => a[0].atanh(),
                Op::Sigmoid => sigma(a[0]),
                Op::Logit => (a[0] / (1.0 - a[0])).ln(),
                Op::Softplus => a[0].exp().ln_1p(),
                Op::InvSoftplus => a[0].exp_m1().ln(),
                Op::Sech2 => 1.0 / (a[0].cosh() * a[0].cosh()),
            }
        }
    }
}

/// The requirement's constants, as `param`.
fn at_chart(name: &str) -> f64 {
    chart(name)
}

fn forward(l: &Link, x: &[f64], param: &dyn Fn(&str) -> f64) -> Vec<f64> {
    l.forward.iter().map(|t| eval(t, x, param)).collect()
}

fn inverse(l: &Link, y: &[f64], param: &dyn Fn(&str) -> f64) -> Vec<f64> {
    l.inverse.iter().map(|t| eval(t, y, param)).collect()
}

#[cfg(feature = "controls")]
fn entry(name: &str) -> &'static Link {
    registry()
        .iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("the registry has no entry `{name}`"))
}

// ── The docs' entries ───────────────────────────────────────────────────────────────────────────────────────────

/// A docs forward at the chart constants its second argument reads.
type DocForward = fn(&[f64], &dyn Fn(&str) -> f64) -> Vec<f64>;

/// A docs log-det at the chart constants its second argument reads.
type DocLogDet = fn(&[f64], &dyn Fn(&str) -> f64) -> f64;

/// One entry as the docs write it: its codomain, its §3.9 constraint, the ε clamp its inverse reads, and its forward
/// and log-det at chart constants `k`.
struct Doc {
    name: &'static str,
    codomain: Codomain,
    constraint: Constraint,
    clamp: Option<&'static str>,
    forward: DocForward,
    log_det: DocLogDet,
}

fn sech2(x: f64) -> f64 {
    1.0 / (x.cosh() * x.cosh())
}

/// softmax(0, μ₁, μ₂), μₖ = μ_max·tanh zₖ (dd_decoder §3.1).
fn softmax_tanh_doc(z: &[f64], k: &dyn Fn(&str) -> f64) -> Vec<f64> {
    let mu = k("mu_max");
    let (e1, e2) = ((mu * z[0].tanh()).exp(), (mu * z[1].tanh()).exp());
    let t = 1.0 + e1 + e2;
    vec![1.0 / t, e1 / t, e2 / t]
}

/// The log of the area element `√det(JᵀJ)` of a 3×2 forward at `z`, from its analytic Jacobian columns.
fn log_area(cols: [[f64; 3]; 2]) -> f64 {
    let [a, b] = cols;
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    cross.iter().map(|c| c * c).sum::<f64>().sqrt().ln()
}

/// softmax_tanh's Jacobian: ∂mᵢ/∂μₖ = mᵢ(δᵢₖ − mₖ), ∂μₖ/∂zₖ = μ_max·sech² zₖ.
fn softmax_tanh_log_det(z: &[f64], k: &dyn Fn(&str) -> f64) -> f64 {
    let m = softmax_tanh_doc(z, k);
    let col = |c: usize| {
        let g = k("mu_max") * sech2(z[c - 1]);
        let mut v = [0.0; 3];
        for (i, vi) in v.iter_mut().enumerate() {
            *vi = m[i] * (f64::from(u8::from(i == c)) - m[c]) * g;
        }
        v
    };
    log_area([col(1), col(2)])
}

/// `(v, 1 − v)` for `v = ½(1 + (1 − ε)·tanh z)`, §3.9's stick fraction, each written as a ratio of sums of positive
/// terms, so that neither cancels against 1. From `tanh z = (1 − w)/(1 + w)` with `w = e^(−2z)` (for `z ≥ 0`; for
/// `z < 0`, `tanh z = −(1 − w)/(1 + w)` with `w = e^(2z)`): `v = ((1 − ε/2) + (ε/2)·w)/(1 + w)` and
/// `1 − v = ((ε/2) + (1 − ε/2)·w)/(1 + w)` for `z ≥ 0`, and the two numerators swapped for `z < 0`. Equal in algebra
/// to §3.9's `½(1 + (1 − ε)·tanh z)`; evaluated directly, that loses about `1e−16/v` relative to cancellation, 2e−11
/// at `z = −6`, more than [`close`] allows on a log-det of 34.
fn stick_half(z: f64, e: f64) -> (f64, f64) {
    let w = (-2.0 * z.abs()).exp();
    let big = (1.0 - e / 2.0) + e / 2.0 * w;
    let small = e / 2.0 + (1.0 - e / 2.0) * w;
    let (v, rest) = if z >= 0.0 { (big, small) } else { (small, big) };
    (v / (1.0 + w), rest / (1.0 + w))
}

/// Stick-breaking (§3.9's definition): s, u = ½(1 + (1 − ε_μ) tanh zₖ), m = (1 − s, s(1 − u), su).
fn stick_doc(z: &[f64], k: &dyn Fn(&str) -> f64) -> Vec<f64> {
    let e = k("eps_mu");
    let ((s, not_s), (u, not_u)) = (stick_half(z[0], e), stick_half(z[1], e));
    vec![not_s, s * not_u, s * u]
}

fn stick_log_det(z: &[f64], k: &dyn Fn(&str) -> f64) -> f64 {
    let e = k("eps_mu");
    let ((s, _), (u, not_u)) = (stick_half(z[0], e), stick_half(z[1], e));
    let ds = 0.5 * (1.0 - e) * sech2(z[0]);
    let du = 0.5 * (1.0 - e) * sech2(z[1]);
    log_area([[-ds, ds * not_u, ds * u], [0.0, -s * du, s * du]])
}

/// An interval's lower end and width at constants `k`: α's (α_min, π/2 − α_min), q's (−q_max, q_max).
fn interval(c: Codomain, k: &dyn Fn(&str) -> f64) -> (f64, f64) {
    match c {
        Codomain::Alpha => (k("alpha_min"), FRAC_PI_2 - 2.0 * k("alpha_min")),
        Codomain::Momentum => (-k("q_max"), 2.0 * k("q_max")),
        _ => unreachable!("not an interval"),
    }
}

macro_rules! sigmoid_doc {
    ($name:literal, $c:expr, $eps:literal) => {
        Doc {
            name: $name,
            codomain: $c,
            constraint: if matches!($c, Codomain::Momentum) {
                Constraint::Symmetric
            } else {
                Constraint::Bounded
            },
            clamp: Some($eps),
            forward: |x, k| {
                let (a, w) = interval($c, k);
                vec![a + w * sigma(x[0])]
            },
            log_det: |x, k| (interval($c, k).1 * sigma(x[0]) * sigma(-x[0])).ln(),
        }
    };
}

macro_rules! tanh_doc {
    ($name:literal, $c:expr, $eps:literal) => {
        Doc {
            name: $name,
            codomain: $c,
            constraint: if matches!($c, Codomain::Momentum) {
                Constraint::Symmetric
            } else {
                Constraint::Bounded
            },
            clamp: Some($eps),
            forward: |x, k| {
                let (a, w) = interval($c, k);
                vec![a + w / 2.0 * (1.0 + x[0].tanh())]
            },
            log_det: |x, k| (interval($c, k).1 / 2.0 * sech2(x[0])).ln(),
        }
    };
}

macro_rules! softsign_doc {
    ($name:literal, $c:expr, $eps:literal) => {
        Doc {
            name: $name,
            codomain: $c,
            constraint: if matches!($c, Codomain::Momentum) {
                Constraint::Symmetric
            } else {
                Constraint::Bounded
            },
            clamp: Some($eps),
            forward: |x, k| {
                let (a, w) = interval($c, k);
                vec![a + w / 2.0 * (1.0 + x[0] / (2.0 + x[0].abs()))]
            },
            // y' = c·u', u' = 2/(2 + |x|)².
            log_det: |x, k| (interval($c, k).1 / 2.0 * 2.0 / (2.0 + x[0].abs()).powi(2)).ln(),
        }
    };
}

/// §3.9's fifteen entries: its six rows, registered once per interval codomain (α, the momenta), its
/// two further definitions, and the periodic `β` link.
fn docs() -> Vec<Doc> {
    vec![
        Doc {
            name: "softmax_tanh",
            codomain: Codomain::Mass,
            constraint: Constraint::Simplex,
            clamp: Some("eps_mu"),
            forward: softmax_tanh_doc,
            log_det: softmax_tanh_log_det,
        },
        Doc {
            name: "stick_breaking",
            codomain: Codomain::Mass,
            constraint: Constraint::Simplex,
            clamp: Some("eps_mu"),
            forward: stick_doc,
            log_det: stick_log_det,
        },
        sigmoid_doc!("sigmoid_alpha", Codomain::Alpha, "eps_z"),
        sigmoid_doc!("sigmoid_q", Codomain::Momentum, "eps_q"),
        tanh_doc!("tanh_alpha", Codomain::Alpha, "eps_z"),
        tanh_doc!("tanh_q", Codomain::Momentum, "eps_q"),
        softsign_doc!("softsign_alpha", Codomain::Alpha, "eps_z"),
        softsign_doc!("softsign_q", Codomain::Momentum, "eps_q"),
        Doc {
            name: "softplus",
            codomain: Codomain::HalfLine,
            constraint: Constraint::Positive,
            clamp: None,
            forward: |x, _| vec![x[0].exp().ln_1p()],
            log_det: |x, _| sigma(x[0]).ln(),
        },
        Doc {
            name: "exp",
            codomain: Codomain::HalfLine,
            constraint: Constraint::Positive,
            clamp: None,
            forward: |x, _| vec![x[0].exp()],
            log_det: |x, _| x[0],
        },
        Doc {
            name: "identity",
            codomain: Codomain::RealLine,
            constraint: Constraint::Unbounded,
            clamp: None,
            forward: |x, _| vec![x[0]],
            log_det: |_, _| 0.0,
        },
        // β = z_β + π/2 on the circle: no clamp, unit slope.
        Doc {
            name: "periodic_beta",
            codomain: Codomain::Beta,
            constraint: Constraint::Periodic,
            clamp: None,
            forward: |x, _| vec![x[0] + FRAC_PI_2],
            log_det: |_, _| 0.0,
        },
    ]
}

/// Interior controls: away from saturation, where every formula is well-conditioned at f64.
const CONTROLS: [f64; 9] = [-6.0, -2.5, -1.0, -0.3, 0.0, 0.4, 1.1, 2.7, 5.5];

fn controls(n: u32) -> Vec<Vec<f64>> {
    if n == 1 {
        CONTROLS.iter().map(|&x| vec![x]).collect()
    } else {
        CONTROLS
            .iter()
            .flat_map(|&a| CONTROLS.iter().map(move |&b| vec![a, b]))
            .collect()
    }
}

/// `a` against `b` to f64 round-off on values of `a`'s size: 64 ulps (a few dozen operations at most).
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 64.0 * f64::EPSILON * (1.0 + a.abs().max(b.abs()))
}

// ── Every row, every member, the docs' formulae ──────────────────────────────────────────────────

/// `registered` holds every docs entry onto its codomain and constraint, with a non-empty sampling note, the ε clamp
/// its inverse reads declared by its chart constant's name and value, and trees that evaluate to the docs' forward
/// and log-det, and whose inverse undoes the forward on the interior.
fn check_entries(registered: &[(Link, Codomain)]) {
    let all = docs();
    let documented: BTreeSet<&str> = all.iter().map(|d| d.name).collect();
    let held: BTreeSet<&str> = registered.iter().map(|(l, _)| l.name).collect();
    assert_eq!(
        held, documented,
        "the registry's entries are not §3.9's (entries)"
    );
    for d in &all {
        let (l, c) = registered
            .iter()
            .find(|(l, _)| l.name == d.name)
            .expect("checked above");
        let fail = |what: String| -> ! { panic!("`{}`: {what} (entries)", d.name) };
        if *c != d.codomain || l.constraint != d.constraint {
            fail(format!("onto {c:?} as {:?}", l.constraint));
        }
        if l.sampling_note.trim().is_empty() {
            fail("no sampling note".into());
        }
        let clamps: Vec<(&str, f64)> = l.clamps.iter().map(|p| (p.name, p.value)).collect();
        let want: Vec<(&str, f64)> = d.clamp.iter().map(|n| (*n, chart(n))).collect();
        if clamps != want {
            fail(format!("ε clamps {clamps:?}, §3.9 gives {want:?}"));
        }
        let n = c.controls();
        for x in controls(n) {
            let got = forward(l, &x, &at_chart);
            let doc = (d.forward)(&x, &at_chart);
            if got.len() != doc.len() || got.iter().zip(&doc).any(|(a, b)| !close(*a, *b)) {
                fail(format!("forward at {x:?} is {got:?}, the docs' {doc:?}"));
            }
            let ld = eval(&l.log_det, &x, &at_chart);
            let doc_ld = (d.log_det)(&x, &at_chart);
            if !close(ld, doc_ld) {
                fail(format!("log-det at {x:?} is {ld}, the docs' {doc_ld}"));
            }
            let back = inverse(l, &got, &at_chart);
            let again = forward(l, &back, &at_chart);
            if back.len() != n as usize || again.iter().zip(&got).any(|(a, b)| !close(*a, *b)) {
                fail(format!(
                    "inverse at {got:?} is {back:?}, which decodes to {again:?}"
                ));
            }
        }
    }
    let classes: BTreeSet<String> = registered
        .iter()
        .map(|(l, _)| format!("{:?}", l.constraint))
        .collect();
    let all_classes: BTreeSet<String> = [
        "Simplex",
        "Bounded",
        "Positive",
        "Symmetric",
        "Unbounded",
        "Periodic",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(
        classes, all_classes,
        "the registry's constraints are not §3.9's (entries)"
    );
}

#[test]
fn link_registry_complete_entries_are_the_docs() {
    check_entries(registered());
}

negative_control!(
    link_registry_complete_entries_are_the_docs,
    "an entry whose log-det drops the square root of the determinant factor must fail",
    expected = "(entries)",
    {
        let mut regs: Vec<(Link, Codomain)> = registered().to_vec();
        let i = regs
            .iter()
            .position(|(l, _)| l.name == "softmax_tanh")
            .unwrap();
        let ld: &'static Expr = Box::leak(Box::new(regs[i].0.log_det));
        regs[i].0.log_det = Expr::Op(Op::Mul, Box::leak(Box::new([Expr::Num(2.0), *ld])));
        check_entries(&regs)
    }
);

/// The members of an entry generation needs: forward, inverse, log-det, ε clamps and sampling note.
type Delete = fn(&mut LinkBuilder);

fn member_deletions() -> [(&'static str, Delete); 6] {
    [
        ("forward", |b| b.forward = None),
        ("inverse", |b| b.inverse = None),
        ("log-det", |b| b.log_det = None),
        ("ε clamps", |b| b.clamps = None),
        ("sampling note", |b| b.sampling_note = None),
        ("sampling note (blank)", |b| b.sampling_note = Some("  ")),
    ]
}

/// Generation refuses `broken`, naming `name`.
fn check_generation_refuses(broken: &[LinkBuilder], name: &str, what: &str) {
    match generate(broken) {
        Ok(_) => panic!("generation accepted the registry without `{name}`'s {what} (refused)"),
        Err(lines) => assert!(
            lines.iter().any(|l| l.contains(name)),
            "generation refused the registry without `{name}`'s {what}, but named no `{name}`: {lines:?} (refused)"
        ),
    }
}

#[test]
fn link_registry_complete_deleting_fails_generation() {
    let whole = builders().to_vec();
    assert!(
        generate(&whole).is_ok(),
        "the registry as written does not generate"
    );
    for i in 0..whole.len() {
        let name = whole[i].name;
        for (what, delete) in member_deletions() {
            let mut broken = whole.clone();
            delete(&mut broken[i]);
            check_generation_refuses(&broken, name, what);
        }
        let mut without = whole.clone();
        without.remove(i);
        check_generation_refuses(&without, name, "entry");
    }
}

negative_control!(
    link_registry_complete_deleting_fails_generation,
    "the whole registry is not refused",
    expected = "(refused)",
    check_generation_refuses(builders(), "softmax_tanh", "nothing")
);

// ── Every tree in §3.9's closed list ────────────────────────────────────────────────────────────────────────────

fn check_arities(e: &Expr, link: &str) {
    if let Expr::Op(op, args) = e {
        let ok = match arity(*op) {
            Some(n) => args.len() == n,
            None => args.len() >= 2,
        };
        assert!(ok, "`{link}`: {op:?} with {} arguments (arity)", args.len());
        args.iter().for_each(|a| check_arities(a, link));
    }
}

fn check_link_arities(l: &Link) {
    for t in l.forward.iter().chain(l.inverse).chain([&l.log_det]) {
        check_arities(t, l.name);
    }
}

#[test]
fn link_registry_trees_in_the_closed_list() {
    registry().iter().for_each(check_link_arities);
}

negative_control!(
    link_registry_trees_in_the_closed_list,
    "an add of one argument is outside §3.9's list",
    expected = "(arity)",
    check_link_arities(&Link {
        log_det: Expr::Op(Op::Add, &[Expr::Num(0.0)]),
        ..*entry("identity")
    })
);

// ── Selection by codomain, defaults by name ────────────────────────────────────────────────────────

/// dd_decoder §3's block controls, their codomains and their defaults.
const SLOTS: [(&str, Codomain, &str); 7] = [
    ("mass", Codomain::Mass, "softmax_tanh"),
    ("alpha", Codomain::Alpha, "sigmoid_alpha"),
    ("beta", Codomain::Beta, "periodic_beta"),
    ("q0", Codomain::Momentum, "sigmoid_q"),
    ("q1", Codomain::Momentum, "sigmoid_q"),
    ("q2", Codomain::Momentum, "sigmoid_q"),
    ("q3", Codomain::Momentum, "sigmoid_q"),
];

/// Through `pick`, every docs entry is selectable for exactly the slots of its codomain, and is refused for the
/// others.
fn check_slot_compat(pick: &dyn Fn(&ledger::links::Slot, &str) -> Result<&'static Link, String>) {
    let docs = docs();
    for slot in slots() {
        for d in &docs {
            let picked = pick(&slot, d.name);
            let fits = d.codomain == slot.codomain;
            assert!(
                picked.is_ok() == fits,
                "slot `{}` ({:?}) {} `{}` onto {:?} (compat)",
                slot.name,
                slot.codomain,
                if fits { "refused" } else { "accepted" },
                d.name,
                d.codomain
            );
            if let Ok(l) = picked {
                assert_eq!(
                    l.name, d.name,
                    "slot `{}`: picked another entry (compat)",
                    slot.name
                );
            }
        }
        assert!(
            pick(&slot, "temperature_softmax").is_err(),
            "an unregistered link is selected (compat)"
        );
    }
}

#[test]
fn link_codomain_compat_by_codomain() {
    check_slot_compat(&select);
    let want: Vec<(&str, Codomain)> = SLOTS.iter().map(|(n, c, _)| (*n, *c)).collect();
    let got: Vec<(&str, Codomain)> = slots().iter().map(|s| (s.name, s.codomain)).collect();
    assert_eq!(
        got, want,
        "the block controls are not dd_decoder §3's (compat)"
    );
}

negative_control!(
    link_codomain_compat_by_codomain,
    "a selection that ignores the codomain must fail",
    expected = "(compat)",
    check_slot_compat(&|slot, name| {
        let wide: &'static [(Link, Codomain)] = Box::leak(
            registered()
                .iter()
                .map(|(l, _)| (*l, slot.codomain))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        ledger::links::select_from(wide, slot, name)
    })
);

/// Each slot's default is dd_decoder §3's, resolves to the entry of that name, and decodes as §3 writes it.
fn check_default_names(defaults: &[(&str, &str)]) {
    for ((slot, default), (name, _, want)) in defaults.iter().zip(SLOTS) {
        assert_eq!(
            (*slot, *default),
            (name, want),
            "slot `{slot}`'s default (defaults)"
        );
    }
    for slot in slots() {
        let l = select(&slot, slot.default).unwrap_or_else(|e| panic!("{e} (defaults)"));
        assert_eq!(l.name, slot.default, "(defaults)");
        for x in controls(slot.codomain.controls()) {
            let got = forward(l, &x, &at_chart);
            let want = match slot.codomain {
                Codomain::Mass => softmax_tanh_doc(&x, &at_chart),
                Codomain::Alpha => vec![FRAC_PI_2 * sigma(x[0])],
                Codomain::Beta => vec![x[0] + FRAC_PI_2],
                _ => vec![chart("q_max") * (2.0 * sigma(x[0]) - 1.0)],
            };
            assert!(
                got.iter().zip(&want).all(|(a, b)| close(*a, *b)),
                "slot `{}`: default decodes {x:?} to {got:?}, dd_decoder §3 to {want:?} (defaults)",
                slot.name
            );
        }
    }
}

#[test]
fn link_codomain_compat_defaults() {
    let defaults: Vec<(&str, &str)> = slots().iter().map(|s| (s.name, s.default)).collect();
    check_default_names(&defaults);
}

negative_control!(
    link_codomain_compat_defaults,
    "tanh as the free momentum default is not dd_decoder §3's",
    expected = "(defaults)",
    check_default_names(&[
        ("mass", "softmax_tanh"),
        ("alpha", "sigmoid_alpha"),
        ("beta", "periodic_beta"),
        ("q0", "tanh_q"),
    ])
);

/// Registering a link onto a codomain its trees do not fit is refused: tanh_q re-tagged onto the mass simplex.
fn check_registration_refused(broken: &[LinkBuilder]) {
    assert!(
        ledger::links::check(broken).is_err(),
        "a link registered onto a codomain it does not fit was accepted (registration)"
    );
}

#[test]
fn link_codomain_compat_registration() {
    let mut broken = builders().to_vec();
    let i = broken.iter().position(|b| b.name == "tanh_q").unwrap();
    broken[i].codomain = Some(Codomain::Mass);
    check_registration_refused(&broken);
}

negative_control!(
    link_codomain_compat_registration,
    "the registry as written is accepted",
    expected = "(registration)",
    check_registration_refused(builders())
);

// ── Two links per block, with differing sampling notes ─────────────────────────────────────────────

/// Every slot's codomain holds two links whose sampling notes differ, but `β`'s. The circle has one link,
/// `periodic_beta`, so the two-densities property is knowingly not met there: the exception is written here, not read
/// from the ledger's own list, and is held to exactly that one entry, so a second codomain slipping under two links,
/// or `β` gaining a link without this test being restated, fails.
fn check_beta_only_exception(registered: &[(Link, Codomain)]) {
    assert_eq!(
        ledger::links::ONE_LINK,
        [Codomain::Beta].as_slice(),
        "the codomains excused from two links are not β alone (two notes)"
    );
    let onto_beta: Vec<&str> = registered
        .iter()
        .filter(|(_, c)| *c == Codomain::Beta)
        .map(|(l, _)| l.name)
        .collect();
    assert_eq!(
        onto_beta,
        ["periodic_beta"],
        "β's one link is not `periodic_beta` (two notes)"
    );
    for slot in slots() {
        if slot.codomain == Codomain::Beta {
            continue;
        }
        let notes: BTreeSet<&str> = registered
            .iter()
            .filter(|(_, c)| *c == slot.codomain)
            .map(|(l, _)| l.sampling_note.trim())
            .filter(|n| !n.is_empty())
            .collect();
        assert!(
            notes.len() >= 2,
            "slot `{}`: {} distinct sampling notes onto {:?} (two notes)",
            slot.name,
            notes.len(),
            slot.codomain
        );
    }
}

#[test]
fn link_registry_two_notes_per_block() {
    check_beta_only_exception(registered());
}

negative_control!(
    link_registry_two_notes_per_block,
    "a registry without stick_breaking has one simplex link",
    expected = "(two notes)",
    {
        let fewer: Vec<(Link, Codomain)> = registered()
            .iter()
            .filter(|(l, _)| l.name != "stick_breaking")
            .copied()
            .collect();
        check_beta_only_exception(&fewer)
    }
);

// ── The chart constants ────────────────────────────────────────────────────────────────────────────

/// Every literal of `l`'s trees.
fn nums(e: &Expr, out: &mut Vec<f64>) {
    match e {
        Expr::Num(v) => out.push(*v),
        Expr::Op(_, args) => args.iter().for_each(|a| nums(a, out)),
        _ => {}
    }
}

/// No tree writes μ_max, ε_μ = ε_z = ε_q, δ_λ or ε_w as a literal (q_max's 2 and α_min's 0 are also the formulae's
/// own numbers; their names are checked by [`check_named`]).
fn check_no_literals(links: &[Link]) {
    for l in links {
        let mut found = Vec::new();
        for t in l.forward.iter().chain(l.inverse).chain([&l.log_det]) {
            nums(t, &mut found);
        }
        for v in found {
            assert!(
                ![5.0, 1e-6, 1e-12, 1e-10].contains(&v),
                "`{}` writes {v:e}, a chart constant's value, as a literal (literal)",
                l.name
            );
        }
    }
}

#[test]
fn link_registry_no_constant_literals() {
    check_no_literals(registry());
}

negative_control!(
    link_registry_no_constant_literals,
    "a tree writing μ_max as num(5) must fail",
    expected = "(literal)",
    check_no_literals(&[Link {
        log_det: Expr::Num(5.0),
        ..*entry("identity")
    }])
);

/// The trees read each chart constant by name: with one constant moved, every entry that §3.9 writes with it decodes
/// (or encodes) as the docs' formula at the moved value, and differently from before.
fn check_named(links: &[Link]) {
    let find = |n: &str| links.iter().find(|l| l.name == n).expect("an entry");
    let moved = |name: &'static str, v: f64| move |n: &str| if n == name { v } else { chart(n) };
    let docs = docs();
    let doc = |n: &str| docs.iter().find(|d| d.name == n).expect("a docs entry");
    // μ_max, q_max and α_min in the forwards.
    for (constant, value, names) in [
        ("mu_max", 4.0, &["softmax_tanh"][..]),
        ("q_max", 3.0, &["sigmoid_q", "tanh_q", "softsign_q"][..]),
        (
            "alpha_min",
            0.1,
            &["sigmoid_alpha", "tanh_alpha", "softsign_alpha"][..],
        ),
        ("eps_mu", 1e-2, &["stick_breaking"][..]),
    ] {
        let k = moved(constant, value);
        for name in names {
            let l = find(name);
            let x = if l.inverse.len() == 2 {
                vec![0.9, -0.4]
            } else {
                vec![0.9]
            };
            let got = forward(l, &x, &k);
            let want = (doc(name).forward)(&x, &k);
            let before = forward(l, &x, &at_chart);
            assert!(
                got.iter().zip(&want).all(|(a, b)| close(*a, *b)) && got != before,
                "`{name}` does not read `{constant}` by name: at {constant} = {value} it decodes {x:?} to {got:?}, \
                 the docs' formula to {want:?} (named)"
            );
        }
    }
    // The ε clamps in the inverses: at a value past the codomain's end, the clamp at the moved ε decides the control.
    for (constant, name, y) in [
        ("eps_mu", "softmax_tanh", vec![1e-9, 0.5, 0.5 - 1e-9]),
        ("eps_mu", "stick_breaking", vec![0.0, 0.0, 1.0]),
        ("eps_z", "sigmoid_alpha", vec![FRAC_PI_2]),
        ("eps_z", "tanh_alpha", vec![FRAC_PI_2]),
        ("eps_q", "sigmoid_q", vec![2.0]),
        ("eps_q", "softsign_q", vec![-2.0]),
    ] {
        let l = find(name);
        let k = moved(constant, 1e-2);
        let at = inverse(l, &y, &k);
        let before = inverse(l, &y, &at_chart);
        assert!(
            at.iter().all(|v| v.is_finite()) && at != before,
            "`{name}`'s inverse does not read `{constant}` by name: at {y:?} it gives {at:?} either way (named)"
        );
    }
}

#[test]
fn link_registry_constants_read_by_name() {
    check_named(registry());
}

negative_control!(
    link_registry_constants_read_by_name,
    "sigmoid_q with q_max written as num(2) does not read q_max",
    expected = "(named)",
    {
        let mut links: Vec<Link> = registry().to_vec();
        let i = links.iter().position(|l| l.name == "sigmoid_q").unwrap();
        // q_max·(2σ(x) − 1) with q_max as the literal 2.
        let fwd: &'static [Expr] = Box::leak(Box::new([Expr::Op(
            Op::Mul,
            Box::leak(Box::new([
                Expr::Num(2.0),
                Expr::Op(
                    Op::Sub,
                    Box::leak(Box::new([
                        Expr::Op(
                            Op::Mul,
                            Box::leak(Box::new([
                                Expr::Num(2.0),
                                Expr::Op(Op::Sigmoid, Box::leak(Box::new([Expr::Input(0)]))),
                            ])),
                        ),
                        Expr::Num(1.0),
                    ])),
                ),
            ])),
        )]));
        links[i].forward = fwd;
        check_named(&links)
    }
);

/// The names the trees read are chart constants: no tree reads a parameter that is not one.
#[test]
fn link_registry_params_are_chart_constants() {
    fn reads(e: &Expr, out: &mut BTreeMap<String, ()>) {
        match e {
            Expr::Param(n) => {
                out.insert((*n).to_owned(), ());
            }
            Expr::Op(_, args) => args.iter().for_each(|a| reads(a, out)),
            _ => {}
        }
    }
    check_params(registry(), &mut |l: &Link| {
        let mut out = BTreeMap::new();
        for t in l.forward.iter().chain(l.inverse).chain([&l.log_det]) {
            reads(t, &mut out);
        }
        out.into_keys().collect()
    });
}

fn check_params(links: &[Link], reads: &mut dyn FnMut(&Link) -> Vec<String>) {
    for l in links {
        for name in reads(l) {
            assert!(
                CHART.iter().any(|(n, _)| *n == name),
                "`{}` reads `{name}`, which is not a chart constant (params)",
                l.name
            );
        }
    }
}

negative_control!(
    link_registry_params_are_chart_constants,
    "a tree reading `mu_maximum` must fail",
    expected = "(params)",
    check_params(registry(), &mut |_| vec!["mu_maximum".to_owned()])
);

/// Every literal in `links`' trees.
fn literals(links: &[Link]) -> Vec<f64> {
    let mut out = Vec::new();
    for l in links {
        for e in l.forward.iter().chain(l.inverse).chain([&l.log_det]) {
            nums(e, &mut out);
        }
    }
    out
}

/// Each literal within 10⁻⁵ of π/2 is the f64 nearest value's bits (an f32 image is 4·10⁻⁸ off or more), and one
/// appears. π is in no tree: its image is the emitted `PI_IMAGE`.
fn check_hashed_pi(lits: &[f64]) {
    for (exact, name) in [(FRAC_PI_2, "π/2")] {
        let near: Vec<f64> = lits
            .iter()
            .copied()
            .filter(|v| (v - exact).abs() < 1e-5)
            .collect();
        assert!(
            !near.is_empty(),
            "no literal {name} in the registry's trees"
        );
        for v in near {
            assert!(
                v.to_bits() == exact.to_bits(),
                "a literal {name} in the registry's trees is {v:?}, not the f64 nearest value's bits (hashed bytes \
                 changed)"
            );
        }
    }
}

#[test]
fn hashed_pi_is_the_f64_value() {
    check_hashed_pi(&literals(registry()));
    // The periodic β has a period, not bounds.
    let (_, b) = Codomain::Alpha.range().expect("an interval codomain");
    assert_eq!(
        b.to_bits(),
        FRAC_PI_2.to_bits(),
        "α's upper bound is not the f64 value"
    );
    assert_eq!(Codomain::Beta.range(), None, "the circle has bounds");
    let (lo, hi) = Codomain::Beta.period().expect("β is periodic");
    assert_eq!(
        (lo.to_bits(), hi.to_bits()),
        (0.0_f64.to_bits(), TAU.to_bits()),
        "β's period is not [0, 2π) at the f64 values"
    );
}

negative_control!(
    hashed_pi_is_the_f64_value,
    "a registry whose literal π/2 is the f32 image rounded toward zero changes the hashed bytes and must fail",
    expected = "not the f64 nearest value's bits",
    check_hashed_pi(&[f64::from(f32::from_bits(0x3FC9_0FDA))])
);

/// The generated links file's text.
fn links_text() -> String {
    let files = generate(builders()).expect("the registry generates");
    let f = files
        .iter()
        .find(|g| g.path == std::path::Path::new(LINKS_PATH))
        .expect("the links file is generated");
    f.contents.clone()
}

/// The f32 value of an emitted f32 literal spelling: `f32::from_bits(0x…)`, a `core::f32::consts` name, or a decimal.
fn decode_literal(e: &str) -> f32 {
    if let Some(h) = e
        .strip_prefix("f32::from_bits(0x")
        .and_then(|h| h.strip_suffix(')'))
    {
        return f32::from_bits(u32::from_str_radix(&h.replace('_', ""), 16).expect("hex"));
    }
    match e {
        "core::f32::consts::PI" => std::f32::consts::PI,
        "core::f32::consts::FRAC_PI_2" => std::f32::consts::FRAC_PI_2,
        "f32::INFINITY" => f32::INFINITY,
        _ => e
            .parse()
            .unwrap_or_else(|_| panic!("unread f32 literal {e}")),
    }
}

/// Every `const …: f32 = <e>;` right-hand side in `text`, decoded, near π/2 or π (within 10⁻⁵) lies strictly below
/// the f64 value (itself below the exact value), so no image passes its bound; and at least one of each is emitted.
fn check_emitted_below(text: &str) {
    let values: Vec<f32> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim().strip_prefix("const ")?;
            let (_, rhs) = l.split_once(": f32 = ")?;
            Some(decode_literal(rhs.strip_suffix(';')?))
        })
        .collect();
    for (exact, name) in [(FRAC_PI_2, "π/2"), (PI, "π")] {
        let near: Vec<f32> = values
            .iter()
            .copied()
            .filter(|&v| (f64::from(v) - exact).abs() < 1e-5)
            .collect();
        assert!(!near.is_empty(), "no f32 literal of {name} emitted");
        for v in near {
            assert!(
                f64::from(v) < exact,
                "the emitted f32 literal of {name} is {v:?}, above {name}"
            );
        }
    }
}

#[test]
fn emitted_f32_pi_below() {
    check_emitted_below(&links_text());
}

negative_control!(
    emitted_f32_pi_below,
    "an emitted round-to-nearest f32 π lies above π and must fail",
    expected = "above π",
    check_emitted_below("    const LIT_0: f32 = f32::from_bits(0x3FC9_0FDA);\n    const LIT_1: f32 = core::f32::consts::PI;\n")
);
