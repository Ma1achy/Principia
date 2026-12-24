// Chazy's final-motion stain (drill-down §10.1 to §10.4), a built-in occupant of the `colour` slot: one colour per
// class of `chazy_final`, from the class wired to its input and nothing else. Hue carries the class; there is no
// lightness encoding, so lightness stays free for a field in the brightness slot. Three sets: Chazy's seven (the
// default), the four families (dispersal, escape, bound, oscillatory, each of one colour) and Okabe–Ito.
//
// The input is the field's class code, `0..8`: B, H, HP, P, HE, PE, OS, collision (the order of the swatches below).
// Collision is magenta `#DA85B6` and B `#141418` in every set but Okabe–Ito's black B. A running sample draws its
// class and never the "not yet" stipple. `sim_failed`, a reserved `state` code and a class that is not a code (NaN,
// out of range, unwired) draw B's colour and take B's place in the filter; a collision-terminated sample reads
// collision whatever the input says. A pixel the chart classifies as not a system and a `decode_failed` sample draw the
// canvas background, in no class: no hatch, which only the debug view draws. A sample the run did not measure draws the
// "not yet" stipple, never B. The plan is unclear here; chose Okabe–Ito's own black B, `#000000`, for its failures,
// because that set has no `#141418`.
//
// Each swatch is a node param, so editing one recompiles nothing. A linear RGB colour, each channel the f32 nearest
// the sRGB decode of the 8-bit code given beside it. The four families' swatches are one per family: the classes of a
// family share it. The categorical filter, `class_mask`, shows class k, its code, where bit k is set and mutes every
// other class by `cat_mute`; every bit set, the default, shows every class. The CPU twin is
// `crates/render/src/colour/chazy.rs`.
// @name Chazy final motion
// @group Colour
// @about One colour per final-motion class: Chazy's seven, four families or Okabe–Ito.
// @maps Chazy final motion class [categorical]
// @glyph swatches "Chazy's seven"
// @input class
// @port class "Class" accepts categorical required
// @uniform swatch_set: u32 = 0 [0, 2]
// @control swatch_set choice("Chazy's seven", "Four families", "Okabe–Ito") "Swatch set" order 0

// bound, or nobody has left yet: #141418.
// @uniform B: vec3<f32> = (0.00699541, 0.00699541, 0.009134059)
// @control B colour "bound, or nobody has left yet" in "Chazy's seven" order 2
// H: #14BBC2.
// @uniform H: vec3<f32> = (0.00699541, 0.49693298, 0.5394795)
// @control H colour "H" in "Chazy's seven" order 3
// HP: #55AEE8.
// @uniform HP: vec3<f32> = (0.09084171, 0.42326766, 0.80695224)
// @control HP colour "HP" in "Chazy's seven" order 4
// P: #A497EA.
// @uniform P: vec3<f32> = (0.3712377, 0.30946892, 0.82278574)
// @control P colour "P" in "Chazy's seven" order 5
// HE: #E4896A.
// @uniform HE: vec3<f32> = (0.7758222, 0.25015828, 0.14412847)
// @control HE colour "HE" in "Chazy's seven" order 6
// PE: #CC9C42.
// @uniform PE: vec3<f32> = (0.60382736, 0.33245152, 0.054480277)
// @control PE colour "PE" in "Chazy's seven" order 7
// OS: #7BB76E.
// @uniform OS: vec3<f32> = (0.19806932, 0.47353148, 0.15592647)
// @control OS colour "OS" in "Chazy's seven" order 8
// collision: #DA85B6.
// @uniform collision: vec3<f32> = (0.7011019, 0.23455058, 0.4677838)
// @control collision colour "collision" in "Chazy's seven" order 9
// dispersal: #14BBC2.
// @uniform fam_dispersal: vec3<f32> = (0.00699541, 0.49693298, 0.5394795)
// @control fam_dispersal colour "dispersal" in "Four families" order 10
// escape: #E4896A.
// @uniform fam_escape: vec3<f32> = (0.7758222, 0.25015828, 0.14412847)
// @control fam_escape colour "escape" in "Four families" order 11
// bound, or nobody has left yet: #141418.
// @uniform fam_bound: vec3<f32> = (0.00699541, 0.00699541, 0.009134059)
// @control fam_bound colour "bound, or nobody has left yet" in "Four families" order 12
// oscillatory: #7BB76E.
// @uniform fam_oscillatory: vec3<f32> = (0.19806932, 0.47353148, 0.15592647)
// @control fam_oscillatory colour "oscillatory" in "Four families" order 13
// collision: #DA85B6.
// @uniform fam_collision: vec3<f32> = (0.7011019, 0.23455058, 0.4677838)
// @control fam_collision colour "collision" in "Four families" order 14
// bound, or nobody has left yet: #000000.
// @uniform oi_B: vec3<f32> = (0.0, 0.0, 0.0)
// @control oi_B colour "bound, or nobody has left yet" in "Okabe–Ito" order 15
// H: #56B4E9.
// @uniform oi_H: vec3<f32> = (0.093058966, 0.45641103, 0.8148466)
// @control oi_H colour "H" in "Okabe–Ito" order 16
// HP: #0072B2.
// @uniform oi_HP: vec3<f32> = (0.0, 0.1682694, 0.4452012)
// @control oi_HP colour "HP" in "Okabe–Ito" order 17
// P: #CC79A7.
// @uniform oi_P: vec3<f32> = (0.60382736, 0.19120169, 0.38642943)
// @control oi_P colour "P" in "Okabe–Ito" order 18
// HE: #E69F00.
// @uniform oi_HE: vec3<f32> = (0.7912979, 0.34670407, 0.0)
// @control oi_HE colour "HE" in "Okabe–Ito" order 19
// PE: #F0E442.
// @uniform oi_PE: vec3<f32> = (0.8713671, 0.7758222, 0.054480277)
// @control oi_PE colour "PE" in "Okabe–Ito" order 20
// OS: #009E73.
// @uniform oi_OS: vec3<f32> = (0.0, 0.34191442, 0.17144111)
// @control oi_OS colour "OS" in "Okabe–Ito" order 21
// collision: #DA85B6.
// @uniform oi_collision: vec3<f32> = (0.7011019, 0.23455058, 0.4677838)
// @control oi_collision colour "collision" in "Okabe–Ito" order 22
// The categorical filter's class mask: bit k shows class k, its code; every bit set shows every class.
// @uniform class_mask: u32 = 4294967295 [0, 4294967295]
// @control class_mask flags("bound, or nobody has left yet", "H", "HP", "P", "HE", "PE", "OS", "collision") "Classes shown" order 1

// The class of the sample as a code `0..8`, or 8 for a sample with no class: the chart's not-a-system pixels and
// `decode_failed`; 10 was not measured.
fn chazy_code(ctx: Ctx) -> u32 {
    if (ctx.validity.forbidden || ctx.sample.state == STATE_DECODE_FAILED) {
        return 8u;
    }
    if (ctx.sample.state == STATE_COLLISION) {
        return 7u;
    }
    if (ctx.sample.state == STATE_SIM_FAILED || ctx.sample.state > STATE_DECODE_FAILED) {
        return 0u;
    }
    // A Chazy source's CHAZY_NOT_MEASURED.
    if (ctx.inputs[0].w == 1.0) {
        return 10u;
    }
    let v = ctx.inputs[0].x;
    // By its bits: a fast-math backend may fold a NaN comparison away.
    if ((bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u || v < 0.0 || v >= 7.5) {
        return 0u;
    }
    return u32(v + 0.5);
}

fn chazy_swatch(k: u32) -> vec3<f32> {
    let s = uniforms.swatch_set;
    if (s == 1u) {
        if (k == 0u) { return uniforms.fam_bound; }
        if (k >= 1u && k <= 3u) { return uniforms.fam_dispersal; }
        if (k == 4u || k == 5u) { return uniforms.fam_escape; }
        if (k == 6u) { return uniforms.fam_oscillatory; }
        return uniforms.fam_collision;
    }
    if (s == 2u) {
        if (k == 0u) { return uniforms.oi_B; }
        if (k == 1u) { return uniforms.oi_H; }
        if (k == 2u) { return uniforms.oi_HP; }
        if (k == 3u) { return uniforms.oi_P; }
        if (k == 4u) { return uniforms.oi_HE; }
        if (k == 5u) { return uniforms.oi_PE; }
        if (k == 6u) { return uniforms.oi_OS; }
        return uniforms.oi_collision;
    }
    if (k == 0u) { return uniforms.B; }
    if (k == 1u) { return uniforms.H; }
    if (k == 2u) { return uniforms.HP; }
    if (k == 3u) { return uniforms.P; }
    if (k == 4u) { return uniforms.HE; }
    if (k == 5u) { return uniforms.PE; }
    if (k == 6u) { return uniforms.OS; }
    return uniforms.collision;
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let k = chazy_code(ctx);
    if (k == 8u) {
        return canvas_background();
    }
    if (k == 10u) {
        return debug_not_yet(ctx.frag_xy);
    }
    return cat_filter(chazy_swatch(k), k, uniforms.class_mask);
}
