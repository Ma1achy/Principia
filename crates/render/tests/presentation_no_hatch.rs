//! Presentation views draw no hatch (R-467, R-511; REQ-COL-108; TASK-M2-34): on the CPU twin and on the GPU, through
//! the outcome view, the word length's and `d_min`'s field ramps and a test stain, in the default, greyscale and hue
//! modes:
//! - a sample REQ-COL-102's lane marks forbidden draws exactly the background uniform whatever its payload, and so does
//!   a `decode_failed` sample of each `detail` (R-511), the lane decided before every other test, the unset value's
//!   included; `running` (in the outcome view), `sim_failed` of each `detail`, a reserved `state` code, a NaN, a `−∞`
//!   that is no declared sentinel and the length ramp's 127 draw exactly `#141418`, the outcome view's failures at
//!   rank 0 in greyscale and hue mode (R-446, R-448); a field ramp draws `sim_failed` and a reserved code `#141418`
//!   whatever the payload the packer wrote, `d_min`'s unset `+∞` or 0.0 and a valid word (R-467, R-511 Z3), and a
//!   `running` sample's unset `+∞` keeps the "not yet" stipple (`presentation_no_hatch_outcome_view`,
//!   `presentation_no_hatch_field_ramps`, `presentation_no_hatch_test_stain`);
//! - overridden, a ramp's invalid value draws the node's colour, and nothing else changes
//!   (`presentation_no_hatch_override`);
//! - no pixel of any presentation output equals `debug_invalid`'s pattern, and no not-a-system pixel draws a palette
//!   colour (C9, R-477): each equals the background uniform (every check above);
//! - a `decode_failed` sample of each decoder tag, at the chart point the decoder raises it at, has REQ-COL-102's lane
//!   unset, sits outside every share (its legend segment empty) and draws exactly the background
//!   (`presentation_no_hatch_decode_failed_tags`);
//! - a `debug/` field view of the same payload still draws the hatch (`presentation_no_hatch_debug_view_hatches`);
//! - a presentation fragment is assembled without the debug arm (R-470 G4; `presentation_no_hatch_no_debug_arm`).
//!
//! The renders take a background of this file's own, [`BG`], no palette's, so a pixel equal to it is the uniform's. The
//! render reads the lane alone, never the chart point, so a pixel past `[0,1]²` whose lane TASK-M8-05 sets draws as one
//! inside it does. Hue mode for a field ramp is the ramp on twilight, the cyclic LUT, as R-369 applies it: §4.1's hue
//! mode is the outcome class's. Each test registers its negative controls (R-176).

use render::assemble::{self, Occupant, Stain, Tier, View};
use render::colour::field_ramp::{FieldRamp, Invalid, Lut, Map, Ramp, Reads, Shown};
use render::colour::outcome;
use render::present::{self, Rgb};
use validation::chart_class;
use validation::golden_scene::{
    render_stain_with, row_scene, Colouring, Inputs, Look, Scene, STATE_DECODE_FAILED,
    STATE_SIM_FAILED,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

use super::outcome_modes as modes;
use modes::{event, greyscale, hue, Mode, K};

use super::decoder_cases;
use decoder_cases::{case_chart, raised, CASES};

/// The canvas background the renders take, linear RGB: a value of this file's own, exact in f32 and no palette's.
const BG: [f32; 3] = [0.25, 0.125, 0.0625];

/// The largest per-channel difference, linear RGB, between a computed pixel and its CPU twin.
const TOL: f64 = 1e-5;

/// The `state` codes (payload §2).
const ESCAPE: u32 = 0;
const BOUNDED: u32 = 1;
const COLLISION: u32 = 2;
const RUNNING: u32 = 3;

/// `d_min`'s f16 bits: the quiet NaN and `−∞`, which no declared sentinel is (R-436).
const F16_QNAN: u32 = 0x7e00;
const F16_NEG_INF: u32 = 0xfc00;

// ── The scene ────────────────────────────────────────────────────────────────────────────────────────────────────

/// A sample's `d_min`: a value, its f16 bits written whole, or left unset, as a fresh sample is.
#[derive(Clone, Copy, Debug)]
enum DMin {
    Value(f32),
    Bits(u32),
    Unset,
}

/// A sample of the scene: its name, payload `(state, detail, t_end_step)`, word length, `d_min` and lane.
#[derive(Clone, Copy, Debug)]
struct Row {
    name: &'static str,
    payload: (u32, u32, u32),
    length: u32,
    d_min: DMin,
    forbidden: bool,
}

/// The scene: physical outcomes, `running`, `sim_failed` of each `detail` with the payload the packer writes (`d_min`
/// unset, `+∞`, or 0.0, payload §2, R-271, and a word), the reserved codes likewise, an escape with a NaN `d_min` and a
/// bounded sample with the length's 127 and a `−∞` `d_min`, `decode_failed` of each `detail` with both invalid and one
/// with `d_min` unset, and forbidden samples of each kind of payload, values valid, invalid or unset among them.
fn rows() -> Vec<Row> {
    let row = |name, payload, length, d_min, forbidden| Row {
        name,
        payload,
        length,
        d_min,
        forbidden,
    };
    let mut out = vec![
        row("escape", (ESCAPE, 0, 120), 38, DMin::Value(0.6), false),
        row("bounded", (BOUNDED, 0, 1000), 0, DMin::Value(1.7), false),
        row(
            "collision",
            (COLLISION, 2, 40),
            51,
            DMin::Value(0.07),
            false,
        ),
        row("running", (RUNNING, 0, 20), 76, DMin::Unset, false),
    ];
    for d in 0..4 {
        let p = (STATE_SIM_FAILED, d, 40);
        let d_min = if d % 2 == 0 {
            DMin::Unset
        } else {
            DMin::Bits(0)
        };
        out.push(row("sim_failed", p, 23, d_min, false));
    }
    out.push(row("reserved 6", (6, 0, 40), 23, DMin::Unset, false));
    out.push(row("reserved 7", (7, 0, 40), 9, DMin::Bits(0), false));
    out.push(row(
        "escape NaN",
        (ESCAPE, 1, 120),
        38,
        DMin::Bits(F16_QNAN),
        false,
    ));
    out.push(row(
        "bounded -inf",
        (BOUNDED, 0, 1000),
        127,
        DMin::Bits(F16_NEG_INF),
        false,
    ));
    for d in 0..4 {
        let p = (STATE_DECODE_FAILED, d, 0);
        out.push(row("decode_failed", p, 127, DMin::Bits(F16_QNAN), false));
    }
    out.push(row(
        "decode_failed unset",
        (STATE_DECODE_FAILED, 1, 0),
        64,
        DMin::Unset,
        false,
    ));
    out.extend([
        row(
            "forbidden escape",
            (ESCAPE, 1, 120),
            38,
            DMin::Value(0.6),
            true,
        ),
        row(
            "forbidden bounded",
            (BOUNDED, 0, 1000),
            0,
            DMin::Value(1.7),
            true,
        ),
        row("forbidden running", (RUNNING, 0, 20), 76, DMin::Unset, true),
        row(
            "forbidden sim_failed",
            (STATE_SIM_FAILED, 0, 40),
            23,
            DMin::Bits(F16_QNAN),
            true,
        ),
        row(
            "forbidden decode_failed",
            (STATE_DECODE_FAILED, 2, 0),
            127,
            DMin::Unset,
            true,
        ),
        row(
            "forbidden reserved",
            (6, 0, 40),
            127,
            DMin::Bits(F16_NEG_INF),
            true,
        ),
    ]);
    out
}

/// `rows` as a scene coloured by `colouring`, which [`Scene::value`] reads the field through.
fn scene(rows: &[Row], colouring: Colouring) -> Scene {
    let mut s =
        row_scene("presentation", rows.len() as u32, colouring).unwrap_or_else(|e| panic!("{e}"));
    for (i, r) in (0u32..).zip(rows) {
        let (state, detail, t) = r.payload;
        s.set
            .sample(i)
            .state(state)
            .detail(detail)
            .times(t, 0)
            .word([0; 4], r.length);
        match r.d_min {
            DMin::Value(v) => {
                s.set.sample(i).d_min(v);
            }
            DMin::Bits(b) => {
                let w = s.set.simstate(i).packed_a;
                s.set.sample(i).packed_a((w & 0xffff) | (b << 16));
            }
            DMin::Unset => {}
        }
        s.set.set_forbidden(i, r.forbidden);
    }
    s
}

// ── The views and their twins ───────────────────────────────────────────────────────────────────────────────────

/// The modes (colour_composition §4.1).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look3 {
    Default,
    Greyscale,
    Hue,
}

const MODES: [Look3; 3] = [Look3::Default, Look3::Greyscale, Look3::Hue];

/// A presentation output's want at a pixel: a colour exactly, its f32 bits; one within [`TOL`]; or a system pixel
/// whose colour another test checks, here only not the background and not the hatch.
#[derive(Clone, Copy, Debug)]
enum Want {
    Exact([f32; 3]),
    Near(Rgb),
    System,
}

fn exact(c: Rgb) -> Want {
    Want::Exact(c.map(|v| v as f32))
}

/// A field ramp of `ramp`'s field in `mode`: the ramp itself by default, its lightness in greyscale mode, the ramp on
/// twilight in hue mode.
fn ramp_in(ramp: &FieldRamp, mode: Look3) -> FieldRamp {
    let map = match mode {
        Look3::Default => return ramp.clone(),
        Look3::Greyscale => Map::Lightness,
        Look3::Hue => Map::ramp(Ramp::Lut(Lut::Twilight)),
    };
    FieldRamp::new(ramp.field.clone(), ramp.compaction, map)
}

/// The stain of `ramp` in `mode`: a colour ramp in the colour slot, the brightness None; a lightness in the brightness
/// slot, the colour None, its style post closing the stain.
fn ramp_mode(ramp: &FieldRamp, edit: Option<(&str, &str)>) -> Mode {
    let wgsl = |w: String| match edit {
        Some((from, to)) => {
            assert!(w.contains(from), "the ramp has no `{from}`:\n{w}");
            w.replace(from, to)
        }
        None => w,
    };
    match ramp.map {
        Map::Lightness => Mode {
            name: "greyscale",
            colour: Occupant::Custom(modes::WHITE.to_owned()),
            brightness: Occupant::Custom(ramp.wgsl()),
            combiner: "replace_l",
            post: Some(wgsl(ramp.style_post())),
        },
        Map::Ramp(_) => Mode {
            name: "ramp",
            colour: Occupant::Custom(wgsl(ramp.wgsl())),
            brightness: Occupant::None,
            combiner: "replace_l",
            post: None,
        },
    }
}

/// The ramp's CPU twin at sample `i` of `s`, pixel `frag`: [`FieldRamp::shown_in`], then its colour, the invalid lane
/// `invalid`; a lightness's placed value the greyscale `OKLab(L = t, 0, 0)`.
fn ramp_want(ramp: &FieldRamp, s: &Scene, i: u32, frag: [f64; 2], invalid: Invalid) -> Want {
    let (v, gate) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
    let read = s.read(i);
    let shown = ramp.shown_in(v, gate, Reads::HEADER, s.set.forbidden(i), read.state);
    match (
        shown,
        ramp.colour_of(shown, frag, invalid, BG.map(f64::from)),
    ) {
        (Shown::NotYet, Some(c)) | (Shown::Ramp(_), Some(c)) => Want::Near(c),
        (Shown::Ramp(t), None) => Want::Near(present::ramp_grey(t)),
        (_, Some(c)) => exact(c),
        (_, None) => unreachable!("only a placed lightness has no colour"),
    }
}

/// The outcome view's CPU twin in `mode` at a sample of `state` and `detail` and lane `forbidden`: the background, or
/// the class's swatch, rank lightness or hue (R-448).
fn outcome_want(mode: Look3, state: u32, detail: u32, forbidden: bool) -> Want {
    match outcome::shown(state, detail, forbidden) {
        outcome::Shown::Forbidden | outcome::Shown::DecodeFailed => Want::Exact(BG),
        outcome::Shown::Swatch(k) => match mode {
            Look3::Default => exact(present::srgb8(outcome::SWATCHES[k].srgb8)),
            Look3::Greyscale => Want::Near(present::ramp_grey((k as f64 + 0.5) / f64::from(K))),
            Look3::Hue => Want::Near(present::hue_wheel(k as f64 / f64::from(K))),
        },
    }
}

/// The outcome view in `mode`, event mode's occupant `colour` where given.
fn outcome_mode(mode: Look3, colour: Option<String>) -> Mode {
    match (mode, colour) {
        (Look3::Default, Some(c)) => Mode {
            colour: Occupant::Custom(c),
            ..event()
        },
        (Look3::Default, None) => event(),
        (Look3::Greyscale, _) => greyscale(),
        (Look3::Hue, _) => hue(),
    }
}

/// The outcome occupant's WGSL with `from` replaced by `to`: a control's altered occupant.
#[cfg(feature = "controls")]
fn altered(from: &str, to: &str) -> String {
    assert!(
        outcome::source().contains(from),
        "the occupant has no `{from}`"
    );
    outcome::source().replace(from, to)
}

/// The outcome occupant drawing the forbidden lane as `colour`, a `decode_failed` sample still the background.
#[cfg(feature = "controls")]
fn lane_drawn(colour: &str) -> String {
    altered(
        "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {",
        &format!(
            "if (ctx.validity.forbidden) {{ return {colour}; }}\n    if (ctx.sample.state == STATE_DECODE_FAILED) {{"
        ),
    )
}

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// `s`'s payload rendered through `mode`'s stain, with the background [`BG`] and the params `param`.
fn render(
    h: &GpuHarness,
    s: &Scene,
    mode: &Mode,
    param: &dyn Fn(&str) -> Option<Vec<f64>>,
) -> Vec<[f32; 4]> {
    let stain: Stain = modes::stain(mode);
    render_stain_with(
        h.device(),
        h.queue(),
        &stain,
        &s.set,
        &s.context,
        &|_, name| param(name),
        Inputs {
            background: BG,
            ..Inputs::default()
        },
    )
    .unwrap_or_else(|e| panic!("{}: {e}", mode.name))
    .pixels
}

fn defaults(_: &str) -> Option<Vec<f64>> {
    None
}

/// Checks `image`, `s` rendered as `what`, against `want` at each pixel of each sample of `rows`, alpha 1: an exact
/// want bit for bit, a near one within [`TOL`], a system pixel neither the background nor the hatch; and no pixel the
/// hatch, `debug_invalid` at its position (R-467).
fn check(
    what: &str,
    rows: &[Row],
    s: &Scene,
    image: &[[f32; 4]],
    want: &dyn Fn(u32, [f64; 2]) -> Want,
) {
    let width = s.size().0;
    for (i, r) in (0u32..).zip(rows) {
        for (x, y) in s.pixels(i) {
            let got = image[(y * width + x) as usize];
            let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
            let rgb = [got[0], got[1], got[2]];
            let near = |c: Rgb| (0..3).all(|k| (f64::from(rgb[k]) - c[k]).abs() <= TOL);
            let w = want(i, frag);
            let ok = got[3] == 1.0
                && match w {
                    Want::Exact(c) => rgb == c,
                    Want::Near(c) => near(c),
                    Want::System => rgb != BG,
                };
            assert!(
                ok,
                "{what}: {} {:?} (sample {i}) pixel ({x}, {y}) is {got:?}, not {w:?}",
                r.name, r.payload
            );
            assert!(
                !near(present::debug_invalid(frag)),
                "{what}: {} {:?} (sample {i}) pixel ({x}, {y}) is the hatch",
                r.name,
                r.payload
            );
        }
    }
}

// ── The outcome view ────────────────────────────────────────────────────────────────────────────────────────────

/// The outcome view in every mode, event mode's occupant `colour` where given, against its twin.
fn check_outcome(colour: Option<String>) {
    let h = gpu();
    let rows = rows();
    let s = scene(
        &rows,
        Colouring::Ramp {
            ramp: FieldRamp::length().unwrap_or_else(|e| panic!("{e}")),
            override_on: false,
        },
    );
    for mode in MODES {
        let image = render(&h, &s, &outcome_mode(mode, colour.clone()), &defaults);
        check(
            &format!("the outcome view, {mode:?}"),
            &rows,
            &s,
            &image,
            &|i, _| {
                let (state, detail, _) = rows[i as usize].payload;
                outcome_want(mode, state, detail, s.set.forbidden(i))
            },
        );
    }
}

#[test]
fn presentation_no_hatch_outcome_view() {
    check_outcome(None);
}

negative_control!(
    presentation_no_hatch_outcome_view,
    "an outcome occupant drawing the forbidden lane in the hatch fails",
    expected = "the outcome view, Default: forbidden escape",
    check_outcome(Some(lane_drawn("debug_invalid(ctx.frag_xy)")))
);

#[cfg(feature = "controls")]
mod presentation_no_hatch_outcome_view_controls {
    use super::*;

    mod sim_failed_hatched {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant drawing sim_failed in the hatch fails",
            expected = "the outcome view, Default: sim_failed (4, 0, 40)",
            check_outcome(Some(altered(
                "    return select(uniforms.bounded, uniforms.oklab_bounded, v);",
                "    if (s == STATE_SIM_FAILED) { return debug_invalid(ctx.frag_xy); }\n    \
                 return select(uniforms.bounded, uniforms.oklab_bounded, v);",
            )))
        );
    }

    mod lane_black {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant drawing the forbidden lane #141418, not the background, fails",
            expected = "the outcome view, Default: forbidden escape",
            check_outcome(Some(lane_drawn("PRESENT_INVALID")))
        );
    }

    mod lane_palette {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant mapping the forbidden lane to a palette entry fails (C9, R-477)",
            expected = "the outcome view, Default: forbidden escape",
            check_outcome(Some(lane_drawn("uniforms.escape_body_1")))
        );
    }

    mod decode_failed_by_detail {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant deciding the background from decode_failed's detail fails",
            expected = "the outcome view, Default: decode_failed (5, 0, 0)",
            check_outcome(Some(altered(
                "ctx.sample.state == STATE_DECODE_FAILED) {",
                "(ctx.sample.state == STATE_DECODE_FAILED && ctx.sample.detail != 0u)) {",
            )))
        );
    }

    mod decode_failed_black {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant drawing decode_failed #141418 fails (R-511)",
            expected = "the outcome view, Default: decode_failed (5, 0, 0)",
            check_outcome(Some(altered(
                "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {",
                "if (ctx.validity.forbidden) {",
            )))
        );
    }

    mod sim_failed_blank {
        use super::*;
        negative_control!(
            presentation_no_hatch_outcome_view,
            "an outcome occupant drawing sim_failed blank fails (R-511: sim_failed keeps #141418)",
            expected = "the outcome view, Default: sim_failed (4, 0, 40)",
            check_outcome(Some(altered(
                "ctx.sample.state == STATE_DECODE_FAILED) {",
                "ctx.sample.state == STATE_DECODE_FAILED || ctx.sample.state == STATE_SIM_FAILED) {",
            )))
        );
    }
}

// ── The field ramps ─────────────────────────────────────────────────────────────────────────────────────────────

/// The two field ramps, the word length's and `d_min`'s.
fn ramps() -> [FieldRamp; 2] {
    [FieldRamp::length(), FieldRamp::d_min()].map(|r| r.unwrap_or_else(|e| panic!("{e}")))
}

/// Each ramp in every mode, the ramp's WGSL (or its post's) edited by `edit` where given, against its twin; with
/// `override_on`, its invalid lane overridden to the node's colour, R-16's magenta by default.
fn check_ramps(edit: Option<(&str, &str)>, override_on: bool) {
    let h = gpu();
    let rows = rows();
    let invalid = match override_on {
        true => Invalid::Colour(render::colour::field_ramp::override_default()),
        false => Invalid::Default,
    };
    let param = |name: &str| (override_on && name == "INVALID_OVERRIDE").then(|| vec![1.0]);
    for base in ramps() {
        let s = scene(
            &rows,
            Colouring::Ramp {
                ramp: base.clone(),
                override_on,
            },
        );
        for mode in MODES {
            let ramp = ramp_in(&base, mode);
            let image = render(&h, &s, &ramp_mode(&ramp, edit), &param);
            let what = format!("`{}`'s ramp, {mode:?}", base.field.field);
            check(&what, &rows, &s, &image, &|i, frag| {
                ramp_want(&ramp, &s, i, frag, invalid)
            });
        }
    }
}

#[test]
fn presentation_no_hatch_field_ramps() {
    check_ramps(None, false);
}

negative_control!(
    presentation_no_hatch_field_ramps,
    "a ramp drawing its invalid values in the hatch fails",
    expected = "`length`'s ramp, Default: sim_failed (4, 0, 40)",
    check_ramps(
        Some((
            "return select(PRESENT_INVALID, uniforms.INVALID_COLOUR, uniforms.INVALID_OVERRIDE != 0u);",
            "return debug_invalid(ctx.frag_xy);",
        )),
        false
    )
);

#[cfg(feature = "controls")]
mod presentation_no_hatch_field_ramps_controls {
    use super::*;

    mod lane_black {
        use super::*;
        negative_control!(
            presentation_no_hatch_field_ramps,
            "a ramp drawing the forbidden lane #141418, not the background, fails",
            expected = "`length`'s ramp, Default: decode_failed (5, 0, 0)",
            check_ramps(
                Some(("return canvas_background();", "return PRESENT_INVALID;")),
                false
            )
        );
    }

    mod decode_failed_black {
        use super::*;
        negative_control!(
            presentation_no_hatch_field_ramps,
            "a ramp deciding blank from the lane alone draws decode_failed's invalid value #141418, and fails (R-511)",
            expected = "`length`'s ramp, Default: decode_failed (5, 0, 0)",
            check_ramps(
                Some((
                    "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) { return canvas_background(); }",
                    "if (ctx.validity.forbidden && ctx.sample.state != STATE_DECODE_FAILED) { return canvas_background(); }",
                )),
                false
            )
        );
    }

    /// The ramp's failed-state test, as [`FieldRamp::wgsl`] writes it.
    const FAILED: &str =
        "if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {";

    mod failed_on_the_ramp {
        use super::*;
        negative_control!(
            presentation_no_hatch_field_ramps,
            "a ramp without the failed-state test places sim_failed's payload, its word's length on the ramp, and fails",
            expected = "`length`'s ramp, Default: sim_failed (4, 0, 40)",
            check_ramps(Some((FAILED, "if (false) {")), false)
        );
    }

    mod failed_unset_stippled {
        use super::*;
        negative_control!(
            presentation_no_hatch_field_ramps,
            "a ramp drawing a sim_failed sample's unset +inf d_min in the \"not yet\" stipple fails (R-467, R-511 Z3)",
            expected = "`d_min`'s ramp, Default: sim_failed (4, 0, 40)",
            check_ramps(
                Some((
                    FAILED,
                    "if ((ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) \
                     && bitcast<u32>(v) != 0x7f800000u) {",
                )),
                false
            )
        );
    }

    mod reserved_on_the_ramp {
        use super::*;
        negative_control!(
            presentation_no_hatch_field_ramps,
            "a ramp whose failed-state test leaves out the reserved codes places them, and fails",
            expected = "`length`'s ramp, Default: reserved 6",
            check_ramps(
                Some((FAILED, "if (ctx.sample.state == STATE_SIM_FAILED) {")),
                false
            )
        );
    }
}

#[test]
fn presentation_no_hatch_override() {
    check_ramps(None, true);
}

negative_control!(
    presentation_no_hatch_override,
    "a ramp ignoring its node's override draws #141418, not the node's colour, and fails",
    expected = "`length`'s ramp, Default: sim_failed (4, 0, 40)",
    check_ramps(
        Some((
            "uniforms.INVALID_OVERRIDE != 0u);",
            "uniforms.INVALID_OVERRIDE == 2u);"
        )),
        true
    )
);

// ── A test stain ────────────────────────────────────────────────────────────────────────────────────────────────

/// The test stain: the outcome palette as the colour, `d_min`'s lightness as the brightness, Replace L, and the
/// lightness's style post, its WGSL edited by `edit` where given.
fn test_stain(edit: Option<(&str, &str)>) -> (FieldRamp, Mode) {
    let d_min = ramp_in(&ramps()[1], Look3::Greyscale);
    let post = ramp_mode(&d_min, edit).post;
    let mode = Mode {
        name: "test stain",
        colour: Occupant::Named(outcome::name().to_owned()),
        brightness: Occupant::Custom(d_min.wgsl()),
        combiner: "replace_l",
        post,
    };
    (d_min, mode)
}

/// The test stain against its twin: its post's styles exactly, every other pixel a system's.
fn check_test_stain(edit: Option<(&str, &str)>) {
    let h = gpu();
    let rows = rows();
    let (d_min, mode) = test_stain(edit);
    let s = scene(
        &rows,
        Colouring::Ramp {
            ramp: ramps()[1].clone(),
            override_on: false,
        },
    );
    let image = render(&h, &s, &mode, &defaults);
    check("the test stain", &rows, &s, &image, &|i, frag| {
        let (v, gate) = s.value(i).unwrap_or_else(|e| panic!("{e}"));
        let shown = d_min.shown_in(v, gate, Reads::HEADER, s.set.forbidden(i), s.read(i).state);
        match shown {
            Shown::Ramp(_) => Want::System,
            _ => ramp_want(&d_min, &s, i, frag, Invalid::Default),
        }
    });
}

#[test]
fn presentation_no_hatch_test_stain() {
    check_test_stain(None);
}

negative_control!(
    presentation_no_hatch_test_stain,
    "a post without the lane's test draws a forbidden sample's colour, and fails",
    expected = "the test stain: decode_failed (5, 0, 0)",
    check_test_stain(Some((
        "    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) { return canvas_background(); }\n",
        "",
    )))
);

// ── decode_failed of each decoder tag (R-511) ───────────────────────────────────────────────────────────────────

/// Each decoder case at the chart point the decoder raises it at, the lane from the chart there, under each
/// `decode_failed` detail (REQ-DEC-038 gives no map from tag to detail): the lane unset, the legend's segment for
/// `decode_failed` empty, so outside every share, and the outcome view and the length ramp drawing exactly the
/// background, event mode's occupant `colour` where given.
fn check_tags(colour: Option<String>) {
    assert!(
        outcome::segment(STATE_DECODE_FAILED).is_empty(),
        "decode_failed has a legend segment"
    );
    for state in [ESCAPE, BOUNDED, COLLISION, RUNNING, STATE_SIM_FAILED, 6, 7] {
        assert!(
            !outcome::segment(state).is_empty(),
            "state {state} has no segment"
        );
    }
    let mut rows = Vec::new();
    for case in CASES {
        let chart = case_chart(case);
        assert!(raised(case, &chart), "the decoder does not raise {case:?}");
        let forbidden = chart_class::forbidden(&chart, 0.5, 0.5)
            .unwrap_or_else(|| panic!("{case:?} is inside [0,1]²"));
        assert!(!forbidden, "{case:?}: REQ-COL-102's lane is set");
        for d in 0..4 {
            rows.push(Row {
                name: "decoder case",
                payload: (STATE_DECODE_FAILED, d, 0),
                length: 38,
                d_min: DMin::Value(0.6),
                forbidden,
            });
        }
    }
    let h = gpu();
    let s = scene(
        &rows,
        Colouring::Ramp {
            ramp: ramps()[0].clone(),
            override_on: false,
        },
    );
    let image = render(&h, &s, &outcome_mode(Look3::Default, colour), &defaults);
    check("the outcome view", &rows, &s, &image, &|_, _| {
        Want::Exact(BG)
    });
    let image = render(&h, &s, &ramp_mode(&ramps()[0], None), &defaults);
    check("the length ramp", &rows, &s, &image, &|_, _| {
        Want::Exact(BG)
    });
}

#[test]
fn presentation_no_hatch_decode_failed_tags() {
    check_tags(None);
}

negative_control!(
    presentation_no_hatch_decode_failed_tags,
    "an outcome occupant drawing decode_failed #141418 fails (R-511)",
    expected = "the outcome view: decoder case (5, 0, 0)",
    check_tags(Some(altered(
        "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {",
        "if (ctx.validity.forbidden) {",
    )))
);

// ── The debug views keep the hatch ──────────────────────────────────────────────────────────────────────────────

/// The scene's payload through `colouring`: the samples [`Scene::look`] gives the hatch drawn in it, there being some.
fn check_debug_hatches(colouring: Colouring) {
    let rows = rows();
    let s = scene(&rows, colouring);
    let h = gpu();
    let image: Vec<Rgb> = s
        .render(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| [p[0], p[1], p[2]].map(f64::from))
        .collect();
    let width = s.size().0;
    let mut hatched = 0;
    for i in 0..rows.len() as u32 {
        if s.look(i).unwrap_or_else(|e| panic!("{e}")) != Look::Invalid {
            continue;
        }
        hatched += 1;
        for (x, y) in s.pixels(i) {
            let want = present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]);
            let got = image[(y * width + x) as usize];
            assert!(
                (0..3).all(|k| (got[k] - want[k]).abs() <= TOL),
                "`{}` sample {i} pixel ({x}, {y}) is {got:?}, not the hatch {want:?}",
                s.field()
            );
        }
    }
    assert!(hatched > 0, "`{}` draws no sample in the hatch", s.field());
}

#[test]
fn presentation_no_hatch_debug_view_hatches() {
    check_debug_hatches(Colouring::View("d_min"));
}

negative_control!(
    presentation_no_hatch_debug_view_hatches,
    "d_min's presentation ramp, not its debug view, draws no sample in the hatch",
    expected = "`d_min` draws no sample in the hatch",
    check_debug_hatches(Colouring::Ramp {
        ramp: FieldRamp::d_min().unwrap_or_else(|e| panic!("{e}")),
        override_on: false,
    })
);

// ── No debug arm in a presentation fragment (R-470 G4) ──────────────────────────────────────────────────────────

/// Every stain above assembled as `view`: none carries the debug arm, its counts' binding or its `debug_view` call.
fn check_no_arm(view: View) {
    let mut stains: Vec<Mode> = MODES.iter().map(|&m| outcome_mode(m, None)).collect();
    for base in ramps() {
        stains.extend(MODES.iter().map(|&m| ramp_mode(&ramp_in(&base, m), None)));
    }
    stains.push(test_stain(None).1);
    for mode in &stains {
        let f = assemble::assemble_view(&modes::stain(mode), Tier::FULL, view)
            .unwrap_or_else(|e| panic!("{}: {e}", mode.name));
        assert!(
            !f.debug_arm && !f.source.contains("debug_counts") && !f.source.contains("debug_view("),
            "{}: the presentation fragment carries the debug arm",
            mode.name
        );
    }
}

#[test]
fn presentation_no_hatch_no_debug_arm() {
    check_no_arm(View::Presentation);
}

negative_control!(
    presentation_no_hatch_no_debug_arm,
    "the debug variant carries its arm",
    expected = "the presentation fragment carries the debug arm",
    check_no_arm(View::Debug)
);

mod presentation_lanes {

    use render::assemble::{self, Kind, Node, Occupant, Stain, Tier, View};
    use render::bind::Context;
    use render::colour::field_ramp::{Compaction, FieldRamp, Lut, Map, Ramp, ScalarField};
    use render::colour::outcome;
    use render::raster::Grid;
    use render::registry::{self, ZERO_SOURCE};
    use validation::golden_scene::{render_fragment, render_stain_with, Inputs};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;

    type Rgb = [f64; 3];

    // ── The corpus's values, typed in ───────────────────────────────────────────────────────────────────────────────

    /// Payload §2's `state` codes.
    const ESCAPE: u32 = 0;
    const BOUNDED: u32 = 1;
    const COLLISION: u32 = 2;
    const RUNNING: u32 = 3;
    const SIM_FAILED: u32 = 4;
    const DECODE_FAILED: u32 = 5;

    /// Bounded / nothing yet's black (colour_composition §1.4), the requirement's invalid colour for a presentation view.
    const BLACK: u32 = 0x141418;
    /// the requirement's stipple: the grey and its dot.
    const GREY: u32 = 0x4E4E4E;
    const DOT: u32 = 0x909090;
    /// the requirement's plain magenta, a field ramp's override default.
    const MAGENTA: u32 = 0xFF00FF;

    /// The canvas backgrounds the renders take, linear RGB, exact in f32 and no palette colour: two, so a pixel drawing
    /// the uniform follows it.
    const BG: [f32; 3] = [0.125, 0.25, 0.5];
    const BG2: [f32; 3] = [0.5, 0.375, 0.0625];

    /// f16 bits of `d_min` (payload §1): the unset `+∞`, `−∞`, a quiet NaN, and 0.5.
    const F16_INF: u32 = 0x7C00;
    const F16_NEG_INF: u32 = 0xFC00;
    const F16_NAN: u32 = 0x7E00;
    const F16_HALF: u32 = 0x3800;

    /// The word's truncation sentinel, `length` 127.
    const LENGTH_SENTINEL: u32 = 127;

    /// The rendered-pixel tolerance for a colour that is not returned unchanged (the stipple, the hatch, the NaN / Inf
    /// style, a composed colour): parity_contract §4's ~1e-5 starting figure for one GPU evaluation.
    const TOL: f64 = 1e-5;

    fn rgb8(h: u32) -> [u8; 3] {
        [(h >> 16) as u8, (h >> 8) as u8, h as u8]
    }

    /// IEC 61966-2-1's sRGB decode of an 8-bit channel.
    fn decode8(c: u8) -> f64 {
        let v = f64::from(c) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn linear(h: u32) -> Rgb {
        rgb8(h).map(decode8)
    }

    /// Ottosson's linear sRGB to OKLab.
    fn oklab([r, g, b]: Rgb) -> Rgb {
        let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
        let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
        let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
        let [l, m, s] = [l.cbrt(), m.cbrt(), s.cbrt()];
        [
            0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_808_380_0 * m - 0.808_675_766_0 * s,
        ]
    }

    fn dist(a: Rgb, b: Rgb) -> f64 {
        let (p, q) = (oklab(a), oklab(b));
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
    }

    /// τ, the OKLab distance from `#FF00FF` to `#E034C6`.
    fn tau() -> f64 {
        dist(linear(0xFF00FF), linear(0xE034C6))
    }

    fn frag(x: u32, y: u32) -> [f64; 2] {
        [f64::from(x) + 0.5, f64::from(y) + 0.5]
    }

    fn hatch(x: u32, y: u32) -> Rgb {
        render::present::debug_invalid(frag(x, y))
    }

    /// the requirement's stipple at pixel `(x, y)`, typed in.
    fn stipple(x: u32, y: u32) -> Rgb {
        if (x | y) & 2 == 0 {
            linear(DOT)
        } else {
            linear(GREY)
        }
    }

    // ── The scene ──────────────────────────────────────────────────────────────────────────────────────────────────

    /// `theta`'s stored value: finite, or non-finite by its bits.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Theta {
        Finite(f32),
        Bits(u32),
    }

    /// A sample: `(state, detail, forbidden, d_min f16 bits, length, theta)`.
    #[derive(Clone, Copy, Debug)]
    struct Row {
        state: u32,
        detail: u32,
        forbidden: bool,
        d_min: u32,
        length: u32,
        theta: Theta,
    }

    const fn row(state: u32, detail: u32, forbidden: bool) -> Row {
        Row {
            state,
            detail,
            forbidden,
            d_min: F16_HALF,
            length: 20,
            theta: Theta::Finite(1.0),
        }
    }

    const fn with(r: Row, d_min: u32, length: u32, theta: Theta) -> Row {
        Row {
            d_min,
            length,
            theta,
            ..r
        }
    }

    const NAN: Theta = Theta::Bits(0x7FC0_0000);
    const NEG_INF: Theta = Theta::Bits(0xFF80_0000);
    const POS_INF: Theta = Theta::Bits(0x7F80_0000);

    /// QA's rows: systems, `running`, `sim_failed` and `decode_failed` of each `detail` holding valid values, the reserved
    /// codes, systems holding NaN, `−∞`, `+∞` and the word's sentinel, the forbidden lane over each kind of payload, a
    /// `sim_failed` holding `d_min`'s unset `+∞` and a running sample holding it.
    const ROWS: [Row; 24] = [
        row(ESCAPE, 0, false),
        row(BOUNDED, 2, false),
        row(COLLISION, 1, false),
        row(RUNNING, 0, false),
        row(SIM_FAILED, 0, false),
        row(SIM_FAILED, 1, false),
        row(SIM_FAILED, 2, false),
        row(SIM_FAILED, 3, false),
        row(DECODE_FAILED, 0, false),
        row(DECODE_FAILED, 1, false),
        row(DECODE_FAILED, 2, false),
        row(DECODE_FAILED, 3, false),
        row(6, 1, false),
        row(7, 3, false),
        with(row(ESCAPE, 1, false), F16_NAN, LENGTH_SENTINEL, NAN),
        with(
            row(BOUNDED, 0, false),
            F16_NEG_INF,
            LENGTH_SENTINEL,
            NEG_INF,
        ),
        with(row(ESCAPE, 2, false), F16_INF, 30, POS_INF),
        row(ESCAPE, 1, true),
        with(row(SIM_FAILED, 0, true), F16_NAN, 20, NAN),
        row(DECODE_FAILED, 2, true),
        with(row(RUNNING, 1, true), F16_INF, 20, Theta::Finite(0.5)),
        with(
            row(BOUNDED, 3, true),
            F16_HALF,
            LENGTH_SENTINEL,
            Theta::Finite(2.0),
        ),
        with(row(SIM_FAILED, 1, false), F16_INF, 20, Theta::Finite(1.5)),
        with(row(RUNNING, 3, false), F16_INF, 40, Theta::Finite(0.25)),
    ];

    const TILE: u32 = 8;
    const N: u32 = ROWS.len() as u32;

    fn grid() -> Grid {
        Grid::new([N, 1], 1, 0, TILE).expect("the scene's grid")
    }

    fn sample_at(g: &Grid, x: u32) -> u32 {
        g.cell(x * TILE + TILE / 2, TILE / 2).sample
    }

    fn payload() -> Synthetic {
        let g = grid();
        let mut set = Synthetic::flat(g, 6);
        for (x, r) in ROWS.iter().enumerate() {
            let i = sample_at(&g, x as u32);
            let theta = match r.theta {
                Theta::Finite(v) => v,
                Theta::Bits(b) => f32::from_bits(b),
            };
            set.sample(i)
                .state(r.state)
                .detail(r.detail)
                .times(40, 10)
                .word([0x1234_5678, 0, 0, 0], r.length)
                .theta(theta);
            let w = set.simstate(i).packed_a;
            set.sample(i).packed_a((w & 0xFFFF) | (r.d_min << 16));
            set.set_forbidden(i, r.forbidden);
        }
        set
    }

    fn context() -> Context {
        Context {
            dt_macro: 0.01,
            delta_0: 1e-6,
            n_renorm: 16,
            horizon_steps: 1000,
            z: [0.0; 8],
            grid: grid(),
            chart_id: 0,
            time: 0.0,
            ensemble_spread: 0.0,
            out_of_chart: false,
            valid_sample_count: 1,
            delta_sync: 0.125,
        }
    }

    /// A stain: source → colour, brightness → Replace-L → (post) → OUT.
    fn stain(colour: Occupant, brightness: Occupant, post: Option<String>) -> Stain {
        let colour = match colour {
            Occupant::None => Occupant::Custom(super::modes::WHITE.to_owned()),
            c => c,
        };
        let node = |kind, occupant, inputs: Vec<Option<usize>>| Node {
            kind,
            occupant,
            inputs,
        };
        let mut nodes = vec![
            node(
                Kind::Source,
                Occupant::Custom(ZERO_SOURCE.to_owned()),
                vec![],
            ),
            node(Kind::Map, colour, vec![Some(0)]),
            node(Kind::Map, brightness, vec![Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("replace_l".to_owned()),
                vec![Some(1), Some(2)],
            ),
        ];
        let mut last = 3;
        if let Some(p) = post {
            nodes.push(node(Kind::Map, Occupant::Custom(p), vec![Some(3), Some(0)]));
            last = 4;
        }
        nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
        Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"))
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// `stain` rendered as `view` with the background `bg`, the override on where `override_on`: its pixels and counts.
    fn render(
        h: &GpuHarness,
        stain: &Stain,
        view: View,
        bg: [f32; 3],
        override_on: bool,
    ) -> (Vec<[f32; 4]>, Option<[u32; 3]>) {
        let r = render_stain_with(
            h.device(),
            h.queue(),
            stain,
            &payload(),
            &context(),
            &|_, name| (override_on && name == "INVALID_OVERRIDE").then(|| vec![1.0]),
            Inputs {
                tier: Tier::FULL,
                view,
                background: bg,
            },
        )
        .unwrap_or_else(|e| panic!("{e}"));
        (r.pixels, r.counts)
    }

    /// Row `x`'s pixels.
    fn tile(x: u32) -> impl Iterator<Item = (u32, u32)> {
        (0..TILE).flat_map(move |py| (x * TILE..(x + 1) * TILE).map(move |px| (px, py)))
    }

    fn at(image: &[[f32; 4]], (px, py): (u32, u32)) -> [f32; 4] {
        image[(py * N * TILE + px) as usize]
    }

    fn near(got: [f32; 4], want: Rgb) -> bool {
        (0..3).all(|c| (f64::from(got[c]) - want[c]).abs() <= TOL)
    }

    // ── what a presentation view draws ─────────────────────────────────────────────────────────────────

    /// What a presentation pixel must be.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Want {
        /// The canvas background uniform, bit for bit.
        Background,
        /// `#141418`, its 8-bit code's decode as the f32 nearest, bit for bit.
        Black,
        /// The node's override colour, the requirement's magenta, bit for bit.
        Override,
        /// the requirement's stipple.
        Stipple,
        /// A system's colour, which other tests place: here only neither the background nor the hatch.
        System,
    }

    /// Which field a ramp reads.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Field {
        Length,
        DMin,
        Theta,
    }

    /// Whether row `r`'s value of `field` is invalid for its ramp (the requirement: NaN, a `±∞` that is no declared sentinel, a
    /// stored sentinel), and whether it is `d_min`'s declared unset `+∞`.
    fn value_kind(field: Field, r: &Row) -> (bool, bool) {
        match field {
            Field::Length => (r.length == LENGTH_SENTINEL, false),
            Field::DMin => (
                r.d_min == F16_NAN || r.d_min == F16_NEG_INF,
                r.d_min == F16_INF,
            ),
            Field::Theta => (matches!(r.theta, Theta::Bits(_)), false),
        }
    }

    /// the requirement for a field ramp of `field` at row `r`, overridden where `override_on`: the lane and `decode_failed`
    /// the background; `sim_failed` and the reserved codes the invalid colour whatever the payload; then
    /// the unset value the stipple, an invalid value the invalid colour; every other sample a system's.
    fn ramp_want(field: Field, r: &Row, override_on: bool) -> Want {
        let invalid = if override_on {
            Want::Override
        } else {
            Want::Black
        };
        if r.forbidden || r.state == DECODE_FAILED {
            return Want::Background;
        }
        if r.state == SIM_FAILED || r.state > DECODE_FAILED {
            return invalid;
        }
        match value_kind(field, r) {
            (_, true) => Want::Stipple,
            (true, _) => invalid,
            _ => Want::System,
        }
    }

    /// the requirements for the outcome view at row `r`: the lane and `decode_failed` the background; bounded,
    /// `running`, `sim_failed` and the reserved codes `#141418`; an escape or a collision its swatch, a system's.
    fn outcome_want(r: &Row) -> Want {
        if r.forbidden || r.state == DECODE_FAILED {
            Want::Background
        } else if r.state == ESCAPE || r.state == COLLISION {
            Want::System
        } else {
            Want::Black
        }
    }

    /// Checks a presentation render, `what`, against `want` per row, with the background `bg`: each pixel alpha 1, bit
    /// for bit or within [`TOL`] as its want is, and none the hatch at its position.
    fn check(what: &str, image: &[[f32; 4]], bg: [f32; 3], want: &dyn Fn(&Row) -> Want) {
        let black = linear(BLACK).map(|c| c as f32);
        let magenta = linear(MAGENTA).map(|c| c as f32);
        for (x, r) in ROWS.iter().enumerate() {
            let w = want(r);
            for p in tile(x as u32) {
                let got = at(image, p);
                let rgb = [got[0], got[1], got[2]];
                let ok = got[3] == 1.0
                    && match w {
                        Want::Background => rgb == bg,
                        Want::Black => rgb == black,
                        Want::Override => rgb == magenta,
                        Want::Stipple => near(got, stipple(p.0, p.1)),
                        Want::System => rgb != bg,
                    };
                assert!(
                    ok,
                    "{what}: row {x} ({r:?}) pixel {p:?} is {got:?}, not {w:?}"
                );
                assert!(
                    !near(got, hatch(p.0, p.1)),
                    "{what}: row {x} pixel {p:?} is the hatch's"
                );
            }
        }
        // The background is no palette colour and not `#141418`, so the checks above tell it apart.
        assert!(
            bg != black && bg != magenta,
            "the test's background is a want's"
        );
    }

    /// The outcome occupant's WGSL with `from` replaced by `to`, which must occur once: a control's occupant.
    #[cfg(feature = "controls")]
    fn altered_outcome(from: &str, to: &str) -> Occupant {
        assert_eq!(
            outcome::source().matches(from).count(),
            1,
            "the outcome occupant has no single `{from}`"
        );
        Occupant::Custom(outcome::source().replace(from, to))
    }

    /// The outcome view, its occupant `colour`, rendered with each background and checked; every pixel but the
    /// background's the same under both.
    fn check_outcome(colour: Occupant) {
        let h = gpu();
        let st = stain(colour, Occupant::None, None);
        let (a, _) = render(&h, &st, View::Presentation, BG, false);
        let (b, _) = render(&h, &st, View::Presentation, BG2, false);
        check("the outcome view", &a, BG, &outcome_want);
        check(
            "the outcome view, the second background",
            &b,
            BG2,
            &outcome_want,
        );
        for (x, r) in ROWS.iter().enumerate() {
            if outcome_want(r) != Want::Background {
                for p in tile(x as u32) {
                    assert_eq!(
                        at(&a, p),
                        at(&b, p),
                        "the outcome view: row {x} pixel {p:?} follows the background"
                    );
                }
            }
        }
    }

    #[test]
    fn presentation_outcome_view() {
        check_outcome(Occupant::Named(outcome::name().to_owned()));
    }

    /// The outcome occupant's first test, the lane and `decode_failed` beside it, as the requirements put it.
    #[cfg(feature = "controls")]
    const OUTCOME_BLANK: &str = "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {\n        return canvas_background();";

    #[cfg(feature = "controls")]
    const BLACK_WGSL: &str = "vec3<f32>(0.00699541, 0.00699541, 0.009134059)";

    negative_control!(
        presentation_outcome_view,
        "an outcome view that hatches the forbidden lane fails",
        expected = "the outcome view: row 17",
        check_outcome(altered_outcome(
            OUTCOME_BLANK,
            "if (ctx.validity.forbidden) {\n        return debug_invalid(ctx.frag_xy);\n    }\n    if (ctx.sample.state == STATE_DECODE_FAILED) {\n        return canvas_background();"
        ))
    );

    #[cfg(feature = "controls")]
    mod presentation_outcome_lane_black {
        use super::*;
        negative_control!(
            presentation_outcome_view,
            "an outcome view that draws the forbidden lane #141418 fails",
            expected = "the outcome view: row 17",
            check_outcome(altered_outcome(
                OUTCOME_BLANK,
                &format!("if (ctx.validity.forbidden) {{\n        return {BLACK_WGSL};\n    }}\n    if (ctx.sample.state == STATE_DECODE_FAILED) {{\n        return canvas_background();")
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_outcome_from_detail {
        use super::*;
        negative_control!(
            presentation_outcome_view,
            "an outcome view that decides the background from decode_failed's detail fails",
            expected = "the outcome view: row 8",
            check_outcome(altered_outcome(
                "ctx.sample.state == STATE_DECODE_FAILED",
                "(ctx.sample.state == STATE_DECODE_FAILED && ctx.sample.detail != 0u)"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_outcome_decode_failed_black {
        use super::*;
        negative_control!(
            presentation_outcome_view,
            "an outcome view that draws decode_failed #141418, as before the requirement, fails",
            expected = "the outcome view: row 8",
            check_outcome(altered_outcome(
                "ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED",
                "ctx.validity.forbidden"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_outcome_sim_failed_blank {
        use super::*;
        negative_control!(
            presentation_outcome_view,
            "an outcome view that draws sim_failed blank fails",
            expected = "the outcome view: row 4",
            check_outcome(altered_outcome(
                "ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED",
                "ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED || ctx.sample.state == STATE_SIM_FAILED"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_outcome_constant_background {
        use super::*;
        negative_control!(
            presentation_outcome_view,
            "an outcome view that draws a constant, the harness's background, not the uniform, fails",
            expected = "row 8",
            check_outcome(altered_outcome(
                OUTCOME_BLANK,
                "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {\n        return vec3<f32>(0.125, 0.25, 0.5);"
            ))
        );
    }

    /// `field`'s colour ramp on `lut`: `length` and `d_min` their ledger ramps, `theta` lin over [0, 4]; twilight is hue
    /// mode's form (colour_composition §4.1, as the task applies it to a field ramp).
    fn ramp(field: Field, map: Map) -> FieldRamp {
        let base = match field {
            Field::Length => FieldRamp::length(),
            Field::DMin => FieldRamp::d_min(),
            Field::Theta => Ok(FieldRamp::new(
                ScalarField::payload("theta").unwrap_or_else(|e| panic!("{e}")),
                Compaction::Lin { lo: 0.0, hi: 4.0 },
                Map::ramp(Ramp::Lut(Lut::Viridis)),
            )),
        }
        .unwrap_or_else(|e| panic!("{e}"));
        FieldRamp::new(base.field.clone(), base.compaction, map)
    }

    /// The three forms of a field ramp of `field`: its colour ramp, its lightness under its closing post (greyscale), and
    /// its ramp on twilight (hue), each WGSL edited by `edit` where given.
    fn ramp_stains(field: Field, edit: Option<(&str, &str)>) -> Vec<(String, Stain)> {
        let e = |w: String| match edit {
            Some((from, to)) => {
                assert!(w.contains(from), "the ramp has no `{from}`");
                w.replace(from, to)
            }
            None => w,
        };
        let colour = ramp(field, Map::ramp(Ramp::Lut(Lut::Viridis)));
        let light = ramp(field, Map::Lightness);
        let hue = ramp(field, Map::ramp(Ramp::Lut(Lut::Twilight)));
        vec![
            (
                format!("{field:?}'s ramp"),
                stain(Occupant::Custom(e(colour.wgsl())), Occupant::None, None),
            ),
            (
                format!("{field:?}'s greyscale"),
                stain(
                    Occupant::None,
                    Occupant::Custom(light.wgsl()),
                    Some(e(light.style_post())),
                ),
            ),
            (
                format!("{field:?}'s hue"),
                stain(Occupant::Custom(e(hue.wgsl())), Occupant::None, None),
            ),
        ]
    }

    /// Each form of each field's ramp, overridden where `override_on`, checked with both backgrounds.
    fn check_ramps(fields: &[Field], edit: Option<(&str, &str)>, override_on: bool) {
        check_ramp_forms(fields, edit, override_on, "");
    }

    /// [`check_ramps`] over the forms whose name holds `only`.
    fn check_ramp_forms(
        fields: &[Field],
        edit: Option<(&str, &str)>,
        override_on: bool,
        only: &str,
    ) {
        let h = gpu();
        for &field in fields {
            for (what, st) in ramp_stains(field, edit) {
                if !what.contains(only) {
                    continue;
                }
                let (a, _) = render(&h, &st, View::Presentation, BG, override_on);
                let (b, _) = render(&h, &st, View::Presentation, BG2, override_on);
                let want = |r: &Row| ramp_want(field, r, override_on);
                check(&what, &a, BG, &want);
                check(&format!("{what}, the second background"), &b, BG2, &want);
            }
        }
    }

    const FIELDS: [Field; 3] = [Field::Length, Field::DMin, Field::Theta];

    #[test]
    fn presentation_field_ramps() {
        check_ramps(&FIELDS, None, false);
    }

    #[test]
    fn presentation_field_ramps_overridden() {
        check_ramps(&FIELDS, None, true);
    }

    negative_control!(
        presentation_field_ramps,
        "a field ramp that hatches its invalid lane fails",
        expected = "Length's ramp: row 4",
        check_ramps(
            &[Field::Length],
            Some(("PRESENT_INVALID", "debug_invalid(ctx.frag_xy)")),
            false
        )
    );

    #[cfg(feature = "controls")]
    mod presentation_field_ramps_lane_black {
        use super::*;
        negative_control!(
            presentation_field_ramps,
            "a field ramp that draws its forbidden lane #141418 fails",
            expected = "DMin's ramp: row 8",
            check_ramps(
                &[Field::DMin],
                Some(("return canvas_background();", "return PRESENT_INVALID;")),
                false
            )
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_field_ramps_failure_read {
        use super::*;
        negative_control!(
            presentation_field_ramps,
            "a field ramp that reads a sim_failed sample's payload, as before physics review P1, fails",
            expected = "DMin's ramp: row 4",
            check_ramps(
                &[Field::DMin],
                Some((
                    "ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED",
                    "false"
                )),
                false
            )
        );
    }

    #[cfg(feature = "controls")]
    mod presentation_field_ramps_post_hatches {
        use super::*;
        negative_control!(
            presentation_field_ramps,
            "a greyscale post that hatches the invalid lane fails",
            expected = "Theta's greyscale: row 4",
            check_ramp_forms(
                &[Field::Theta],
                Some(("PRESENT_INVALID", "debug_invalid(ctx.frag_xy)")),
                false,
                "greyscale"
            )
        );
    }

    negative_control!(
        presentation_field_ramps_overridden,
        "an override that also recolours the background fails",
        expected = "row 8",
        check_ramps(
            &[Field::Length],
            Some((
                "return canvas_background();",
                "return select(canvas_background(), uniforms.INVALID_COLOUR, uniforms.INVALID_OVERRIDE != 0u);"
            )),
            true
        )
    );

    /// The test stain: length's colour ramp as the colour, `d_min`'s lightness as the brightness, Replace-L, `d_min`'s
    /// closing post. Only `d_min`'s post's styles are placed: elsewhere a system's composed colour.
    fn check_test_stain(edit: Option<(&str, &str)>) {
        let h = gpu();
        let post = ramp(Field::DMin, Map::Lightness).style_post();
        let post = match edit {
            Some((from, to)) => {
                assert!(post.contains(from), "the post has no `{from}`");
                post.replace(from, to)
            }
            None => post,
        };
        let st = stain(
            Occupant::Custom(ramp(Field::Length, Map::ramp(Ramp::Lut(Lut::Viridis))).wgsl()),
            Occupant::Custom(ramp(Field::DMin, Map::Lightness).wgsl()),
            Some(post),
        );
        let (a, _) = render(&h, &st, View::Presentation, BG, false);
        check("the test stain", &a, BG, &|r| {
            ramp_want(Field::DMin, r, false)
        });
    }

    #[test]
    fn presentation_test_stain() {
        check_test_stain(None);
    }

    negative_control!(
        presentation_test_stain,
        "a test stain whose post draws sim_failed in the hatch fails",
        expected = "the test stain: row 4",
        check_test_stain(Some(("PRESENT_INVALID", "debug_invalid(ctx.frag_xy)")))
    );

    /// A `debug/` field view keeps its own treatment ('s last clause): `debug/generated/<field>` over the same
    /// payload, a presentation variant, hatches the row's NaN and `−∞`.
    fn check_debug_field(field: &str, rows: &[usize], edit: Option<(&str, &str)>) {
        let id = format!("debug/generated/{field}");
        let mut src = registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("no `{id}`"))
            .source;
        if let Some((from, to)) = edit {
            assert!(src.contains(from), "`{id}` has no `{from}`");
            src = src.replace(from, to);
        }
        let h = gpu();
        let st = stain(Occupant::Custom(src), Occupant::None, None);
        let (a, _) = render(&h, &st, View::Presentation, BG, false);
        for &x in rows {
            for p in tile(x as u32) {
                assert!(
                    near(at(&a, p), hatch(p.0, p.1)),
                    "`{id}`: row {x} pixel {p:?} is {:?}, not the hatch",
                    at(&a, p)
                );
            }
        }
    }

    #[test]
    fn presentation_debug_field_view_hatches() {
        check_debug_field("d_min", &[14, 15], None);
        check_debug_field("theta", &[14, 15, 16], None);
    }

    negative_control!(
        presentation_debug_field_view_hatches,
        "a debug field view drawing its invalid samples #141418, as a presentation view does, fails",
        expected = "`debug/generated/d_min`: row 14",
        check_debug_field(
            "d_min",
            &[14, 15],
            Some(("debug_invalid(ctx.frag_xy)", BLACK_WGSL))
        )
    );

    // ── the debug view ─────────────────────────────────────────────────────────────────────────────────

    /// A debug-view category (render_gui_spec §G6's "Debug" key), in the counts' order.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Cat {
        Forbidden = 0,
        Failure = 1,
        NanInf = 2,
    }

    /// the requirement at row `r` of a stain that reads `reads` (the outcome view reads no scalar): the lane first; then a
    /// non-finite sample (`sim_failed` 0–2, `decode_failed` 0, a non-finite value the stain reads that is no declared
    /// sentinel); then any other failure; `None` for a system, drawn as the stain draws it. The ramps here read no value of
    /// a failed sample, so a non-finite value read is a system's.
    fn category(r: &Row, reads: Option<Field>) -> Option<Cat> {
        let failed = !matches!(r.state, ESCAPE | BOUNDED | COLLISION | RUNNING);
        let payload_non_finite =
            (r.state == SIM_FAILED && r.detail <= 2) || (r.state == DECODE_FAILED && r.detail == 0);
        let read_non_finite = !failed
            && match reads {
                Some(Field::DMin) => r.d_min == F16_NAN || r.d_min == F16_NEG_INF,
                Some(Field::Theta) => matches!(r.theta, Theta::Bits(_)),
                _ => false,
            };
        if r.forbidden {
            Some(Cat::Forbidden)
        } else if payload_non_finite || read_non_finite {
            Some(Cat::NanInf)
        } else if failed {
            Some(Cat::Failure)
        } else {
            None
        }
    }

    /// Checks the debug render `debug` of a stain reading `reads` against its presentation render `plain`, and its
    /// `counts` against the pixels it drew in each category.
    fn check_debug(
        what: &str,
        debug: &[[f32; 4]],
        plain: &[[f32; 4]],
        counts: [u32; 3],
        reads: Option<Field>,
    ) {
        let mut want = [0u32; 3];
        let mut nan_inf: Vec<[f32; 3]> = Vec::new();
        for (x, r) in ROWS.iter().enumerate() {
            let c = category(r, reads);
            for p in tile(x as u32) {
                let got = at(debug, p);
                let ok = match c {
                    None => got == at(plain, p),
                    Some(Cat::Forbidden | Cat::Failure) => near(got, hatch(p.0, p.1)),
                    Some(Cat::NanInf) => {
                        let rgb = [got[0], got[1], got[2]];
                        if !nan_inf.contains(&rgb) {
                            nan_inf.push(rgb);
                        }
                        near(got, render::present::debug_nan_inf(frag(p.0, p.1)))
                            && !near(got, hatch(p.0, p.1))
                    }
                };
                assert!(
                    ok && got[3] == 1.0,
                    "{what}: row {x} ({r:?}) pixel {p:?} is {got:?}, not {c:?}"
                );
                if let Some(c) = c {
                    want[c as usize] += 1;
                }
            }
        }
        assert!(
            want.iter().all(|&n| n > 0),
            "{what}: the scene draws no pixel of some category: {want:?}"
        );
        // each of the style's colours farther than τ from `#FF00FF`; the: not one flat colour.
        assert!(
            nan_inf.len() >= 2,
            "{what}: the NaN / Inf style is one flat colour"
        );
        for c in &nan_inf {
            let d = dist(c.map(f64::from), linear(0xFF00FF));
            assert!(
                d > tau(),
                "{what}: the NaN / Inf colour {c:?} is {d} from #FF00FF, within τ"
            );
        }
        assert_eq!(
            counts, want,
            "{what}: the debug counts are not the pixels drawn in each"
        );
    }

    /// The stains the debug view is checked over: the outcome view, and the field ramps of `d_min` and `theta`.
    fn debug_stains() -> Vec<(&'static str, Stain, Option<Field>)> {
        vec![
            (
                "the outcome view",
                stain(
                    Occupant::Named(outcome::name().to_owned()),
                    Occupant::None,
                    None,
                ),
                None,
            ),
            (
                "d_min's ramp",
                stain(
                    Occupant::Custom(ramp(Field::DMin, Map::ramp(Ramp::Lut(Lut::Viridis))).wgsl()),
                    Occupant::None,
                    None,
                ),
                Some(Field::DMin),
            ),
            (
                "theta's ramp",
                stain(
                    Occupant::Custom(ramp(Field::Theta, Map::ramp(Ramp::Lut(Lut::Viridis))).wgsl()),
                    Occupant::None,
                    None,
                ),
                Some(Field::Theta),
            ),
        ]
    }

    /// The debug view, its arm `arm` (the shipped one where `None`), over each stain, its counts mapped by `count`.
    fn check_debug_view(arm: Option<&str>, count: &dyn Fn([u32; 3]) -> [u32; 3]) {
        let h = gpu();
        for (what, st, reads) in debug_stains() {
            let (plain, none) = render(&h, &st, View::Presentation, BG, false);
            assert_eq!(
                none, None,
                "{what}: a presentation render returned debug counts"
            );
            let r = match arm {
                None => {
                    let (p, c) = render(&h, &st, View::Debug, BG, false);
                    (p, c)
                }
                Some(a) => {
                    let f = assemble::assemble_arm(&st, Tier::FULL, Some(a))
                        .unwrap_or_else(|e| panic!("{e}"));
                    let r = render_fragment(
                        h.device(),
                        h.queue(),
                        &f,
                        Tier::FULL,
                        &payload(),
                        &context(),
                        &|_, _| None,
                        BG,
                    )
                    .unwrap_or_else(|e| panic!("{e}"));
                    (r.pixels, r.counts)
                }
            };
            let counts =
                r.1.unwrap_or_else(|| panic!("{what}: the debug view returned no counts"));
            check_debug(what, &r.0, &plain, count(counts), reads);
        }
    }

    #[test]
    fn debug_view_styles_and_counts() {
        check_debug_view(None, &|c| c);
    }

    /// The arm with `from` replaced by `to`, which must occur once.
    #[cfg(feature = "controls")]
    fn arm_with(edits: &[(&str, &str)]) -> String {
        let mut a = render::assemble::DEBUG_ARM.to_owned();
        for (from, to) in edits {
            assert_eq!(a.matches(from).count(), 1, "the arm has no single `{from}`");
            a = a.replace(from, to);
        }
        a
    }

    /// The arm's lane test, as the arm writes it.
    #[cfg(feature = "controls")]
    const LANE_TEST: &str = "    if (forbidden) {\n        atomicAdd(&debug_counts[0], 1u);\n        return debug_invalid(frag_xy);\n    }\n";

    negative_control!(
        debug_view_styles_and_counts,
        "a debug view that reads the payload before the lane draws a forbidden sim_failed as a failure",
        expected = "the outcome view: row 18",
        check_debug_view(
            Some(&arm_with(&[
                (LANE_TEST, ""),
                (
                    "    return rgb;\n",
                    &format!("{LANE_TEST}    return rgb;\n")
                ),
            ])),
            &|c| c
        )
    );

    #[cfg(feature = "controls")]
    mod debug_view_nan_hatched {
        use super::*;
        negative_control!(
            debug_view_styles_and_counts,
            "a debug view that draws a NaN sim_failed with debug_invalid fails",
            expected = "the outcome view: row 4",
            check_debug_view(
                Some(&arm_with(&[(
                    "(s.state == STATE_SIM_FAILED && s.detail <= 2u) || ",
                    ""
                )])),
                &|c| c
            )
        );
    }

    #[cfg(feature = "controls")]
    mod debug_view_counts_per_sample {
        use super::*;
        negative_control!(
            debug_view_styles_and_counts,
            "counts taken per sample, as an area statistic over samples is, not per pixel, fail",
            expected = "the debug counts are not the pixels drawn in each",
            check_debug_view(None, &|c| c.map(|n| n / (TILE * TILE)))
        );
    }

    #[test]
    fn debug_view_presentation_has_no_arm() {
        // the requirement G4: the presentation variant is assembled without the debug arm, so it can draw no debug style.
        for (what, st, _) in debug_stains() {
            let p = assemble::assemble_view(&st, Tier::FULL, View::Presentation)
                .unwrap_or_else(|e| panic!("{e}"));
            let d = assemble::assemble_view(&st, Tier::FULL, View::Debug)
                .unwrap_or_else(|e| panic!("{e}"));
            check_arms(what, &p.source, &d.source);
        }
    }

    fn check_arms(what: &str, presentation: &str, debug: &str) {
        assert!(
            !presentation.contains("debug_counts")
                && !presentation.contains("debug_nan_inf(frag_xy)"),
            "{what}: the presentation variant carries the debug arm"
        );
        assert!(
            debug.contains("debug_counts"),
            "{what}: the debug variant carries no counts"
        );
    }

    negative_control!(
        debug_view_presentation_has_no_arm,
        "a presentation variant assembled with the arm fails",
        expected = "the presentation variant carries the debug arm",
        {
            let (what, st, _) = debug_stains().remove(0);
            let d = assemble::assemble_view(&st, Tier::FULL, View::Debug)
                .unwrap_or_else(|e| panic!("{e}"));
            check_arms(what, &d.source, &d.source);
        }
    );
}
