//! The outcome class in pitfalls §1.2 (c)'s three modes, event, greyscale and hue (colour_composition §4.1; REQ-COL-067,
//! REQ-COL-068; TASK-M1-14), as R-446 and R-448 change them (TASK-M2-32): one list for the colour-independence check
//! (`tests/colour_independence.rs`) and the outcome view's failures in every mode (`tests/outcome_view.rs`).
//!
//! **The rank (R-448):** the outcome class's nine classes, bounded / nothing yet first, the darkest, then collision
//! 1–2, 1–3 and 2–3, triple collision, escape body 1, 2 and 3 and triple ejection (the names as shown, R-449): `K = 9`,
//! `B = (r + ½)/K` in greyscale mode and `t = r/K` in hue mode. `running`, every failure and a reserved `state` code are
//! the bounded / nothing yet class, rank 0 (R-446). A sample the chart classifies as not a system
//! (`ctx.validity.forbidden`, REQ-COL-102) has no rank and draws the canvas background in every mode, decided from the
//! chart, never from the payload (R-467; REQ-COL-108); a `decode_failed` sample has none either and draws it too
//! (R-511). Each mode is a presentation view and draws no hatch.

use render::assemble::{self, Kind, Node, Occupant, Stain};
use render::registry::ZERO_SOURCE;

/// The outcome class count (R-444, R-448).
pub const K: u32 = 9;

/// The outcome field's rank, WGSL, which each mode's occupants share (colour_composition §4.1; R-448): `-1` for a
/// sample the chart classifies as not a system or a `decode_failed` sample, which the canvas background draws (R-467,
/// R-511).
pub const RANK: &str = "fn outcome_rank(ctx: Ctx) -> i32 {
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) { return -1; }
    let s = ctx.sample.state;
    let d = ctx.sample.detail;
    if (s == STATE_COLLISION) {
        if (d == 3u) { return 4; }
        return 3 - i32(d);
    }
    if (s == STATE_ESCAPE) {
        if (d == 3u) { return 8; }
        return 5 + i32(d);
    }
    return 0;
}
";

/// Greyscale mode's brightness: `B = (r + ½)/K`.
pub fn grey_brightness() -> String {
    format!(
        "{RANK}fn value(ctx: Ctx) -> f32 {{ handles_validity(); return (f32(max(outcome_rank(ctx), 0)) + 0.5) / {K}.0; }}\n"
    )
}

/// Greyscale mode's closing post: a sample with no rank in the canvas background, every other colour passed on.
pub fn grey_post() -> String {
    format!(
        "{RANK}fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> {{
    if (outcome_rank(ctx) == -1) {{ return canvas_background(); }}
    return rgb;
}}
"
    )
}

/// Hue mode's colour, the class of rank `r` at `t = r/turns` on the hue wheel, a sample with no rank in the canvas
/// background: `turns` is `K` in hue mode, `K − 1` in the merging control.
pub fn hue_colour(turns: u32) -> String {
    format!(
        "{RANK}fn colour(ctx: Ctx) -> vec3<f32> {{
    handles_validity();
    let r = outcome_rank(ctx);
    if (r == -1) {{ return canvas_background(); }}
    return hue_wheel(f32(r) / {turns}.0);
}}
"
    )
}

/// A mode: its colour and brightness occupants, its combiner and its post, if any.
pub struct Mode {
    pub name: &'static str,
    pub colour: Occupant,
    pub brightness: Occupant,
    pub combiner: &'static str,
    pub post: Option<String>,
}

/// Event mode: the outcome palette in the colour slot, the brightness None.
pub fn event() -> Mode {
    Mode {
        name: "event",
        colour: Occupant::Named(render::colour::outcome::name().to_owned()),
        brightness: Occupant::None,
        combiner: "replace_l",
        post: None,
    }
}

/// A white colour: the combiner takes its lightness from the value and nothing else.
pub const WHITE: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> {\n    handles_validity();\n    return vec3<f32>(1.0);\n}\n";

/// Greyscale mode: a white colour, the rank's lightness in the brightness slot, the background drawn by a post.
pub fn greyscale() -> Mode {
    Mode {
        name: "greyscale",
        colour: Occupant::Custom(WHITE.to_owned()),
        brightness: Occupant::Custom(grey_brightness()),
        combiner: "replace_l",
        post: Some(grey_post()),
    }
}

/// Hue mode: the rank on the hue wheel in the colour slot, the brightness None.
pub fn hue() -> Mode {
    Mode {
        name: "hue",
        colour: Occupant::Custom(hue_colour(K)),
        brightness: Occupant::None,
        combiner: "replace_l",
        post: None,
    }
}

/// The stain of `mode`: source → colour, brightness → combiner → post → OUT.
pub fn stain(mode: &Mode) -> Stain {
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
        node(Kind::Map, mode.colour.clone(), vec![Some(0)]),
        node(Kind::Map, mode.brightness.clone(), vec![Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named(mode.combiner.to_owned()),
            vec![Some(1), Some(2)],
        ),
    ];
    let last = match &mode.post {
        Some(post) => {
            // The recolour's colour, then the zero source at each field in-port it declares.
            let occupant = Occupant::Custom(post.clone());
            let declared = assemble::declaration(Kind::Map, &occupant)
                .unwrap_or_else(|e| panic!("{}: {e}", mode.name))
                .inputs
                .len();
            let mut wires = vec![Some(3)];
            wires.extend(vec![Some(0); declared]);
            nodes.push(node(Kind::Map, occupant, wires));
            4
        }
        None => 3,
    };
    nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
    Stain::new(nodes).unwrap_or_else(|e| panic!("{}: {e}", mode.name))
}
