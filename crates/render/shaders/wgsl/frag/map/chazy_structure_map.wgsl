// Chazy's structure stain (drill-down §10.5.2), a built-in occupant of the `colour` slot: one hue per row of
// `chazy_structure`, which bodies are separating from which, its lightness left free for how hard. The input is the
// field's class code, `0..4`: dispersal, hierarchy, interacting, oscillatory. Collision is class 4, read from the
// sample's `state` whatever the input says: the field has no collision row.
//
// A sample the run did not measure draws the "not yet" stipple, outside the filter. `sim_failed`, a reserved `state`
// code and a class that is not a code draw `#141418`, which is no class here and so is never muted. A pixel the chart
// classifies as not a system and a `decode_failed` sample draw the canvas background. The CPU twin is
// `crates/render/src/colour/chazy.rs`.
// @name Chazy structure
// @group Colour
// @about One hue per structure: which bodies are separating from which.
// @maps Chazy structure class [categorical]
// @glyph swatches "Structure"
// @input class
// @port class "Class" accepts categorical required

// dispersal: #14BBC2.
// @uniform dispersal: vec3<f32> = (0.00699541, 0.49693298, 0.5394795)
// @control dispersal colour "dispersal" in "Structure" order 2
// hierarchy: #E4896A.
// @uniform hierarchy: vec3<f32> = (0.7758222, 0.25015828, 0.14412847)
// @control hierarchy colour "hierarchy" in "Structure" order 3
// interacting: #A497EA.
// @uniform interacting: vec3<f32> = (0.3712377, 0.30946892, 0.82278574)
// @control interacting colour "interacting" in "Structure" order 4
// oscillatory: #7BB76E.
// @uniform oscillatory: vec3<f32> = (0.19806932, 0.47353148, 0.15592647)
// @control oscillatory colour "oscillatory" in "Structure" order 5
// collision: #DA85B6.
// @uniform collision: vec3<f32> = (0.7011019, 0.23455058, 0.4677838)
// @control collision colour "collision" in "Structure" order 6
// The categorical filter's class mask: bit k shows class k, its code; every bit set shows every class.
// @uniform class_mask: u32 = 4294967295 [0, 4294967295]
// @control class_mask flags("dispersal", "hierarchy", "interacting", "oscillatory", "collision") "Classes shown" order 1

// The class of the sample as a code `0..5`; 8 is a sample with no class; 9 is a failure; 10 was not measured.
fn chazy_structure_code(ctx: Ctx) -> u32 {
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {
        return 8u;
    }
    if (ctx.sample.state == STATE_COLLISION) {
        return 4u;
    }
    if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {
        return 9u;
    }
    // A Chazy source's CHAZY_NOT_MEASURED.
    if (ctx.inputs[0].w == 1.0) {
        return 10u;
    }
    let v = ctx.inputs[0].x;
    if ((bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u || v < 0.0 || v >= 4.5) {
        return 9u;
    }
    return u32(v + 0.5);
}

fn chazy_structure_swatch(k: u32) -> vec3<f32> {
    if (k == 0u) { return uniforms.dispersal; }
    if (k == 1u) { return uniforms.hierarchy; }
    if (k == 2u) { return uniforms.interacting; }
    if (k == 3u) { return uniforms.oscillatory; }
    return uniforms.collision;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let k = chazy_structure_code(ctx);
    if (k == 8u) {
        return canvas_background();
    }
    if (k == 9u) {
        return PRESENT_INVALID;
    }
    if (k == 10u) {
        return debug_not_yet(ctx.frag_xy);
    }
    return cat_filter(chazy_structure_swatch(k), k, uniforms.class_mask);
}
