//! The numeric field view's template (`ledger::gen::numeric`; render_gui_spec §10.1; R-114, R-136; RQ-231;
//! TASK-M1-09), REQ-RENDER-022:
//! - every generated numeric view is the two-line template, the non-finite guard then the `range_norm` ramp, a
//!   sentinel's or unset value's line before the guard, with no self-comparison
//!   (`numeric_view_template_is_the_two_lines`);
//! - REQ-COL-070 (R-436; TASK-M2-31): the guard is the bit test on an exponent field of all ones, after a sentinel's or
//!   unset value's line, with no `isinf` and no infinite literal (`numeric_view_template_non_finite_guard_*`); every
//!   generated numeric view draws `+∞` and `−∞` (f32 bits `0x7F80_0000`, `0xFF80_0000`) and every NaN invalid on its
//!   CPU twin, before any compaction, and `d_min`'s unset `+∞` "not yet" (`numeric_view_template_non_finite_*`); the
//!   measured range is taken over the finite values (`numeric_view_template_measures_the_ramp_values_only`);
//! - each ledger scale generates RQ-231's `raw`, and the CPU twin places it as the WGSL does
//!   (`numeric_view_template_scales_*`);
//! - a field with an unbounded ledger range defaults to `RANGE_AUTO = 1` (`numeric_view_template_unbounded_*`);
//! - REQ-RENDER-084 (R-400, R-403; TASK-M1-17): a field whose declared range spans zero is on `ramp_coolwarm` over the
//!   symmetric `[−M, M]`, fixed and auto, 0 at `t = ½`; a field with `lo ≥ 0` on `ramp_viridis`; the cyclic fields on
//!   `ramp_twilight`; the ledger gains no member (`numeric_view_template_zero_spanning_*`,
//!   `numeric_view_template_ledger_*`); `K_0` and `V_0` on `ramp_viridis`, increasing in the value in both modes,
//!   defaulting to `RANGE_AUTO = 1`, `V_0`'s most negative value at `t = 0` (`numeric_view_template_k0_v0_*`);
//! - REQ-GEN-035 (R-426; TASK-M1-21): the views on `ramp_coolwarm` are the eight that were before, but `q_mass`, whose
//!   range REQ-PAY-097 declared [0, 1] (TASK-M2-03), and `mean_y`, whose range REQ-PAY-098 declared [0, 4] from `y`'s
//!   definition (REQ-PAY-073; TASK-M3-13), now on `ramp_viridis`; a gap
//!   never spans zero (`numeric_view_template_coolwarm_views_kept_r426`);
//! - REQ-RENDER-085 (R-423; TASK-M1-20): `theta`, an angle, is cyclic: raw = fract(θ̃ / 2π), `fract(x) = x − ⌊x⌋`, on
//!   the fixed `[0, 1]` with `ramp_twilight`, defaulting to `RANGE_AUTO = 0`, one turn apart giving the same raw for
//!   either sign of `θ̃` (`numeric_view_template_theta_*`);
//! - REQ-TOOL-160 (R-401, R-419; TASK-M1-18): every log view places raw at `dbg_log`'s form with its own field's floor,
//!   in the WGSL and the CPU twin, each a power of two an f32 holds exactly; two log fields with different floors
//!   place the same `|x|` differently; a log field with no floor of its own is refused (`numeric_view_template_log_*`);
//! - setting the `RANGE_AUTO` param writes the header default `@uniform RANGE_AUTO: u32 = <0|1> [0, 1]`, which the
//!   assembler's `Declaration::parse` gives back (`numeric_view_template_range_auto_round_trips`).
//!
//! Each test registers its negative control (R-176).

use std::collections::BTreeSet;
use std::path::PathBuf;

use ledger::constants::{LOG_FLOORS, LOG_FLOOR_CLOSURE_MIN, LOG_FLOOR_DE_MAX, LOG_FLOOR_D_MIN};
use ledger::gen::catalogue::numeric_view;
use ledger::gen::numeric::{self, End, NumericView, Placement, Ramp, Sentinel, Shown};
use ledger::schema::{Bound, Entry, EntryBuilder, FieldType, Ledger, Location, Range, Scale};
use validation::{negative_control, Declaration, UniformType};

/// The guard every numeric view carries: the bit test of an exponent field of all ones, a non-finite value, NaN or
/// `±∞` (R-114, R-436).
const GUARD: &str =
    "    if ((bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u) { return debug_invalid(ctx.frag_xy); }";

/// The guard's condition, as the views write it: the controls' edit.
#[cfg(feature = "controls")]
const GUARD_TEST: &str = "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u";

/// `d_min`'s unset line: its f16 +∞, widened, by its bits (R-271, R-280, R-399).
const UNSET: &str =
    "    if (bitcast<u32>(raw) == 0x7f800000u) { return debug_not_yet(ctx.frag_xy); }";

/// Whether `line` is a sentinel's or unset value's line: shown literally through `dbg_sentinel`, or "not yet".
fn sentinel_line(line: &str) -> bool {
    (line.starts_with("    if (raw == ") && line.contains("{ return dbg_sentinel("))
        || line == UNSET
}

fn entries(l: &Ledger) -> Vec<Entry> {
    ledger::gen::validate(l).unwrap_or_else(|e| panic!("{e}"))
}

/// Every field the template colours: its entry, its view and the generated WGSL, `RANGE_AUTO` at its default.
fn numeric_views() -> Vec<(Entry, NumericView, String)> {
    let l = ledger::layout();
    let entries = entries(&l);
    entries
        .iter()
        .filter_map(|e| {
            let n = NumericView::of(e)?;
            let wgsl = numeric_view(&l.words, &entries, e.name, None)
                .unwrap_or_else(|| panic!("`{}` has a numeric view but no WGSL", e.name));
            Some((e.clone(), n, wgsl))
        })
        .collect()
}

/// The lines of `view`'s `colour()` body.
fn body(view: &str) -> Vec<&str> {
    view.lines()
        .skip_while(|l| !l.starts_with("fn colour("))
        .skip(1)
        .take_while(|l| *l != "}")
        .collect()
}

/// Checks that `view` (of `field`) is the two-line template: `raw`'s binding, at most the sentinel's or unset value's
/// line, the guard (render_gui_spec §10.1's order, R-436), at most a diverging view's symmetric bound, then the ramp;
/// and that nothing compares `raw` with itself.
fn check_template(field: &str, view: &str) {
    for bad in ["raw != raw", "raw == raw", "isnan"] {
        assert!(
            !view.contains(bad),
            "`{field}`'s view tests NaN by a self-comparison, `{bad}`"
        );
    }
    let lines = body(view);
    let shape = |ok: bool, why: &str| {
        assert!(
            ok,
            "`{field}`'s view is not the two-line template ({why}):\n{}",
            lines.join("\n")
        )
    };
    shape(lines.len() >= 3, "too short");
    shape(
        lines[0].starts_with("    let raw = "),
        "`raw`'s binding first",
    );
    let at = lines.iter().position(|l| *l == GUARD).unwrap_or(0);
    shape(
        at == 1 || (at == 2 && sentinel_line(lines[1])),
        "the bit-test guard after `raw` and at most a sentinel's line",
    );
    let last = lines[lines.len() - 1];
    shape(
        (last.starts_with("    return ramp_viridis(range_norm(")
            || last.starts_with("    return ramp_twilight(range_norm(")
            || last.starts_with("    return ramp_coolwarm(range_norm("))
            && last.contains(", uniforms.RANGE_AUTO != 0u, "),
        "the ramp last",
    );
    for line in &lines[at + 1..lines.len() - 1] {
        let symmetric =
            *line == "    let m = max(abs(uniforms.u_range.x), abs(uniforms.u_range.y));";
        shape(symmetric, "a line between the two");
    }
}

#[test]
fn numeric_view_template_is_the_two_lines() {
    let views = numeric_views();
    assert!(views.len() >= 10, "{} numeric views", views.len());
    for (e, _, wgsl) in &views {
        check_template(e.name, wgsl);
    }
}

negative_control!(
    numeric_view_template_is_the_two_lines,
    "a view guarding NaN by `raw != raw` fails the check",
    expected = "by a self-comparison",
    {
        let (e, _, wgsl) = numeric_views().remove(0);
        check_template(e.name, &wgsl.replace(GUARD_TEST, "raw != raw"));
    }
);

/// The ramp line of `wgsl`: its last body line.
fn ramp_line(wgsl: &str) -> String {
    body(wgsl).last().map_or(String::new(), |l| (*l).to_owned())
}

/// Checks that each view's ramp places RQ-231's `raw` for its ledger scale, a `lin` field whose range spans zero as a
/// diverging one is (R-400), and that every scale is seen.
fn check_scales(views: &[(Entry, NumericView, String)]) {
    let mut seen = [false; 4];
    for (e, n, wgsl) in views {
        let ramp = ramp_line(wgsl);
        let scale = match e.scale {
            Scale::Lin if e.range.spans_zero() => Scale::Diverging,
            s => s,
        };
        let (k, want) = match scale {
            Scale::Lin => (0, "ramp_viridis(range_norm(raw, ".to_owned()),
            Scale::Log => (
                1,
                format!(
                    "ramp_viridis(range_norm(1.0 - 1.0 / (1.0 + log(1.0 + abs(raw) / {})), 0.0, 1.0, ",
                    numeric::float(want_floor(e.name))
                ),
            ),
            Scale::Cyclic => (
                2,
                "ramp_twilight(range_norm(fract(raw / 6.2831855), 0.0, 1.0, ".to_owned(),
            ),
            Scale::Diverging => {
                let want = match (n.lo, n.hi) {
                    (End::Fixed(lo), End::Fixed(hi)) => {
                        let r = numeric::float(lo.abs().max(hi.abs()));
                        format!("ramp_coolwarm(range_norm(raw, -{r}, {r}, ")
                    }
                    _ => "ramp_coolwarm(range_norm(raw, -m, m, ".to_owned(),
                };
                assert!(
                    ramp.ends_with(", vec2<f32>(-m, m)));"),
                    "`{}`'s measured range is not symmetric: {ramp}",
                    e.name
                );
                (3, want)
            }
            _ => panic!("`{}` is numeric but {:?}", e.name, e.scale),
        };
        seen[k] = true;
        assert!(
            ramp.contains(&want),
            "`{}` ({:?}) does not place RQ-231's raw, `{want}`: {ramp}",
            e.name,
            e.scale
        );
    }
    assert_eq!(
        seen, [true; 4],
        "the scales seen: lin, log, cyclic, diverging"
    );
}

#[test]
fn numeric_view_template_scales_generate_their_raw() {
    check_scales(&numeric_views());
}

negative_control!(
    numeric_view_template_scales_generate_their_raw,
    "a log view placing raw linearly fails the check",
    expected = "does not place RQ-231's raw",
    {
        let views: Vec<_> = numeric_views()
            .into_iter()
            .map(|(e, n, wgsl)| {
                let wgsl = if e.scale == Scale::Log {
                    let ramp = ramp_line(&wgsl);
                    wgsl.replace(
                        &ramp,
                        "    return ramp_viridis(range_norm(raw, 0.0, 1.0, x));",
                    )
                } else {
                    wgsl
                };
                (e, n, wgsl)
            })
            .collect();
        check_scales(&views);
    }
);

#[test]
fn numeric_view_template_step_indices_use_the_horizon() {
    let views = numeric_views();
    for field in ["t_end_step", "t_dmin_step"] {
        let (_, n, wgsl) = views
            .iter()
            .find(|(e, ..)| e.name == field)
            .unwrap_or_else(|| panic!("no view of `{field}`"));
        assert_eq!((n.lo, n.hi), (End::Fixed(0.0), End::Horizon), "`{field}`");
        check_horizon(field, &ramp_line(wgsl));
    }
}

/// Checks that `ramp` places its value on `[0, horizon_steps]`.
fn check_horizon(field: &str, ramp: &str) {
    assert!(
        ramp.contains("range_norm(raw, 0.0, f32(ctx.params.horizon_steps), "),
        "`{field}` is not on [0, horizon_steps]: {ramp}"
    );
}

negative_control!(
    numeric_view_template_step_indices_use_the_horizon,
    "a step index on the ledger's register bound fails the check",
    expected = "is not on [0, horizon_steps]",
    check_horizon(
        "t_end_step",
        "    return ramp_viridis(range_norm(raw, 0.0, 65535.0, uniforms.RANGE_AUTO != 0u, uniforms.u_range));"
    )
);

/// A view of `placement` on the fixed `[lo, hi]`, with `sentinel`.
fn view(placement: Placement, lo: End, hi: End, sentinel: Option<Sentinel>) -> NumericView {
    NumericView {
        field: "probe",
        placement,
        lo,
        hi,
        sentinel,
        range_auto: false,
    }
}

/// The ramp position `n` shows `x` at, with the fixed range, or `None` off the ramp.
fn t(n: &NumericView, x: f32) -> Option<f64> {
    match n.shown(x, false, [0.0, 1.0], 1000) {
        Shown::Ramp { t, .. } => Some(t),
        _ => None,
    }
}

/// Checks the CPU twin's placement of each scale at its boundaries, `cyclic` the cyclic view under test.
fn check_twin_places(cyclic: &NumericView) {
    let lin = view(Placement::Lin, End::Fixed(0.0), End::Fixed(4.0), None);
    assert_eq!(lin.compact(-2.5), -2.5, "lin is the identity");
    assert_eq!(t(&lin, 1.0), Some(0.25));
    assert_eq!(t(&lin, -1.0), Some(0.0), "below lo clamps to 0");
    assert_eq!(t(&lin, 9.0), Some(1.0), "above hi clamps to 1");
    let floor = LOG_FLOOR_CLOSURE_MIN.number();
    let log = view(
        Placement::Log { floor },
        End::Fixed(0.0),
        End::Fixed(1.0),
        None,
    );
    assert_eq!(log.compact(0.0), 0.0, "log places 0 at 0");
    assert_eq!(log.compact(-0.3), log.compact(0.3), "log places |x|");
    let at_floor = 1.0 - 1.0 / (1.0 + 2f64.ln());
    assert!((log.compact(floor) - at_floor).abs() < 1e-15, "log at ε");
    let period = numeric::cyclic_period();
    assert_eq!(cyclic.compact(0.0), 0.0, "cyclic places 0 at 0");
    assert!(
        cyclic.compact(period).abs() < 1e-12,
        "a whole turn wraps to 0"
    );
    assert!(
        (cyclic.compact(-period / 4.0) - 0.75).abs() < 1e-12,
        "a quarter turn back is 0.75"
    );
    assert!(
        matches!(
            cyclic.shown(1.0, false, [0.0, 1.0], 1),
            Shown::Ramp {
                ramp: Ramp::Twilight,
                ..
            }
        ),
        "cyclic is on twilight"
    );
    let measured = view(Placement::Diverging, End::Measured, End::Measured, None);
    assert_eq!(measured.range([-1.0, 3.0], 1), ([-3.0, 3.0], [-3.0, 3.0]));
    let fixed = view(
        Placement::Diverging,
        End::Fixed(-2.0),
        End::Fixed(1.0),
        None,
    );
    assert_eq!(fixed.range([-1.0, 3.0], 1), ([-2.0, 2.0], [-3.0, 3.0]));
    let step = view(Placement::Lin, End::Fixed(0.0), End::Horizon, None);
    assert_eq!(t(&step, 500.0), Some(0.5), "a step on [0, horizon_steps]");
    let flat = view(Placement::Lin, End::Fixed(2.0), End::Fixed(2.0), None);
    assert_eq!(t(&flat, 7.0), Some(0.0), "a degenerate range places at 0");
    let open = view(Placement::Lin, End::Fixed(0.0), End::Measured, None);
    assert_eq!(
        open.range([1.0, 8.0], 1).0,
        [0.0, 8.0],
        "the open end is measured"
    );
    assert_eq!(
        open.shown(4.0, true, [2.0, 6.0], 1),
        Shown::Ramp {
            ramp: Ramp::Viridis,
            t: 0.5
        },
        "RANGE_AUTO places on the measured range"
    );
}

#[test]
fn numeric_view_template_scales_place_on_the_cpu_twin() {
    check_twin_places(&view(
        Placement::Cyclic {
            period: numeric::cyclic_period(),
        },
        End::Fixed(0.0),
        End::Fixed(1.0),
        None,
    ));
}

negative_control!(
    numeric_view_template_scales_place_on_the_cpu_twin,
    "a cyclic view of period 1, not a turn, fails the check",
    expected = "a whole turn wraps to 0",
    check_twin_places(&view(
        Placement::Cyclic { period: 1.0 },
        End::Fixed(0.0),
        End::Fixed(1.0),
        None,
    ))
);

#[test]
fn numeric_view_template_guard_and_sentinels_on_the_twin() {
    let literal = view(
        Placement::Lin,
        End::Fixed(0.0),
        End::Fixed(76.0),
        Some(Sentinel::Literal(127.0)),
    );
    let qnan = f32::from_bits(0x7fc0_0000);
    assert_eq!(literal.shown(qnan, false, [0.0, 1.0], 1), Shown::Invalid);
    // R-436: the guard is an exponent field of all ones, so every NaN, not the canonical quiet NaN's bits alone.
    for bits in [0x7fc0_0001, 0xffc0_0000, 0x7f80_0001, 0xffff_ffff] {
        assert_eq!(
            literal.shown(f32::from_bits(bits), false, [0.0, 1.0], 1),
            Shown::Invalid,
            "the NaN {bits:#010x} is not invalid"
        );
    }
    assert_eq!(
        literal.shown(127.0, false, [0.0, 1.0], 1),
        Shown::Literal(127.0)
    );
    for x in [126.0, 128.0, f32::from_bits(127.0f32.to_bits() + 1)] {
        assert!(t(&literal, x).is_some(), "{x} is on the ramp");
    }
    let unset = view(
        Placement::Lin,
        End::Fixed(0.0),
        End::Fixed(2.0),
        Some(Sentinel::Unset {
            bits: f32::INFINITY.to_bits(),
        }),
    );
    check_unset(&unset);
}

/// Checks that `n` draws +∞ in the "not yet" style, the largest finite f32 either side on the ramp, and −∞, which is
/// no unset value, invalid (R-436).
fn check_unset(n: &NumericView) {
    assert_eq!(
        n.shown(f32::INFINITY, false, [0.0, 1.0], 1),
        Shown::NotYet,
        "+inf is not the grey"
    );
    for x in [f32::MAX, -f32::MAX] {
        assert!(t(n, x).is_some(), "{x} is on the ramp");
    }
    assert_eq!(
        n.shown(f32::NEG_INFINITY, false, [0.0, 1.0], 1),
        Shown::Invalid,
        "-inf is not invalid"
    );
}

negative_control!(
    numeric_view_template_guard_and_sentinels_on_the_twin,
    "a view with no unset value draws +inf on the ramp",
    expected = "+inf is not the grey",
    check_unset(&view(
        Placement::Lin,
        End::Fixed(0.0),
        End::Fixed(2.0),
        None
    ))
);

#[test]
fn numeric_view_template_measures_the_ramp_values_only() {
    let n = view(
        Placement::Lin,
        End::Fixed(0.0),
        End::Measured,
        Some(Sentinel::Literal(127.0)),
    );
    let qnan = f32::from_bits(0x7fc0_0000);
    check_measured(&n, &[3.0, qnan, 127.0, -1.0, 9.0], [-1.0, 9.0]);
    check_measured(&n, &[qnan, 127.0], [0.0, 1.0]);
    check_measured(&n, &[5.0], [5.0, 5.0]);
    // R-436: over the finite values. `V_0`'s `−∞` at the collision pole, and `E_0`'s, are no end of the range.
    let (inf, neg) = (f32::from_bits(0x7f80_0000), f32::from_bits(0xff80_0000));
    for field in ["V_0", "E_0"] {
        let n = generated(field);
        check_measured(&n, &[-1.5, neg, -0.25, qnan, -2.0, inf], [-2.0, -0.25]);
        check_measured(&n, &[neg, -f32::MAX, -0.25], [-f64::from(f32::MAX), -0.25]);
        check_measured(&n, &[neg, inf, qnan], [0.0, 1.0]);
    }
}

/// The generated numeric view of `field`.
fn generated(field: &str) -> NumericView {
    numeric_views()
        .into_iter()
        .find(|(e, ..)| e.name == field)
        .map(|(_, n, _)| n)
        .unwrap_or_else(|| panic!("no view of `{field}`"))
}

/// Checks that `n` measures `xs` as `want`.
fn check_measured(n: &NumericView, xs: &[f32], want: [f64; 2]) {
    let got = n.measured(xs);
    assert_eq!(got, want, "{xs:?} measures as {got:?}, not {want:?}");
}

negative_control!(
    numeric_view_template_measures_the_ramp_values_only,
    "a measurement taking the sentinel in reaches 127",
    expected = "not [-1.0, 9.0]",
    check_measured(
        &view(Placement::Lin, End::Fixed(0.0), End::Measured, None),
        &[3.0, 127.0, -1.0, 9.0],
        [-1.0, 9.0]
    )
);

// ── R-436 (TASK-M2-31): a non-finite value is invalid, tested on its bits (REQ-COL-070) ─────────────────────────────

/// Checks that `field`'s view `view` carries the non-finite guard, the bit test of an exponent field of all ones, after
/// its sentinel's or unset value's line where it has one (render_gui_spec §10.1's order), with no `isinf` and no
/// float literal that is not finite as an f32, which naga rejects (gpu_determinism_note rule 4).
fn check_guard(field: &str, view: &str) {
    let lines = body(view);
    let guard = lines.iter().position(|l| *l == GUARD);
    let Some(guard) = guard else {
        panic!("`{field}`'s view does not test a non-finite value on its bits:\n{view}");
    };
    if let Some(s) = lines.iter().position(|l| sentinel_line(l)) {
        assert!(
            s < guard,
            "`{field}`'s guard comes before its sentinel's or unset value's line:\n{view}"
        );
    }
    assert!(!view.contains("isinf"), "`{field}`'s view tests `isinf`");
    for line in view.lines().filter(|l| !l.trim_start().starts_with("//")) {
        for literal in float_literals(line) {
            let x: f32 = literal
                .trim_end_matches('f')
                .parse()
                .unwrap_or_else(|e| panic!("`{field}`: `{literal}`: {e}"));
            assert!(
                x.is_finite(),
                "`{field}`'s view writes an infinite literal `{literal}`"
            );
        }
    }
}

/// The decimal float literals of the WGSL `line`: a run of digits, `.` and an exponent, not inside a name or a hex
/// literal, holding a `.` or an exponent.
fn float_literals(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let starts = (chars[i].is_ascii_digit()
            || (chars[i] == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)))
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'));
        if !starts {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut token = String::new();
        while j < chars.len() {
            let c = chars[j];
            let sign = (c == '-' || c == '+') && matches!(chars[j - 1], 'e' | 'E');
            if c.is_ascii_alphanumeric() || c == '.' || sign {
                token.push(c);
                j += 1;
            } else {
                break;
            }
        }
        let hex = token.starts_with("0x") || token.starts_with("0X");
        let float = token.contains('.') || token.contains(['e', 'E']);
        if !hex && float {
            out.push(token);
        }
        i = j;
    }
    out
}

#[test]
fn numeric_view_template_non_finite_guard_on_bits() {
    let views = numeric_views();
    for (e, _, wgsl) in &views {
        check_guard(e.name, wgsl);
    }
    assert!(
        views.iter().any(|(e, ..)| e.name == "d_min"),
        "no view of `d_min`, whose unset line the order is for"
    );
    let literals = float_literals("x(1.0, 2e-3, -3.5e+2, 0x7f800000u, f32(9), a1.5, .25)");
    assert_eq!(
        literals,
        ["1.0", "2e-3", "3.5e+2", ".25"],
        "the literals read"
    );
}

negative_control!(
    numeric_view_template_non_finite_guard_on_bits,
    "`rho_ratio`'s view guarding NaN alone, as TASK-M1-09 built it, does not test its +∞",
    expected = "`rho_ratio`'s view does not test a non-finite value on its bits",
    {
        let (e, _, wgsl) = numeric_views()
            .into_iter()
            .find(|(e, ..)| e.name == "rho_ratio")
            .unwrap_or_else(|| panic!("no view of `rho_ratio`"));
        check_guard(
            e.name,
            &wgsl.replace(GUARD_TEST, "bitcast<u32>(raw) == 0x7fc00000u"),
        );
    }
);

#[cfg(feature = "controls")]
mod non_finite_guard_order {
    use super::*;
    negative_control!(
        numeric_view_template_non_finite_guard_on_bits,
        "`d_min`'s guard before its unset line would draw the unset +∞ invalid",
        expected = "`d_min`'s guard comes before its sentinel's or unset value's line",
        {
            let (e, _, wgsl) = numeric_views()
                .into_iter()
                .find(|(e, ..)| e.name == "d_min")
                .unwrap_or_else(|| panic!("no view of `d_min`"));
            let swapped = wgsl
                .replace(UNSET, "@@")
                .replace(GUARD, UNSET)
                .replace("@@", GUARD);
            check_guard(e.name, &swapped);
        }
    );
}

#[cfg(feature = "controls")]
mod non_finite_guard_literal {
    use super::*;
    negative_control!(
        numeric_view_template_non_finite_guard_on_bits,
        "a view comparing with an infinite literal, past f32's range",
        expected = "writes an infinite literal `1e39`",
        check_guard(
            "probe",
            &format!(
                "fn colour(ctx: Ctx) -> vec3<f32> {{\n    let raw = 0.0;\n{GUARD}\n    \
                 if (raw > 1e39) {{ return vec3<f32>(0.0); }}\n}}\n"
            )
        )
    );
}

/// The pole values and every NaN: f32 `+∞` and `−∞` by their bits, the canonical quiet NaN, a quiet NaN of other
/// bits, a negative NaN and a signalling one.
const NON_FINITE: [u32; 6] = [
    0x7f80_0000,
    0xff80_0000,
    0x7fc0_0000,
    0x7fc0_0001,
    0xffc0_0000,
    0x7f80_0001,
];

/// Checks that each of `views`, through `shown` (its CPU twin), draws every [`NON_FINITE`] value invalid, but its
/// unset value "not yet"; and the largest finite f32, either sign, and 0 off the hatch; in both `RANGE_AUTO` modes.
fn check_non_finite(
    views: &[(Entry, NumericView, String)],
    shown: impl Fn(&NumericView, f32, bool) -> Shown,
) {
    for (e, n, _) in views {
        let unset = match n.sentinel {
            Some(Sentinel::Unset { bits }) => Some(bits),
            _ => None,
        };
        for auto in [false, true] {
            for bits in NON_FINITE {
                let x = f32::from_bits(bits);
                let got = shown(n, x, auto);
                let want = if unset == Some(bits) {
                    Shown::NotYet
                } else {
                    Shown::Invalid
                };
                assert_eq!(
                    got, want,
                    "`{}` draws {x} ({bits:#010x}) as {got:?}",
                    e.name
                );
            }
            for x in [f32::MAX, -f32::MAX, 0.0] {
                let got = shown(n, x, auto);
                assert!(
                    !matches!(got, Shown::Invalid | Shown::NotYet),
                    "`{}` draws the finite {x} as {got:?}",
                    e.name
                );
            }
        }
    }
}

/// The views' twin, `RANGE_AUTO` `auto`, over a measured `[−1, 1]` and a horizon of 1000.
fn twin(n: &NumericView, x: f32, auto: bool) -> Shown {
    n.shown(x, auto, [-1.0, 1.0], 1000)
}

/// A twin whose guard tests the canonical quiet NaN alone, as TASK-M1-09 built it: the controls' wrong twin.
#[cfg(feature = "controls")]
fn nan_alone(n: &NumericView, x: f32, auto: bool) -> Shown {
    if x.to_bits() == 0x7fc0_0000 {
        return Shown::Invalid;
    }
    match n.sentinel {
        Some(Sentinel::Unset { bits }) if x.to_bits() == bits => return Shown::NotYet,
        Some(Sentinel::Literal(s)) if f64::from(x) == s => {
            return Shown::Literal(n.compact(f64::from(x)))
        }
        _ => {}
    }
    let ([lo, hi], meas) = n.range([-1.0, 1.0], 1000);
    let (l, h) = if auto { (meas[0], meas[1]) } else { (lo, hi) };
    let raw = n.compact(f64::from(x));
    let t = if h == l {
        0.0
    } else {
        ((raw - l) / (h - l)).clamp(0.0, 1.0)
    };
    Shown::Ramp { ramp: n.ramp(), t }
}

#[test]
fn numeric_view_template_non_finite_is_invalid_on_the_twin() {
    let views = numeric_views();
    for field in ["rho_ratio", "V_0", "E_0", "d_min"] {
        assert!(
            views.iter().any(|(e, ..)| e.name == field),
            "no view of `{field}`"
        );
    }
    check_non_finite(&views, twin);
}

negative_control!(
    numeric_view_template_non_finite_is_invalid_on_the_twin,
    "a guard that tests NaN alone draws `rho_ratio`'s +∞ at the top of the ramp",
    expected = "`rho_ratio` draws inf (0x7f800000) as Ramp { ramp: Viridis, t: 1.0 }",
    check_non_finite(
        &numeric_views()
            .into_iter()
            .filter(|(e, ..)| e.name == "rho_ratio")
            .collect::<Vec<_>>(),
        nan_alone
    )
);

#[cfg(feature = "controls")]
mod non_finite_twin_order {
    use super::*;
    negative_control!(
        numeric_view_template_non_finite_is_invalid_on_the_twin,
        "a twin testing the guard before `d_min`'s unset value draws the unset +∞ invalid",
        expected = "`d_min` draws inf (0x7f800000) as Invalid",
        check_non_finite(
            &numeric_views()
                .into_iter()
                .filter(|(e, ..)| e.name == "d_min")
                .collect::<Vec<_>>(),
            |n, x, auto| {
                if numeric::non_finite(x) {
                    Shown::Invalid
                } else {
                    twin(n, x, auto)
                }
            }
        )
    );
}

/// Checks that each view defaults `RANGE_AUTO` to 1 exactly where its ledger range is unbounded and it is not cyclic,
/// in the view and in its header.
fn check_defaults(views: &[(Entry, NumericView, String)]) {
    let (mut unbounded, mut bounded) = (0, 0);
    for (e, n, wgsl) in views {
        let finite = |b: ledger::schema::Bound| match b {
            ledger::schema::Bound::Closed(v) | ledger::schema::Bound::Open(v) => v.is_finite(),
            _ => false,
        };
        let open = !(finite(e.range.lo) && finite(e.range.hi));
        let want = open && e.scale != Scale::Cyclic;
        if open {
            unbounded += 1;
        } else {
            bounded += 1;
        }
        let header = format!("// @uniform RANGE_AUTO: u32 = {} [0, 1]", u32::from(want));
        assert!(
            n.range_auto == want && wgsl.contains(&header),
            "`{}` does not default to RANGE_AUTO = {}",
            e.name,
            u32::from(want)
        );
    }
    assert!(
        unbounded > 0 && bounded > 0,
        "{unbounded} unbounded, {bounded} bounded"
    );
}

#[test]
fn numeric_view_template_unbounded_defaults_range_auto() {
    check_defaults(&numeric_views());
}

negative_control!(
    numeric_view_template_unbounded_defaults_range_auto,
    "views generated with RANGE_AUTO = 0 throughout miss the unbounded fields' default",
    expected = "does not default to RANGE_AUTO = 1",
    {
        let l = ledger::layout();
        let entries = entries(&l);
        let views: Vec<_> = numeric_views()
            .into_iter()
            .map(|(e, n, _)| {
                let wgsl =
                    numeric_view(&l.words, &entries, e.name, Some(false)).unwrap_or_default();
                (e, n.with_range_auto(false), wgsl)
            })
            .collect();
        check_defaults(&views);
    }
);

#[test]
fn numeric_view_template_has_no_view_for_the_uncoloured() {
    let l = ledger::layout();
    for e in entries(&l) {
        let none = matches!(e.scale, Scale::Categorical(_) | Scale::Flag)
            || e.floor.is_some()
            || matches!(e.ty, ledger::schema::FieldType::Vector { .. });
        assert_eq!(
            NumericView::of(&e).is_none(),
            none,
            "`{}`: a numeric view only for a numeric scalar with no floor",
            e.name
        );
    }
    for field in ["energy_drift", "Lz_drift", "state", "r"] {
        assert!(
            numeric_view(&l.words, &entries(&l), field, None).is_none(),
            "`{field}` keeps its view"
        );
    }
}

negative_control!(
    numeric_view_template_has_no_view_for_the_uncoloured,
    "the drifts, given a numeric view, would lose R-381's symlog default",
    expected = "keeps its view",
    {
        let l = ledger::layout();
        let field = "ftle";
        assert!(
            numeric_view(&l.words, &entries(&l), field, None).is_none(),
            "`{field}` keeps its view"
        );
    }
);

/// Checks that the header of `wgsl` declares `RANGE_AUTO: u32 = <on> [0, 1]` and `u_range: vec2<f32>`, by the
/// assembler's parser.
fn check_round_trip(wgsl: &str, on: bool) {
    let d = Declaration::parse(wgsl).unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<&str> = d.uniforms.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["RANGE_AUTO", "u_range"], "the view's uniforms");
    let r = &d.uniforms[0];
    assert_eq!(r.ty, UniformType::U32);
    assert_eq!(r.range, Some((0.0, 1.0)));
    assert_eq!(
        r.default,
        vec![f64::from(u32::from(on))],
        "the header does not give the param back"
    );
    assert_eq!(d.uniforms[1].ty, UniformType::Vec2);
}

#[test]
fn numeric_view_template_range_auto_round_trips() {
    let l = ledger::layout();
    let entries = entries(&l);
    for field in ["ftle", "d_min", "rho_angle", "E_0", "length"] {
        for on in [false, true] {
            let wgsl = numeric_view(&l.words, &entries, field, Some(on))
                .unwrap_or_else(|| panic!("no numeric view of `{field}`"));
            check_round_trip(&wgsl, on);
        }
    }
}

negative_control!(
    numeric_view_template_range_auto_round_trips,
    "a generator ignoring the param writes the field's default back",
    expected = "does not give the param back",
    {
        let l = ledger::layout();
        let wgsl = numeric_view(&l.words, &entries(&l), "ftle", Some(true)).unwrap_or_default();
        check_round_trip(&wgsl, false);
    }
);

/// Checks that `float` writes each of `cases` as its literal.
fn check_floats(cases: &[(f64, &str)]) {
    for &(x, want) in cases {
        assert_eq!(numeric::float(x), want, "{x} is not written as {want}");
    }
}

/// The template's numbers are WGSL f32 literals: the f32's shortest round-trip form, with a decimal point unless it
/// has one or an exponent already.
#[test]
fn numeric_view_template_floats_are_wgsl_literals() {
    check_floats(&[
        (1.0, "1.0"),
        (0.0, "0.0"),
        (-2.0, "-2.0"),
        (2.5, "2.5"),
        (76.0, "76.0"),
        (1e-8, "1e-8"),
        (1e20, "1e20"),
        (LOG_FLOOR_D_MIN.number(), "6.1035156e-5"),
        (LOG_FLOOR_DE_MAX.number(), "9.536743e-7"),
        (LOG_FLOOR_CLOSURE_MIN.number(), "1.1920929e-7"),
        (numeric::cyclic_period(), "6.2831855"),
        (f64::from(f32::MAX), "3.4028235e38"),
    ]);
}

negative_control!(
    numeric_view_template_floats_are_wgsl_literals,
    "an integer-valued number written without its decimal point is no f32 literal",
    expected = "is not written as",
    check_floats(&[(76.0, "76")])
);

/// Checks that `float` refuses each of `cases`, a value with no WGSL f32 literal, by a panic naming it.
fn check_refused(cases: &[f64]) {
    for &x in cases {
        let got = std::panic::catch_unwind(|| numeric::float(x));
        match got {
            Ok(s) => panic!("{x} is written as `{s}`, not refused"),
            Err(e) => {
                let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
                assert!(msg.contains("has no WGSL literal"), "{x}: {msg}");
            }
        }
    }
}

/// WGSL has no literal for an infinity or a NaN: `float` refuses a value that is not finite as an f32, an f64 past
/// f32's range included (applied per R-369, code review 5469198081 N1).
#[test]
fn numeric_view_template_floats_refuse_non_finite() {
    check_refused(&[f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 1e39, -1e39]);
}

negative_control!(
    numeric_view_template_floats_refuse_non_finite,
    "a finite value, which has its literal",
    expected = "not refused",
    check_refused(&[1.5])
);

/// Checks that the diverging view `n`'s ramp line places raw on `[-r, r]`, `r` written as `want`, on `ramp_coolwarm`.
fn check_symmetric(n: &NumericView, want: &str) {
    let wgsl = n.colour("ctx.sample.probe");
    let ramp = ramp_line(&wgsl);
    assert!(
        ramp.contains(&format!("ramp_coolwarm(range_norm(raw, -{want}, {want}, ")),
        "the diverging view is not on [-{want}, {want}]: {ramp}"
    );
    assert!(ramp.ends_with(", vec2<f32>(-m, m)));"), "{ramp}");
}

/// A diverging view with both ends fixed places raw on the symmetric range of the larger magnitude, `[-2, 2]` for
/// `[-2, 1]` and for `[-0.5, 2]`; with one end unbounded, on `[−M, M]`, `M` the larger magnitude of the fixed end and
/// the measured one (R-400: "an unbounded end takes the measured end"); with both unbounded, on the measured `[-m, m]`.
#[test]
fn numeric_view_template_diverging_fixed_is_symmetric() {
    check_symmetric(
        &view(
            Placement::Diverging,
            End::Fixed(-2.0),
            End::Fixed(1.0),
            None,
        ),
        "2.0",
    );
    check_symmetric(
        &view(
            Placement::Diverging,
            End::Fixed(-0.5),
            End::Fixed(2.0),
            None,
        ),
        "2.0",
    );
    check_symmetric(
        &view(Placement::Diverging, End::Fixed(-1.0), End::Measured, None),
        "max(abs(-1.0), abs(uniforms.u_range.y))",
    );
    check_symmetric(
        &view(Placement::Diverging, End::Measured, End::Fixed(3.0), None),
        "max(abs(uniforms.u_range.x), abs(3.0))",
    );
    check_symmetric(
        &view(Placement::Diverging, End::Measured, End::Measured, None),
        "m",
    );
}

negative_control!(
    numeric_view_template_diverging_fixed_is_symmetric,
    "a fixed diverging view is not on the measured range",
    expected = "is not on [-m, m]",
    check_symmetric(
        &view(
            Placement::Diverging,
            End::Fixed(-2.0),
            End::Fixed(1.0),
            None
        ),
        "m"
    )
);

// ── R-400 and R-403 (TASK-M1-17): the ramp follows the declared range ──────────────────────────────────────────────

/// The ramp a view of `e` must draw on (R-400, R-423, R-426): twilight for a cyclic field, cool-warm where the
/// declared (or provisional) range spans zero, viridis otherwise; a gap never spans zero.
fn want_ramp(e: &Entry) -> Ramp {
    if e.scale == Scale::Cyclic {
        Ramp::Twilight
    } else if ledger::payload::spans_zero(e) {
        Ramp::Coolwarm
    } else {
        Ramp::Viridis
    }
}

/// Checks that each view draws on the ramp its declared range gives, in the view and in its WGSL; that each on
/// cool-warm places 0 at `t = ½`, a negative value below and a positive above, fixed and auto, on the symmetric
/// range; and that the three ramps are all seen.
fn check_ramps(views: &[(Entry, NumericView, String)]) {
    let mut seen = [false; 3];
    for (e, n, wgsl) in views {
        let want = want_ramp(e);
        seen[want as usize] = true;
        let line = ramp_line(wgsl);
        assert!(
            n.ramp() == want && line.starts_with(&format!("    return {}(", want.wgsl())),
            "`{}` over {} is not on {}: {line}",
            e.name,
            e.range,
            want.wgsl()
        );
        if want != Ramp::Coolwarm {
            continue;
        }
        for auto in [false, true] {
            let at = |x: f32| match n.shown(x, auto, [-0.4, 1.6], 1) {
                Shown::Ramp { ramp, t } => {
                    assert_eq!(ramp, Ramp::Coolwarm, "`{}` at {x}", e.name);
                    t
                }
                other => panic!("`{}` shows {x} as {other:?}", e.name),
            };
            let (zero, below, above) = (at(0.0), at(-0.3), at(0.3));
            assert!(
                zero == 0.5 && below < 0.5 && above > 0.5,
                "`{}` (auto {auto}) does not place 0 at the neutral: −0.3 at {below}, 0 at {zero}, 0.3 at {above}",
                e.name
            );
            assert!(
                (above - 0.5 - (0.5 - below)).abs() < 1e-12,
                "`{}` (auto {auto}) is not symmetric about 0",
                e.name
            );
        }
    }
    assert_eq!(
        seen, [true; 3],
        "the ramps seen: viridis, twilight, cool-warm"
    );
}

#[test]
fn numeric_view_template_zero_spanning_is_coolwarm_centred_at_zero() {
    let views = numeric_views();
    check_ramps(&views);
    let coolwarm: Vec<&str> = views
        .iter()
        .filter(|(_, n, _)| n.ramp() == Ramp::Coolwarm)
        .map(|(e, ..)| e.name)
        .collect();
    for field in ["E_0", "Lz_0", "C_ty", "S", "ftle", "diffusion"] {
        assert!(coolwarm.contains(&field), "`{field}` is not on cool-warm");
    }
    // REQ-PAY-097: `q_mass`'s declared [0, 1] does not span zero (R-400, R-426); nor does `mean_y`'s declared
    // [0, 4] (REQ-PAY-098).
    assert!(!coolwarm.contains(&"q_mass"), "`q_mass` is on cool-warm");
    assert!(!coolwarm.contains(&"mean_y"), "`mean_y` is on cool-warm");
}

negative_control!(
    numeric_view_template_zero_spanning_is_coolwarm_centred_at_zero,
    "every view left on viridis, as TASK-M1-09 built it, puts E_0's zero mid-viridis",
    expected = "is not on ramp_coolwarm",
    check_ramps(
        &numeric_views()
            .into_iter()
            .map(|(e, n, wgsl)| (e, n, wgsl.replace("ramp_coolwarm(", "ramp_viridis(")))
            .collect::<Vec<_>>()
    )
);

/// The fields on `ramp_coolwarm` before R-426 (TASK-M1-17, TASK-M1-20): R-426 moves none (REQ-GEN-035);
/// REQ-PAY-097 moves `q_mass` to viridis once its range is declared [0, 1] (TASK-M2-03), and REQ-PAY-098 `mean_y`
/// once its range is declared [0, 4] (TASK-M3-13).
/// R-605's `dE_reg_final`, signed, joins them (TASK-M3-41).
const COOLWARM: [&str; 7] = [
    "S",
    "C_ty",
    "E_0",
    "Lz_0",
    "ftle",
    "diffusion",
    "dE_reg_final",
];

/// Checks that the views on `ramp_coolwarm`, in `views`, are exactly [`COOLWARM`].
fn check_coolwarm_kept(views: &[(Entry, NumericView, String)]) {
    let mut coolwarm: Vec<&str> = views
        .iter()
        .filter(|(_, n, wgsl)| {
            n.ramp() == Ramp::Coolwarm || ramp_line(wgsl).contains("ramp_coolwarm(")
        })
        .map(|(e, ..)| e.name)
        .collect();
    let mut want = COOLWARM.to_vec();
    coolwarm.sort_unstable();
    want.sort_unstable();
    assert_eq!(coolwarm, want, "the views on cool-warm changed (R-426)");
}

#[test]
fn numeric_view_template_coolwarm_views_kept_r426() {
    check_coolwarm_kept(&numeric_views());
}

negative_control!(
    numeric_view_template_coolwarm_views_kept_r426,
    "`mean_y` drawn on cool-warm, as R-426 kept it provisionally until REQ-PAY-098 declared [0, 4]",
    expected = "the views on cool-warm changed",
    check_coolwarm_kept(
        &numeric_views()
            .into_iter()
            .map(|(e, n, wgsl)| {
                let wgsl = if e.name == "mean_y" {
                    wgsl.replace("ramp_viridis(", "ramp_coolwarm(")
                } else {
                    wgsl
                };
                (e, n, wgsl)
            })
            .collect::<Vec<_>>()
    )
);

/// A one-field entry `name`: an f32 at scalar index 0, `scale` over `range`, declared, as the payload ledger writes
/// one (R-426: an uncited (−∞, ∞) would be a gap).
fn probe(name: &'static str, scale: Scale, range: Range) -> Entry {
    EntryBuilder::new(name)
        .location(Location::Scalar(0))
        .ty(FieldType::F32)
        .scale(scale)
        .range(range)
        .cited("a probe's declared range, R-400's boundary cases (dd_generation_root §3.8, R-426)")
        .provenance(ledger::schema::Provenance::Decode)
        .consumers(&[ledger::schema::Consumer::Debug])
        .build()
        .unwrap_or_else(|e| panic!("{e}"))
}

/// The ramp the template gives a `lin` field over `[lo, hi]`.
fn lin_ramp(lo: Bound, hi: Bound) -> Ramp {
    let e = probe("probe", Scale::Lin, Range { lo, hi });
    NumericView::of(&e)
        .unwrap_or_else(|| panic!("no view of a lin field"))
        .ramp()
}

/// Checks the ramp at the range's boundary: a `lin` field reaches cool-warm only when `lo < 0 < hi`; an end at 0,
/// open or closed, keeps viridis, either side.
fn check_boundary(ramp: fn(Bound, Bound) -> Ramp) {
    use Bound::{Closed, Open, Unbounded};
    let cases = [
        (Unbounded, Unbounded, Ramp::Coolwarm),
        (Closed(-1.0), Closed(1.0), Ramp::Coolwarm),
        (Open(-1e-30), Open(1e-30), Ramp::Coolwarm),
        (Closed(0.0), Unbounded, Ramp::Viridis),
        (Open(0.0), Unbounded, Ramp::Viridis),
        (Unbounded, Closed(0.0), Ramp::Viridis),
        (Unbounded, Open(0.0), Ramp::Viridis),
        (Closed(0.0), Closed(1.0), Ramp::Viridis),
        (Closed(-2.0), Closed(-1.0), Ramp::Viridis),
        (Closed(1e-30), Unbounded, Ramp::Viridis),
    ];
    for (lo, hi, want) in cases {
        let got = ramp(lo, hi);
        let range = Range { lo, hi };
        assert_eq!(got, want, "a lin field over {range} is on {got:?}");
    }
}

#[test]
fn numeric_view_template_zero_spanning_boundary() {
    check_boundary(lin_ramp);
}

negative_control!(
    numeric_view_template_zero_spanning_boundary,
    "a rule counting a closed end at 0 as spanning zero puts [0, ∞) on cool-warm",
    expected = "a lin field over [0, ∞) is on Coolwarm",
    check_boundary(|lo, hi| {
        let below = !matches!(lo, Bound::Closed(v) | Bound::Open(v) if v > 0.0);
        let above = !matches!(hi, Bound::Closed(v) | Bound::Open(v) if v < 0.0);
        if below && above {
            Ramp::Coolwarm
        } else {
            Ramp::Viridis
        }
    })
);

/// Checks that the ledger's §3.8 keys are the seven required ones, `keys`, with no signed-or-not mark (R-400: "no new
/// ledger mark").
fn check_keys(keys: &[&str]) {
    assert_eq!(
        keys,
        [
            "name",
            "location",
            "type",
            "scale",
            "range",
            "provenance",
            "consumers"
        ],
        "the ledger's required keys changed"
    );
}

/// The ledger gains no member (REQ-RENDER-084): its required keys are §3.8's, and an entry is exactly §3.8's members,
/// `declaration` being the state half of §3.8's `range` key (R-426) and `index_base` the key §3.8 leaves R-449's task
/// to choose for a body- or pair-indexed field's base (REQ-GEN-036), which the destructuring below names, each, so a
/// new one fails to compile.
#[test]
fn numeric_view_template_ledger_gains_no_member() {
    check_keys(&ledger::schema::REQUIRED_KEYS);
    for e in entries(&ledger::layout()) {
        let Entry {
            name: _,
            location: _,
            ty: _,
            scale: _,
            range: _,
            sentinel: _,
            tier_gate: _,
            overflow: _,
            floor: _,
            provenance: _,
            consumers: _,
            declaration: _,
            index_base: _,
        } = e;
    }
}

negative_control!(
    numeric_view_template_ledger_gains_no_member,
    "a `signed` key added to the ledger's required keys",
    expected = "the ledger's required keys changed",
    {
        let mut keys = ledger::schema::REQUIRED_KEYS.to_vec();
        keys.push("signed");
        check_keys(&keys);
    }
);

/// `K_0`'s and `V_0`'s views and their WGSL.
fn energies() -> [(NumericView, String); 2] {
    let views = numeric_views();
    ["K_0", "V_0"].map(|field| {
        let (_, n, wgsl) = views
            .iter()
            .find(|(e, ..)| e.name == field)
            .unwrap_or_else(|| panic!("no view of `{field}`"));
        (n.clone(), wgsl.clone())
    })
}

/// `n`'s place for `x`, with `RANGE_AUTO` `auto` and `u_range` measured over `xs`.
fn place(n: &NumericView, x: f32, auto: bool, xs: &[f32]) -> f64 {
    match n.shown(x, auto, n.measured(xs), 1) {
        Shown::Ramp { ramp, t } => {
            assert_eq!(ramp, Ramp::Viridis, "`{}` is not on ramp_viridis", n.field);
            t
        }
        other => panic!("`{}` shows {x} as {other:?}", n.field),
    }
}

/// Checks R-403's map: `K_0` and `V_0` on `ramp_viridis`, the template's `lin`, increasing in the value in both modes,
/// their headers defaulting to `RANGE_AUTO = 1`; under auto `t = 0` at the measured minimum; under fixed, `K_0`'s
/// `t = 0` at its declared 0 and `V_0`'s at its measured minimum, a positive `V_0` clamping to `t = 1`. `V_0`'s most
/// negative value is at `t = 0` in both modes.
fn check_energies([(k, kw), (v, vw)]: [(NumericView, String); 2]) {
    for (n, wgsl) in [(&k, &kw), (&v, &vw)] {
        let line = ramp_line(wgsl);
        assert!(
            n.placement == Placement::Lin && line.starts_with("    return ramp_viridis("),
            "`{}` is not on ramp_viridis, lin: {line}",
            n.field
        );
        assert!(
            n.range_auto && wgsl.contains("// @uniform RANGE_AUTO: u32 = 1 [0, 1]"),
            "`{}` does not default to RANGE_AUTO = 1",
            n.field
        );
    }
    let ks = [0.2f32, 0.45, 0.9, 1.3];
    let vs = [-2.1f32, -1.4, -0.9, -0.35];
    for auto in [false, true] {
        for (n, xs) in [(&k, &ks[..]), (&v, &vs[..])] {
            let ts: Vec<f64> = xs.iter().map(|&x| place(n, x, auto, xs)).collect();
            assert!(
                ts.windows(2).all(|w| w[0] < w[1]),
                "`{}` (auto {auto}) does not increase in the value: {ts:?}",
                n.field
            );
        }
        assert_eq!(
            place(&v, -2.1, auto, &vs),
            0.0,
            "`V_0`'s most negative value is not at t = 0 (auto {auto})"
        );
    }
    assert_eq!(
        place(&k, 0.2, true, &ks),
        0.0,
        "auto: `K_0`'s minimum at t = 0"
    );
    assert_eq!(
        place(&k, 0.0, false, &ks),
        0.0,
        "fixed: `K_0`'s declared 0 at t = 0"
    );
    assert!(
        place(&k, 0.2, false, &ks) > 0.0,
        "fixed: `K_0`'s minimum above its 0"
    );
    assert_eq!(
        place(&k, 1.3, false, &ks),
        1.0,
        "fixed: `K_0`'s top is measured"
    );
    let top = place(&v, -0.35, false, &vs);
    assert!(
        (top - (1.0 - 0.35 / 2.1)).abs() < 1e-6,
        "fixed: `V_0`'s top is not its 0: −0.35 at {top}"
    );
    assert_eq!(place(&v, 0.0, false, &vs), 1.0, "fixed: `V_0`'s 0 at t = 1");
    assert_eq!(
        place(&v, 10.0, false, &vs),
        1.0,
        "fixed: a positive `V_0` clamps to t = 1"
    );
}

#[test]
fn numeric_view_template_k0_v0_are_viridis_increasing() {
    check_energies(energies());
}

negative_control!(
    numeric_view_template_k0_v0_are_viridis_increasing,
    "`V_0` on its old `diverging` placement, before R-403, lands on cool-warm",
    expected = "`V_0` is not on ramp_viridis, lin",
    {
        let [k, (mut v, vw)] = energies();
        v.placement = Placement::Diverging;
        check_energies([k, (v, vw.replace("ramp_viridis", "ramp_coolwarm"))]);
    }
);

// ── R-423 (TASK-M1-20): `theta`, an angle, on the cyclic ramp ────────────────────────────────────────────────────────

/// Checks that `wgsl`, the generated view of `theta` (`n`), is cyclic (REQ-RENDER-085): one turn, 2π, its period;
/// `raw = fract(θ̃ / 2π)` on the fixed `[0, 1]` with `ramp_twilight`; its header defaulting to `RANGE_AUTO = 0`.
fn check_theta_view(n: &NumericView, wgsl: &str) {
    let line = ramp_line(wgsl);
    assert!(
        n.ramp() == Ramp::Twilight
            && line.starts_with(
                "    return ramp_twilight(range_norm(fract(raw / 6.2831855), 0.0, 1.0, "
            ),
        "`theta` is not on ramp_twilight at fract(θ̃ / 2π): {line}"
    );
    assert_eq!(
        n.placement,
        Placement::Cyclic {
            period: std::f64::consts::TAU
        },
        "`theta`'s period"
    );
    assert_eq!(
        (n.lo, n.hi),
        (End::Fixed(0.0), End::Fixed(1.0)),
        "`theta`'s range"
    );
    assert!(!n.range_auto, "`theta` defaults to RANGE_AUTO = 1");
    check_round_trip(wgsl, false);
}

/// `theta`'s view and generated WGSL, `RANGE_AUTO` at its default, from the ledger `entries`.
fn theta_view(entries: &[Entry]) -> (NumericView, String) {
    let l = ledger::layout();
    let e = entries
        .iter()
        .find(|e| e.name == "theta")
        .unwrap_or_else(|| panic!("no `theta` in the ledger"));
    let n = NumericView::of(e).unwrap_or_else(|| panic!("`theta` has no numeric view"));
    let wgsl = numeric_view(&l.words, entries, "theta", None)
        .unwrap_or_else(|| panic!("`theta` has a numeric view but no WGSL"));
    (n, wgsl)
}

#[test]
fn numeric_view_template_theta_is_cyclic_on_twilight() {
    let (n, wgsl) = theta_view(&entries(&ledger::layout()));
    check_theta_view(&n, &wgsl);
}

negative_control!(
    numeric_view_template_theta_is_cyclic_on_twilight,
    "`theta` as R-400 left it, lin over (−∞, ∞), is on ramp_coolwarm",
    expected = "is not on ramp_twilight",
    {
        let mut entries = entries(&ledger::layout());
        for e in entries.iter_mut().filter(|e| e.name == "theta") {
            e.scale = Scale::Lin;
        }
        let (n, wgsl) = theta_view(&entries);
        check_theta_view(&n, &wgsl);
    }
);

/// The distance between `a` and `b` modulo one turn of raw, 1: the shorter way round the cyclic ramp, so a raw of 1.0
/// (`fract` of a negative value rounding up to 1, which WGSL's `fract` allows) reads as 0.
fn turn_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(1.0);
    d.min(1.0 - d)
}

/// Checks that `raw`, the raw a cyclic view gives `θ̃`, is `fract(θ̃ / 2π)` with `fract(x) = x − ⌊x⌋`
/// (REQ-RENDER-085): `θ̃ = −π/2` gives 0.75; each `θ̃` gives its raw on `[0, 1]`, `x − ⌊x⌋` in f64; and `θ̃`, `θ̃ + 2π`
/// and `θ̃ − 2π` give the same raw modulo 1, for negative `θ̃` as for positive.
fn check_fract(raw: impl Fn(f32) -> f64) {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let quarter = raw(-FRAC_PI_2 as f32);
    assert!(
        (quarter - 0.75).abs() < 1e-6,
        "θ̃ = −π/2 gives raw {quarter}, not 0.75"
    );
    for x in [
        0.0, 1e-30, -1e-30, 0.5, -0.5, 1.0, -1.0, FRAC_PI_2, PI, -PI, 3.0, -3.0, 6.0, -6.0, 7.5,
        -7.5, 20.0, -20.0, 100.25, -100.25,
    ] {
        let theta = x as f32;
        let r = raw(theta);
        let y = f64::from(theta) / TAU;
        assert!(
            (0.0..=1.0).contains(&r),
            "θ̃ = {theta} gives raw {r}, off [0, 1]"
        );
        assert!(
            r == y - y.floor(),
            "θ̃ = {theta} gives raw {r}, not x − ⌊x⌋ = {}",
            y - y.floor()
        );
        for turn in [TAU, -TAU] {
            let other = (f64::from(theta) + turn) as f32;
            let d = turn_distance(r, raw(other));
            assert!(
                d < 1e-6,
                "θ̃ = {theta} and {other}, one turn apart, give raws {d} apart"
            );
        }
    }
}

/// The raw `theta`'s view gives `x`: its `t` on the fixed `[0, 1]`, on `ramp_twilight`.
fn theta_raw(n: &NumericView, x: f32) -> f64 {
    match n.shown(x, false, [0.0, 1.0], 1) {
        Shown::Ramp {
            ramp: Ramp::Twilight,
            t,
        } => t,
        other => panic!("`theta` shows {x} as {other:?}"),
    }
}

#[test]
fn numeric_view_template_theta_raw_is_fract_of_a_turn() {
    let (n, _) = theta_view(&entries(&ledger::layout()));
    check_fract(|x| theta_raw(&n, x));
}

negative_control!(
    numeric_view_template_theta_raw_is_fract_of_a_turn,
    "a trunc-based fract, Rust's f64::fract (x − trunc x), gives −0.25 at θ̃ = −π/2",
    expected = "not 0.75",
    check_fract(|x| (f64::from(x) / std::f64::consts::TAU).fract())
);

// ── R-401 and R-419 (TASK-M1-18): each log field's own floor (REQ-TOOL-160) ─────────────────────────────────────────

/// The proposed floors (R-71, REQ-TOOL-160), each a power of two, `(field, log2 ε_f)`: the distances 2⁻¹⁴, binary16's
/// smallest normal; the drift latches 2⁻²⁰, nearest `eps_E` and `eps_L`'s default 10⁻⁶; `closure_min` and `rho_ratio`
/// 2⁻²³, f32's spacing on `[1, 2)`.
const FLOORS: [(&str, i32); 7] = [
    ("d_min", -14),
    ("dE_max", -20),
    // R-605's regularised drift maximum, at `dE_max`'s floor (TASK-M3-41).
    ("dE_reg_max", -20),
    ("dLz_max", -20),
    ("closure_min", -23),
    ("rho_ratio", -23),
    ("r_min_pair_0", -14),
];

/// `field`'s proposed floor, from [`FLOORS`].
fn want_floor(field: &str) -> f64 {
    let (_, k) = FLOORS
        .iter()
        .find(|(f, _)| *f == field)
        .unwrap_or_else(|| panic!("`{field}` is no log field of REQ-TOOL-160's"));
    2f64.powi(*k)
}

/// `dbg_log`'s place of `x` for the floor `eps` (render contract, presentation layer).
fn dbg_log_place(x: f64, eps: f64) -> f64 {
    1.0 - 1.0 / (1.0 + (1.0 + x.abs() / eps).ln())
}

/// `field`'s floor as the constants register gives it ([`LOG_FLOORS`]; R-427), or `None` for a field with none.
fn register_floor(field: &str) -> Option<f64> {
    LOG_FLOORS
        .iter()
        .find(|(f, _)| *f == field)
        .map(|(_, k)| k.number())
}

/// Checks that the log views are exactly `floors`' fields and that each places raw at `dbg_log`'s form with its own
/// floor: its register entry gives it, confirmed at the M1 gate (R-428), `rho_ratio`'s and `r_min_pair_0`'s
/// provisionally, marked provisional until M2 (R-419), the view carries it, an f32 holds it
/// exactly, the WGSL writes it, and the CPU twin places `0`, `ε_f`, `ε_f·(e − 1)` and values about it as `dbg_log`
/// does. A field with no log view has no floor.
fn check_floors(views: &[(Entry, NumericView, String)], floors: &[(&str, i32)]) {
    let logs: Vec<&str> = views
        .iter()
        .filter(|(e, ..)| e.scale == Scale::Log)
        .map(|(e, ..)| e.name)
        .collect();
    let mut want: Vec<&str> = floors.iter().map(|(f, _)| *f).collect();
    let mut got = logs.clone();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(
        got, want,
        "the log views are not REQ-TOOL-160's six and dE_reg_max"
    );
    for &(field, k) in floors {
        let eps = 2f64.powi(k);
        let (_, n, wgsl) = views
            .iter()
            .find(|(e, ..)| e.name == field)
            .unwrap_or_else(|| panic!("no view of `{field}`"));
        assert_eq!(
            register_floor(field),
            Some(eps),
            "`{field}`'s floor is not its own, 2^{k}"
        );
        let (_, entry) = LOG_FLOORS
            .iter()
            .find(|(f, _)| *f == field)
            .unwrap_or_else(|| panic!("no register entry for `{field}`'s floor"));
        let gate = match field {
            "rho_ratio" | "r_min_pair_0" => Some("M2"),
            // proposed by TASK-M3-41, provisional until the M3 gate (R-605)
            "dE_reg_max" => Some("M3"),
            _ => None,
        };
        assert_eq!(
            entry.provisional, gate,
            "`{field}`'s floor is not marked as R-428 left it"
        );
        assert_eq!(
            n.placement,
            Placement::Log { floor: eps },
            "`{field}`'s view is not placed on its own floor, 2^{k}"
        );
        assert_eq!(
            f64::from(eps as f32),
            eps,
            "`{field}`'s floor is not exact in f32"
        );
        let form = format!(
            "1.0 - 1.0 / (1.0 + log(1.0 + abs(raw) / {})), ",
            numeric::float(eps)
        );
        assert!(
            ramp_line(wgsl).contains(&form),
            "`{field}`'s WGSL does not place raw at dbg_log's form with its floor 2^{k}: {}",
            ramp_line(wgsl)
        );
        assert_eq!(n.compact(0.0), 0.0, "`{field}` places 0 at 0");
        assert!(
            (n.compact(eps * (std::f64::consts::E - 1.0)) - 0.5).abs() < 1e-12,
            "`{field}` does not place ε_f·(e − 1) at ½"
        );
        for x in [eps / 8.0, eps, -eps, 3.0 * eps, 1e3 * eps, 1.0] {
            assert_eq!(
                n.compact(x),
                dbg_log_place(x, eps),
                "`{field}`'s twin does not place {x} at dbg_log's form with its floor 2^{k}"
            );
        }
    }
    for field in [
        "ftle",
        "energy_drift",
        "Lz_drift",
        "K_0",
        "theta",
        "t_end_step",
    ] {
        assert_eq!(register_floor(field), None, "`{field}` has a display floor");
    }
}

#[test]
fn numeric_view_template_log_floors_are_each_fields_own() {
    check_floors(&numeric_views(), &FLOORS);
}

negative_control!(
    numeric_view_template_log_floors_are_each_fields_own,
    "`d_min` read against `dE_max`'s floor, the two swapped",
    expected = "`d_min`'s floor is not its own, 2^-20",
    {
        let mut floors = FLOORS;
        floors[0].1 = -20;
        floors[1].1 = -14;
        check_floors(&numeric_views(), &floors);
    }
);

#[cfg(feature = "controls")]
mod log_floors_single_eps {
    use super::*;
    negative_control!(
        numeric_view_template_log_floors_are_each_fields_own,
        "TASK-M1-09's single ε = 2⁻²⁴, which R-401 replaces, read for every field",
        expected = "is not its own, 2^-24",
        check_floors(&numeric_views(), &FLOORS.map(|(f, _)| (f, -24)))
    );
}

/// Checks that, for each pair of log fields whose floors differ, the two views place the same `|x|` differently, the
/// field with the smaller floor higher, in the CPU twin and on the ramp; and that some pair differs.
fn check_differ(views: &[(Entry, NumericView, String)]) {
    let logs: Vec<&NumericView> = views
        .iter()
        .filter(|(e, ..)| e.scale == Scale::Log)
        .map(|(_, n, _)| n)
        .collect();
    let floor = |n: &NumericView| match n.placement {
        Placement::Log { floor } => floor,
        other => panic!("`{}` is log-scaled but placed {other:?}", n.field),
    };
    let mut pairs = 0;
    for a in &logs {
        for b in &logs {
            if floor(a) >= floor(b) {
                continue;
            }
            pairs += 1;
            for x in [1e-6f32, 1e-3, 0.25, 4.0] {
                let (ta, tb) = (t(a, x), t(b, x));
                assert!(
                    a.compact(f64::from(x)) > b.compact(f64::from(x)) && ta > tb,
                    "`{}` and `{}`, floors {} and {}, do not place {x} apart: {ta:?}, {tb:?}",
                    a.field,
                    b.field,
                    floor(a),
                    floor(b)
                );
            }
        }
    }
    assert!(pairs > 0, "no two log fields have different floors");
}

#[test]
fn numeric_view_template_log_floors_place_the_same_x_differently() {
    check_differ(&numeric_views());
}

negative_control!(
    numeric_view_template_log_floors_place_the_same_x_differently,
    "every log view on one floor, TASK-M1-09's single ε",
    expected = "no two log fields have different floors",
    check_differ(
        &numeric_views()
            .into_iter()
            .map(|(e, mut n, wgsl)| {
                if let Placement::Log { .. } = n.placement {
                    n.placement = Placement::Log {
                        floor: 2f64.powi(-24),
                    };
                }
                (e, n, wgsl)
            })
            .collect::<Vec<_>>()
    )
);

/// Checks that the view of a log field named `name` with no ledger `floor` is refused when `name` has no display floor
/// of its own (R-401: no default), by a panic naming it, and given one otherwise.
fn check_refused_floor(name: &'static str, refused: bool) {
    let e = probe(
        name,
        Scale::Log,
        Range {
            lo: Bound::Open(0.0),
            hi: Bound::Unbounded,
        },
    );
    let got = std::panic::catch_unwind(|| NumericView::of(&e));
    match got {
        Ok(n) => assert!(
            !refused,
            "`{name}`, log-scaled with no floor, is not refused: {n:?}"
        ),
        Err(p) => {
            let msg = p.downcast_ref::<String>().cloned().unwrap_or_default();
            assert!(
                refused
                    && msg.contains(&format!("`{name}` is log-scaled"))
                    && msg.contains("R-401"),
                "`{name}` is refused: {msg}"
            );
        }
    }
}

#[test]
fn numeric_view_template_log_field_without_a_floor_is_refused() {
    check_refused_floor("probe", true);
    check_refused_floor("closure_min", false);
}

negative_control!(
    numeric_view_template_log_field_without_a_floor_is_refused,
    "a field with its own floor, read as one that has none",
    expected = "is not refused",
    check_refused_floor("rho_ratio", true)
);

/// An f32's exponent field, all ones: the non-finite guard's mask and value (it replaced lowering Part 3a's
/// canonical quiet NaN, 0x7FC0_0000, as the guard's bits).
const NON_FINITE_MASK: u32 = 0x7F80_0000;

/// f32 +∞'s bits: f16 +∞ (0x7C00) widened by `unpack2x16float`.
const F32_INF: u32 = 0x7F80_0000;

/// The fields whose unset value is +∞, drawn "not yet": `d_min`'s, f16 +∞, and `closure_min`'s, f32 +∞
/// before departure (payload §1).
const UNSET_INF: [&str; 2] = ["d_min", "closure_min"];

/// The log-scaled numeric fields with no ledger `floor`: six, and the regularised drift's maximum, `dE_reg_max`, the
/// seventh, with its own register floor.
const LOG_FIELDS: [&str; 7] = [
    "d_min",
    "dE_max",
    "dE_reg_max",
    "dLz_max",
    "closure_min",
    "rho_ratio",
    "r_min_pair_0",
];

/// The floor of the log field `f`, `ε_f`: its own constants-register entry, `log_floor_<f>`.
fn eps(f: &str) -> f32 {
    let name = format!("log_floor_{f}");
    ledger::constants::REGISTER
        .iter()
        .find(|k| k.name == name)
        .unwrap_or_else(|| panic!("the register holds no `{name}`"))
        .number() as f32
}

fn payload_entries() -> Vec<Entry> {
    ledger::gen::validate(&ledger::layout()).unwrap_or_else(|e| panic!("{e}"))
}

/// Whether the template colours `e`, from its §3.8 metadata alone.
fn is_numeric(e: &Entry) -> bool {
    !matches!(e.ty, FieldType::Vector { .. })
        && e.floor.is_none()
        && matches!(
            e.scale,
            Scale::Lin | Scale::Log | Scale::Cyclic | Scale::Diverging
        )
}

fn finite(b: Bound) -> Option<f64> {
    match b {
        Bound::Closed(v) | Bound::Open(v) if v.is_finite() => Some(v),
        _ => None,
    }
}

/// Whether `e`'s declared range spans zero, `lo < 0 < hi`, either end possibly unbounded: an end at 0,
/// open or closed, does not.
fn spans_zero(e: &Entry) -> bool {
    let below = match e.range.lo {
        Bound::Closed(v) | Bound::Open(v) => v < 0.0,
        Bound::Unbounded => true,
    };
    let above = match e.range.hi {
        Bound::Closed(v) | Bound::Open(v) => v > 0.0,
        Bound::Unbounded => true,
    };
    below && above
}

/// Whether `e`'s view is on `ramp_coolwarm`, symmetric about 0: a `lin` or `diverging` field whose declared range
/// spans zero (only such a field is `diverging`).
fn is_coolwarm(e: &Entry) -> bool {
    matches!(e.scale, Scale::Lin | Scale::Diverging) && spans_zero(e)
}

/// A step index (render_gui_spec §10.1: "a `u16` step index `[0, horizon_steps]`").
fn is_step_index(e: &Entry) -> bool {
    e.name.ends_with("_step")
}

fn generated_path(field: &str) -> PathBuf {
    PathBuf::from(crate::manifest_dir())
        .join("../render/frag/debug/generated")
        .join(format!("{field}.wgsl"))
}

/// The checked-in view of `field`.
fn checked_in(field: &str) -> String {
    let p = generated_path(field);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// `s` without whitespace.
fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The statements of `colour()`'s body, trimmed.
fn body_lines(wgsl: &str) -> Vec<String> {
    let start = wgsl
        .find("fn colour(ctx: Ctx) -> vec3<f32> {")
        .unwrap_or_else(|| panic!("no colour() in:\n{wgsl}"));
    wgsl[start..]
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|l| *l != "}")
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The text of the call `name(...)`'s arguments, split at its top-level commas.
fn call_args(text: &str, name: &str) -> Option<Vec<String>> {
    let at = text.find(&format!("{name}("))? + name.len() + 1;
    let mut depth = 0i32;
    let mut args = vec![String::new()];
    for c in text[at..].chars() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(args.iter().map(|a| a.trim().to_owned()).collect()),
            ')' => depth -= 1,
            ',' if depth == 0 => {
                args.push(String::new());
                continue;
            }
            _ => {}
        }
        args.last_mut().unwrap().push(c);
    }
    None
}

/// Every comparison in `wgsl` whose two operands are the same text: a self-comparison, which fast-math may fold away
/// (a self-comparison is no NaN test).
fn self_comparisons(wgsl: &str) -> Vec<String> {
    let b = wgsl.as_bytes();
    let mut out = Vec::new();
    for op in ["!=", "=="] {
        for (at, _) in wgsl.match_indices(op) {
            let mut depth = 0i32;
            let mut l = at;
            while l > 0 {
                let c = b[l - 1];
                match c {
                    b')' => depth += 1,
                    b'(' if depth == 0 => break,
                    b'(' => depth -= 1,
                    b',' | b'&' | b'|' | b'{' | b';' | b'\n' if depth == 0 => break,
                    _ => {}
                }
                l -= 1;
            }
            let mut depth = 0i32;
            let mut r = at + 2;
            while r < b.len() {
                let c = b[r];
                match c {
                    b'(' => depth += 1,
                    b')' if depth == 0 => break,
                    b')' => depth -= 1,
                    b',' | b'&' | b'|' | b'{' | b';' | b'\n' if depth == 0 => break,
                    _ => {}
                }
                r += 1;
            }
            let (lhs, rhs) = (squash(&wgsl[l..at]), squash(&wgsl[at + 2..r]));
            if !lhs.is_empty() && lhs == rhs {
                out.push(format!("{lhs} {op} {rhs}"));
            }
        }
    }
    out
}

/// A WGSL f32 literal's value.
fn lit(s: &str) -> f32 {
    s.trim()
        .trim_end_matches('f')
        .parse::<f32>()
        .unwrap_or_else(|e| panic!("`{s}` is no f32 literal: {e}"))
}

/// The `RANGE_AUTO` default `e`'s view must carry: 1 for an unbounded ledger range, 0 for a bounded one, and 0 for a
/// cyclic field, which sits on its fixed [0, 1] (render_gui_spec §10.1).
fn range_auto_default(e: &Entry) -> f64 {
    let bounded = finite(e.range.lo).is_some() && finite(e.range.hi).is_some();
    if bounded || e.scale == Scale::Cyclic {
        0.0
    } else {
        1.0
    }
}

/// Checks `wgsl`, the view of `e`, against the template and its scale's `raw`.
fn check_view_template(e: &Entry, wgsl: &str) {
    let f = e.name;
    let selfs = self_comparisons(wgsl);
    assert!(
        selfs.is_empty(),
        "`{f}`'s view has a self-comparison: {selfs:?}"
    );
    assert!(!wgsl.contains("isnan"), "`{f}`'s view tests NaN with isnan");

    // The header: RANGE_AUTO and u_range, and nothing else.
    let decl = Declaration::parse(wgsl).unwrap_or_else(|e| panic!("`{f}`: {e:?}"));
    let names: Vec<&str> = decl.uniforms.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["RANGE_AUTO", "u_range"], "`{f}`'s view's uniforms");
    let ra = &decl.uniforms[0];
    assert!(
        ra.ty == UniformType::U32 && ra.range == Some((0.0, 1.0)),
        "`{f}`'s RANGE_AUTO is not a u32 in [0, 1]: {ra:?}"
    );
    assert_eq!(
        ra.default,
        vec![range_auto_default(e)],
        "`{f}`'s RANGE_AUTO default for its ledger range {:?}",
        e.range
    );
    assert_eq!(
        decl.uniforms[1].ty,
        UniformType::Vec2,
        "`{f}`'s u_range type"
    );

    // The body: `let raw`, a sentinel's or unset value's line, the guard, the ramp (the guard follows the
    // sentinel's or unset value's line, render_gui_spec §10.1).
    let lines = body_lines(wgsl);
    assert!(
        lines.len() >= 3 && lines[0].starts_with("let raw = "),
        "`{f}`'s colour() does not bind raw first: {lines:?}"
    );
    let g = 1 + usize::from(e.sentinel.is_some());
    assert!(
        lines.len() > g + 1,
        "`{f}`'s colour() is too short: {lines:?}"
    );
    assert_eq!(
        squash(&lines[g]),
        squash(&format!(
            "if ((bitcast<u32>(raw) & {NON_FINITE_MASK:#010x}u) == {NON_FINITE_MASK:#010x}u) {{ return debug_invalid(ctx.frag_xy); }}"
        )),
        "`{f}`'s line after raw and its sentinel's is not the bitcast non-finite guard returning the hatch"
    );
    let last = lines.last().unwrap();
    let ramp = if e.scale == Scale::Cyclic {
        "ramp_twilight"
    } else if is_coolwarm(e) {
        "ramp_coolwarm"
    } else {
        "ramp_viridis"
    };
    assert!(
        last.starts_with(&format!("return {ramp}(range_norm(")),
        "`{f}`'s last line is not `return {ramp}(range_norm(…))`: {last}"
    );
    let args = call_args(last, "range_norm").unwrap_or_else(|| panic!("`{f}`: {last}"));
    assert_eq!(args.len(), 5, "`{f}`'s range_norm arguments: {args:?}");
    assert!(
        args[3].contains("RANGE_AUTO"),
        "`{f}`'s range_norm is not switched by RANGE_AUTO: {args:?}"
    );
    let middle: Vec<String> = lines[1..g]
        .iter()
        .chain(&lines[g + 1..lines.len() - 1])
        .cloned()
        .collect();
    let lets: Vec<&String> = middle.iter().filter(|l| l.starts_with("let ")).collect();
    let meas_ok = args[4].contains("u_range") || lets.iter().all(|l| l.contains("u_range"));
    assert!(meas_ok, "`{f}`'s measured range is not u_range's: {args:?}");

    // raw' and the fixed [lo, hi], by scale.
    let raw = squash(&args[0]);
    match e.scale {
        Scale::Log => {
            let want = "1.0-1.0/(1.0+log(1.0+abs(raw)/";
            assert!(
                raw.starts_with(want) && raw.ends_with("))"),
                "`{f}`'s log view does not place raw at dbg_log's form: {raw}"
            );
            let e_lit = &raw[want.len()..raw.len() - 2];
            assert_eq!(
                lit(e_lit).to_bits(),
                eps(f).to_bits(),
                "`{f}`'s log floor ε is {e_lit}, not its register entry `log_floor_{f}`"
            );
            assert!(
                lit(&args[1]) == 0.0 && lit(&args[2]) == 1.0,
                "`{f}`'s log view is not on the fixed [0, 1]: {args:?}"
            );
        }
        Scale::Cyclic => {
            let want = "fract(raw/";
            assert!(
                raw.starts_with(want) && raw.ends_with(')'),
                "`{f}`'s cyclic view does not place raw at fract(raw / period): {raw}"
            );
            let p = &raw[want.len()..raw.len() - 1];
            assert_eq!(
                lit(p).to_bits(),
                (std::f64::consts::TAU as f32).to_bits(),
                "`{f}`'s cyclic period is {p}, not 2π"
            );
            assert!(
                lit(&args[1]) == 0.0 && lit(&args[2]) == 1.0,
                "`{f}`'s cyclic view is not on the fixed [0, 1]: {args:?}"
            );
        }
        Scale::Lin => {
            assert_eq!(raw, "raw", "`{f}`'s lin view compacts raw");
            if spans_zero(e) {
                let (lo, hi) = (squash(&args[1]), squash(&args[2]));
                assert!(
                    lo == format!("-{hi}") || lo == format!("-({hi})"),
                    "`{f}`'s zero-spanning range is not symmetric about 0: {args:?}"
                );
            } else if is_step_index(e) {
                assert!(
                    lit(&args[1]) == 0.0 && squash(&args[2]).contains("horizon_steps"),
                    "`{f}`, a step index, is not on [0, horizon_steps]: {args:?}"
                );
            } else {
                for (k, (b, axis)) in [(e.range.lo, "x"), (e.range.hi, "y")]
                    .into_iter()
                    .enumerate()
                {
                    match finite(b) {
                        Some(v) => assert_eq!(
                            lit(&args[1 + k]),
                            v as f32,
                            "`{f}`'s fixed end {k} is not its ledger range's {v}: {args:?}"
                        ),
                        None => assert!(
                            squash(&args[1 + k]).contains(&format!("u_range.{axis}")),
                            "`{f}`'s unbounded end {k} is not the measured one: {args:?}"
                        ),
                    }
                }
            }
        }
        Scale::Diverging => {
            assert_eq!(raw, "raw", "`{f}`'s diverging view compacts raw");
            let (lo, hi) = (squash(&args[1]), squash(&args[2]));
            assert!(
                lo == format!("-{hi}") || lo == format!("-({hi})"),
                "`{f}`'s diverging range is not symmetric about 0: {args:?}"
            );
        }
        _ => unreachable!(),
    }

    // A stored sentinel's line or d_min's unset line, and nothing else.
    let mut want_middle = 0;
    match e.sentinel {
        Some(s) if s.is_finite() => {
            want_middle += 1;
            let line = middle
                .iter()
                .find(|l| l.contains("dbg_sentinel("))
                .unwrap_or_else(|| {
                    panic!("`{f}`'s sentinel {s} has no dbg_sentinel line: {lines:?}")
                });
            let sarg = call_args(line, "dbg_sentinel").unwrap();
            assert_eq!(
                squash(&sarg[0]),
                raw,
                "`{f}`'s sentinel is not fed the compacted value: {line}"
            );
            assert!(
                line.contains(&format!("{s}")),
                "`{f}`'s sentinel line does not test its sentinel {s}: {line}"
            );
        }
        Some(_) => {
            want_middle += 1;
            let line = middle
                .iter()
                .find(|l| l.contains("debug_not_yet"))
                .unwrap_or_else(|| {
                    panic!("`{f}`'s unset value is not drawn in the \"not yet\" style: {lines:?}")
                });
            assert_eq!(
                squash(line),
                squash(&format!(
                    "if (bitcast<u32>(raw) == {F32_INF:#010x}u) {{ return debug_not_yet(ctx.frag_xy); }}"
                )),
                "`{f}`'s unset value is not tested by its bits"
            );
        }
        None => {}
    }
    let others: Vec<&String> = middle.iter().filter(|l| !l.starts_with("let ")).collect();
    assert_eq!(
        others.len(),
        want_middle,
        "`{f}`'s colour() has lines beyond the template's: {lines:?}"
    );
    // "Not yet" is never the flat grey, in any view.
    assert!(
        !wgsl.contains("DBG_NOT_YET"),
        "`{f}`'s view draws the flat \"not yet\" grey"
    );
    if !UNSET_INF.contains(&f) {
        assert!(
            !wgsl.contains("debug_not_yet"),
            "`{f}`'s view draws the \"not yet\" style, which is d_min's and closure_min's unset values' alone"
        );
    }
}

/// Checks each numeric field's checked-in view, and that it is what the generator writes, `views` the views by field.
fn check_all(views: &[(Entry, String)]) {
    assert!(views.len() >= 20, "only {} numeric fields", views.len());
    for (e, wgsl) in views {
        check_view_template(e, wgsl);
    }
}

fn checked_in_numeric_views() -> Vec<(Entry, String)> {
    let l = ledger::layout();
    let es = payload_entries();
    es.iter()
        .filter(|e| is_numeric(e))
        .map(|e| {
            let gen = numeric_view(&l.words, &es, e.name, None)
                .unwrap_or_else(|| panic!("`{}` is numeric but has no numeric view", e.name));
            let file = checked_in(e.name);
            assert_eq!(
                gen, file,
                "`{}`'s checked-in view is not the generator's",
                e.name
            );
            (e.clone(), file)
        })
        .collect()
}

#[test]
fn numeric_view_template_every_numeric_view_is_the_template() {
    check_all(&checked_in_numeric_views());
}

negative_control!(
    numeric_view_template_every_numeric_view_is_the_template,
    "a view guarded by `raw != raw` instead of the bitcast is caught",
    expected = "has a self-comparison",
    {
        let views: Vec<(Entry, String)> = checked_in_numeric_views()
            .into_iter()
            .map(|(e, w)| {
                let w = w.replace(
                    "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u",
                    "raw != raw",
                );
                (e, w)
            })
            .collect();
        check_all(&views)
    }
);

/// More controls: each leg of the template can fail.
#[cfg(feature = "controls")]
mod numeric_view_template_controls {
    use super::*;

    fn mutated(field: &str, from: &str, to: &str) -> Vec<(Entry, String)> {
        checked_in_numeric_views()
            .into_iter()
            .map(|(e, w)| {
                let w = if e.name == field {
                    assert!(w.contains(from), "`{field}` has no `{from}`");
                    w.replace(from, to)
                } else {
                    w
                };
                (e, w)
            })
            .collect()
    }

    mod guard_returns_ramp {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a NaN guard that returns the ramp's start rather than the hatch is caught",
            expected = "is not the bitcast non-finite guard",
            check_all(&mutated(
                "ftle",
                "return debug_invalid(ctx.frag_xy);",
                "return ramp_viridis(0.0);"
            ))
        );
    }

    mod log_eps {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a log view with the replaced single ε = 2^-24 in place of its own floor 2^-23 is caught",
            expected = "not its register entry",
            check_all(&mutated("closure_min", "1.1920929e-7", "5.9604645e-8"))
        );
    }

    mod cyclic_period {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a cyclic view with period π is caught",
            expected = "not 2π",
            check_all(&mutated("rho_angle", "6.2831855", "3.1415927"))
        );
    }

    mod cyclic_ramp {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a cyclic view on viridis is caught",
            expected = "is not `return ramp_twilight",
            check_all(&mutated("rho_angle", "ramp_twilight", "ramp_viridis"))
        );
    }

    mod zero_spanning_on_viridis {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a zero-spanning field (E_0) on viridis is caught",
            expected = "is not `return ramp_coolwarm",
            check_all(&mutated("E_0", "ramp_coolwarm", "ramp_viridis"))
        );
    }

    mod one_signed_on_coolwarm {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a one-signed field (V_0) on cool-warm is caught",
            expected = "is not `return ramp_viridis",
            check_all(&mutated("V_0", "ramp_viridis", "ramp_coolwarm"))
        );
    }

    mod zero_spanning_asymmetric {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a zero-spanning lin field (C_ty) on its measured, asymmetric range is caught",
            expected = "is not symmetric about 0",
            check_all(&mutated(
                "C_ty",
                "raw, -m, m,",
                "raw, uniforms.u_range.x, m,"
            ))
        );
    }

    mod unset_flat_grey {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "d_min's unset value drawn in the flat grey is caught",
            expected = "is not drawn in the \"not yet\" style",
            check_all(&mutated(
                "d_min",
                "debug_not_yet(ctx.frag_xy)",
                "DBG_NOT_YET"
            ))
        );
    }

    mod unset_float_compare {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "d_min's unset value tested by a float comparison is caught",
            expected = "is not tested by its bits",
            check_all(&mutated(
                "d_min",
                "bitcast<u32>(raw) == 0x7f800000u",
                "raw == 1.0 / 0.0"
            ))
        );
    }

    mod unset_flat_grey_closure_min {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "closure_min's unset value drawn in the flat grey is caught",
            expected = "`closure_min`'s unset value is not drawn in the \"not yet\" style",
            check_all(&mutated(
                "closure_min",
                "debug_not_yet(ctx.frag_xy)",
                "DBG_NOT_YET"
            ))
        );
    }

    mod unset_float_compare_closure_min {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "closure_min's unset value tested by a float comparison is caught",
            expected = "`closure_min`'s unset value is not tested by its bits",
            check_all(&mutated(
                "closure_min",
                "bitcast<u32>(raw) == 0x7f800000u",
                "raw == 1.0 / 0.0"
            ))
        );
    }

    mod not_yet_elsewhere {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a view other than d_min's and closure_min's naming the \"not yet\" style is caught (its template's \
             lines are checked above, so the name goes in its header)",
            expected = "`dE_max`'s view draws the \"not yet\" style",
            check_all(&mutated(
                "dE_max",
                "Its colouring is the numeric template",
                "Its colouring, debug_not_yet(ctx.frag_xy), is the numeric template"
            ))
        );
    }

    mod step_range {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "t_end_step on its ledger [0, 65535] rather than [0, horizon_steps] is caught",
            expected = "is not on [0, horizon_steps]",
            check_all(&mutated(
                "t_end_step",
                "f32(ctx.params.horizon_steps)",
                "65535.0"
            ))
        );
    }

    mod masked {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "a view masking a failed state is caught",
            expected = "has lines beyond the template's",
            check_all(&mutated(
                "dE_max",
                "    return ramp_viridis(",
                "    if (ctx.sample.state == 4u) { return debug_invalid(ctx.frag_xy); }\n    return ramp_viridis("
            ))
        );
    }

    mod range_auto_default {
        use super::*;
        negative_control!(
            numeric_view_template_every_numeric_view_is_the_template,
            "an unbounded field whose RANGE_AUTO defaults to 0 is caught",
            expected = "RANGE_AUTO default for its ledger range",
            check_all(&mutated(
                "ftle",
                "@uniform RANGE_AUTO: u32 = 1",
                "@uniform RANGE_AUTO: u32 = 0"
            ))
        );
    }
}

// ── The log fields, ε ───────────────────────────────────────────────────────────────────────────────

/// The numeric log fields are exactly the statement's six and `dE_reg_max`, and the drifts (with a ledger floor) are no numeric view.
fn check_log_fields(es: &[Entry]) {
    let got: BTreeSet<&str> = es
        .iter()
        .filter(|e| is_numeric(e) && e.scale == Scale::Log)
        .map(|e| e.name)
        .collect();
    let want: BTreeSet<&str> = LOG_FIELDS.into_iter().collect();
    assert_eq!(
        got, want,
        "the log fields with no ledger floor are not the documented six and dE_reg_max"
    );
    let l = ledger::layout();
    for drift in ["energy_drift", "Lz_drift"] {
        assert!(
            numeric_view(&l.words, es, drift, None).is_none(),
            "`{drift}` takes the template, not the diagnostic view"
        );
    }
}

#[test]
fn numeric_view_template_log_fields_are_req_tool_160s() {
    check_log_fields(&payload_entries());
}

negative_control!(
    numeric_view_template_log_fields_are_req_tool_160s,
    "a seventh log field is caught",
    expected = "are not the documented six",
    {
        let mut es = payload_entries();
        let k = es.iter().position(|e| e.name == "ftle").unwrap();
        es[k].scale = Scale::Log;
        check_log_fields(&es)
    }
);

// ── render_gui_spec §10.1 gives the period ──────────────────────────────────────────────────────────

/// render_gui_spec §10.1's text.
fn spec_10_1() -> String {
    let p =
        PathBuf::from(crate::manifest_dir()).join("../../docs/gui/principia_render_gui_spec.md");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let start = text
        .find("### 10.1 The shared prelude library")
        .expect("§10.1");
    let rest = &text[start + 4..];
    let end = rest.find("\n## ").unwrap_or(rest.len());
    rest[..end].to_owned()
}

fn check_period_defined(section: &str) {
    let flat = section.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("cyclic period is one turn, 2π") && flat.contains("radians"),
        "render_gui_spec §10.1 does not give the cyclic period 2π, in radians"
    );
    assert!(
        flat.contains("REQ-TOOL-161"),
        "render_gui_spec §10.1's period does not cite REQ-TOOL-161"
    );
}

#[test]
fn numeric_view_template_spec_defines_the_cyclic_period() {
    check_period_defined(&spec_10_1());
}

negative_control!(
    numeric_view_template_spec_defines_the_cyclic_period,
    "§10.1 without the period is caught",
    expected = "does not give the cyclic period",
    check_period_defined(&spec_10_1().replace("2π", "τ/2"))
);

// ── RANGE_AUTO, node param ↔ code ─────────────────────────────────────────────────────────────────

/// For every numeric field and each value of the param, the generated header's `RANGE_AUTO` default is the param, read
/// back by `Declaration::parse`; the two views differ in that line alone.
fn check_range_auto(gen: impl Fn(&str, Option<bool>) -> Option<String>) {
    let es = payload_entries();
    for e in es.iter().filter(|e| is_numeric(e)) {
        let f = e.name;
        let mut views = Vec::new();
        for on in [false, true] {
            let w = gen(f, Some(on)).unwrap_or_else(|| panic!("`{f}` has no view"));
            let d = Declaration::parse(&w).unwrap_or_else(|e| panic!("`{f}`: {e:?}"));
            let ra = d
                .uniforms
                .iter()
                .find(|u| u.name == "RANGE_AUTO")
                .unwrap_or_else(|| panic!("`{f}` declares no RANGE_AUTO"));
            assert_eq!(
                ra.default,
                vec![f64::from(u8::from(on))],
                "`{f}`'s RANGE_AUTO param {on} is not the code's default"
            );
            views.push(w);
        }
        let differ: Vec<(&str, &str)> = views[0]
            .lines()
            .zip(views[1].lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert!(
            views[0].lines().count() == views[1].lines().count()
                && differ.len() == 1
                && differ[0].0.contains("@uniform RANGE_AUTO"),
            "`{f}`: toggling RANGE_AUTO changes {differ:?}"
        );
    }
}

#[test]
fn numeric_view_template_range_auto_param_round_trips() {
    let l = ledger::layout();
    let es = payload_entries();
    check_range_auto(|f, on| numeric_view(&l.words, &es, f, on));
}

negative_control!(
    numeric_view_template_range_auto_param_round_trips,
    "a generator ignoring the param is caught",
    expected = "is not the code's default",
    {
        let l = ledger::layout();
        let es = payload_entries();
        check_range_auto(|f, _| numeric_view(&l.words, &es, f, Some(true)))
    }
);

// ── Every non-finite payload, every view: the CPU twin, the measured range and the checked-in WGSL ───────────────────
//
// Each view's CPU twin draws every non-finite f32 (each NaN payload of either sign, and ±∞) in the invalid colour in
// fixed and auto range alike, except the field's declared unset value, which keeps its "not yet" style; no finite f32
// is drawn invalid. The measured range is taken over the finite samples only. Every view's checked-in WGSL carries the
// bit test once, after the sentinel's or unset value's line and before the ramp. The sentinel each field declares is
// read from the ledger's own entry, never from the emitter's classification.

/// f32 `+∞`'s bits: `d_min`'s unset value, f16 `+∞` (0x7C00) widened, and `closure_min`'s, f32 `+∞`.
const POS_INF: u32 = 0x7F80_0000;
/// f32 `−∞`'s bits: `V_0`'s and `E_0`'s value at the collision pole.
const NEG_INF: u32 = 0xFF80_0000;
/// An f32's exponent field (IEEE 754 binary32): all ones is non-finite.
const EXP: u32 = 0x7F80_0000;
const SIGN: u32 = 0x8000_0000;
const MANT: u32 = 0x007F_FFFF;

/// The read side's `horizon_steps` the tests draw with (the golden scenes' context).
const HORIZON: u32 = 1000;

fn ledger_entries() -> Vec<Entry> {
    ledger::gen::validate(&ledger::layout()).unwrap_or_else(|e| panic!("{e}"))
}

/// Every field the catalogue generates a numeric view for, with its CPU twin and its checked-in WGSL.
fn views() -> Vec<(Entry, NumericView, String)> {
    let l = ledger::layout();
    let es = ledger_entries();
    let out: Vec<(Entry, NumericView, String)> = es
        .iter()
        .filter_map(|e| {
            let gen = numeric_view(&l.words, &es, e.name, None)?;
            let n = NumericView::of(e)
                .unwrap_or_else(|| panic!("`{}` has a numeric view but no twin", e.name));
            let p = std::path::PathBuf::from(crate::manifest_dir())
                .join("../render/frag/debug/generated")
                .join(format!("{}.wgsl", e.name));
            let file =
                std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert_eq!(
                gen, file,
                "`{}`'s checked-in view is not the generator's",
                e.name
            );
            Some((e.clone(), n, file))
        })
        .collect();
    assert!(out.len() >= 30, "only {} numeric views", out.len());
    out
}

/// The non-finite f32 bit patterns probed: `±∞`, and NaN payloads of both signs, quiet (mantissa's top bit set) and
/// signalling (clear, mantissa non-zero), at the mantissa's edges and on a stride through it.
fn non_finite_bits() -> Vec<u32> {
    let mut m: Vec<u32> = vec![
        0, // ±∞
        1,
        2,
        0x0020_0000,
        0x003F_FFFF, // the largest signalling payload
        0x0040_0000, // the canonical quiet NaN
        0x0040_0001,
        0x0055_5555,
        0x007F_FFFE,
        MANT,
    ];
    m.extend((1..MANT).step_by(7919));
    m.iter().flat_map(|&m| [EXP | m, SIGN | EXP | m]).collect()
}

/// Finite f32 bit patterns at the edges: `±0`, `±` the smallest and largest subnormal, `±` the smallest normal,
/// `±` the largest finite and the one below it, and, for every exponent below all ones, its smallest and largest
/// mantissa of each sign.
fn finite_bits() -> Vec<u32> {
    let mut v: Vec<u32> = [0, 1, MANT, 0x0080_0000, 0x7F7F_FFFF, 0x7F7F_FFFE]
        .iter()
        .flat_map(|&b| [b, SIGN | b])
        .collect();
    for e in 0..255u32 {
        for m in [0, MANT] {
            v.push(e << 23 | m);
            v.push(SIGN | e << 23 | m);
        }
    }
    v
}

/// What `field`'s view must draw for a stored non-finite `bits`, from the ledger's entry alone: its unset value's
/// "not yet" style when `bits` is the field's declared non-finite sentinel, `d_min`'s or `closure_min`'s `+∞`, else
/// the invalid colour.
fn want_non_finite(e: &Entry, bits: u32) -> Shown {
    match e.sentinel {
        Some(s) if !s.is_finite() && (s as f32).to_bits() == bits => Shown::NotYet,
        _ => Shown::Invalid,
    }
}

/// The `u_range`s the twin is drawn with: the default unit interval, and wide, narrow and reversed ones.
const U_RANGES: [[f64; 2]; 4] = [[0.0, 1.0], [-1e30, 1e30], [0.25, 0.25], [3.0, -2.0]];

/// `shown` the CPU twin under test: `NumericView::shown`, or a control's wrong one.
type Twin = fn(&NumericView, f32, bool, [f64; 2], u32) -> Shown;

fn shown_twin(n: &NumericView, x: f32, auto: bool, u: [f64; 2], h: u32) -> Shown {
    n.shown(x, auto, u, h)
}

/// Checks `shown` over every numeric view: every non-finite value invalid but the declared unset value, which is
/// "not yet"; every finite one on the ramp (or its literal sentinel), at a finite `t` in `[0, 1]`.
fn check_twin(shown: Twin) {
    let nf = non_finite_bits();
    let fin = finite_bits();
    for (e, n, _) in views() {
        let f = e.name;
        for auto in [false, true] {
            for u in U_RANGES {
                for &b in &nf {
                    let x = f32::from_bits(b);
                    assert_eq!(
                        shown(&n, x, auto, u, HORIZON),
                        want_non_finite(&e, b),
                        "`{f}` draws the non-finite {b:#010x} (auto {auto}, u_range {u:?})"
                    );
                }
                for &b in &fin {
                    let x = f32::from_bits(b);
                    match shown(&n, x, auto, u, HORIZON) {
                        Shown::Ramp { t, .. } => assert!(
                            t.is_finite() && (0.0..=1.0).contains(&t),
                            "`{f}` places the finite {b:#010x} at t = {t}"
                        ),
                        Shown::Literal(_) if e.sentinel == Some(f64::from(x)) => {}
                        other => panic!(
                            "`{f}` draws the finite {b:#010x} ({x:e}) as {other:?}, not on its ramp"
                        ),
                    }
                }
            }
        }
    }
}

#[test]
fn non_finite_twin_every_view_every_payload() {
    check_twin(shown_twin);
}

/// The ±∞ sentinels the views declare are exactly `closure_min`'s and `d_min`'s unset `+∞`, in
/// the ledger's order: a new one has no drawn style here, so it must not silently take the "not yet" style.
fn check_infinite_sentinels(es: &[Entry]) {
    let got: Vec<(&str, u32)> = es
        .iter()
        .filter_map(|e| {
            e.sentinel
                .filter(|s| !s.is_finite())
                .map(|s| (e.name, (s as f32).to_bits()))
        })
        .collect();
    assert_eq!(
        got,
        [("closure_min", POS_INF), ("d_min", POS_INF)],
        "the views' non-finite sentinels"
    );
}

#[test]
fn non_finite_twin_the_infinite_sentinels_are_the_unset_values() {
    let es: Vec<Entry> = views().into_iter().map(|(e, ..)| e).collect();
    check_infinite_sentinels(&es);
}

negative_control!(
    non_finite_twin_the_infinite_sentinels_are_the_unset_values,
    "a view declaring a second infinite sentinel (V_0 at its collision pole's -inf) is caught",
    expected = "the views' non-finite sentinels",
    {
        let es: Vec<Entry> = views()
            .into_iter()
            .map(|(mut e, ..)| {
                if e.name == "V_0" {
                    e.sentinel = Some(f64::NEG_INFINITY);
                }
                e
            })
            .collect();
        assert!(
            es.iter().any(|e| e.name == "V_0"),
            "no `V_0` view to mutate"
        );
        check_infinite_sentinels(&es)
    }
);

negative_control!(
    non_finite_twin_every_view_every_payload,
    "a twin whose guard tests the canonical NaN alone draws +inf on the ramp",
    expected = "draws the non-finite 0x7f800000",
    check_twin(|n, x, auto, u, h| {
        if x.to_bits() != 0x7FC0_0000 && x.is_nan() {
            // Keep every other NaN invalid, so the control isolates ±∞.
            return Shown::Invalid;
        }
        if x.is_infinite()
            && !matches!(n.sentinel, Some(ledger::gen::numeric::Sentinel::Unset { bits }) if bits == x.to_bits())
        {
            // ±∞ reaching the ramp, as the old guard let it: the compaction of the largest finite value.
            return n.shown(f32::MAX.copysign(x), auto, u, h);
        }
        n.shown(x, auto, u, h)
    })
);

/// More controls: the other ways the twin can be wrong.
#[cfg(feature = "controls")]
mod non_finite_twin_controls {
    use super::*;

    mod guard_before_unset {
        use super::*;
        negative_control!(
            non_finite_twin_every_view_every_payload,
            "a twin testing the non-finite guard before d_min's unset value draws its +inf invalid",
            expected = "`d_min` draws the non-finite 0x7f800000",
            check_twin(|n, x, auto, u, h| {
                // d_min's alone, so the control names it: closure_min, before it in the ledger, has its own.
                if n.field == "d_min" && x.to_bits() & EXP == EXP {
                    return Shown::Invalid;
                }
                n.shown(x, auto, u, h)
            })
        );
    }

    /// `closure_min`'s unset `+∞`, as `d_min`'s.
    mod guard_before_unset_closure_min {
        use super::*;
        negative_control!(
            non_finite_twin_every_view_every_payload,
            "a twin testing the non-finite guard before closure_min's unset value draws its +inf invalid",
            expected = "`closure_min` draws the non-finite 0x7f800000",
            check_twin(|n, x, auto, u, h| {
                if n.field == "closure_min" && x.to_bits() & EXP == EXP {
                    return Shown::Invalid;
                }
                n.shown(x, auto, u, h)
            })
        );
    }

    mod guard_too_wide {
        use super::*;
        negative_control!(
            non_finite_twin_every_view_every_payload,
            "a guard that also catches the largest finite value (a float comparison against it) is caught",
            expected = "draws the finite 0x7f7fffff",
            check_twin(|n, x, auto, u, h| {
                if x.to_bits() == 0x7F7F_FFFF {
                    return Shown::Invalid;
                }
                n.shown(x, auto, u, h)
            })
        );
    }

    mod signalling_nan_missed {
        use super::*;
        negative_control!(
            non_finite_twin_every_view_every_payload,
            "a guard that misses a signalling NaN of negative sign is caught",
            expected = "draws the non-finite 0xff800001",
            check_twin(|n, x, auto, u, h| {
                if x.to_bits() == 0xFF80_0001 {
                    return n.shown(0.0, auto, u, h);
                }
                n.shown(x, auto, u, h)
            })
        );
    }
}

// ── The measured range over the finite samples ──────────────────────────────────────────────────────────────────

/// `measured` under test: `NumericView::measured`, or a control's wrong one.
type Measure = fn(&NumericView, &[f32]) -> [f64; 2];

fn measure(n: &NumericView, xs: &[f32]) -> [f64; 2] {
    n.measured(xs)
}

/// A field's finite sample values, of both signs, a subnormal among them.
const FINITE: [f32; 6] = [0.75, -1.5, 2.25, 0.0, 9.5, 1e-40];

/// `a` and `b` interleaved, the rest of the longer appended.
fn interleave(a: &[f32], b: &[f32]) -> Vec<f32> {
    (0..a.len().max(b.len()))
        .flat_map(|k| a.get(k).into_iter().chain(b.get(k)).copied())
        .collect()
}

/// Checks `measure` over every view: the buffer `FINITE` with every non-finite probe interleaved measures as `FINITE`
/// alone, bit for bit; a `lin` view's as `FINITE`'s own `(min, max)`, and, with `±∞` beside `∓` the largest finite
/// value, as those finite ends; a buffer of non-finite values only, as an empty one; and no end is ever non-finite.
fn check_measured_over_finite(measure: Measure) {
    let nf: Vec<f32> = non_finite_bits()
        .into_iter()
        .step_by(37)
        .chain([POS_INF, NEG_INF])
        .map(f32::from_bits)
        .collect();
    for (e, n, _) in views() {
        let f = e.name;
        let fin: Vec<f32> = FINITE
            .into_iter()
            .filter(|&x| e.sentinel != Some(f64::from(x)))
            .collect();
        let mixed = interleave(&fin, &nf);
        assert_eq!(mixed.len(), fin.len() + nf.len(), "`{f}`: the mix");
        let (a, b) = (measure(&n, &mixed), measure(&n, &fin));
        assert!(
            a.iter().all(|v| v.is_finite()),
            "`{f}`'s measured range over finite values and ±inf has a non-finite end: {a:?}"
        );
        assert_eq!(
            a.map(f64::to_bits),
            b.map(f64::to_bits),
            "`{f}`'s measured range with ±inf and NaN mixed in is {a:?}, not the finite values' {b:?}"
        );
        if e.scale == Scale::Lin {
            let lo = fin.iter().copied().fold(f32::INFINITY, f32::min);
            let hi = fin.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            assert_eq!(
                a,
                [f64::from(lo), f64::from(hi)],
                "`{f}`, lin, measures the mix as {a:?}, not its finite values' (min, max)"
            );
            let edge = [
                f32::from_bits(NEG_INF),
                -f32::MAX,
                0.5,
                f32::MAX,
                f32::from_bits(POS_INF),
                f32::NAN,
            ];
            let got = measure(&n, &edge);
            assert_eq!(
                got,
                [-f64::from(f32::MAX), f64::from(f32::MAX)],
                "`{f}`, lin, measures -inf, -max, 0.5, max, +inf, NaN as {got:?}, not the finite values' (min, max)"
            );
        }
        let none = measure(&n, &nf);
        assert!(
            none.iter().all(|v| v.is_finite()),
            "`{f}`'s measured range over non-finite values only has a non-finite end: {none:?}"
        );
        assert_eq!(
            none.map(f64::to_bits),
            measure(&n, &[]).map(f64::to_bits),
            "`{f}`'s measured range over non-finite values only is {none:?}, not an empty buffer's"
        );
    }
}

#[test]
fn non_finite_measured_over_the_finite_samples() {
    check_measured_over_finite(measure);
}

negative_control!(
    non_finite_measured_over_the_finite_samples,
    "a measured range that takes -inf as its low end is caught",
    expected = "has a non-finite end",
    check_measured_over_finite(|n, xs| {
        let mut r = n.measured(xs);
        if xs.iter().any(|x| x.to_bits() == NEG_INF) {
            r[0] = f64::NEG_INFINITY;
        }
        r
    })
);

#[cfg(feature = "controls")]
mod non_finite_measured_controls {
    use super::*;

    mod nan_payload_counted {
        use super::*;
        negative_control!(
            non_finite_measured_over_the_finite_samples,
            "a measured range that counts a NaN payload's compaction as a sample is caught",
            expected = "not the finite values'",
            check_measured_over_finite(|n, xs| {
                let counted: Vec<f32> = xs
                    .iter()
                    .map(|&x| if x.is_nan() { 1e6 } else { x })
                    .collect();
                n.measured(&counted)
            })
        );
    }
}

// ── The generated WGSL ──────────────────────────────────────────────────────────────────────────────────────────

/// The statements of `colour()`'s body, trimmed.
fn trimmed_body(wgsl: &str) -> Vec<String> {
    let start = wgsl
        .find("fn colour(ctx: Ctx) -> vec3<f32> {")
        .unwrap_or_else(|| panic!("no colour() in:\n{wgsl}"));
    wgsl[start..]
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|l| *l != "}")
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The float literals in `code` (a token of digits with a `.` or an exponent), with their values.
fn valued_float_literals(code: &str) -> Vec<(String, f64)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_digit()
            && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'));
        if !starts {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len()
            && (b[i].is_ascii_alphanumeric()
                || b[i] == b'.'
                || ((b[i] == b'-' || b[i] == b'+') && matches!(b[i - 1], b'e' | b'E')))
        {
            i += 1;
        }
        let tok = &code[s..i];
        if tok.starts_with("0x") || tok.starts_with("0X") {
            continue;
        }
        let t = tok.trim_end_matches(['f', 'h', 'u', 'i']);
        if t.contains('.') || t.contains('e') || t.contains('E') {
            if let Ok(v) = t.parse::<f64>() {
                out.push((tok.to_owned(), v));
            }
        }
    }
    out
}

/// The guard line every numeric view carries.
fn guard() -> String {
    squash("if ((bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u) { return debug_invalid(ctx.frag_xy); }")
}

/// Checks one view's WGSL `wgsl` for the field `e`.
fn check_wgsl(e: &Entry, wgsl: &str) {
    let f = e.name;
    let code: String = wgsl
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    // No isinf, no infinite literal, no comparison against the largest finite value (naga rejects an infinite literal).
    assert!(!code.contains("isinf"), "`{f}`'s view tests isinf");
    assert!(!code.contains("isnan"), "`{f}`'s view tests isnan");
    for (tok, v) in valued_float_literals(&code) {
        assert!(
            (v as f32).is_finite(),
            "`{f}`'s view carries the infinite literal `{tok}`"
        );
        assert!(
            (v as f32).abs() != f32::MAX,
            "`{f}`'s view compares against the largest finite value `{tok}`"
        );
    }
    let sq = squash(&code);
    for z in ["/0.0", "/0.", "/-0.0", "/0f", "/0.0f"] {
        assert!(
            !sq.contains(&format!("{z})")) && !sq.contains(&format!("{z};")),
            "`{f}`'s view divides by zero (an infinite value): {z}"
        );
    }

    // The order: let raw; the declared sentinel's or unset value's line; the guard, exactly once; the ramp.
    let lines = trimmed_body(wgsl);
    assert!(
        lines[0].starts_with("let raw = "),
        "`{f}` does not bind raw first: {lines:?}"
    );
    let g = guard();
    let at: Vec<usize> = (0..lines.len())
        .filter(|&k| squash(&lines[k]) == g)
        .collect();
    assert_eq!(
        at.len(),
        1,
        "`{f}`'s view does not carry the non-finite bit test exactly once: {lines:?}"
    );
    let at = at[0];
    let before = &lines[1..at];
    let want_before = usize::from(e.sentinel.is_some());
    assert_eq!(
        before.len(),
        want_before,
        "`{f}`'s non-finite guard is not right after its declared sentinel's or unset value's line: {lines:?}"
    );
    match e.sentinel {
        Some(s) if !s.is_finite() => assert_eq!(
            squash(&before[0]),
            squash(&format!(
                "if (bitcast<u32>(raw) == {:#010x}u) {{ return debug_not_yet(ctx.frag_xy); }}",
                (s as f32).to_bits()
            )),
            "`{f}`'s unset value is not tested by its bits ahead of the guard"
        ),
        Some(_) => assert!(
            before[0].contains("dbg_sentinel(") && before[0].starts_with("if ("),
            "`{f}`'s line before the guard is not its sentinel's: {}",
            before[0]
        ),
        None => {}
    }
    // No arithmetic on raw before the guard: before it, `raw` appears only bitcast or compared with the sentinel.
    for l in before {
        let cond = &l[..l.find('{').unwrap_or(l.len())];
        let stripped = squash(cond)
            .replace("bitcast<u32>(raw)", "")
            .replace("raw==", "");
        assert!(
            !stripped.contains("raw"),
            "`{f}`'s line before the guard reads raw in arithmetic: {l}"
        );
    }
    let last = lines.last().unwrap();
    assert!(
        at < lines.len() - 1 && last.starts_with("return ramp_"),
        "`{f}`'s guard is not before the ramp: {lines:?}"
    );
}

fn check_all_wgsl(views: &[(Entry, NumericView, String)]) {
    for (e, _, w) in views {
        check_wgsl(e, w);
    }
}

#[test]
fn non_finite_wgsl_every_view_bit_test_in_order() {
    check_all_wgsl(&views());
}

/// Each view with `from` replaced by `to` in `field`'s.
#[cfg(feature = "controls")]
fn mutated(field: &str, from: &str, to: &str) -> Vec<(Entry, NumericView, String)> {
    views()
        .into_iter()
        .map(|(e, n, w)| {
            let w = if e.name == field {
                assert!(w.contains(from), "`{field}` has no `{from}`");
                w.replace(from, to)
            } else {
                w
            };
            (e, n, w)
        })
        .collect()
}

negative_control!(
    non_finite_wgsl_every_view_bit_test_in_order,
    "rho_ratio's view guarding the canonical NaN alone is caught",
    expected = "`rho_ratio`'s view does not carry the non-finite bit test",
    check_all_wgsl(&mutated(
        "rho_ratio",
        "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u",
        "bitcast<u32>(raw) == 0x7fc00000u"
    ))
);

#[cfg(feature = "controls")]
mod non_finite_wgsl_controls {
    use super::*;

    const D_MIN_UNSET: &str =
        "    if (bitcast<u32>(raw) == 0x7f800000u) { return debug_not_yet(ctx.frag_xy); }\n";
    const D_MIN_GUARD: &str = "    if ((bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u) { return debug_invalid(ctx.frag_xy); }\n";

    mod guard_before_unset {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "d_min's guard ahead of its unset line is caught",
            expected = "`d_min`'s non-finite guard is not right after",
            check_all_wgsl(&mutated(
                "d_min",
                &format!("{D_MIN_UNSET}{D_MIN_GUARD}"),
                &format!("{D_MIN_GUARD}{D_MIN_UNSET}")
            ))
        );
    }

    /// `closure_min`'s unset line, the same as `d_min`'s.
    mod guard_before_unset_closure_min {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "closure_min's guard ahead of its unset line is caught",
            expected = "`closure_min`'s non-finite guard is not right after",
            check_all_wgsl(&mutated(
                "closure_min",
                &format!("{D_MIN_UNSET}{D_MIN_GUARD}"),
                &format!("{D_MIN_GUARD}{D_MIN_UNSET}")
            ))
        );
    }

    mod isinf {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "a view testing isinf is caught",
            expected = "`V_0`'s view tests isinf",
            check_all_wgsl(&mutated(
                "V_0",
                "    return ramp_viridis(",
                "    if (isinf(raw)) { return debug_invalid(ctx.frag_xy); }\n    return ramp_viridis("
            ))
        );
    }

    mod infinite_literal {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "a view comparing with an infinite literal is caught",
            expected = "carries the infinite literal `1e39`",
            check_all_wgsl(&mutated(
                "E_0",
                "    return ramp_coolwarm(",
                "    if (abs(raw) == 1e39) { return debug_invalid(ctx.frag_xy); }\n    return ramp_coolwarm("
            ))
        );
    }

    mod max_compare {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "a view comparing with the largest finite value is caught",
            expected = "compares against the largest finite value",
            check_all_wgsl(&mutated(
                "rho_ratio",
                "    return ramp_viridis(",
                "    if (abs(raw) > 3.4028235e38) { return debug_invalid(ctx.frag_xy); }\n    return ramp_viridis("
            ))
        );
    }

    mod divide_by_zero {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "a view forming +inf as 1.0 / 0.0 is caught",
            expected = "divides by zero",
            check_all_wgsl(&mutated(
                "K_0",
                "    return ramp_viridis(",
                "    if (raw == 1.0 / 0.0) { return debug_invalid(ctx.frag_xy); }\n    return ramp_viridis("
            ))
        );
    }

    mod arithmetic_before_guard {
        use super::*;
        negative_control!(
            non_finite_wgsl_every_view_bit_test_in_order,
            "length's sentinel line doing arithmetic on raw ahead of the guard is caught",
            expected = "reads raw in arithmetic",
            check_all_wgsl(&mutated(
                "length",
                "if (raw == 127.0)",
                "if (raw - 127.0 == 0.0)"
            ))
        );
    }
}
