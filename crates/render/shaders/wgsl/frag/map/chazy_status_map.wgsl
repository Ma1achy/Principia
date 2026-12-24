// Chazy's status stain (drill-down §10.6), a built-in occupant of the `colour` slot: one colour per class of
// `chazy_status`, the classifier's working states beside what it has committed to. Read it beside a final-motion map:
// that one says what, this one says how sure. The input is the field's class code, `0..7`: committed, B-stable,
// B-so-far, excursion, transient, OS-candidate, collision.
//
// B-so-far is near-black violet, not slate, which is too close to the "not yet" grey. OS-candidate and B-stable are
// labels, not predictions. A running sample draws its class and never the "not yet" stipple. `sim_failed`, a reserved
// `state` code and a class that is not a code (NaN, out of range, unwired) draw `#141418`, B's black, which is no
// class here and so is never muted; a collision-terminated sample reads collision whatever the input says. A pixel
// the chart classifies as not a system and a `decode_failed` sample draw the canvas background. A sample the run did not
// measure draws the "not yet" stipple, never a class. The categorical filter, `class_mask`, shows class k, its code,
// where bit k is set and mutes every other class by `cat_mute`. The CPU twin is `crates/render/src/colour/chazy.rs`.
// @name Chazy status
// @group Colour
// @about One colour per status of the Chazy classifier: what it has committed to and its working states.
// @maps Chazy status class [categorical]
// @glyph swatches "Status"
// @input class
// @port class "Class" accepts categorical required

// committed: #E2E3E8.
// @uniform committed: vec3<f32> = (0.7605245, 0.76815116, 0.80695224)
// @control committed colour "committed" in "Status" order 2
// B-stable: #2F6DB5.
// @uniform B_stable: vec3<f32> = (0.02842604, 0.15292615, 0.462077)
// @control B_stable colour "B-stable" in "Status" order 3
// B-so-far: #160928.
// @uniform B_so_far: vec3<f32> = (0.008023193, 0.0027317428, 0.02121901)
// @control B_so_far colour "B-so-far" in "Status" order 4
// excursion: #E08A2E.
// @uniform excursion: vec3<f32> = (0.7454042, 0.2541521, 0.027320892)
// @control excursion colour "excursion" in "Status" order 5
// transient: #16A394.
// @uniform transient: vec3<f32> = (0.008023193, 0.3662526, 0.29613826)
// @control transient colour "transient" in "Status" order 6
// OS-candidate: #7BB76E.
// @uniform OS_candidate: vec3<f32> = (0.19806932, 0.47353148, 0.15592647)
// @control OS_candidate colour "OS-candidate" in "Status" order 7
// collision: #DA85B6.
// @uniform collision: vec3<f32> = (0.7011019, 0.23455058, 0.4677838)
// @control collision colour "collision" in "Status" order 8
// The categorical filter's class mask: bit k shows class k, its code; every bit set shows every class.
// @uniform class_mask: u32 = 4294967295 [0, 4294967295]
// @control class_mask flags("committed", "B-stable", "B-so-far", "excursion", "transient", "OS-candidate", "collision") "Classes shown" order 1

// The class of the sample as a code `0..7`; 6 is collision; 8 is a sample with no class; 9 is a failure, which draws
// `#141418` outside the filter; 10 was not measured.
fn chazy_status_code(ctx: Ctx) -> u32 {
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {
        return 8u;
    }
    if (ctx.sample.state == STATE_COLLISION) {
        return 6u;
    }
    if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {
        return 9u;
    }
    // A Chazy source's CHAZY_NOT_MEASURED.
    if (ctx.inputs[0].w == 1.0) {
        return 10u;
    }
    let v = ctx.inputs[0].x;
    if ((bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u || v < 0.0 || v >= 6.5) {
        return 9u;
    }
    return u32(v + 0.5);
}

fn chazy_status_swatch(k: u32) -> vec3<f32> {
    if (k == 0u) { return uniforms.committed; }
    if (k == 1u) { return uniforms.B_stable; }
    if (k == 2u) { return uniforms.B_so_far; }
    if (k == 3u) { return uniforms.excursion; }
    if (k == 4u) { return uniforms.transient; }
    if (k == 5u) { return uniforms.OS_candidate; }
    return uniforms.collision;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let k = chazy_status_code(ctx);
    if (k == 8u) {
        return canvas_background();
    }
    if (k == 9u) {
        return PRESENT_INVALID;
    }
    if (k == 10u) {
        return debug_not_yet(ctx.frag_xy);
    }
    return cat_filter(chazy_status_swatch(k), k, uniforms.class_mask);
}
