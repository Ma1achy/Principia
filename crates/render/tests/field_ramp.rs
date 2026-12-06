//! The minimal field ramp (`render::colour::field_ramp`; colour_composition §1.2, §3; RQ-232; TASK-M1-09), REQ-COL-001
//! on the CPU side: each `ScalarField` returns `(value, valid)` with the ledger's validity, a sentinel and a non-finite
//! value invalid, the absence NaN and every stored `±∞` by an exponent field of all ones (R-436; REQ-COL-070),
//! `d_min`'s unset value its own case (`field_ramp_scalar_*`); the `lin` compaction clamps to its range
//! (`field_ramp_compaction_*`); the ramp's WGSL declares its invalid lane's uniforms, the override off and R-16's
//! magenta by default (`field_ramp_declares_*`), and its CPU twin orders the unset grey before the invalid lane
//! (`field_ramp_shown_*`); a float field's non-finite twin, which the debug view reads, is its NaN and `±∞` under its gate
//! (`field_ramp_non_finite_*`; REQ-COL-109). The renders are `numeric_views.rs`'s.
//!
//! Each test registers its negative control (R-176).

use render::assemble::{Declaration, UniformType};
use render::colour::field_ramp::{override_default, Compaction, FieldRamp, ScalarField, Shown};
use validation::negative_control;

fn field(name: &str) -> ScalarField {
    ScalarField::payload(name).unwrap_or_else(|e| panic!("{e}"))
}

/// Checks `length`'s validity: the word's, the validity lane's `word_valid` (a truncated word, `length` 127, is
/// invalid); 127, its stored sentinel, is invalid in the twin; its neighbours and 0 are valid; a failed gate makes any
/// value invalid.
fn check_length(f: &ScalarField) {
    assert!(
        f.lane == "word"
            && f.valid
                .contains("fgw_reduced_length_valid(ctx.sample.word)"),
        "`length`'s predicate: {}",
        f.valid
    );
    assert_eq!(f.read(127.0, true), (127.0, false), "127 is invalid");
    for x in [0.0, 76.0, 126.0, 128.0] {
        assert_eq!(f.read(x, true), (x, true), "{x} is valid");
    }
    assert_eq!(f.read(3.0, false), (3.0, false), "a failed gate is invalid");
    // A u-bits field's value is never non-finite, so, as in its WGSL, it has no non-finite test (R-436).
    assert!(
        !f.valid.contains("0x7f800000u") && f.read(f32::INFINITY, true).1,
        "`length` tests a non-finite value: {}",
        f.valid
    );
    assert!(
        f.unset.is_none() && !f.is_unset(f32::INFINITY),
        "`length` has no unset value"
    );
}

#[test]
fn field_ramp_scalar_length_sentinel_is_invalid() {
    check_length(&field("length"));
}

negative_control!(
    field_ramp_scalar_length_sentinel_is_invalid,
    "`d_min`'s field, which has no finite sentinel, takes 127 as valid",
    expected = "`length`'s predicate",
    check_length(&field("d_min"))
);

/// Checks `d_min`'s validity: a non-finite value, every NaN and `±∞`, is invalid, by an exponent field of all ones
/// (R-436); the largest finite f32 is valid; +∞ is its unset value, by its bits.
fn check_d_min(f: &ScalarField) {
    assert!(
        f.valid
            .contains("(bitcast<u32>(v) & 0x7f800000u) != 0x7f800000u"),
        "`d_min`'s non-finite test: {}",
        f.valid
    );
    for bits in [
        0x7fc0_0000,
        0x7fc0_0001,
        0xffc0_0000,
        0x7f80_0001,
        0x7f80_0000,
        0xff80_0000,
    ] {
        assert!(
            !f.read(f32::from_bits(bits), true).1,
            "{bits:#010x} is not invalid"
        );
    }
    for x in [0.0, 1.5, f32::MAX, -f32::MAX] {
        assert!(f.read(x, true).1, "{x} is not valid");
    }
    assert_eq!(
        f.unset.as_deref(),
        Some("bitcast<u32>(v) == 0x7f800000u"),
        "the unset test is by its bits"
    );
    assert!(f.is_unset(f32::INFINITY), "+inf is unset");
    for x in [f32::MAX, f32::NEG_INFINITY, 0.0] {
        assert!(!f.is_unset(x), "{x} is not unset");
    }
}

#[test]
fn field_ramp_scalar_d_min_nan_invalid_inf_unset() {
    check_d_min(&field("d_min"));
}

negative_control!(
    field_ramp_scalar_d_min_nan_invalid_inf_unset,
    "the word `length`, a u-bits field, has no NaN test",
    expected = "`d_min`'s non-finite test",
    check_d_min(&field("length"))
);

#[test]
fn field_ramp_scalar_gates_and_refusals() {
    let ftle = field("ftle");
    assert!(
        ftle.valid.contains("ctx.sample.ftle_valid"),
        "{}",
        ftle.valid
    );
    let diffusion = field("diffusion");
    assert!(
        diffusion.valid.contains("ctx.sample.diffusion_slope_valid"),
        "{}",
        diffusion.valid
    );
    assert_eq!(
        field("t_end_step").valid,
        "true",
        "a u-bits field with no gate or sentinel"
    );
    check_refused("r", "is not a scalar field");
    check_refused("saturated", "is not a scalar field");
    check_refused("no_such_field", "is no ledger field");
}

/// Checks that `name` is refused as a scalar field, with a message containing `why`.
fn check_refused(name: &str, why: &str) {
    match ScalarField::payload(name) {
        Ok(_) => panic!("`{name}` is a scalar field"),
        Err(e) => assert!(e.contains(why), "`{name}`: {e}"),
    }
}

negative_control!(
    field_ramp_scalar_gates_and_refusals,
    "`ftle`, a scalar, is accepted",
    expected = "`ftle` is a scalar field",
    check_refused("ftle", "is not a scalar field")
);

/// Checks the `lin` compaction `c` over `[0, 4]`: 0 at lo, 1 at hi, clamped beyond.
fn check_lin(c: Compaction) {
    for (x, t) in [(0.0, 0.0), (1.0, 0.25), (4.0, 1.0), (-1.0, 0.0), (9.0, 1.0)] {
        assert_eq!(c.place(x), t, "{x} places at {}, not {t}", c.place(x));
    }
    assert_eq!(
        c.wgsl("v"),
        "range_norm(v, 0.0, 4.0, false, vec2<f32>(0.0, 0.0))"
    );
}

#[test]
fn field_ramp_compaction_lin_clamps_to_its_range() {
    check_lin(Compaction::Lin { lo: 0.0, hi: 4.0 });
}

negative_control!(
    field_ramp_compaction_lin_clamps_to_its_range,
    "a compaction over [0, 8] places 4 at 0.5",
    expected = "places at",
    check_lin(Compaction::Lin { lo: 0.0, hi: 8.0 })
);

/// Checks that `wgsl` declares, first, `INVALID_OVERRIDE: u32 = override_on [0, 1]` and `INVALID_COLOUR`, R-16's
/// magenta; a compaction's and a ramp's run-time settings follow them (TASK-M7-05; lowering contract Part 3).
fn check_declares(wgsl: &str, override_on: f64) {
    let d = Declaration::parse(wgsl).unwrap_or_else(|e| panic!("{e}"));
    // The baked parameters (the field, the curve) are in the code, not in the block.
    let bound: Vec<_> = d.uniforms.iter().filter(|u| !u.is_baked()).collect();
    let names: Vec<&str> = bound.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names[..2], ["INVALID_OVERRIDE", "INVALID_COLOUR"]);
    let o = bound[0];
    assert_eq!((o.ty, o.range), (UniformType::U32, Some((0.0, 1.0))));
    assert_eq!(o.default, vec![override_on], "the override's default");
    let c = bound[1];
    assert_eq!(c.ty, UniformType::Vec3);
    assert_eq!(
        c.default,
        override_default().to_vec(),
        "the override colour"
    );
    assert_eq!(override_default(), [1.0, 0.0, 1.0], "#FF00FF, linear");
}

#[test]
fn field_ramp_declares_its_invalid_lane() {
    for ramp in [FieldRamp::length(), FieldRamp::d_min()] {
        let ramp = ramp.unwrap_or_else(|e| panic!("{e}"));
        let wgsl = ramp.wgsl();
        check_declares(&wgsl, 0.0);
        assert!(
            wgsl.contains(
                "return select(PRESENT_INVALID, uniforms.INVALID_COLOUR, uniforms.INVALID_OVERRIDE != 0u);"
            ),
            "{wgsl}"
        );
    }
}

negative_control!(
    field_ramp_declares_its_invalid_lane,
    "a ramp with the override on by default does not draw #141418 by default",
    expected = "the override's default",
    check_declares(
        &FieldRamp::length().unwrap_or_else(|e| panic!("{e}")).wgsl(),
        1.0
    )
);

/// Checks the CPU twin of `d_min`'s ramp `r`: the unset value grey, before the invalid lane; NaN and −∞ invalid
/// (R-436); a value at its place on `[0, 2]`.
fn check_shown(r: &FieldRamp) {
    assert_eq!(
        r.shown(f32::INFINITY, false),
        Shown::NotYet,
        "unset, even with a failed gate"
    );
    assert_eq!(r.shown(f32::from_bits(0x7fc0_0000), true), Shown::Invalid);
    assert_eq!(
        r.shown(f32::NEG_INFINITY, true),
        Shown::Invalid,
        "-inf, no unset value, is invalid"
    );
    assert_eq!(
        r.shown(f32::MAX, true),
        Shown::Ramp(1.0),
        "the largest finite"
    );
    assert_eq!(r.shown(0.5, true), Shown::Ramp(0.25));
    assert_eq!(r.shown(0.5, false), Shown::Invalid, "a failed gate");
    assert_eq!(r.shown(3.0, true), Shown::Ramp(1.0), "clamped");
}

#[test]
fn field_ramp_shown_orders_unset_before_invalid() {
    check_shown(&FieldRamp::d_min().unwrap_or_else(|e| panic!("{e}")));
    let length = FieldRamp::length().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(length.shown(127.0, true), Shown::Invalid);
    assert_eq!(length.shown(38.0, true), Shown::Ramp(0.5));
}

negative_control!(
    field_ramp_shown_orders_unset_before_invalid,
    "the length ramp has no unset value, so +inf is not grey",
    expected = "unset, even with a failed gate",
    check_shown(&FieldRamp::length().unwrap_or_else(|e| panic!("{e}")))
);

/// Checks that every field `payload` accepts takes the validity lane's predicate for its lane member, `rc` read as
/// `ctx`, followed by the non-finite test for an `f32`, which stands behind it (R-436); and that a field `payload`
/// refuses has no lane member to take it from or is no scalar.
fn check_lane(payload: fn(&str) -> Result<ScalarField, String>) {
    let lanes = render::bind::lanes().unwrap_or_else(|e| panic!("{e}"));
    let lane_valid = |lane: &str| {
        lanes
            .iter()
            .filter(|l| l.name == "validity")
            .flat_map(|l| &l.members)
            .find(|m| m.name == format!("{lane}_valid"))
            .map(|m| m.fill.replace("rc.", "ctx."))
    };
    let l = ledger::payload::ledger();
    let entries = ledger::gen::validate(&l).unwrap_or_else(|e| panic!("{e}"));
    let mut accepted = 0;
    for e in &entries {
        let Ok(f) = payload(e.name) else {
            continue;
        };
        accepted += 1;
        let want = lane_valid(f.lane).unwrap_or_else(|| {
            panic!(
                "`{}` is accepted with no `{}_valid` in the lane",
                e.name, f.lane
            )
        });
        let nan = "(bitcast<u32>(v) & 0x7f800000u) != 0x7f800000u";
        let ok = f.valid == want
            || f.valid == format!("{want} && {nan}")
            || (want == "true" && f.valid == nan);
        assert!(
            ok,
            "`{}`'s validity `{}` is not the lane's `{want}`",
            e.name, f.valid
        );
    }
    assert!(accepted >= 3, "the ramp accepts its fields: {accepted}");
    for refused in ["word", "r"] {
        assert!(payload(refused).is_err(), "`{refused}` is refused");
    }
}

#[test]
fn field_ramp_scalar_validity_is_the_lane() {
    check_lane(ScalarField::payload);
    let f = field("last_symbol");
    assert!(
        f.valid
            .contains("sd_last_symbol_valid(fgw_length_raw(ctx.sample.word))"),
        "`last_symbol`'s validity is the lane's: {}",
        f.valid
    );
}

negative_control!(
    field_ramp_scalar_validity_is_the_lane,
    "a ScalarField whose validity is `true`, not the lane's, as a hand-copied predicate that drops `last_symbol`'s",
    expected = "is not the lane's",
    check_lane(|name| {
        let mut f = ScalarField::payload(name)?;
        f.valid = "true".to_owned();
        Ok(f)
    })
);

/// Checks `is_non_finite`, the twin of a field's non-finite test (`ScalarField::is_non_finite`; R-436, REQ-COL-109):
/// `d_min`'s NaN and `−∞` are non-finite under its gate and nothing is with the gate closed; its finite values,
/// `f32::MAX` among them, are not ([`check_unset_outside_lane`] has its `+∞`); `length`, a word count, has no
/// non-finite value and no WGSL test for one.
fn check_non_finite(is_non_finite: fn(&ScalarField, f32, bool) -> bool) {
    let d = ScalarField::payload("d_min").unwrap_or_else(|e| panic!("{e}"));
    assert!(d.non_finite.is_some(), "d_min has a non-finite test");
    for x in [f32::NAN, f32::NEG_INFINITY] {
        assert!(is_non_finite(&d, x, true), "{x} is non-finite");
        assert!(!is_non_finite(&d, x, false), "{x}, the gate closed");
    }
    for x in [0.0, 0.6, -1.0, f32::MAX] {
        assert!(!is_non_finite(&d, x, true), "{x} is finite");
    }
    let l = ScalarField::payload("length").unwrap_or_else(|e| panic!("{e}"));
    assert!(l.non_finite.is_none(), "length has a non-finite test");
    assert!(!is_non_finite(&l, 127.0, true), "length's 127 is finite");
}

#[test]
fn field_ramp_non_finite_is_the_bits() {
    check_non_finite(ScalarField::is_non_finite);
}

negative_control!(
    field_ramp_non_finite_is_the_bits,
    "a twin taking every value its gate admits as non-finite fails",
    expected = "0 is finite",
    check_non_finite(|_, _, gate| gate)
);

/// Checks that `is_non_finite` applies the lane's predicate, as the WGSL test does (`(lane_valid) && bits`,
/// `ScalarField::non_finite`): `d_min`'s `+∞`, its unset value (R-271), which the lane excludes, is not non-finite,
/// while `d_min`'s NaN and `−∞` are.
fn check_unset_outside_lane(is_non_finite: fn(&ScalarField, f32, bool) -> bool) {
    let d = ScalarField::payload("d_min").unwrap_or_else(|e| panic!("{e}"));
    assert!(d.is_unset(f32::INFINITY), "d_min's +inf is its unset value");
    for x in [f32::NAN, f32::NEG_INFINITY] {
        assert!(is_non_finite(&d, x, true), "{x} is non-finite");
    }
    assert!(
        !is_non_finite(&d, f32::INFINITY, true),
        "d_min's unset +inf is outside its lane, not non-finite"
    );
}

#[test]
fn field_ramp_non_finite_excludes_the_unset() {
    check_unset_outside_lane(ScalarField::is_non_finite);
}

negative_control!(
    field_ramp_non_finite_excludes_the_unset,
    "a twin that drops the lane's predicate, taking d_min's unset +inf as non-finite, fails",
    expected = "d_min's unset +inf is outside its lane",
    check_unset_outside_lane(|_, x, gate| gate && !x.is_finite())
);

mod non_finite_views {
    use render::colour::field_ramp::{Compaction, FieldRamp, Lut, Map, Ramp, ScalarField};
    use render::present;
    use validation::golden_scene::{row_scene, Colouring, Look, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    /// The harness's tolerance between a render and the colour it is compared with, per channel, linear RGB
    /// (`render/tests/numeric_views.rs`'s `TOL`: the renders sit within 6e-7 of their twins on Metal).
    const TOL: f64 = 1e-5;

    /// The canonical quiet NaN (lowering Part 3a), the reference a non-finite value's pixels must equal.
    const QNAN: u32 = 0x7FC0_0000;

    /// The non-finite values probed: `+∞` (`rho_ratio`'s pole), `−∞` (`V_0`'s and `E_0`'s), and NaN payloads, quiet and
    /// signalling, of both signs.
    const NON_FINITE: [u32; 10] = [
        0x7F80_0000,
        0xFF80_0000,
        0x7FC0_0000,
        0xFFC0_0000,
        0x7FC0_0001,
        0x7F80_0001,
        0xFF80_0001,
        0x7FBF_FFFF,
        0x7FFF_FFFF,
        0xFFFF_FFFF,
    ];

    /// Finite values, each sample's: `±0`, `±` the smallest subnormal, and two ordinary values.
    const FINITE: [u32; 6] = [
        0x0000_0000,
        0x8000_0000,
        0x0000_0001,
        0x8000_0001,
        0x3E80_0000, // 0.25
        0x3F00_0000, // 0.5
    ];

    /// The f32 fields the fragment reads as stored, each with a numeric view.
    const FIELDS: [&str; 19] = [
        "m0",
        "m1",
        "m2",
        "q_mass",
        "rho_mag",
        "lambda_mag",
        "rho_ratio",
        "rho_angle",
        "K_0",
        "V_0",
        "virial_ratio",
        "r_min_pair_0",
        "S",
        "theta",
        "mean_y",
        "C_ty",
        "E_0",
        "Lz_0",
        "closure_min",
    ];

    /// The fields of [`FIELDS`] whose unset value is `+∞`, drawn "not yet" before the guard: `closure_min`'s, before
    /// departure (the requirement (a); payload §1; render_gui_spec §10.1).
    const UNSET_INF: [&str; 1] = ["closure_min"];

    /// f32 `+∞`'s bits.
    const POS_INF: u32 = 0x7F80_0000;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// Stores `v` in sample `i`'s `field`.
    fn set(s: &mut Scene, field: &str, i: u32, v: f32) {
        match field {
            "m0" => s.set.ic(i).m0 = v,
            "m1" => s.set.ic(i).m1 = v,
            "m2" => s.set.ic(i).m2 = v,
            "q_mass" => s.set.ic(i).q_mass = v,
            "rho_mag" => s.set.ic(i).rho_mag = v,
            "lambda_mag" => s.set.ic(i).lambda_mag = v,
            "rho_ratio" => s.set.ic(i).rho_ratio = v,
            "rho_angle" => s.set.ic(i).rho_angle = v,
            "K_0" => s.set.ic(i).K_0 = v,
            "V_0" => s.set.ic(i).V_0 = v,
            "virial_ratio" => s.set.ic(i).virial_ratio = v,
            "r_min_pair_0" => s.set.ic(i).r_min_pair_0 = v,
            "S" => {
                s.set.sample(i).S(v);
            }
            "theta" => {
                s.set.sample(i).theta(v);
            }
            "mean_y" => {
                s.set.sample(i).mean_y(v);
            }
            "C_ty" => {
                s.set.sample(i).C_ty(v);
            }
            "E_0" => {
                s.set.sample(i).E_0(v);
            }
            "Lz_0" => {
                s.set.sample(i).Lz_0(v);
            }
            "closure_min" => {
                s.set.sample(i).closure_min(v);
            }
            other => panic!("no setter for `{other}`"),
        }
    }

    /// `field`'s scene: the non-finite values `NON_FINITE`, each replaced by `nan` where it is `Some`, then `FINITE`.
    fn scene(field: &'static str, nan: Option<u32>) -> Scene {
        let n = (NON_FINITE.len() + FINITE.len()) as u32;
        let mut s = row_scene(field, n, Colouring::View(field)).unwrap_or_else(|e| panic!("{e}"));
        for (i, b) in (0u32..).zip(NON_FINITE.iter().map(|&b| nan.unwrap_or(b)).chain(FINITE)) {
            set(&mut s, field, i, f32::from_bits(b));
        }
        for (i, b) in (0u32..).zip(NON_FINITE.iter().map(|&b| nan.unwrap_or(b)).chain(FINITE)) {
            let (v, _) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                v.to_bits(),
                b,
                "`{field}`'s sample {i} reads {v}, not {b:#010x}"
            );
        }
        s
    }

    fn near(a: [f32; 4], b: [f64; 3]) -> bool {
        (0..3).all(|c| (f64::from(a[c]) - b[c]).abs() <= TOL)
    }

    /// Checks `field`'s render `got` against `nan`, the render of its scene `s` with the canonical NaN in place of every
    /// non-finite value: every pixel the same bits, and each non-finite sample's the hatch; but the field's unset `+∞`
    /// ([`UNSET_INF`]) is drawn "not yet", where the NaN is still the hatch.
    fn check_view(field: &str, s: &Scene, got: &[[f32; 4]], nan: &[[f32; 4]]) {
        assert_eq!(got.len(), nan.len(), "`{field}`: the images' sizes");
        let width = s.size().0;
        for (i, &b) in (0u32..).zip(NON_FINITE.iter().chain(&FINITE)) {
            let non_finite = (i as usize) < NON_FINITE.len();
            for (x, y) in s.pixels(i) {
                let k = (y * width + x) as usize;
                if non_finite {
                    let hatch = Look::Invalid.colour([x, y]);
                    assert!(
                        near(nan[k], hatch),
                        "`{field}`'s canonical NaN at pixel ({x}, {y}) is {:?}, not the hatch {hatch:?}",
                        nan[k]
                    );
                    if b == POS_INF && UNSET_INF.contains(&field) {
                        let not_yet = Look::NotYet.colour([x, y]);
                        assert!(
                            near(got[k], not_yet),
                            "`{field}`'s unset {b:#010x} at pixel ({x}, {y}) is {:?}, not \"not yet\" {not_yet:?}",
                            got[k]
                        );
                        continue;
                    }
                    assert!(
                        got[k].map(f32::to_bits) == nan[k].map(f32::to_bits),
                        "`{field}`'s non-finite {b:#010x} at pixel ({x}, {y}) is {:?}, not the NaN's hatch {:?}",
                        got[k],
                        nan[k]
                    );
                } else {
                    assert!(
                        got[k].map(f32::to_bits) == nan[k].map(f32::to_bits),
                        "`{field}`'s finite {b:#010x} at pixel ({x}, {y}) is {:?} beside the non-finite values, {:?} \
                         beside NaN: the measured range moved",
                        got[k],
                        nan[k]
                    );
                }
            }
        }
    }

    /// Renders `s` with its view, `edit` (from, to) applied to the WGSL when given: a control's wrong view.
    fn render(h: &GpuHarness, s: &Scene, edit: Option<(&str, &str)>) -> Vec<[f32; 4]> {
        match edit {
            None => s.render(h.device(), h.queue()),
            Some((from, to)) => {
                let src = s.colour().unwrap_or_else(|e| panic!("{e}"));
                assert!(src.contains(from), "`{}`'s view has no `{from}`", s.name);
                s.render_colour(h.device(), h.queue(), &src.replace(from, to))
            }
        }
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn check_views(edit: Option<(&str, &str)>) {
        let h = gpu();
        for field in FIELDS {
            let s = scene(field, None);
            let r = scene(field, Some(QNAN));
            let (got, nan) = (render(&h, &s, edit), render(&h, &r, None));
            check_view(field, &s, &got, &nan);
        }
    }

    #[test]
    fn gpu_non_finite_views_draw_the_hatch() {
        check_views(None);
    }

    negative_control!(
        gpu_non_finite_views_draw_the_hatch,
        "views guarding the canonical NaN alone ('s guard) draw +inf off the hatch",
        expected = "non-finite 0x7f800000 at pixel",
        check_views(Some((
            "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u",
            "bitcast<u32>(raw) == 0x7fc00000u"
        )))
    );

    #[cfg(feature = "controls")]
    mod gpu_non_finite_views_controls {
        use super::*;

        mod signalling_missed {
            use super::*;
            negative_control!(
                gpu_non_finite_views_draw_the_hatch,
                "views guarding the quiet NaNs and ±inf but not a signalling NaN are caught",
                expected = "non-finite 0x7f800001 at pixel",
                check_views(Some((
                    "(bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u",
                    "(bitcast<u32>(raw) & 0x7fc00000u) == 0x7fc00000u || (bitcast<u32>(raw) & 0x7fffffffu) == 0x7f800000u"
                )))
            );
        }
    }

    // ── d_min: the unset +∞ first, then the guard ───────────────────────────────────────────────────────────────────

    /// `d_min`'s probes, f16 bits in `packed_a`'s high half (payload §1), and the f32 each reads as: the unset `+∞`
    /// (0x7C00), `−∞` (0xFC00) and a NaN (0x7E00), written whole (`packed_a`), since `set_d_min` stores neither
    ///: a bitwise-adversarial descriptor (debug tooling plan, "Synthetic-first"); and 0.5, finite.
    const D_MIN: [(u32, f32); 4] = [
        (0x7C00, f32::INFINITY),
        (0xFC00, f32::NEG_INFINITY),
        (0x7E00, f32::NAN),
        (0x3800, 0.5),
    ];

    /// The look `d_min`'s sample `i` must draw: the unset `+∞` "not yet"; `−∞` and NaN the hatch in the view and, in the
    /// field ramp (`ramp`), a presentation view, bounded / nothing yet's `#141418` decoded from its sRGB code (the requirement
    /// clause 2, D4, D14; colour_composition §1.4); `None` for the finite.
    fn d_min_look(i: usize, ramp: bool) -> Option<Look> {
        match i {
            0 => Some(Look::NotYet),
            1 | 2 if ramp => Some(Look::Flat(present::srgb8([0x14, 0x14, 0x18]))),
            1 | 2 => Some(Look::Invalid),
            _ => None,
        }
    }

    /// `d_min`'s scene, coloured by its view or, when `ramp`, its field ramp.
    fn d_min_scene(ramp: bool) -> Scene {
        let colouring = if ramp {
            Colouring::Ramp {
                ramp: render::colour::field_ramp::FieldRamp::d_min()
                    .unwrap_or_else(|e| panic!("{e}")),
                override_on: false,
            }
        } else {
            Colouring::View("d_min")
        };
        let mut s =
            row_scene("d_min", D_MIN.len() as u32, colouring).unwrap_or_else(|e| panic!("{e}"));
        for (i, (h, _)) in (0u32..).zip(D_MIN) {
            let w = s.set.simstate(i).packed_a;
            s.set.sample(i).packed_a((w & 0xFFFF) | h << 16);
        }
        for (i, (_, v)) in (0u32..).zip(D_MIN) {
            let (got, _) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                got.to_bits() == v.to_bits() || (v.is_nan() && got.is_nan()),
                "`d_min`'s sample {i} reads {got}, not {v}"
            );
        }
        s
    }

    fn check_d_min(what: &str, s: &Scene, got: &[[f32; 4]]) {
        check_unset("d_min", what, s, got, &D_MIN.map(|(_, v)| v));
    }

    /// Checks `field`'s render `got` of its scene `s`, whose samples hold `values`, the unset `+∞`, `−∞`, a NaN and a
    /// finite value in [`d_min_look`]'s order, coloured by its view or (`what` "field ramp") its field ramp.
    fn check_unset(field: &str, what: &str, s: &Scene, got: &[[f32; 4]], values: &[f32]) {
        let width = s.size().0;
        for (i, v) in values.iter().enumerate() {
            let Some(look) = d_min_look(i, what == "field ramp") else {
                continue;
            };
            for (x, y) in s.pixels(i as u32) {
                let want = look.colour([x, y]);
                let k = (y * width + x) as usize;
                assert!(
                    near(got[k], want),
                    "`{field}`'s {what} draws {} at pixel ({x}, {y}) as {:?}, not {look:?} {want:?}",
                    v,
                    got[k]
                );
            }
        }
    }

    /// `d_min`'s unset line and its guard, as the requirement orders them.
    #[cfg(feature = "controls")]
    const UNSET: &str =
        "    if (bitcast<u32>(raw) == 0x7f800000u) { return debug_not_yet(ctx.frag_xy); }\n";
    #[cfg(feature = "controls")]
    const GUARD: &str =
        "    if ((bitcast<u32>(raw) & 0x7f800000u) == 0x7f800000u) { return debug_invalid(ctx.frag_xy); }\n";

    fn check_d_min_view(edit: Option<(&str, &str)>) {
        let h = gpu();
        let s = d_min_scene(false);
        check_d_min("view", &s, &render(&h, &s, edit));
    }

    #[test]
    fn gpu_non_finite_d_min_view_unset_first() {
        check_d_min_view(None);
    }

    negative_control!(
        gpu_non_finite_d_min_view_unset_first,
        "d_min's view with the guard ahead of its unset line draws +inf as the hatch",
        expected = "`d_min`'s view draws inf",
        check_d_min_view(Some((
            &format!("{UNSET}{GUARD}"),
            &format!("{GUARD}{UNSET}")
        )))
    );

    #[cfg(feature = "controls")]
    mod gpu_non_finite_d_min_controls {
        use super::*;

        mod nan_alone {
            use super::*;
            negative_control!(
                gpu_non_finite_d_min_view_unset_first,
                "d_min's view guarding the canonical NaN alone draws -inf off the hatch",
                expected = "`d_min`'s view draws -inf",
                check_d_min_view(Some((GUARD, "    if (bitcast<u32>(raw) == 0x7fc00000u) { return debug_invalid(ctx.frag_xy); }\n")))
            );
        }
    }

    fn check_d_min_ramp(wgsl: Option<(&str, &str)>) {
        let h = gpu();
        let s = d_min_scene(true);
        check_d_min("field ramp", &s, &render(&h, &s, wgsl));
    }

    #[test]
    fn gpu_non_finite_d_min_ramp_unset_first() {
        check_d_min_ramp(None);
    }

    negative_control!(
        gpu_non_finite_d_min_ramp_unset_first,
        "d_min's field ramp testing the canonical NaN alone draws -inf on the ramp",
        expected = "`d_min`'s field ramp draws -inf",
        check_d_min_ramp(Some((
            "(bitcast<u32>(v) & 0x7f800000u) != 0x7f800000u",
            "bitcast<u32>(v) != 0x7fc00000u"
        )))
    );

    /// the control: a field ramp that still hatches `−∞` and NaN, as before the requirement, is caught
    ///.
    #[cfg(feature = "controls")]
    mod gpu_non_finite_d_min_ramp_hatch {
        use super::*;
        negative_control!(
            gpu_non_finite_d_min_ramp_unset_first,
            "d_min's field ramp drawing -inf and NaN in the hatch is caught",
            expected = "`d_min`'s field ramp draws -inf",
            check_d_min_ramp(Some((
                "return select(PRESENT_INVALID,",
                "return select(debug_invalid(ctx.frag_xy),"
            )))
        );
    }

    // ── closure_min: its unset +∞ first, then the guard (the requirement (a)) ─────────────────────

    /// `closure_min`'s probes, stored f32 (payload §1): its unset `+∞` before departure (the requirement (a)), `−∞`, a NaN and 0.5,
    /// in [`d_min_look`]'s order.
    const CLOSURE_MIN: [f32; 4] = [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.5];

    /// `closure_min`'s scene, coloured by its view or, when `ramp`, a field ramp of it (`lin` on [0, 2], viridis).
    fn closure_min_scene(ramp: bool) -> Scene {
        let colouring = if ramp {
            Colouring::Ramp {
                ramp: FieldRamp::new(
                    ScalarField::payload("closure_min").unwrap_or_else(|e| panic!("{e}")),
                    Compaction::Lin { lo: 0.0, hi: 2.0 },
                    Map::ramp(Ramp::Lut(Lut::Viridis)),
                ),
                override_on: false,
            }
        } else {
            Colouring::View("closure_min")
        };
        let mut s = row_scene("closure_min", CLOSURE_MIN.len() as u32, colouring)
            .unwrap_or_else(|e| panic!("{e}"));
        for (i, v) in (0u32..).zip(CLOSURE_MIN) {
            set(&mut s, "closure_min", i, v);
        }
        for (i, v) in (0u32..).zip(CLOSURE_MIN) {
            let (got, _) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                got.to_bits() == v.to_bits() || (v.is_nan() && got.is_nan()),
                "`closure_min`'s sample {i} reads {got}, not {v}"
            );
        }
        s
    }

    fn check_closure_min_view(edit: Option<(&str, &str)>) {
        let h = gpu();
        let s = closure_min_scene(false);
        check_unset(
            "closure_min",
            "view",
            &s,
            &render(&h, &s, edit),
            &CLOSURE_MIN,
        );
    }

    #[test]
    fn gpu_non_finite_closure_min_view_unset_first() {
        check_closure_min_view(None);
    }

    negative_control!(
        gpu_non_finite_closure_min_view_unset_first,
        "closure_min's view with the guard ahead of its unset line draws +inf as the hatch",
        expected = "`closure_min`'s view draws inf",
        check_closure_min_view(Some((
            &format!("{UNSET}{GUARD}"),
            &format!("{GUARD}{UNSET}")
        )))
    );

    #[cfg(feature = "controls")]
    mod gpu_non_finite_closure_min_controls {
        use super::*;

        mod no_unset_line {
            use super::*;
            negative_control!(
                gpu_non_finite_closure_min_view_unset_first,
                "closure_min's view without its unset line, as before the requirement (a), draws +inf as the hatch",
                expected = "`closure_min`'s view draws inf",
                check_closure_min_view(Some((UNSET, "")))
            );
        }

        mod nan_alone {
            use super::*;
            negative_control!(
                gpu_non_finite_closure_min_view_unset_first,
                "closure_min's view guarding the canonical NaN alone draws -inf off the hatch",
                expected = "`closure_min`'s view draws -inf",
                check_closure_min_view(Some((GUARD, "    if (bitcast<u32>(raw) == 0x7fc00000u) { return debug_invalid(ctx.frag_xy); }\n")))
            );
        }
    }

    fn check_closure_min_ramp(wgsl: Option<(&str, &str)>) {
        let h = gpu();
        let s = closure_min_scene(true);
        check_unset(
            "closure_min",
            "field ramp",
            &s,
            &render(&h, &s, wgsl),
            &CLOSURE_MIN,
        );
    }

    #[test]
    fn gpu_non_finite_closure_min_ramp_unset_first() {
        check_closure_min_ramp(None);
    }

    negative_control!(
        gpu_non_finite_closure_min_ramp_unset_first,
        "closure_min's field ramp without its unset line, as before the requirement (a), draws +inf as invalid",
        expected = "`closure_min`'s field ramp draws inf",
        check_closure_min_ramp(Some((
            "    if (bitcast<u32>(v) == 0x7f800000u) { return debug_not_yet(ctx.frag_xy); }\n",
            ""
        )))
    );

    #[cfg(feature = "controls")]
    mod gpu_non_finite_closure_min_ramp_controls {
        use super::*;

        mod nan_alone {
            use super::*;
            negative_control!(
                gpu_non_finite_closure_min_ramp_unset_first,
                "closure_min's field ramp testing the canonical NaN alone draws -inf on the ramp",
                expected = "`closure_min`'s field ramp draws -inf",
                check_closure_min_ramp(Some((
                    "(bitcast<u32>(v) & 0x7f800000u) != 0x7f800000u",
                    "bitcast<u32>(v) != 0x7fc00000u"
                )))
            );
        }
    }
}
