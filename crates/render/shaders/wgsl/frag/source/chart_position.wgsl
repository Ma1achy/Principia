// Chart position (state map SM1, SM5, SM5a, SM7): where the sample's system is now on a target chart. The point on
// the target's quotient is the field's xyz: on a flat chart the point in chart units and the frame (0 the chart frame,
// 1 the View frame), which the colour node compacts, a left axis at ±1e38 on its side; n̂ on the shape sphere. Its w
// is the projection's result plus 16 times the quotient, 0 a plane, 1 the sphere, 2 the simplex
// (render::chart_position::Status, Quotient): 0 on the chart, 1 left and drawn at the edge it left by, 3 undetermined,
// 4 blank, 5 ended, 6 left with no value. The target's projection, `chart_position_place`, is the
// translation of the one Rust source the assembler places for the target (render::chart_position::block); it reads the
// target chart and its parameters, Chart position's exception to seam 6. The CPU twin is render::chart_position::field.
// @name Chart position
// @group Source
// @about Where the system is now on a chart: its point on the chart's quotient, and whether it left.
// @maps chart point
// @glyph name
// The target: 0 the view's own chart, 1 the shape sphere.
// @uniform target: u32 = 0 [0, 1] baked
// @control target choice("View's own chart", "Shape sphere") "Chart"
// The view's chart, as render::chart_position::Target::code numbers it: the host writes it.
// @uniform view: u32 = 1 [0, 4] baked
// @control view hidden "View chart"
// @uniform leaving: u32 = 0 [0, 1]
// @control leaving choice("At the edge", "No value") "When it leaves"
// @uniform after_end: u32 = 0 [0, 1]
// @control after_end choice("Hold", "Outcome colour") "After its end"
// @uniform frame: u32 = 0 [0, 1]
// @control frame choice("Chart", "View") "Colour frame"
// @uniform mirror: u32 = 0 [0, 1]
// @control mirror choice("Off", "Mirror-identified") "Mirror images"

// Whether `x` is ±∞ or a NaN, by its bits.
fn cp_non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

// Axis `u` in chart units, or ±1e38 (±∞, render::chart_position::EDGE) where it left by `side` and is drawn there.
fn cp_axis(u: f32, side: f32, at_edge: bool) -> f32 {
    if (at_edge && side != 0.0) { return side * 1.0e38; }
    return u;
}

fn source(ctx: Ctx) -> Field {
    let state = ctx.sample.state;
    if (ctx.validity.forbidden || state == STATE_DECODE_FAILED) { return Field(0.0, 0.0, 0.0, 4.0); }
    if (state == STATE_SIM_FAILED || state > STATE_DECODE_FAILED) { return Field(0.0, 0.0, 0.0, 3.0); }
    let ended = uniforms.after_end != 0u && (state == STATE_ESCAPE || state == STATE_COLLISION);
    let n = ctx.sample.n;
    // The mirror-identified view, labelled in the node and off by default: a state whose shape is on the lower
    // hemisphere is read as its mirror image. Off, every state is read signed.
    let flip = uniforms.mirror != 0u && n.z < 0.0;
    if (CHART_POSITION_SPHERE) {
        if (cp_non_finite(n.x) || cp_non_finite(n.y) || cp_non_finite(n.z)) { return Field(0.0, 0.0, 0.0, 4.0); }
        return Field(n.x, n.y, select(n.z, -n.z, flip), select(0.0, 5.0, ended) + 16.0);
    }
    var r = ctx.sample.r;
    var p = ctx.sample.p;
    if (flip) {
        for (var i = 0u; i < 3u; i++) {
            r[i].y = -r[i].y;
            p[i].y = -p[i].y;
        }
    }
    let o = chart_position_place(vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2), r, p);
    if (!o.projected) { return Field(0.0, 0.0, 0.0, 4.0); }
    let at_edge = o.leaves && uniforms.leaving == 0u;
    let x = cp_axis(o.point.x, o.sides.x, at_edge);
    let y = cp_axis(o.point.y, o.sides.y, at_edge);
    let view = select(0.0, 1.0, uniforms.frame == 1u && CHART_POSITION_VIEW_OWN);
    // Left with a side is drawn at the edge (1); left with none, or under "No value", is its own grey (6).
    let drawn = at_edge && (o.sides.x != 0.0 || o.sides.y != 0.0);
    let status = select(select(0.0, select(6.0, 1.0, drawn), o.leaves), 5.0, ended);
    return Field(x, y, view, status + select(0.0, 32.0, CHART_POSITION_BOUNDED));
}
