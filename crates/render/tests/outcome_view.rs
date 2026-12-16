//! The outcome view as R-444 to R-448 leave it (TASK-M2-32), with R-467 and R-511 (TASK-M2-34): physical outcomes
//! only, failures in black, a pixel that is not a system and a `decode_failed` sample blank, and the OKLab-uniform
//! variant.
//! - REQ-COL-101 (`outcome_view_failures_*`), as REQ-COL-108 changes it: running, `sim_failed` of each `detail`, a
//!   reserved `state` code and bounded draw exactly bounded / nothing yet's `#141418`, on the CPU twin
//!   (`render::colour::outcome::shown`) and on the GPU; on the latent chart, whose `validate` is `Valid` everywhere, a
//!   sample carrying each decoder tag (`ENERGY_UNSCALABLE`, `ENERGY_INFEASIBLE`, `M01_TINY`) and a non-finite decode,
//!   each shown by the decoder at its chart point, keeps REQ-COL-102's field clear and draws the canvas background, as
//!   every `decode_failed` sample does (R-511); a sample the field marks forbidden draws exactly the background uniform,
//!   whatever its payload (R-467); in greyscale and hue mode running and failures sit at rank 0 and a forbidden or
//!   `decode_failed` sample draws the background. The forbidden rows read the background, a uniform this file sets to
//!   a value of its own ([`BG`]), so a pixel equal to it is the uniform's. REQ-COL-102's CPU fill
//!   (`engine::chart_class`) is checked at the unit square's edges, outside it, where `Φ` fails to evaluate and where
//!   `validate` rejects.
//! - REQ-COL-103 (`outcome_oklab_variant_*`): the variant renders exactly its eight swatches and `#141418`; each
//!   chromatic swatch measures OKLab L 0.72 ± 0.002, C 0.123 ± 0.002 and its hue within 0.5° of its class's own (R-447;
//!   R-455); failures and forbidden samples as in the default; the default is the sRGB set; editing one set leaves the
//!   other unchanged.
//! - REQ-COL-104 and REQ-COL-105 (`outcome_palette_separation_*`): the separation evidence R-444, R-445 and R-447
//!   measured, recomputed and printed for the PR (`--nocapture`), measured as REQ-COL-055 measures: Euclidean distance
//!   in OKLab, from 8-bit sRGB through dd_colouring §3.1's transforms (`render::present`). Proposals for the M2
//!   gate, R-454 (R-71), not values: the swatches are the human's.
//!
//! The classes are named as shown, 1-based (R-449): R-449's names, fixed strings until TASK-M2-33's conversion function
//! lands. Each GPU check takes a render, so its control runs it on the render of an altered occupant, payload or field
//! and shows it fails (pitfalls §9). Each test registers its negative control (R-176).

use render::assemble::Occupant;
use render::bind::Context;
use render::colour::outcome::{self, Shown, OKLAB_UNIFORM, SWATCHES};
use render::present::{self, Rgb};
use render::raster::Grid;
use validation::chart::{self, Chart, ChartOut, Float, Latent, ValidationResult};
use validation::chart_class;
use validation::golden_scene::{render_stain_with, Inputs, STATE_DECODE_FAILED, STATE_SIM_FAILED};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::synthetic::Synthetic;

use super::outcome_modes as modes;
use modes::{event, greyscale, hue, stain, Mode, K};

/// Each sample's tile, in pixels.
const TILE: u32 = 8;

/// The `state` codes (payload §2).
const ESCAPE: u32 = 0;
const BOUNDED: u32 = 1;
const COLLISION: u32 = 2;
const RUNNING: u32 = 3;

/// Bounded / nothing yet's swatch, `#141418` (R-446).
const BLACK: [u8; 3] = [0x14, 0x14, 0x18];

/// The canvas background this file's renders take, linear RGB: a value of its own, no palette's, exact in f32, so a
/// pixel equal to it is the uniform's (R-467 D2; REQ-COL-108).
const BG: [f32; 3] = [0.25, 0.125, 0.0625];

/// The largest per-channel difference, linear RGB, allowed between a computed colour and its CPU value.
const TOL: f64 = 1e-5;

// ── The chart points REQ-COL-102's field is classified from ──────────────────────────────────────────────────────

use super::decoder_cases;
use decoder_cases::{case_chart, pinned, raised, Case, CASES};

/// A test chart that rejects past `from` along `u`, as `result`, and is the latent chart pinned at `z0` otherwise: the
/// layer-2 or layer-3 failure REQ-COL-102 marks forbidden.
struct Walled {
    latent: Latent<f64>,
    from: f64,
    result: ValidationResult,
}

impl Chart for Walled {
    type Param = f64;
    fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
        self.latent.map(u, v)
    }
    fn name(&self) -> &str {
        "walled"
    }
    fn validate(&self, u: f64, _v: f64) -> ValidationResult {
        if u > self.from {
            self.result
        } else {
            ValidationResult::Valid
        }
    }
}

/// A rejection, layer 2's mass simplex.
const REJECT: ValidationResult = ValidationResult::Reject {
    failed: chart::Constraint::MassPositive,
};

/// The walled chart rejecting past `u = ½`, the latent chart at `z0 = 0` before it.
fn walled(result: ValidationResult) -> Walled {
    Walled {
        latent: pinned([0.0; 8]),
        from: 0.5,
        result,
    }
}

/// Where a row's sample sits, which REQ-COL-102's field is classified from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    /// The latent chart at `z0 = 0`, `(½, ½)`: `Valid`, `Φ` finite.
    Plain,
    /// `case`'s latent chart at `(½, ½)`.
    Decoder(Case),
    /// The walled chart at `(¾, ½)`, past its wall: `validate` rejects.
    Rejected,
    /// The latent chart with `z0` NaN, at `(½, ½)`: `Φ` fails to evaluate.
    Unevaluated,
}

/// The field's value at `at`, from the chart alone ([`chart_class::forbidden`]).
fn classified(at: At) -> bool {
    let f = match at {
        At::Plain => chart_class::forbidden(&pinned([0.0; 8]), 0.5, 0.5),
        At::Decoder(case) => chart_class::forbidden(&case_chart(case), 0.5, 0.5),
        At::Rejected => chart_class::forbidden(&walled(REJECT), 0.75, 0.5),
        At::Unevaluated => chart_class::forbidden(&pinned([f64::NAN; 8]), 0.5, 0.5),
    };
    f.unwrap_or_else(|| panic!("{at:?} is inside [0,1]²"))
}

// ── The failures scene ───────────────────────────────────────────────────────────────────────────────────────────

/// What a sample must show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    /// Bounded / nothing yet's `#141418`, in event mode; rank 0 in the others.
    Black,
    /// The canvas background, the uniform [`BG`], exactly (R-467, R-511).
    Background,
}

/// A sample of the failures scene: its name, payload `(state, detail, t_end_step)`, where it sits and its want.
#[derive(Clone, Copy, Debug)]
struct Row {
    name: &'static str,
    payload: (u32, u32, u32),
    at: At,
    want: Want,
}

/// The failures scene: bounded, running, `sim_failed` of each `detail` (NaN in state, Inf/overflow in state, a
/// non-finite derived quantity, reserved), `decode_failed` of each `detail` and the reserved codes 6 and 7, each on a
/// plain chart point; each decoder case under each `decode_failed` detail at its own chart point (REQ-DEC-038 gives no
/// map from tag to detail, so every detail is drawn); then samples in a forbidden region, the walled chart's and the
/// unevaluated latent chart's, with a physical, a running, a failed and a reserved payload each. Every `decode_failed`
/// sample and every forbidden one wants the background (R-467, R-511).
fn rows() -> Vec<Row> {
    let row = |name, payload, at, want| Row {
        name,
        payload,
        at,
        want,
    };
    let mut out = vec![
        row("bounded", (BOUNDED, 0, 1000), At::Plain, Want::Black),
        row("running", (RUNNING, 0, 20), At::Plain, Want::Black),
    ];
    for d in 0..4 {
        out.push(row(
            "sim_failed",
            (STATE_SIM_FAILED, d, 40),
            At::Plain,
            Want::Black,
        ));
    }
    for d in 0..4 {
        out.push(row(
            "decode_failed",
            (STATE_DECODE_FAILED, d, 0),
            At::Plain,
            Want::Background,
        ));
    }
    out.push(row("reserved 6", (6, 0, 40), At::Plain, Want::Black));
    out.push(row("reserved 7", (7, 0, 40), At::Plain, Want::Black));
    for case in CASES {
        for d in 0..4 {
            out.push(row(
                "decoder case",
                (STATE_DECODE_FAILED, d, 0),
                At::Decoder(case),
                Want::Background,
            ));
        }
    }
    for at in [At::Rejected, At::Unevaluated] {
        out.extend([
            row(
                "forbidden bounded",
                (BOUNDED, 0, 1000),
                at,
                Want::Background,
            ),
            row(
                "forbidden collision",
                (COLLISION, 2, 40),
                at,
                Want::Background,
            ),
            row("forbidden escape", (ESCAPE, 1, 120), at, Want::Background),
            row("forbidden running", (RUNNING, 0, 20), at, Want::Background),
            row(
                "forbidden sim_failed",
                (STATE_SIM_FAILED, 0, 40),
                at,
                Want::Background,
            ),
            row("forbidden reserved", (6, 0, 40), at, Want::Background),
        ]);
        for d in 0..4 {
            out.push(row(
                "forbidden decode_failed",
                (STATE_DECODE_FAILED, d, 0),
                at,
                Want::Background,
            ));
        }
    }
    out
}

/// The grid of `n` samples in one row, one quad each, each tile [`TILE`] px.
fn grid(n: usize) -> Grid {
    Grid::new([n as u32, 1], 1, 0, TILE).expect("the scene's grid")
}

/// The sample of column `x`.
fn sample_at(g: &Grid, x: u32) -> u32 {
    g.cell(x * TILE + TILE / 2, TILE / 2).sample
}

/// The payload of `rows`, each sample's field from `lane`.
fn payload(rows: &[Row], lane: &dyn Fn(&Row) -> bool) -> Synthetic {
    let g = grid(rows.len());
    let mut set = Synthetic::flat(g, 3);
    for (x, r) in rows.iter().enumerate() {
        let i = sample_at(&g, x as u32);
        let (state, detail, t) = r.payload;
        set.sample(i).state(state).detail(detail).times(t, 0);
        set.set_forbidden(i, lane(r));
    }
    set
}

/// The validity lane's `forbidden` as REQ-COL-102 defines it: the chart's classification of the row's point.
fn validity_lane(r: &Row) -> bool {
    classified(r.at)
}

fn context(n: usize) -> Context {
    Context {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        z: [0.0; 8],
        grid: grid(n),
        chart_id: 0,
        time: 0.0,
        ensemble_spread: 0.0,
        out_of_chart: false,
        valid_sample_count: 1,
        delta_sync: 0.125,
    }
}

fn gpu() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

/// `set` rendered in `mode`, `swatch_set` at `set_param` where given, the canvas background [`BG`].
fn render(
    h: &GpuHarness,
    set: &Synthetic,
    n: usize,
    mode: &Mode,
    param: &dyn Fn(&str) -> Option<Vec<f64>>,
) -> Vec<[f32; 4]> {
    render_stain_with(
        h.device(),
        h.queue(),
        &stain(mode),
        set,
        &context(n),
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

/// Event mode with the colour occupant `colour`.
fn event_with(colour: String) -> Mode {
    Mode {
        colour: Occupant::Custom(colour),
        ..event()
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

/// Column `x`'s pixels in an image of `n` tiles, with their positions.
fn tile(image: &[[f32; 4]], n: usize, x: u32) -> Vec<((u32, u32), [f32; 4])> {
    let width = n as u32 * TILE;
    let mut out = Vec::new();
    for py in 0..TILE {
        for px in x * TILE..(x + 1) * TILE {
            out.push(((px, py), image[(py * width + px) as usize]));
        }
    }
    out
}

fn black() -> [f32; 3] {
    present::srgb8(BLACK).map(|c| c as f32)
}

/// Checks the failures scene's event-mode render `image` against the want of each row `which` picks: `#141418`
/// exactly, or the background uniform [`BG`] exactly; alpha 1.
fn check_event(rows: &[Row], which: Which, image: &[[f32; 4]]) {
    for (x, r) in rows.iter().enumerate().filter(|(_, r)| which(r)) {
        for ((px, py), got) in tile(image, rows.len(), x as u32) {
            let ok = got[3] == 1.0
                && match r.want {
                    Want::Black => got[..3] == black(),
                    Want::Background => got[..3] == BG,
                };
            assert!(
                ok,
                "{} {:?} at {:?}: pixel ({px}, {py}) is {got:?}, not {:?}",
                r.name, r.payload, r.at, r.want
            );
        }
    }
}

/// Checks each row's field, as `lane` sets it, against REQ-COL-102: clear on the plain and decoder points, each
/// decoder case raised by the decoder there; set where the chart rejects or `Φ` fails to evaluate.
fn check_lane(rows: &[Row], lane: &dyn Fn(&Row) -> bool) {
    for r in rows {
        if let At::Decoder(case) = r.at {
            let c = case_chart(case);
            assert!(raised(case, &c), "the decoder does not raise {case:?}");
            assert_eq!(c.validate(0.5, 0.5), ValidationResult::Valid);
        }
        let want = matches!(r.at, At::Rejected | At::Unevaluated);
        assert_eq!(
            lane(r),
            want,
            "{} {:?} at {:?}: REQ-COL-102's field",
            r.name,
            r.payload,
            r.at
        );
    }
}

/// Which rows a check reads.
type Which = fn(&Row) -> bool;

/// Renders the failures scene in event mode, the outcome occupant `colour`, the field from `lane`, and checks the rows
/// `which` picks. `lane` is first checked against REQ-COL-102's field: since R-511 a presentation render draws a
/// forbidden and a `decode_failed` sample alike, so a field set from the decoder's tags shows only where it is set.
fn failures_event(which: Which, colour: Option<String>, lane: &dyn Fn(&Row) -> bool) {
    let h = gpu();
    let rows = rows();
    check_lane(&rows, lane);
    let set = payload(&rows, lane);
    let mode = colour.map_or_else(event, event_with);
    let image = render(&h, &set, rows.len(), &mode, &defaults);
    check_event(&rows, which, &image);
}

fn every(_: &Row) -> bool {
    true
}

fn state_is(r: &Row, state: u32) -> bool {
    r.payload.0 == state && r.at == At::Plain
}

#[test]
fn outcome_view_failures_render_black_or_the_background() {
    failures_event(every, None, &validity_lane);
}

negative_control!(
    outcome_view_failures_render_black_or_the_background,
    "an occupant drawing blank from the payload alone, not the chart, fails",
    expected = "forbidden bounded (1, 0, 1000) at Rejected",
    failures_event(
        every,
        Some(altered(
            "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {",
            "if (ctx.sample.state == STATE_DECODE_FAILED) {",
        )),
        &validity_lane,
    )
);

#[cfg(feature = "controls")]
mod outcome_view_failures_render_black_or_the_background_hatch {
    use super::*;
    negative_control!(
        outcome_view_failures_render_black_or_the_background,
        "an occupant still drawing the forbidden region with the hatch fails (R-467)",
        expected = "forbidden bounded (1, 0, 1000) at Rejected",
        failures_event(
            |r| matches!(r.at, At::Rejected | At::Unevaluated),
            Some(altered(
                "return canvas_background();",
                "return debug_invalid(ctx.frag_xy);",
            )),
            &validity_lane,
        )
    );
}

#[test]
fn outcome_view_failures_running_not_stippled() {
    failures_event(|r| state_is(r, RUNNING), None, &validity_lane);
}

negative_control!(
    outcome_view_failures_running_not_stippled,
    "an occupant drawing running in the \"not yet\" stipple fails",
    expected = "running (3, 0, 20) at Plain",
    failures_event(
        |r| state_is(r, RUNNING),
        Some(altered(
            "    return select(uniforms.bounded, uniforms.oklab_bounded, v);",
            "    if (s == STATE_RUNNING) { return debug_not_yet(ctx.frag_xy); }\n    \
             return select(uniforms.bounded, uniforms.oklab_bounded, v);",
        )),
        &validity_lane,
    )
);

#[test]
fn outcome_view_failures_sim_failed_not_hatched() {
    failures_event(|r| state_is(r, STATE_SIM_FAILED), None, &validity_lane);
}

negative_control!(
    outcome_view_failures_sim_failed_not_hatched,
    "an occupant drawing sim_failed in the hatch fails",
    expected = "sim_failed (4, 0, 40) at Plain",
    failures_event(
        |r| state_is(r, STATE_SIM_FAILED),
        Some(altered(
            "    return select(uniforms.bounded, uniforms.oklab_bounded, v);",
            "    if (s == STATE_SIM_FAILED) { return debug_invalid(ctx.frag_xy); }\n    \
             return select(uniforms.bounded, uniforms.oklab_bounded, v);",
        )),
        &validity_lane,
    )
);

#[test]
fn outcome_view_failures_decode_failed_blank() {
    failures_event(|r| state_is(r, STATE_DECODE_FAILED), None, &validity_lane);
}

negative_control!(
    outcome_view_failures_decode_failed_blank,
    "an occupant drawing decode_failed black, as R-446 had it before R-511, fails",
    expected = "decode_failed (5, 0, 0) at Plain",
    failures_event(
        |r| state_is(r, STATE_DECODE_FAILED),
        Some(altered(
            "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {",
            "if (ctx.validity.forbidden) {",
        )),
        &validity_lane,
    )
);

/// The rows on a decoder case's chart point.
fn decoder_rows(r: &Row) -> bool {
    matches!(r.at, At::Decoder(_))
}

#[test]
fn outcome_view_failures_field_not_from_the_decoder() {
    failures_event(decoder_rows, None, &validity_lane);
}

negative_control!(
    outcome_view_failures_field_not_from_the_decoder,
    "a field set from the decoder's tags marks the tagged samples forbidden, and fails",
    expected = "decoder case (5, 0, 0) at Decoder(Unscalable): REQ-COL-102's field",
    {
        let from_tags = |r: &Row| match r.at {
            At::Decoder(case) => case != Case::NonFinite,
            _ => validity_lane(r),
        };
        failures_event(decoder_rows, None, &from_tags)
    }
);

/// Checks the failures scene's render in `mode`, `image`, against the rank: every black row the colour of rank 0,
/// `rank0`, within [`TOL`], and every forbidden or `decode_failed` row the background uniform [`BG`] exactly.
fn check_ranked(mode: &str, rows: &[Row], image: &[[f32; 4]], rank0: Rgb) {
    for (x, r) in rows.iter().enumerate() {
        for ((px, py), got) in tile(image, rows.len(), x as u32) {
            let ok = match r.want {
                Want::Black => (0..3).all(|c| (f64::from(got[c]) - rank0[c]).abs() <= TOL),
                Want::Background => got[..3] == BG,
            };
            assert!(
                ok,
                "{mode}: {} {:?} at {:?}: pixel ({px}, {py}) is {got:?}, not {:?}",
                r.name, r.payload, r.at, r.want
            );
        }
    }
}

/// Renders the failures scene in greyscale and hue mode (R-448: `K = 9`), the field from `lane`, and checks running and
/// the failures at rank 0 and the forbidden and `decode_failed` rows in the background: greyscale's rank 0 the
/// None-colour row at `B = ½/K`, hue's the hue wheel at `t = 0`.
fn failures_ranked(lane: &dyn Fn(&Row) -> bool) {
    let h = gpu();
    let rows = rows();
    let set = payload(&rows, lane);
    let grey0 = present::oklab_to_linear([0.5 / f64::from(K), 0.0, 0.0]);
    for (mode, rank0) in [(greyscale(), grey0), (hue(), present::hue_wheel(0.0))] {
        let image = render(&h, &set, rows.len(), &mode, &defaults);
        check_ranked(mode.name, &rows, &image, rank0);
    }
}

#[test]
fn outcome_view_failures_rank_zero_in_every_mode() {
    failures_ranked(&validity_lane);
}

negative_control!(
    outcome_view_failures_rank_zero_in_every_mode,
    "a field that marks nothing forbidden ranks the forbidden samples in greyscale, and fails",
    expected = "greyscale: forbidden bounded (1, 0, 1000) at Rejected",
    failures_ranked(&|_: &Row| false)
);

/// Checks the CPU twin `shown` (`render::colour::outcome::shown`): every `state` code 0 to 7 and `detail` 0 to 3, the
/// field set or clear, a forbidden sample always `Forbidden`, a clear `decode_failed` one `DecodeFailed` (R-511), and a
/// clear one the class §1.4 gives it: a collision its pair's or the triple collision's, an escape its body's or the
/// triple ejection's, and every other state, bounded, running, `sim_failed` and the reserved codes, bounded / nothing
/// yet. The failures scene's rows against their wants, under the field from the chart.
fn check_twin(shown: &dyn Fn(u32, u32, bool) -> Shown) {
    assert_eq!(SWATCHES[0].srgb8, BLACK, "bounded / nothing yet's swatch");
    for state in 0..8 {
        for detail in 0..4 {
            assert_eq!(
                shown(state, detail, true),
                Shown::Forbidden,
                "a forbidden sample, state {state} detail {detail}"
            );
            let want = match (state, detail) {
                (STATE_DECODE_FAILED, _) => Shown::DecodeFailed,
                (COLLISION, 3) => Shown::Swatch(4),
                (COLLISION, d) => Shown::Swatch(3 - d as usize),
                (ESCAPE, d) => Shown::Swatch(5 + d as usize),
                _ => Shown::Swatch(0),
            };
            assert_eq!(
                shown(state, detail, false),
                want,
                "state {state} detail {detail}, the field clear"
            );
        }
    }
    for r in rows() {
        let (state, detail, _) = r.payload;
        let got = shown(state, detail, validity_lane(&r));
        let want = match r.want {
            Want::Black => got == Shown::Swatch(0),
            Want::Background => matches!(got, Shown::Forbidden | Shown::DecodeFailed),
        };
        assert!(want, "{} {:?} at {:?}: {got:?}", r.name, r.payload, r.at);
    }
}

#[test]
fn outcome_view_failures_cpu_twin() {
    check_twin(&outcome::shown);
}

negative_control!(
    outcome_view_failures_cpu_twin,
    "a twin drawing sim_failed blank fails (R-511: sim_failed keeps #141418)",
    expected = "state 4 detail 0, the field clear",
    check_twin(&|s, d, f| if s == STATE_SIM_FAILED && !f {
        Shown::DecodeFailed
    } else {
        outcome::shown(s, d, f)
    })
);

#[cfg(feature = "controls")]
mod outcome_view_failures_cpu_twin_decode_failed {
    use super::*;
    negative_control!(
        outcome_view_failures_cpu_twin,
        "a twin drawing decode_failed black, the class R-446 gave it, fails (R-511)",
        expected = "state 5 detail 0, the field clear",
        check_twin(&|s, d, f| if s == STATE_DECODE_FAILED && !f {
            Shown::Swatch(0)
        } else {
            outcome::shown(s, d, f)
        })
    );
}

// ── REQ-COL-102's CPU fill ───────────────────────────────────────────────────────────────────────────────────────

/// Checks a classifier, `classify`, against REQ-COL-102 on walled charts: inside `[0,1]²` its edges included, the
/// point forbidden exactly where `validate` returns anything but `Valid` (a rejection, a projection or a clamp) or `Φ`
/// fails to evaluate (a NaN or an infinite `z`); `None` just outside each edge, where the extension types decide.
fn check_classifier(classify: &dyn Fn(&Walled, f64, f64) -> Option<bool>) {
    let open = walled(REJECT);
    for (u, v) in [(0.0, 0.0), (0.0, 1.0), (0.5, 0.5), (0.5, 1.0), (0.5, 0.0)] {
        assert_eq!(
            classify(&open, u, v),
            Some(false),
            "({u}, {v}) before the wall"
        );
    }
    for (u, v) in [(1.0, 1.0), (1.0, 0.0), (0.5f64.next_up(), 0.5)] {
        assert_eq!(
            classify(&open, u, v),
            Some(true),
            "({u}, {v}) past the wall"
        );
    }
    let below = 0.0f64.next_down();
    let above = 1.0f64.next_up();
    for (u, v) in [(below, 0.5), (above, 0.5), (0.25, below), (0.25, above)] {
        assert_eq!(classify(&open, u, v), None, "({u}, {v}) outside [0,1]²");
    }
    let remedies = [
        ValidationResult::Project {
            u: 0.5,
            v: 0.5,
            failed: chart::Constraint::LzEParabola,
        },
        ValidationResult::Clamp {
            u: 0.5,
            v: 0.5,
            moved: [true, false],
            failed: chart::Constraint::BurrauNu,
        },
    ];
    for result in remedies {
        assert_eq!(
            classify(&walled(result), 0.75, 0.5),
            Some(true),
            "{result:?} is not Valid"
        );
    }
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut z0 = [0.0; 8];
        z0[5] = bad;
        let chart = Walled {
            latent: pinned(z0),
            from: 1.0,
            result: REJECT,
        };
        assert_eq!(
            classify(&chart, 0.25, 0.25),
            Some(true),
            "Φ gives z₅ = {bad}"
        );
    }
}

#[test]
fn outcome_view_failures_chart_class_classifies() {
    check_classifier(&|c, u, v| chart_class::forbidden(c, u, v));
}

negative_control!(
    outcome_view_failures_chart_class_classifies,
    "a classifier reading validate alone misses where Φ fails to evaluate",
    expected = "Φ gives z₅ = NaN",
    check_classifier(&|c, u, v| chart_class::forbidden(c, u, v)
        .map(|_| c.validate(u, v) != ValidationResult::Valid))
);

/// Checks [`chart_class::fill`] on a set of three samples: each sample's field its chart point's classification, and
/// a point outside `[0,1]²` refused by name; `points` the samples' chart points.
fn check_fill(points: [[f64; 2]; 3]) {
    let mut set = Synthetic::flat(grid(3), 3);
    chart_class::fill(&mut set, &walled(REJECT), |i| points[i as usize])
        .unwrap_or_else(|e| panic!("{e}"));
    let got: Vec<bool> = (0..3).map(|i| set.forbidden(i)).collect();
    assert_eq!(got, [false, true, false], "the filled field");
    let refused = chart_class::fill(&mut set, &walled(REJECT), |i| {
        [points[i as usize][0] + 1.0, 0.5]
    });
    assert_eq!(
        refused.map_err(|e| e.contains("outside [0,1]²")),
        Err(true),
        "a point outside the square"
    );
}

#[test]
fn outcome_view_failures_chart_class_fills() {
    check_fill([[0.25, 0.5], [0.75, 0.5], [0.5, 0.5]]);
}

negative_control!(
    outcome_view_failures_chart_class_fills,
    "points past the wall in another order fill another field",
    expected = "the filled field",
    check_fill([[0.75, 0.5], [0.25, 0.5], [0.5, 0.5]])
);

// ── REQ-COL-103: the OKLab-uniform variant ───────────────────────────────────────────────────────────────────────

/// R-447's hues, degrees, in the chromatic swatches' order (`OKLAB_UNIFORM[1..]`).
const HUES: [f64; 8] = [27.0, 147.0, 265.0, 65.0, 103.0, 335.0, 208.0, 305.0];

/// A colour's OKLCh: L, C and the hue in degrees, in `[0, 360)`.
fn lch(rgb: Rgb) -> [f64; 3] {
    let [l, a, b] = present::linear_to_oklab(rgb);
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

/// The smaller angle between two hues, degrees.
fn hue_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Checks the variant's swatches, `variant`: bounded `#141418`, and each chromatic swatch at OKLab L 0.72 ± 0.002, C
/// 0.123 ± 0.002 and within 0.5° of its class's own hue, the sRGB swatch's (R-447: "each chromatic class keeps its own
/// OKLab hue"). Against the table's rounded hues, the one departure past 0.5° is escape body 3's `#09B9CD`, 0.54° from
/// its row's 208° (R-455); the check pins it, so a swatch that moves past 0.5° of its row fails.
fn check_measured(variant: &[outcome::Swatch]) {
    assert_eq!(variant[0].srgb8, BLACK, "the variant's bounded");
    let mut past_row = Vec::new();
    for ((s, own), row) in variant[1..].iter().zip(&SWATCHES[1..]).zip(HUES) {
        let [l, c, h] = lch(present::srgb8(s.srgb8));
        let own = lch(present::srgb8(own.srgb8))[2];
        assert!(
            (l - 0.72).abs() <= 0.002 && (c - 0.123).abs() <= 0.002 && hue_gap(h, own) <= 0.5,
            "{} {:02X?}: L {l:.4}, C {c:.4}, hue {h:.2}°, not L 0.72, C 0.123, hue {own:.2}°",
            s.label,
            s.srgb8
        );
        if hue_gap(h, row) > 0.5 {
            past_row.push(format!("{} {:.2}°", s.label, hue_gap(h, row)));
        }
    }
    assert_eq!(
        past_row,
        ["escape body 3 0.54°"],
        "the swatches past 0.5° of their row's hue"
    );
}

/// The variant scene: one sample per class, then running, a `sim_failed`, a `decode_failed` and a forbidden sample.
fn variant_rows() -> Vec<Row> {
    let row = |name, payload, at, want| Row {
        name,
        payload,
        at,
        want,
    };
    let mut out: Vec<Row> = [
        (BOUNDED, 0),
        (COLLISION, 2),
        (COLLISION, 1),
        (COLLISION, 0),
        (COLLISION, 3),
        (ESCAPE, 0),
        (ESCAPE, 1),
        (ESCAPE, 2),
        (ESCAPE, 3),
    ]
    .into_iter()
    .map(|(s, d)| row("class", (s, d, 40), At::Plain, Want::Black))
    .collect();
    out.extend([
        row("running", (RUNNING, 0, 20), At::Plain, Want::Black),
        row(
            "sim_failed",
            (STATE_SIM_FAILED, 1, 40),
            At::Plain,
            Want::Black,
        ),
        row(
            "decode_failed",
            (STATE_DECODE_FAILED, 1, 0),
            At::Plain,
            Want::Background,
        ),
        row(
            "forbidden",
            (COLLISION, 0, 40),
            At::Rejected,
            Want::Background,
        ),
    ]);
    out
}

/// The 8-bit sRGB each variant row must show under the set `set`: the class's swatch, `#141418` for running and
/// `sim_failed`; `None`, the background, for the `decode_failed` and forbidden rows (R-511, R-467).
fn variant_wants(set: &[outcome::Swatch]) -> Vec<Option<[u8; 3]>> {
    let mut out: Vec<Option<[u8; 3]>> = set.iter().map(|s| Some(s.srgb8)).collect();
    out.extend([Some(BLACK); 2]);
    out.extend([None; 2]);
    out
}

/// Checks a render of the variant scene, `image`, against `wants`: each class's swatch exactly, the f32 nearest its
/// sRGB decode, and the `decode_failed` and forbidden rows the background uniform [`BG`] exactly; alpha 1.
fn check_swatches(what: &str, image: &[[f32; 4]], wants: &[Option<[u8; 3]>]) {
    for (x, want) in wants.iter().enumerate() {
        for ((px, py), got) in tile(image, wants.len(), x as u32) {
            let ok = got[3] == 1.0
                && match want {
                    Some(c) => got[..3] == present::srgb8(*c).map(|v| v as f32),
                    None => got[..3] == BG,
                };
            assert!(
                ok,
                "{what}: sample {x} pixel ({px}, {py}) is {got:?}, not {want:02X?}"
            );
        }
    }
}

/// The variant's params: `swatch_set` at `set`, and the param `edit`, if any, at `#FFFFFF`.
fn variant_params(set: u32, edit: Option<&'static str>) -> impl Fn(&str) -> Option<Vec<f64>> {
    move |name| {
        if name == outcome::set_param() {
            Some(vec![f64::from(set)])
        } else if Some(name) == edit {
            Some(present::srgb8([0xFF; 3]).to_vec())
        } else {
            None
        }
    }
}

/// The variant scene and a render of it through `mode`'s occupant under params.
struct VariantScene {
    h: GpuHarness,
    set: Synthetic,
    n: usize,
}

impl VariantScene {
    fn new() -> Self {
        let h = gpu();
        let rows = variant_rows();
        let set = payload(&rows, &validity_lane);
        VariantScene {
            h,
            set,
            n: rows.len(),
        }
    }

    fn at(&self, mode: &Mode, params: &dyn Fn(&str) -> Option<Vec<f64>>) -> Vec<[f32; 4]> {
        render(&self.h, &self.set, self.n, mode, params)
    }
}

/// Renders the variant scene through `mode`'s occupant: the sRGB set by default, the variant at `swatch_set = 1`, each
/// class exactly, running and `sim_failed` `#141418` and the `decode_failed` and forbidden samples the background in
/// both; the variant with escape body 2's
/// swatch edited, that class alone changed.
fn check_variant(mode: &Mode) {
    let v = VariantScene::new();
    check_swatches(
        "the default",
        &v.at(mode, &defaults),
        &variant_wants(&*SWATCHES),
    );
    check_swatches(
        "the variant",
        &v.at(mode, &variant_params(1, None)),
        &variant_wants(&*OKLAB_UNIFORM),
    );
    let mut edited = *OKLAB_UNIFORM;
    edited[6].srgb8 = [0xFF; 3];
    check_swatches(
        "the variant, edited",
        &v.at(mode, &variant_params(1, Some("oklab_escape_body_1"))),
        &variant_wants(&edited),
    );
}

/// Checks that editing escape body 2's swatch in one set leaves the other set's render of the variant scene, through
/// `mode`'s occupant, unchanged.
fn check_edits_apart(mode: &Mode) {
    let v = VariantScene::new();
    assert!(
        v.at(mode, &variant_params(0, Some("oklab_escape_body_1"))) == v.at(mode, &defaults),
        "editing the variant changed the sRGB set's render"
    );
    assert!(
        v.at(mode, &variant_params(1, Some("escape_body_1")))
            == v.at(mode, &variant_params(1, None)),
        "editing the sRGB set changed the variant's render"
    );
}

#[test]
fn outcome_oklab_variant_measures_r_447() {
    check_measured(&*OKLAB_UNIFORM);
}

negative_control!(
    outcome_oklab_variant_measures_r_447,
    "the sRGB palette measures neither L 0.72 nor C 0.123",
    expected = "not L 0.72, C 0.123",
    check_measured(&*SWATCHES)
);

#[test]
fn outcome_oklab_variant_renders_its_swatches() {
    check_variant(&event());
}

negative_control!(
    outcome_oklab_variant_renders_its_swatches,
    "an occupant that never selects the variant fails",
    expected = "the variant: sample 1",
    check_variant(&event_with(altered(
        "let v = uniforms.swatch_set == 1u;",
        "let v = uniforms.swatch_set == 2u;",
    )))
);

#[test]
fn outcome_oklab_variant_edits_stay_in_their_set() {
    check_edits_apart(&event());
}

negative_control!(
    outcome_oklab_variant_edits_stay_in_their_set,
    "an occupant whose variant reads the sRGB set's escape body 2 where it is light fails",
    expected = "editing the sRGB set changed the variant's render",
    check_edits_apart(&event_with(altered(
        "select(uniforms.escape_body_1, uniforms.oklab_escape_body_1, v)",
        "select(uniforms.escape_body_1, max(uniforms.oklab_escape_body_1, uniforms.escape_body_1 - vec3<f32>(0.5)), v)",
    )))
);

// ── REQ-COL-104 and REQ-COL-105: the separation evidence ─────────────────────────────────────────────────────────

/// The OKLab distance between two 8-bit sRGB colours.
fn distance(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (
        present::linear_to_oklab(present::srgb8(a)),
        present::linear_to_oklab(present::srgb8(b)),
    );
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Every pair of `set`'s swatches with its distance, nearest first.
fn pairs(set: &[outcome::Swatch]) -> Vec<(f64, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (i, a) in set.iter().enumerate() {
        for b in &set[i + 1..] {
            out.push((distance(a.srgb8, b.srgb8), a.label, b.label));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The colours beside the palette that a swatch must stand apart from: the hatch's two (REQ-COL-055), the stipple's
/// grey and dot (REQ-COL-053, REQ-COL-064), the pending hatch's blue and the fallback tint's pink (REQ-TOOL-124).
fn others() -> Vec<(String, [u8; 3])> {
    let [violet, cyan] = ledger::gen::prelude::hatch().colours;
    vec![
        ("the hatch's violet".to_owned(), violet),
        ("the hatch's cyan".to_owned(), cyan),
        ("the stipple's grey".to_owned(), present::NOT_YET_SRGB8),
        ("the stipple's dot".to_owned(), present::NOT_YET_DOT_SRGB8),
        ("the pending hatch".to_owned(), [0x00, 0x00, 0xFF]),
        ("the fallback tint".to_owned(), [0xFF, 0x69, 0xFF]),
    ]
}

/// Whether `(L, C, hue)` is in the sRGB gamut: every linear channel in `[0, 1]`.
fn in_gamut(l: f64, c: f64, hue: f64) -> bool {
    present::oklch_to_linear(l, c, hue / 360.0)
        .iter()
        .all(|x| (0.0..=1.0).contains(x))
}

/// The largest in-gamut chroma at `(L, hue)`, by bisection to 1e-9.
fn max_chroma(l: f64, hue: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 0.5);
    while hi - lo > 1e-9 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(l, mid, hue) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A distance as the rulings quote it, three decimals.
fn r3(x: f64) -> String {
    format!("{x:.3}")
}

/// The sRGB palette's evidence (REQ-COL-104; R-444, R-445): its pairwise distances, its closest pair, triple collision
/// against escape body 1 at 0.175 (the human's 0.185 is collision 1–3 against escape body 3, the next; RQ-331), and
/// purple's distance from every entry, the nearest the "not yet" grey at 0.192, every one at least 0.19. Printed, then
/// checked against the figures R-444 and R-445 record.
fn check_srgb(set: &[outcome::Swatch]) {
    println!("REQ-COL-104, the sRGB palette's pairwise OKLab distances, nearest first:");
    let p = pairs(set);
    for (d, a, b) in &p {
        println!("  {d:.3}  {a} / {b}");
    }
    let purple = set[8];
    let mut from: Vec<(f64, String)> = set[..8]
        .iter()
        .map(|s| {
            (
                distance(purple.srgb8, s.srgb8),
                format!("{} {:02X?}", s.label, s.srgb8),
            )
        })
        .chain(
            others()
                .into_iter()
                .map(|(n, c)| (distance(purple.srgb8, c), format!("{n} {c:02X?}"))),
        )
        .collect();
    from.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!(
        "  triple ejection {:02X?}'s distance from every entry:",
        purple.srgb8
    );
    for (d, n) in &from {
        println!("    {d:.4}  {n}");
    }
    assert_eq!(
        (r3(p[0].0), p[0].1, p[0].2),
        (r3(0.175), "triple collision", "escape body 1"),
        "the closest pair"
    );
    assert_eq!(
        (r3(p[1].0), p[1].1, p[1].2),
        (r3(0.185), "collision 1–3", "escape body 3"),
        "the next pair, the human's 0.185"
    );
    assert_eq!(
        (
            format!("{:.4}", from[0].0),
            from[0].1.starts_with("the stipple's grey")
        ),
        ("0.1915".to_owned(), true),
        "purple's nearest"
    );
    assert!(
        from.iter().all(|(d, _)| *d >= 0.19),
        "purple within 0.19 of an entry"
    );
    let [l, c, h] = lch(present::srgb8(purple.srgb8));
    assert_eq!(
        (r3(l), r3(c), format!("{h:.1}")),
        (r3(0.401), r3(0.190), "305.1".to_owned())
    );
}

#[test]
fn outcome_palette_separation_srgb() {
    check_srgb(&*SWATCHES);
}

negative_control!(
    outcome_palette_separation_srgb,
    "the palette with triple ejection back in R-433's navy #000097 measures another nearest to it",
    expected = "purple's nearest",
    {
        let mut old = *SWATCHES;
        old[8].srgb8 = [0x00, 0x00, 0x97];
        check_srgb(&old)
    }
);

/// The OKLab-uniform variant's evidence (REQ-COL-105; R-447): its pairwise distances, its closest pair escape body 2
/// against triple ejection at 0.063 and the four more under 0.101; each swatch's measured L, C and hue; C = 0.123 in
/// gamut at every listed hue, the narrowest escape body 3's 208° at 0.1238; and the largest chroma in gamut at every
/// hue at L = 0.72, 0.1224 near 199.8°, under 0.123 (RQ-332); and each chromatic swatch's distance from the entries
/// beside it, as R-447 records. Printed, then checked.
fn check_variant_evidence(set: &[outcome::Swatch]) {
    println!("REQ-COL-105, the OKLab-uniform variant's pairwise OKLab distances, nearest first:");
    let p = pairs(set);
    for (d, a, b) in &p {
        println!("  {d:.3}  {a} / {b}");
    }
    println!("  each chromatic swatch measured, and C = 0.123 at its hue and L = 0.72:");
    let mut narrowest = (f64::INFINITY, 0.0);
    for (s, hue) in set[1..].iter().zip(HUES) {
        let [l, c, h] = lch(present::srgb8(s.srgb8));
        let most = max_chroma(0.72, hue);
        println!(
            "    {} {:02X?}: L {l:.4}, C {c:.4}, hue {h:.2}° (R-447 {hue}°); C 0.123 in gamut: {}, largest {most:.4}",
            s.label,
            s.srgb8,
            in_gamut(0.72, 0.123, hue)
        );
        assert!(in_gamut(0.72, 0.123, hue), "C 0.123 out of gamut at {hue}°");
        if most < narrowest.0 {
            narrowest = (most, hue);
        }
    }
    let every = (0..3600)
        .map(|k| (max_chroma(0.72, f64::from(k) / 10.0), f64::from(k) / 10.0))
        .fold((f64::INFINITY, 0.0), |a, b| if b.0 < a.0 { b } else { a });
    println!(
        "  the narrowest listed hue {}° at {:.4}; over every hue (0.1° steps) the largest in-gamut chroma at L = 0.72 \
         is {:.4}, at {:.1}°",
        narrowest.1, narrowest.0, every.0, every.1
    );
    let mut nearest: Vec<(String, f64)> = Vec::new();
    for (name, c) in others() {
        let d = set[1..]
            .iter()
            .map(|s| distance(s.srgb8, c))
            .fold(f64::INFINITY, f64::min);
        println!("  the nearest chromatic swatch to {name} {c:02X?}: {d:.3}");
        nearest.push((name, d));
    }
    assert_eq!(
        (r3(p[0].0), p[0].1, p[0].2),
        (r3(0.063), "escape body 2", "triple ejection"),
        "the closest pair"
    );
    let under: Vec<String> = p[1..]
        .iter()
        .filter(|x| x.0 < 0.101)
        .map(|(d, a, b)| format!("{a} / {b} {d:.3}"))
        .collect();
    assert_eq!(
        under,
        [
            "collision 1–2 / triple collision 0.079",
            "triple collision / escape body 1 0.081",
            "collision 2–3 / triple ejection 0.084",
            "collision 1–3 / escape body 1 0.091",
        ],
        "the pairs under 0.101"
    );
    assert_eq!(
        (format!("{:.4}", narrowest.0), narrowest.1),
        ("0.1238".to_owned(), 208.0),
        "the narrowest listed hue"
    );
    assert_eq!(
        (format!("{:.4}", every.0), (every.1 - 199.8).abs() < 0.5),
        ("0.1224".to_owned(), true),
        "the largest in-gamut chroma at every hue"
    );
    let floors: Vec<(String, String)> = nearest.iter().map(|(n, d)| (n.clone(), r3(*d))).collect();
    for (name, floor) in [
        ("the stipple's dot", 0.139),
        ("the hatch's violet", 0.196),
        ("the fallback tint", 0.132),
        ("the stipple's grey", 0.320),
    ] {
        let got = floors
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d.clone());
        assert!(
            got.as_deref()
                .is_some_and(|d| d.parse::<f64>().is_ok_and(|d| d >= floor)),
            "{name}: {got:?}, under R-447's {floor}"
        );
    }
}

#[test]
fn outcome_palette_separation_variant() {
    check_variant_evidence(&*OKLAB_UNIFORM);
}

negative_control!(
    outcome_palette_separation_variant,
    "a variant with escape body 2 moved onto triple ejection's hue measures another closest pair",
    expected = "the closest pair",
    {
        let mut moved = *OKLAB_UNIFORM;
        moved[6].srgb8 = OKLAB_UNIFORM[8].srgb8;
        check_variant_evidence(&moved)
    }
);

mod outcome_view_twin {

    use std::path::Path;

    use render::assemble::{Kind, Node, Occupant, Stain};
    use render::bind::Context;
    use render::colour::outcome::{self, Shown};
    use render::raster::Grid;
    use render::registry::ZERO_SOURCE;
    use validation::chart::{Chart, ChartOut, Constraint, Float, Latent, ValidationResult};
    use validation::golden_scene::render_stain;
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::synthetic::Synthetic;
    use validation::{chart_class, energy_norm, Defaults, Degenerate, StickBreakingLinks};

    type Rgb = [f64; 3];

    // ── The rulings' values, typed in ───────────────────────────────────────────────────────────────────────────────

    /// Payload §2's `state` codes.
    const ESCAPE: u32 = 0;
    const BOUNDED: u32 = 1;
    const COLLISION: u32 = 2;
    const RUNNING: u32 = 3;
    const SIM_FAILED: u32 = 4;
    const DECODE_FAILED: u32 = 5;

    /// the requirement's nine classes, in colour_composition §1.4's order and the requirement's rank: `(param, label as shown, sRGB,
    /// the requirement's variant, the requirement's hue)`. Pair `k` is the side opposite body `k`: pair 2 is bodies 1 and 2 as shown.
    const CLASSES: [(&str, &str, u32, u32, f64); 9] = [
        (
            "bounded",
            "bounded / nothing yet",
            0x141418,
            0x141418,
            f64::NAN,
        ),
        (
            "collision_pair_2",
            "collision 1–2",
            0xDE2D2D,
            0xE7857A,
            27.0,
        ),
        (
            "collision_pair_1",
            "collision 1–3",
            0x2EBC4E,
            0x6EB976,
            147.0,
        ),
        (
            "collision_pair_0",
            "collision 2–3",
            0x3462E0,
            0x7FA2F2,
            265.0,
        ),
        (
            "triple_collision",
            "triple collision",
            0xF29620,
            0xD99349,
            65.0,
        ),
        ("escape_body_0", "escape body 1", 0xF0DE32, 0xB3A841, 103.0),
        ("escape_body_1", "escape body 2", 0xE034C6, 0xD486C3, 335.0),
        ("escape_body_2", "escape body 3", 0x30C8DC, 0x09B9CD, 208.0),
        (
            "triple_ejection",
            "triple ejection",
            0x611597,
            0xB790E2,
            305.0,
        ),
    ];

    /// The class rank of `(state, detail)` as the requirements define it: a collision's pair (pair 2 rank 1, pair 1
    /// rank 2, pair 0 rank 3) or the triple collision (4), an escape's body (5, 6, 7) or the triple ejection (8); every other
    /// state, bounded, running, the failures and the reserved codes, bounded / nothing yet, 0.
    fn rank(state: u32, detail: u32) -> usize {
        match (state, detail) {
            (COLLISION, 3) => 4,
            (COLLISION, d) => 3 - d as usize,
            (ESCAPE, 3) => 8,
            (ESCAPE, d) => 5 + d as usize,
            _ => 0,
        }
    }

    /// The colours the outcome view must not show any more, or that the separation counts: the removed degenerate white
    /// and navy, the "not yet" grey and dot, the hatch, the pending hatch's blue and the
    /// fallback tint (debug_tooling_plan §G).
    const WHITE: u32 = 0xECECF0;
    const NAVY: u32 = 0x000097;
    const GREY: u32 = 0x4E4E4E;
    const DOT: u32 = 0x909090;
    const VIOLET: u32 = 0x9B00FF;
    const CYAN: u32 = 0x48FFFF;
    const PENDING: u32 = 0x0000FF;
    const TINT: u32 = 0xFF69FF;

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

    /// IEC 61966-2-1's sRGB encode of a linear channel, to 8 bits, rounded.
    fn encode8(c: f64) -> u8 {
        let c = c.clamp(0.0, 1.0);
        let v = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    }

    /// Ottosson's linear sRGB to OKLab.
    fn oklab_linear([r, g, b]: Rgb) -> Rgb {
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

    fn oklab(h: u32) -> Rgb {
        oklab_linear(linear(h))
    }

    /// Ottosson's OKLab to linear sRGB.
    fn linear_of_oklab([l, a, b]: Rgb) -> Rgb {
        let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
        let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
        let s_ = l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
        let [l, m, s] = [l_.powi(3), m_.powi(3), s_.powi(3)];
        [
            4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
            -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
            -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
        ]
    }

    fn dist(a: u32, b: u32) -> f64 {
        let (p, q) = (oklab(a), oklab(b));
        ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
    }

    /// OKLCh: L, C and the hue in degrees, in `[0, 360)`.
    fn lch(h: u32) -> Rgb {
        let [l, a, b] = oklab(h);
        [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
    }

    fn hue_gap(a: f64, b: f64) -> f64 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    /// τ, the OKLab distance from `#FF00FF` to `#E034C6`.
    fn tau() -> f64 {
        dist(0xFF00FF, 0xE034C6)
    }

    // ── the CPU twin and the rank ──────────────────────────────────────────────────────────────────────

    /// Checks a twin `shown` and a rank `class` over every `state` code 0–7, `detail` 0–3 and field value against the requirement
    /// to the requirements: forbidden first, the canvas background whatever the payload; then `decode_failed` of
    /// every `detail`, the background as a pixel that is not a system, `Shown::DecodeFailed`; else the class of [`rank`], whose swatch is the typed-in table's.
    fn check_twin(shown: &dyn Fn(u32, u32, bool) -> Shown, class: &dyn Fn(u32, u32) -> usize) {
        assert_eq!(outcome::K, 9, "K is not 's 9");
        for state in 0..8 {
            for detail in 0..4 {
                let want = rank(state, detail);
                assert_eq!(
                    class(state, detail),
                    want,
                    "state {state}, detail {detail}: rank is not the requirement's"
                );
                assert_eq!(
                    shown(state, detail, true),
                    Shown::Forbidden,
                    "state {state}, detail {detail}, forbidden: not the background"
                );
                if state == DECODE_FAILED {
                    assert_eq!(
                        shown(state, detail, false),
                        Shown::DecodeFailed,
                        "state {state}, detail {detail}, not forbidden: not decode_failed's background"
                    );
                    continue;
                }
                match shown(state, detail, false) {
                    Shown::Swatch(k) => assert_eq!(
                        outcome::SWATCHES[k].srgb8,
                        rgb8(CLASSES[want].2),
                        "state {state}, detail {detail}: swatch {k}, not {}",
                        CLASSES[want].1
                    ),
                    other => panic!("state {state}, detail {detail}, not forbidden: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn outcome_view_twin_and_rank() {
        check_twin(&outcome::shown, &outcome::class);
    }

    negative_control!(
        outcome_view_twin_and_rank,
        "a twin that hatches decode_failed of detail 1 from its payload fails",
        expected = "state 5, detail 1, not forbidden",
        check_twin(
            &|s, d, f| if s == DECODE_FAILED && d == 1 {
                Shown::Forbidden
            } else {
                outcome::shown(s, d, f)
            },
            &outcome::class
        )
    );

    /// the requirement's control: a twin that draws `decode_failed` in bounded / nothing yet's swatch, as before the requirement, fails (added
    #[cfg(feature = "controls")]
    mod outcome_view_twin_decode_failed_black {
        use super::*;
        negative_control!(
            outcome_view_twin_and_rank,
            "a twin that draws decode_failed in bounded's swatch fails",
            expected = "state 5, detail 0, not forbidden: not decode_failed's background",
            check_twin(
                &|s, d, f| if !f && s == DECODE_FAILED {
                    Shown::Swatch(0)
                } else {
                    outcome::shown(s, d, f)
                },
                &outcome::class
            )
        );
    }

    #[cfg(feature = "controls")]
    mod outcome_view_twin_and_rank_eleven {
        use super::*;
        negative_control!(
            outcome_view_twin_and_rank,
            "a rank that puts decode_failed at the old degenerate's 4 fails",
            expected = "state 5, detail 0: rank is not the requirement's",
            check_twin(&outcome::shown, &|s, d| if s == DECODE_FAILED {
                4
            } else {
                outcome::class(s, d)
            })
        );
    }

    /// The declared swatch sets are the requirement's and the requirement's, in §1.4's order, with the requirement's labels, none a proposal.
    fn check_declared(srgb: &[outcome::Swatch], variant: &[outcome::Swatch]) {
        assert_eq!(srgb.len(), 9);
        assert_eq!(variant.len(), 9);
        for (k, &(param, label, s, v, _)) in CLASSES.iter().enumerate() {
            assert_eq!(
                (srgb[k].param, srgb[k].label, srgb[k].srgb8),
                (param, label, rgb8(s)),
                "the sRGB set's class {k}"
            );
            assert_eq!(
                (variant[k].label, variant[k].srgb8),
                (label, rgb8(v)),
                "the variant's class {k}"
            );
            assert_ne!(variant[k].param, srgb[k].param, "the sets share a param");
            assert!(
                !srgb[k].proposed && !variant[k].proposed,
                "class {k} proposed"
            );
        }
    }

    #[test]
    fn outcome_view_declared_sets() {
        check_declared(&*outcome::SWATCHES, &*outcome::OKLAB_UNIFORM);
    }

    negative_control!(
        outcome_view_declared_sets,
        "the sets swapped are not the requirement's and the requirement's",
        expected = "the sRGB set's class 0",
        check_declared(&*outcome::OKLAB_UNIFORM, &*outcome::SWATCHES)
    );

    // ── : the GPU scene ────────────────────────────────────────────────────────────────────

    /// What a row must draw: the class of this rank, flat, or the canvas background.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Want {
        Class(usize),
        Background,
    }

    /// QA's rows: `(state, detail, t_end_step, forbidden)`; 40 samples, the forbidden ones at 30–38, across the lane's
    /// word boundary.
    const ROWS: [(u32, u32, u32, bool); 40] = [
        (BOUNDED, 2, 1000, false),
        (COLLISION, 2, 40, false),
        (COLLISION, 1, 40, false),
        (COLLISION, 0, 40, false),
        (COLLISION, 3, 40, false),
        (ESCAPE, 0, 120, false),
        (ESCAPE, 1, 120, false),
        (ESCAPE, 2, 120, false),
        (ESCAPE, 3, 120, false),
        // a collision at step 0 is its pair's, a triple collision there the triple collision's.
        (COLLISION, 2, 0, false),
        (COLLISION, 1, 0, false),
        (COLLISION, 0, 0, false),
        (COLLISION, 3, 0, false),
        // running, the failures of every detail and the reserved codes are bounded / nothing yet.
        (RUNNING, 0, 0, false),
        (RUNNING, 3, 77, false),
        (SIM_FAILED, 0, 40, false),
        (SIM_FAILED, 1, 40, false),
        (SIM_FAILED, 2, 40, false),
        (SIM_FAILED, 3, 40, false),
        (DECODE_FAILED, 0, 0, false),
        (DECODE_FAILED, 1, 0, false),
        (DECODE_FAILED, 2, 0, false),
        (DECODE_FAILED, 3, 0, false),
        (6, 1, 40, false),
        (7, 3, 40, false),
        (ESCAPE, 2, 0, false),
        (BOUNDED, 0, 5, false),
        (RUNNING, 1, 3, false),
        (ESCAPE, 1, 500, false),
        (COLLISION, 0, 9, false),
        // the requirement's field set: the canvas background, whatever the payload.
        (ESCAPE, 1, 120, true),
        (DECODE_FAILED, 0, 0, true),
        (DECODE_FAILED, 1, 0, true),
        (DECODE_FAILED, 2, 0, true),
        (DECODE_FAILED, 3, 0, true),
        (RUNNING, 2, 4, true),
        (COLLISION, 3, 0, true),
        (BOUNDED, 1, 1000, true),
        (SIM_FAILED, 1, 40, true),
        // The twin of row 32, not forbidden: the background as well, the field playing no part for it.
        (DECODE_FAILED, 1, 0, false),
    ];

    fn want(row: (u32, u32, u32, bool)) -> Want {
        let (state, detail, _, forbidden) = row;
        if forbidden || state == DECODE_FAILED {
            Want::Background
        } else {
            Want::Class(rank(state, detail))
        }
    }

    const TILE: u32 = 8;

    fn grid() -> Grid {
        Grid::new([ROWS.len() as u32, 1], 1, 0, TILE).expect("the scene's grid")
    }

    fn sample_at(g: &Grid, x: u32) -> u32 {
        g.cell(x * TILE + TILE / 2, TILE / 2).sample
    }

    /// The scene's payload, the descriptor's other bits contaminated, the requirement's field from the rows.
    fn payload() -> Synthetic {
        let g = grid();
        let mut set = Synthetic::flat(g, 6);
        for (x, &(state, detail, t, forbidden)) in ROWS.iter().enumerate() {
            let i = sample_at(&g, x as u32);
            set.sample(i)
                .state(state)
                .detail(detail)
                .times(t, t / 3)
                .saturated(i % 2 == 1)
                .dmin_pair(i % 4)
                .last_symbol((i / 2) % 4)
                .d_min(0.02 * (i + 1) as f32);
            set.set_forbidden(i, forbidden);
        }
        let forbidden: Vec<u32> = (0..ROWS.len() as u32)
            .map(|x| sample_at(&g, x))
            .filter(|&i| set.forbidden(i))
            .collect();
        assert!(
            forbidden.iter().any(|&i| i < 32) && forbidden.iter().any(|&i| i >= 32),
            "the forbidden samples {forbidden:?} do not straddle the lane's word boundary"
        );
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

    /// Event mode's stain with `colour` in the colour slot: source → colour, brightness None → Replace-L → OUT.
    fn stain(colour: Occupant) -> Stain {
        let node = |kind, occupant, inputs: Vec<Option<usize>>| Node {
            kind,
            occupant,
            inputs,
        };
        Stain::new(vec![
            node(
                Kind::Source,
                Occupant::Custom(ZERO_SOURCE.to_owned()),
                vec![],
            ),
            node(Kind::Map, colour, vec![Some(0)]),
            node(Kind::Map, Occupant::None, vec![Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("replace_l".to_owned()),
                vec![Some(1), Some(2)],
            ),
            node(Kind::Out, Occupant::None, vec![Some(3)]),
        ])
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// The scene rendered with `colour`, the params `params` gives by name.
    fn render(
        h: &GpuHarness,
        colour: Occupant,
        params: &dyn Fn(&str) -> Option<Vec<f64>>,
    ) -> Vec<[f32; 4]> {
        render_stain(
            h.device(),
            h.queue(),
            &stain(colour),
            &payload(),
            &context(),
            &|_, name| params(name),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn built_in() -> Occupant {
        Occupant::Named(outcome::name().to_owned())
    }

    fn no_params(_: &str) -> Option<Vec<f64>> {
        None
    }

    /// The canvas background alone, the GPU's `canvas_background()`: the forbidden and `decode_failed` rows' reference
    ///.
    fn background_probe(h: &GpuHarness) -> Vec<[f32; 4]> {
        render(
            h,
            Occupant::Custom(
                "fn colour(ctx: Ctx) -> vec3<f32> { return canvas_background(); }\n".to_owned(),
            ),
            &no_params,
        )
    }

    /// The canvas background the harness records (`golden_scene::BACKGROUND`, D2), decoded here; it is no
    /// palette colour and not `#141418`, so the controls drawing it so can fail.
    fn background() -> u32 {
        let [r, g, b] = validation::golden_scene::BACKGROUND;
        let hex = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
        for c in CLASSES {
            assert!(
                hex != c.2 && hex != c.3,
                "the background {hex:06X} is the palette colour of {}",
                c.1
            );
        }
        hex
    }

    /// The outcome occupant with `to` inserted after its `detail` read: a control's altered occupant.
    #[cfg(feature = "controls")]
    fn inserted(to: &str) -> Occupant {
        replaced(
            "let d = ctx.sample.detail;",
            &format!("let d = ctx.sample.detail;\n    {to}"),
        )
    }

    #[cfg(feature = "controls")]
    fn replaced(from: &str, to: &str) -> Occupant {
        assert_eq!(
            outcome::source().matches(from).count(),
            1,
            "`{from}` in the occupant"
        );
        Occupant::Custom(outcome::source().replace(from, to))
    }

    /// Row `x`'s pixels and their positions.
    fn tile(image: &[[f32; 4]], x: u32) -> Vec<((u32, u32), [f32; 4])> {
        let width = ROWS.len() as u32 * TILE;
        let mut out = Vec::new();
        for py in 0..TILE {
            for px in x * TILE..(x + 1) * TILE {
                out.push(((px, py), image[(py * width + px) as usize]));
            }
        }
        out
    }

    /// Checks `image` against the rows: a class's swatch from `set` (the sRGB column or the variant's) bit-exact, as the
    /// f32 of its linear decode the fragment returns unchanged; the background bit-identical to `probe` and to the f32 of
    /// the recorded background's linear decode, and never the hatch at that pixel; alpha 1.
    fn check_scene(what: &str, image: &[[f32; 4]], probe: &[[f32; 4]], variant: bool) {
        for (x, &row) in ROWS.iter().enumerate() {
            let w = want(row);
            for (((px, py), got), (_, bg)) in
                tile(image, x as u32).into_iter().zip(tile(probe, x as u32))
            {
                let ok = got[3] == 1.0
                    && match w {
                        Want::Class(k) => {
                            let hex = if variant { CLASSES[k].3 } else { CLASSES[k].2 };
                            let lin = linear(hex);
                            (0..3).all(|c| got[c] == lin[c] as f32)
                                && [got[0], got[1], got[2]].map(|c| encode8(f64::from(c)))
                                    == rgb8(hex)
                        }
                        Want::Background => {
                            let lin = linear(background());
                            let hatch = render::present::debug_invalid([
                                f64::from(px) + 0.5,
                                f64::from(py) + 0.5,
                            ]);
                            got == bg
                                && (0..3).all(|c| got[c] == lin[c] as f32)
                                && !(0..3).all(|c| (f64::from(got[c]) - hatch[c]).abs() <= 1e-5)
                        }
                    };
                let (s, d, t, f) = row;
                assert!(
                    ok,
                    "{what}: row {x} (state {s}, detail {d}, t {t}, forbidden {f}) pixel ({px}, {py}) is {got:?}, not {w:?}"
                );
            }
        }
    }

    #[test]
    fn outcome_view_renders_failures_black_and_forbidden_hatched() {
        let h = gpu();
        check_scene(
            "event",
            &render(&h, built_in(), &no_params),
            &background_probe(&h),
            false,
        );
    }

    /// A control: the scene rendered with `colour`, checked as the default.
    #[cfg(feature = "controls")]
    fn control(colour: Occupant) {
        let h = gpu();
        check_scene(
            "event",
            &render(&h, colour, &no_params),
            &background_probe(&h),
            false,
        );
    }

    negative_control!(
        outcome_view_renders_failures_black_and_forbidden_hatched,
        "running drawn in the \"not yet\" stipple fails",
        expected = "row 13 (state 3, detail 0",
        control(inserted(
            "if (s == STATE_RUNNING) { return debug_not_yet(ctx.frag_xy); }"
        ))
    );

    #[cfg(feature = "controls")]
    mod failures_sim_failed_hatched {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "sim_failed drawn in the hatch fails",
            expected = "row 15 (state 4, detail 0",
            control(inserted(
                "if (s == STATE_SIM_FAILED) { return debug_invalid(ctx.frag_xy); }"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_decode_failed_white {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "decode_failed drawn in the old degenerate white fails",
            expected = "row 19 (state 5, detail 0",
            //: `decode_failed` is now tested beside the lane, ahead of the `detail` read
            //, so the white goes there.
            control(replaced(
                FORBIDDEN_TEST,
                "if (ctx.sample.state == STATE_DECODE_FAILED) { return vec3<f32>(0.838799, 0.838799, 0.8713671); }\n    if (ctx.validity.forbidden) {"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_reserved_hatched {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "a reserved code drawn in the hatch, as before the requirement, fails",
            expected = "row 23 (state 6, detail 1",
            control(inserted(
                "if (s > 5u) { return debug_invalid(ctx.frag_xy); }"
            ))
        );
    }

    /// The occupant's forbidden test, the chart's lane, ahead of everything, with `decode_failed` beside it
    ///: the controls replace it.
    #[cfg(feature = "controls")]
    const FORBIDDEN_TEST: &str =
        "if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {";

    /// the requirement's control: `decode_failed` drawn bounded's `#141418`, as before the requirement, fails (;
    /// it was the requirement's "the hatch decided from decode_failed's detail", which the requirement leaves no pixel to show).
    #[cfg(feature = "controls")]
    mod failures_hatch_from_detail {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "decode_failed drawn #141418, as before the requirement, fails",
            expected = "row 19 (state 5, detail 0",
            control(replaced(FORBIDDEN_TEST, "if (ctx.validity.forbidden) {"))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_field_ignored {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "an occupant that ignores the requirement's field draws a forbidden escape in its swatch",
            expected = "row 30 (state 0, detail 1, t 120, forbidden true)",
            control(replaced(
                FORBIDDEN_TEST,
                "if (ctx.sample.state == STATE_DECODE_FAILED) {"
            ))
        );
    }

    /// the's and the requirement's controls: the forbidden lane drawn in the hatch, or `#141418` instead of the
    /// background, and `sim_failed` drawn blank, each fail.
    #[cfg(feature = "controls")]
    mod failures_forbidden_hatched {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "the forbidden lane drawn in the hatch, as before the requirement, fails",
            expected = "row 30 (state 0, detail 1, t 120, forbidden true)",
            control(replaced(
                FORBIDDEN_TEST,
                "if (ctx.validity.forbidden) { return debug_invalid(ctx.frag_xy); }\n    if (ctx.sample.state == STATE_DECODE_FAILED) {"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_forbidden_black {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "the forbidden lane drawn #141418 instead of the background fails",
            expected = "row 30 (state 0, detail 1, t 120, forbidden true)",
            control(replaced(
                FORBIDDEN_TEST,
                "if (ctx.validity.forbidden) { return vec3<f32>(0.00699541, 0.00699541, 0.009134059); }\n    if (ctx.sample.state == STATE_DECODE_FAILED) {"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_sim_failed_blank {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "sim_failed drawn blank, as decode_failed is, fails",
            expected = "row 15 (state 4, detail 0",
            control(inserted(
                "if (s == STATE_SIM_FAILED) { return canvas_background(); }"
            ))
        );
    }

    #[cfg(feature = "controls")]
    mod failures_orange_at_start {
        use super::*;
        negative_control!(
            outcome_view_renders_failures_black_and_forbidden_hatched,
            "a collision at t_end_step == 0 drawn in the orange, as before the requirement, fails",
            expected = "row 9 (state 2, detail 2, t 0",
            control(inserted(
                "if (s == STATE_COLLISION && ctx.sample.t_end_step == 0u) { return uniforms.triple_collision; }"
            ))
        );
    }

    // ── the OKLab-uniform variant on the GPU ───────────────────────────────────────────────────────────

    /// The params: `swatch_set` at `set` where given, and `edit`'s param at linear `#80FF10`.
    fn variant_params(
        set: Option<u32>,
        edit: Option<&'static str>,
    ) -> impl Fn(&str) -> Option<Vec<f64>> {
        move |name: &str| {
            if Some(name) == edit {
                return Some(linear(0x80FF10).to_vec());
            }
            match set {
                Some(s) if name == outcome::set_param() => Some(vec![f64::from(s)]),
                _ => None,
            }
        }
    }

    #[test]
    fn oklab_variant_renders_its_swatches() {
        let h = gpu();
        let probe = background_probe(&h);
        let default = render(&h, built_in(), &no_params);
        check_scene("default", &default, &probe, false);
        let zero = render(&h, built_in(), &variant_params(Some(0), None));
        assert_eq!(zero, default, "swatch_set 0 is not the default render");
        let one = render(&h, built_in(), &variant_params(Some(1), None));
        check_scene("swatch_set 1", &one, &probe, true);
    }

    negative_control!(
        oklab_variant_renders_its_swatches,
        "an occupant that selects the variant at swatch_set 2 shows the sRGB set at 1",
        expected = "swatch_set 1: row 1 (state 2, detail 2",
        {
            let h = gpu();
            let altered = replaced(
                "let v = uniforms.swatch_set == 1u;",
                "let v = uniforms.swatch_set == 2u;",
            );
            let one = render(&h, altered, &variant_params(Some(1), None));
            check_scene("swatch_set 1", &one, &background_probe(&h), true);
        }
    );

    /// Checks that `edited`, a render with `param` edited, differs from `base` exactly on the rows of class `k`, each
    /// pixel there the edit, when `moves`; and is bit-identical to `base` otherwise.
    fn check_edit(what: &str, base: &[[f32; 4]], edited: &[[f32; 4]], k: usize, moves: bool) {
        let lin = linear(0x80FF10);
        let mut changed = 0;
        for (x, &row) in ROWS.iter().enumerate() {
            let mine = moves && want(row) == Want::Class(k);
            for (((px, py), a), (_, b)) in
                tile(base, x as u32).into_iter().zip(tile(edited, x as u32))
            {
                if mine {
                    assert!(
                        (0..3).all(|c| b[c] == lin[c] as f32),
                        "{what}: row {x} pixel ({px}, {py}) is {b:?}, not the edit"
                    );
                    changed += 1;
                } else {
                    assert_eq!(a, b, "{what}: row {x} pixel ({px}, {py}) changed");
                }
            }
        }
        assert_eq!(
            changed > 0,
            moves,
            "{what}: the edit's class changed {changed} pixels"
        );
    }

    #[test]
    fn oklab_variant_edits_stay_in_their_set() {
        let h = gpu();
        let k = 6; // escape body 2
        let (srgb, variant) = (CLASSES[k].0, outcome::OKLAB_UNIFORM[k].param);
        assert_eq!(outcome::SWATCHES[k].param, srgb);
        let base = |set| render(&h, built_in(), &variant_params(Some(set), None));
        let edited = |set, p| render(&h, built_in(), &variant_params(Some(set), Some(p)));
        let (b0, b1) = (base(0), base(1));
        check_edit(
            "the variant's edit, shown at 0",
            &b0,
            &edited(0, variant),
            k,
            false,
        );
        check_edit(
            "the variant's edit, shown at 1",
            &b1,
            &edited(1, variant),
            k,
            true,
        );
        check_edit("the sRGB edit, shown at 1", &b1, &edited(1, srgb), k, false);
        check_edit("the sRGB edit, shown at 0", &b0, &edited(0, srgb), k, true);
    }

    negative_control!(
        oklab_variant_edits_stay_in_their_set,
        "the sRGB set's edit, shown at swatch_set 0, does change the render",
        expected = "the sRGB edit, claimed apart: row 6",
        {
            let h = gpu();
            let b0 = render(&h, built_in(), &variant_params(Some(0), None));
            let e0 = render(
                &h,
                built_in(),
                &variant_params(Some(0), Some("escape_body_1")),
            );
            check_edit("the sRGB edit, claimed apart", &b0, &e0, 6, false);
        }
    );

    /// Checks the variant `set` measures as the requirement rules: bounded `#141418`; each chromatic swatch at L 0.72 ± 0.002 and
    /// C 0.123 ± 0.002, its hue within 0.5° of its class's own sRGB hue, and within 0.5° of the table's row but for the
    /// departures `past_row` names.
    fn check_measured(set: &[u32; 9], past_row: &[usize]) {
        assert_eq!(set[0], 0x141418, "the variant's bounded");
        for k in 1..9 {
            let [l, c, h] = lch(set[k]);
            let own = lch(CLASSES[k].2)[2];
            let row = CLASSES[k].4;
            println!(
                "{}: #{:06X} L {l:.4} C {c:.4} hue {h:.2}°, its class's own {own:.2}° ({:.2}° off), its row {row}° ({:.2}° off)",
                CLASSES[k].1,
                set[k],
                hue_gap(h, own),
                hue_gap(h, row)
            );
            assert!(
                (l - 0.72).abs() <= 0.002 && (c - 0.123).abs() <= 0.002 && hue_gap(h, own) <= 0.5,
                "{}: L {l:.4}, C {c:.4}, hue {h:.2}°: not L 0.72, C 0.123 at its own hue {own:.2}°",
                CLASSES[k].1
            );
            assert_eq!(
                hue_gap(h, row) > 0.5,
                past_row.contains(&k),
                "{}: hue {h:.2}° against its row's {row}°",
                CLASSES[k].1
            );
        }
    }

    fn variant_hexes() -> [u32; 9] {
        CLASSES.map(|c| c.3)
    }

    #[test]
    fn oklab_variant_measures() {
        // Escape body 3's `#09B9CD` is 0.53° from its row's 208°, within 0.5° of its class's own 208.48°.
        check_measured(&variant_hexes(), &[7]);
    }

    negative_control!(
        oklab_variant_measures,
        "the sRGB palette taken as the variant is not at L 0.72, C 0.123",
        expected = "collision 1–2: L",
        check_measured(&CLASSES.map(|c| c.2), &[7])
    );

    // ── : the separation evidence ──────────────────────────────────────────────────────────

    /// Every pair of `set`'s entries with its distance, nearest first.
    fn pairs(set: &[(&str, u32)]) -> Vec<(f64, &'static str, &'static str)> {
        let mut out = Vec::new();
        for i in 0..set.len() {
            for j in i + 1..set.len() {
                out.push((dist(set[i].1, set[j].1), name(set[i].0), name(set[j].0)));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    fn name(n: &str) -> &'static str {
        CLASSES
            .iter()
            .map(|c| c.1)
            .find(|l| *l == n)
            .unwrap_or_else(|| panic!("no class {n}"))
    }

    fn near(got: f64, want: f64, what: &str) {
        assert!(
            (got - want).abs() < 5e-4,
            "{what}: {got:.4}, recorded {want}"
        );
    }

    /// Checks the requirement's figures for the sRGB palette `set`.
    fn check_srgb_evidence(set: &[u32; 9]) {
        let named: Vec<(&str, u32)> = CLASSES.iter().zip(set).map(|(c, &h)| (c.1, h)).collect();
        let p = pairs(&named);
        println!("sRGB palette, nearest pairs: {:?}", &p[..4]);
        near(p[0].0, 0.175, "the closest pair");
        assert_eq!((p[0].1, p[0].2), ("triple collision", "escape body 1"));
        let no_orange: Vec<_> = p
            .iter()
            .filter(|q| q.1 != "triple collision" && q.2 != "triple collision")
            .collect();
        near(
            no_orange[0].0,
            0.185,
            "the closest pair, the orange left out",
        );
        assert_eq!(
            (no_orange[0].1, no_orange[0].2),
            ("collision 1–3", "escape body 3")
        );
        let purple = set[8];
        let mut from: Vec<(f64, String)> = named[..8]
            .iter()
            .map(|&(n, h)| (dist(purple, h), n.to_owned()))
            .chain(
                [
                    ("grey", GREY),
                    ("dot", DOT),
                    ("violet", VIOLET),
                    ("cyan", CYAN),
                    ("pending", PENDING),
                    ("tint", TINT),
                ]
                .map(|(n, h)| (dist(purple, h), n.to_owned())),
            )
            .collect();
        from.sort_by(|a, b| a.0.total_cmp(&b.0));
        println!("purple's distances: {from:?}");
        assert!(
            from[0].0 >= 0.19,
            "purple is {:.4} from {}",
            from[0].0,
            from[0].1
        );
        near(from[0].0, 0.192, "purple's nearest");
        assert_eq!(from[0].1, "grey");
        let t = tau();
        near(t, 0.101, "τ");
        for (n, h) in &named {
            let d = dist(*h, DOT);
            assert!(d > t, "{n} is {d:.4} from the dot, within τ");
        }
    }

    #[test]
    fn separation_srgb() {
        check_srgb_evidence(&CLASSES.map(|c| c.2));
    }

    negative_control!(
        separation_srgb,
        "the M1 palette's navy in place of purple is not the requirement's evidence",
        expected = "purple is 0.1780 from pending",
        {
            let mut set = CLASSES.map(|c| c.2);
            set[8] = NAVY;
            check_srgb_evidence(&set)
        }
    );

    /// Whether OKLab `(l, c, hue°)` is inside the sRGB gamut.
    fn in_gamut(l: f64, c: f64, hue: f64) -> bool {
        let h = hue.to_radians();
        linear_of_oklab([l, c * h.cos(), c * h.sin()])
            .iter()
            .all(|&x| (-1e-12..=1.0 + 1e-12).contains(&x))
    }

    /// The largest chroma in gamut at `(l, hue°)`, by bisection.
    fn max_chroma(l: f64, hue: f64) -> f64 {
        let (mut lo, mut hi) = (0.0, 0.5);
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            if in_gamut(l, m, hue) {
                lo = m;
            } else {
                hi = m;
            }
        }
        lo
    }

    /// Checks the requirement's figures for the variant `set`.
    fn check_variant_evidence(set: &[u32; 9]) {
        let named: Vec<(&str, u32)> = CLASSES.iter().zip(set).map(|(c, &h)| (c.1, h)).collect();
        let chromatic = &named[1..];
        let p = pairs(chromatic);
        println!("the variant, pairs under τ and the next: {:?}", &p[..6]);
        near(p[0].0, 0.063, "the variant's closest pair");
        assert_eq!((p[0].1, p[0].2), ("escape body 2", "triple ejection"));
        let t = tau();
        let under: Vec<(&str, &str)> = p.iter().filter(|q| q.0 < t).map(|q| (q.1, q.2)).collect();
        assert_eq!(
            under,
            [
                ("escape body 2", "triple ejection"),
                ("collision 1–2", "triple collision"),
                ("triple collision", "escape body 1"),
                ("collision 2–3", "triple ejection"),
                ("collision 1–3", "escape body 1"),
            ],
            "the pairs under τ"
        );
        for (want, d) in [
            (0.079, p[1].0),
            (0.081, p[2].0),
            (0.084, p[3].0),
            (0.091, p[4].0),
        ] {
            near(d, want, "a pair under τ");
        }
        let least = |others: &[u32]| {
            chromatic
                .iter()
                .flat_map(|&(_, h)| others.iter().map(move |&o| dist(h, o)))
                .fold(f64::INFINITY, f64::min)
        };
        for (what, others, at_least) in [
            ("the dot", vec![DOT], 0.139),
            ("the hatch", vec![VIOLET, CYAN], 0.196),
            ("the tint", vec![TINT], 0.132),
            ("the grey", vec![GREY], 0.320),
        ] {
            let d = least(&others);
            println!("the variant's nearest to {what}: {d:.4}");
            assert!(
                d >= at_least - 5e-4,
                "a chromatic swatch is {d:.4} from {what}, under {at_least}"
            );
        }
        // C = 0.123 at L = 0.72: in gamut at each listed hue; the largest in-gamut chroma at every hue 0.1224, near 199.8°.
        for c in &CLASSES[1..] {
            assert!(
                in_gamut(0.72, 0.123, c.4),
                "C 0.123 is out of gamut at {}°",
                c.4
            );
        }
        let (worst, at) = (0..3600)
            .map(|k| f64::from(k) / 10.0)
            .map(|h| (max_chroma(0.72, h), h))
            .fold((f64::INFINITY, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        println!(
            "the largest chroma in gamut at every hue, L 0.72: {worst:.5}, at {at:.1}°; at 208°: {:.5}",
            max_chroma(0.72, 208.0)
        );
        near(worst, 0.1224, "the largest chroma in gamut at every hue");
        assert!(
            (at - 199.8).abs() <= 1.0,
            "the narrowest hue is {at}°, not near 199.8°"
        );
        near(
            max_chroma(0.72, 208.0),
            0.1238,
            "the largest chroma at escape body 3's 208°",
        );
    }

    #[test]
    fn separation_variant() {
        check_variant_evidence(&variant_hexes());
    }

    negative_control!(
        separation_variant,
        "the sRGB palette taken as the variant is not the requirement's evidence",
        expected = "the variant's closest pair",
        check_variant_evidence(&CLASSES.map(|c| c.2))
    );

    // ── the chart's classification ─────────────────────────────────────────────────────────────────────

    /// QA's chart: the latent chart pinned at the origin, which `validate` rejects at `u > 0.6` (layer 2), projects at
    /// `v > 0.8`, clamps at `v < 0.05`, and whose `Φ` gives a NaN component at `u < 0.1` and +∞ at `0.1 ≤ u < 0.15`.
    struct QaChart {
        latent: Latent<f64>,
    }

    impl Chart for QaChart {
        type Param = f64;
        fn map<F: Float + From<f64>>(&self, u: F, v: F) -> ChartOut<F> {
            let mut out = self.latent.map(u, v);
            if u < <F as From<f64>>::from(0.1) {
                out.z.z[3] = F::nan();
            } else if u < <F as From<f64>>::from(0.15) {
                out.z.z[5] = F::infinity();
            }
            out
        }
        fn name(&self) -> &str {
            "qa"
        }
        fn validate(&self, u: f64, v: f64) -> ValidationResult {
            if u > 0.6 {
                ValidationResult::Reject {
                    failed: Constraint::MassPositive,
                }
            } else if v > 0.8 {
                ValidationResult::Project {
                    u,
                    v: 0.8,
                    failed: Constraint::MassSum,
                }
            } else if v < 0.05 {
                ValidationResult::Clamp {
                    u,
                    v: 0.05,
                    moved: [false, true],
                    failed: Constraint::MassBuffer,
                }
            } else {
                ValidationResult::Valid
            }
        }
    }

    fn qa_chart() -> QaChart {
        QaChart {
            latent: Latent {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
        }
    }

    /// The points of `[0,1]²` checked: a 41 × 41 lattice, its edges at exactly 0 and 1.
    fn lattice() -> Vec<[f64; 2]> {
        (0..=40)
            .flat_map(|j| (0..=40).map(move |i| [f64::from(i) / 40.0, f64::from(j) / 40.0]))
            .collect()
    }

    /// Checks a classifier against the requirement on QA's chart: forbidden exactly where `validate` rejects or `Φ` is not
    /// finite, `None` outside the square.
    fn check_classifier(classify: &dyn Fn(&QaChart, f64, f64) -> Option<bool>) {
        let c = qa_chart();
        for [u, v] in lattice() {
            let want = c.validate(u, v) != ValidationResult::Valid
                || !c.map(u, v).z.z.iter().all(|x: &f64| x.is_finite());
            assert_eq!(classify(&c, u, v), Some(want), "QA's chart at ({u}, {v})");
        }
        for [u, v] in [
            [-1e-9, 0.5],
            [1.0 + 1e-9, 0.5],
            [0.5, -0.25],
            [0.5, 1.5],
            [2.0, -1.0],
        ] {
            assert_eq!(classify(&c, u, v), None, "({u}, {v}), outside the square");
        }
    }

    #[test]
    fn chart_class_validate_and_map() {
        check_classifier(&|c, u, v| chart_class::forbidden(c, u, v));
    }

    negative_control!(
        chart_class_validate_and_map,
        "a classifier that reads only validate leaves Φ's NaN unhatched",
        expected = "QA's chart at (0, 0.05)",
        check_classifier(&|c, u, v| {
            let inside = (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
            inside.then(|| c.validate(u, v) != ValidationResult::Valid)
        })
    );

    /// A latent chart from a seed, its centre and plane's directions in `[-3, 3)` (a small LCG).
    fn latent(seed: u64) -> Latent<f64> {
        let mut s = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let mut next = || {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((s >> 11) as f64 / (1u64 << 53) as f64) * 6.0 - 3.0
        };
        Latent {
            z0: std::array::from_fn(|_| next()),
            q1: std::array::from_fn(|_| next()),
            q2: std::array::from_fn(|_| next()),
        }
    }

    /// The latent chart pinned at `z0`.
    fn pinned(z0: [f64; 8]) -> Latent<f64> {
        Latent {
            z0,
            q1: [0.0; 8],
            q2: [0.0; 8],
        }
    }

    /// A classifier of the latent chart's points: the requirement's field at `(u, v)`.
    type LatentClassifier = dyn Fn(&Latent<f64>, f64, f64) -> Option<bool>;

    /// Checks a classifier on the latent chart, `validate` `Valid` everywhere: no point forbidden, the points where the
    /// shared decoder raises `M01_TINY` and `ENERGY_UNSCALABLE` among them (the requirement: the decoder's own outcomes never set the
    /// field).
    fn check_latent(classify: &LatentClassifier) {
        let tiny = pinned([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 30.0, 30.0]);
        assert_eq!(
            validation::chart::decode::<StickBreakingLinks, f64, _>(&tiny, 0.5, 0.5).degenerate,
            Some(Degenerate::M01Tiny),
            "the decoder does not raise M01_TINY there"
        );
        let rest = pinned([0.0; 8]);
        assert_eq!(
            energy_norm::decode_chart::<Defaults, f64, _>(&rest, 0.5, 0.5, Some(0.0))
                .0
                .degenerate,
            Some(Degenerate::EnergyUnscalable),
            "the decoder does not raise ENERGY_UNSCALABLE there"
        );
        for (what, c) in [("M01_TINY", tiny), ("ENERGY_UNSCALABLE", rest)] {
            assert_eq!(
                classify(&c, 0.5, 0.5),
                Some(false),
                "the {what} point is forbidden"
            );
        }
        for seed in 0..16 {
            let c = latent(seed);
            for [u, v] in lattice().into_iter().step_by(7) {
                assert_eq!(
                    classify(&c, u, v),
                    Some(false),
                    "latent chart {seed} at ({u}, {v})"
                );
            }
        }
    }

    #[test]
    fn chart_class_latent_never_forbidden() {
        check_latent(&|c, u, v| chart_class::forbidden(c, u, v));
    }

    negative_control!(
        chart_class_latent_never_forbidden,
        "a field set from the decoder's tag fails",
        expected = "the M01_TINY point is forbidden",
        check_latent(&|c, u, v| {
            let tag = validation::chart::decode::<StickBreakingLinks, f64, _>(c, u, v).degenerate;
            chart_class::forbidden(c, u, v).map(|f| f || tag.is_some())
        })
    );

    /// Checks `fill` on a 5 × 8 grid of QA's chart: each sample's field its point's classification, the bound bytes bit
    /// `i mod 32` of little-endian word `i / 32`; a point outside the square refused, naming its sample.
    fn check_fill(bit: &dyn Fn(&[u8], usize) -> bool) {
        let g = Grid::new([5, 8], 1, 0, 4).expect("a 5 × 8 grid");
        let n = g.sample_count() as usize;
        assert!(n > 32, "{n} samples do not reach a second word");
        let point = |i: u32| [f64::from(i % 7) / 6.0, f64::from(i / 7) / 6.0];
        let mut set = Synthetic::flat(g, 4);
        let c = qa_chart();
        chart_class::fill(&mut set, &c, point).unwrap_or_else(|e| panic!("{e}"));
        let bytes = set.bytes().chart_forbidden;
        assert_eq!(bytes.len() % 4, 0, "the lane is not whole words");
        assert!(
            bytes.len() >= n.div_ceil(32) * 4,
            "the lane holds {} bytes for {n} samples",
            bytes.len()
        );
        let mut forbidden = 0;
        for i in 0..n as u32 {
            let [u, v] = point(i);
            let want = chart_class::forbidden(&c, u, v) == Some(true);
            assert_eq!(set.forbidden(i), want, "sample {i}'s field");
            assert_eq!(bit(&bytes, i as usize), want, "sample {i}'s bit");
            forbidden += usize::from(want);
        }
        assert!(
            forbidden > 0 && forbidden < n,
            "{forbidden} of {n} forbidden: no contrast"
        );
        let err = chart_class::fill(
            &mut set,
            &c,
            |i| if i == 17 { [1.25, 0.5] } else { point(i) },
        )
        .expect_err("a point outside the square is classified");
        assert!(
            err.contains("17"),
            "the refusal does not name sample 17: {err}"
        );
    }

    #[test]
    fn chart_class_fill_and_bytes() {
        check_fill(&|b, i| {
            (u32::from_le_bytes(b[i / 32 * 4..i / 32 * 4 + 4].try_into().unwrap()) >> (i % 32)) & 1
                == 1
        });
        assert_eq!(
            render::bind::chart_words(&[]),
            [0],
            "no sample: one empty word"
        );
        let mut f = vec![false; 33];
        (f[0], f[31], f[32]) = (true, true, true);
        assert_eq!(render::bind::chart_words(&f), [0x8000_0001, 1]);
    }

    negative_control!(
        chart_class_fill_and_bytes,
        "the bytes read big-endian within a word fail",
        expected = "bit",
        check_fill(
            &|b, i| (u32::from_be_bytes(b[i / 32 * 4..i / 32 * 4 + 4].try_into().unwrap())
                >> (i % 32))
                & 1
                == 1
        )
    );

    // ── the re-rendered goldens ────────────────────────────────────────────────────────────────────────

    /// A golden reference: its width and pixels, RGBA8, opaque where the file holds RGB. The harness stores the linear
    /// colour, 8-bit.
    fn golden(case: &str) -> (u32, Vec<[u8; 4]>) {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/golden")
            .join(case)
            .join("reference.png");
        let f = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let mut r = png::Decoder::new(std::io::Cursor::new(f))
            .read_info()
            .unwrap_or_else(|e| panic!("{e}"));
        let mut buf = vec![0; r.output_buffer_size().expect("a buffer size")];
        let info = r.next_frame(&mut buf).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(info.bit_depth, png::BitDepth::Eight, "{case}: not 8-bit");
        let channels = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            other => panic!("{case}: {other:?}, not RGB or RGBA"),
        };
        let px = buf[..info.buffer_size()]
            .chunks(channels)
            .map(|c| [c[0], c[1], c[2], c.get(3).copied().unwrap_or(255)])
            .collect();
        (info.width, px)
    }

    /// The 8-bit store of linear `c`.
    fn store(c: Rgb) -> [u8; 3] {
        c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    /// What a golden tile must show: a flat colour, or the canvas background (the requirements,
    /// it was the hatch).
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Tile {
        Flat(u32),
        Background,
    }

    /// Checks a golden's tiles, 8 px square in one row, against `want`, and that no tile shows a colour the requirements
    /// removed from the outcome view.
    fn check_golden(case: &str, width: u32, px: &[[u8; 4]], want: &[Tile]) {
        assert_eq!(width, want.len() as u32 * 8, "{case}: {width} px wide");
        let removed = [WHITE, NAVY, GREY, DOT, 0xD6A1FF].map(|h| store(linear(h)));
        for (k, w) in want.iter().enumerate() {
            for y in 0..8u32 {
                for x in k as u32 * 8..(k as u32 + 1) * 8 {
                    let p = px[(y * width + x) as usize];
                    let got = [p[0], p[1], p[2]];
                    let ok = p[3] == 255
                        && match *w {
                            Tile::Flat(h) => got == store(linear(h)),
                            Tile::Background => got == store(linear(background())),
                        };
                    assert!(
                        ok,
                        "{case}: tile {k} pixel ({x}, {y}) is {p:02X?}, not {w:?}"
                    );
                    assert!(
                        !removed.contains(&got),
                        "{case}: tile {k} shows a colour the requirements removed"
                    );
                    // No presentation pixel is the hatch's.
                    assert!(
                        got != store(render::present::debug_invalid([
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                        ])),
                        "{case}: tile {k} pixel ({x}, {y}) is the hatch's"
                    );
                }
            }
        }
    }

    /// The `outcome` scene's tiles, from its samples as the scene names them, and the rows the requirement's verify asks for.
    fn outcome_tiles(samples: &[(&str, u32, u32)], forbidden: usize) -> Vec<Tile> {
        let code = |name: &str| match name {
            "escape" => ESCAPE,
            "bounded" => BOUNDED,
            "collision" => COLLISION,
            "running" => RUNNING,
            "sim_failed" => SIM_FAILED,
            "decode_failed" => DECODE_FAILED,
            "reserved 6" => 6,
            "reserved 7" => 7,
            other => panic!("no state {other}"),
        };
        let rows: Vec<(u32, u32, u32)> = samples.iter().map(|&(s, d, t)| (code(s), d, t)).collect();
        let has = |f: &dyn Fn(&(u32, u32, u32)) -> bool, what: &str| {
            assert!(
                rows.iter().enumerate().any(|(k, r)| k != forbidden && f(r)),
                "the outcome scene has no {what} row"
            );
        };
        for d in 0..4 {
            has(
                &|r| r.0 == COLLISION && r.1 == d && r.2 > 0,
                "collision with t_end_step > 0",
            );
            has(&|r| r.0 == ESCAPE && r.1 == d, "escape");
            has(
                &|r| r.0 == SIM_FAILED && r.1 == d,
                "sim_failed of each detail",
            );
            has(
                &|r| r.0 == DECODE_FAILED && r.1 == d,
                "decode_failed of each detail",
            );
        }
        has(&|r| r.0 == BOUNDED, "bounded");
        has(&|r| r.0 == RUNNING, "running");
        has(
            &|r| r.0 == COLLISION && r.1 < 3 && r.2 == 0,
            "pair collision at t_end_step == 0",
        );
        has(
            &|r| r.0 == COLLISION && r.1 == 3 && r.2 == 0,
            "triple collision at t_end_step == 0",
        );
        rows.iter()
            .enumerate()
            .map(|(k, &(s, d, _))| {
                if k == forbidden || s == DECODE_FAILED {
                    Tile::Background
                } else {
                    Tile::Flat(CLASSES[rank(s, d)].2)
                }
            })
            .collect()
    }

    #[test]
    fn goldens_outcome() {
        use validation::golden_scene::{OUTCOME_FORBIDDEN, OUTCOME_SAMPLES};
        let tiles = outcome_tiles(&OUTCOME_SAMPLES, OUTCOME_FORBIDDEN as usize);
        let (w, base) = golden("m1-outcome/outcome");
        check_golden("m1-outcome/outcome", w, &base, &tiles);
        // Edited: escape body 2's swatch (`escape_body_1`) to #808020, every other tile bit-identical.
        let edited_tiles: Vec<Tile> = tiles
            .iter()
            .map(|&t| {
                if t == Tile::Flat(CLASSES[6].2) {
                    Tile::Flat(0x808020)
                } else {
                    t
                }
            })
            .collect();
        assert_ne!(edited_tiles, tiles, "the scene has no escape body 2 tile");
        let (we, edited) = golden("m1-outcome/outcome_edited");
        check_golden("m1-outcome/outcome_edited", we, &edited, &edited_tiles);
    }

    /// the's and the requirement's controls: the reference read with `decode_failed` in `#141418`, or with the
    /// forbidden tile in the hatch, fails.
    #[cfg(feature = "controls")]
    mod goldens_outcome_before {
        use super::*;
        negative_control!(
            goldens_outcome,
            "the reference read with decode_failed in #141418, as before the requirement, fails",
            expected = "m1-outcome/outcome: tile 16",
            {
                use validation::golden_scene::{OUTCOME_FORBIDDEN, OUTCOME_SAMPLES};
                let tiles: Vec<Tile> = outcome_tiles(&OUTCOME_SAMPLES, OUTCOME_FORBIDDEN as usize)
                    .into_iter()
                    .enumerate()
                    .map(|(k, t)| {
                        if OUTCOME_SAMPLES[k].0 == "decode_failed"
                            && k != OUTCOME_FORBIDDEN as usize
                        {
                            Tile::Flat(CLASSES[0].2)
                        } else {
                            t
                        }
                    })
                    .collect();
                let (w, base) = golden("m1-outcome/outcome");
                check_golden("m1-outcome/outcome", w, &base, &tiles);
            }
        );
    }

    #[cfg(feature = "controls")]
    mod goldens_outcome_hatch_wanted {
        use super::*;
        negative_control!(
            goldens_outcome,
            "a reference whose forbidden tile is hatched, as before the requirement, fails",
            expected = "m1-outcome/outcome: tile 22 pixel (176, 0)",
            {
                use validation::golden_scene::{OUTCOME_FORBIDDEN, OUTCOME_SAMPLES};
                let tiles = outcome_tiles(&OUTCOME_SAMPLES, OUTCOME_FORBIDDEN as usize);
                let (w, mut base) = golden("m1-outcome/outcome");
                for y in 0..8u32 {
                    for x in 176..184u32 {
                        let c = store(render::present::debug_invalid([
                            f64::from(x) + 0.5,
                            f64::from(y) + 0.5,
                        ]));
                        base[(y * w + x) as usize] = [c[0], c[1], c[2], 255];
                    }
                }
                check_golden("m1-outcome/outcome", w, &base, &tiles);
            }
        );
    }

    negative_control!(
        goldens_outcome,
        "the reference read as the M1 table, decode_failed in the white, fails",
        expected = "m1-outcome/outcome: tile",
        {
            use validation::golden_scene::{OUTCOME_FORBIDDEN, OUTCOME_SAMPLES};
            let tiles: Vec<Tile> = outcome_tiles(&OUTCOME_SAMPLES, OUTCOME_FORBIDDEN as usize)
                .into_iter()
                .zip(OUTCOME_SAMPLES)
                .map(|(t, s)| {
                    if s.0 == "decode_failed" {
                        Tile::Flat(WHITE)
                    } else {
                        t
                    }
                })
                .collect();
            let (w, base) = golden("m1-outcome/outcome");
            check_golden("m1-outcome/outcome", w, &base, &tiles);
        }
    );

    /// `known_escaper`'s tiles, from `engine::fixtures`' table as the fixture's doc gives it: escapes of bodies 1, 2, 3,
    /// the triple ejection, the earliest escape (body 2), bounded, a collision of pair 0, running.
    fn known_escaper_tiles(triple_ejection: u32, running: u32) -> Vec<Tile> {
        vec![
            Tile::Flat(CLASSES[5].2),
            Tile::Flat(CLASSES[6].2),
            Tile::Flat(CLASSES[7].2),
            Tile::Flat(triple_ejection),
            Tile::Flat(CLASSES[6].2),
            Tile::Flat(CLASSES[0].2),
            Tile::Flat(CLASSES[3].2),
            Tile::Flat(running),
        ]
    }

    #[test]
    fn goldens_known_escaper() {
        let (w, px) = golden("m1-synthetic/known_escaper");
        check_golden(
            "m1-synthetic/known_escaper",
            w,
            &px,
            &known_escaper_tiles(0x611597, 0x141418),
        );
    }

    negative_control!(
        goldens_known_escaper,
        "the M1 reference's navy triple ejection is not the re-rendered golden",
        expected = "m1-synthetic/known_escaper: tile 3",
        {
            let (w, px) = golden("m1-synthetic/known_escaper");
            check_golden(
                "m1-synthetic/known_escaper",
                w,
                &px,
                &known_escaper_tiles(NAVY, 0x141418),
            );
        }
    );

    // ── the requirement with the requirement: the classification is a validity predicate, not chart state ─────────────────────

    /// Checks that `lanes` carry the chart classification `forbidden` in the validity lane alone, a `bool` filled from the
    /// CPU's classification (`chart_forbidden_at`), and that `occupant` reads it there and reads no chart-lane identifier
    /// (seam 6; render contract Part 4; colour_composition §3).
    fn check_forbidden_lane(lanes: &[render::bind::Lane], occupant: &str) {
        for lane in lanes {
            let has = lane
                .members
                .iter()
                .filter(|m| m.name == "forbidden")
                .count();
            let want = usize::from(lane.name == "validity");
            assert_eq!(
                has, want,
                "lane `{}` holds `forbidden` {has} times, not {want}",
                lane.name
            );
        }
        let validity = lanes
            .iter()
            .find(|l| l.name == "validity")
            .unwrap_or_else(|| panic!("no validity lane"));
        let f = validity
            .members
            .iter()
            .find(|m| m.name == "forbidden")
            .unwrap_or_else(|| panic!("no forbidden in the validity lane"));
        assert!(
            f.ty == "bool" && f.fill.contains("chart_forbidden_at("),
            "validity.forbidden is {} filled by {}, not a bool from the chart classification",
            f.ty,
            f.fill
        );
        assert!(
            !occupant.contains("ctx.chart"),
            "the outcome occupant reads a chart-lane identifier"
        );
        assert!(
            occupant.contains("ctx.validity.forbidden"),
            "the outcome occupant does not read ctx.validity.forbidden"
        );
    }

    #[test]
    fn forbidden_is_a_validity_predicate() {
        let lanes = render::bind::lanes().unwrap_or_else(|e| panic!("{e}"));
        check_forbidden_lane(&lanes, outcome::source());
    }

    #[cfg(feature = "controls")]
    mod forbidden_in_chart_lane {
        use super::*;
        negative_control!(
            forbidden_is_a_validity_predicate,
            "forbidden moved back into the chart lane fails",
            expected = "lane `chart` holds `forbidden` 1 times, not 0",
            {
                let mut lanes = render::bind::lanes().unwrap_or_else(|e| panic!("{e}"));
                let v = lanes.iter().position(|l| l.name == "validity").unwrap();
                let c = lanes.iter().position(|l| l.name == "chart").unwrap();
                let k = lanes[v]
                    .members
                    .iter()
                    .position(|m| m.name == "forbidden")
                    .unwrap();
                let m = lanes[v].members.remove(k);
                lanes[c].members.push(m);
                check_forbidden_lane(&lanes, outcome::source())
            }
        );
    }

    #[cfg(feature = "controls")]
    mod forbidden_read_from_chart {
        use super::*;
        negative_control!(
            forbidden_is_a_validity_predicate,
            "an occupant reading the classification from the chart lane fails",
            expected = "reads a chart-lane identifier",
            {
                let lanes = render::bind::lanes().unwrap_or_else(|e| panic!("{e}"));
                //: the occupant's first test now holds `decode_failed` beside the lane.
                let src = outcome::source().replacen(
                    "ctx.validity.forbidden",
                    "ctx.validity.forbidden || ctx.chart.chart_id == 7u",
                    1,
                );
                assert_ne!(
                    src,
                    outcome::source(),
                    "the occupant reads no ctx.validity.forbidden"
                );
                check_forbidden_lane(&lanes, &src)
            }
        );
    }

    #[cfg(feature = "controls")]
    mod forbidden_from_payload {
        use super::*;
        negative_control!(
            forbidden_is_a_validity_predicate,
            "a validity forbidden filled from the payload, not the chart classification, fails",
            expected = "not a bool from the chart classification",
            {
                let mut lanes = render::bind::lanes().unwrap_or_else(|e| panic!("{e}"));
                let v = lanes.iter().position(|l| l.name == "validity").unwrap();
                for m in &mut lanes[v].members {
                    if m.name == "forbidden" {
                        m.fill = "s.state == STATE_DECODE_FAILED && s.detail == 1u".to_owned();
                    }
                }
                check_forbidden_lane(&lanes, outcome::source())
            }
        );
    }
}
