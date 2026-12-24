// A class drawn as a flat colour: the wire's x is the class index. A class past the last swatch takes the swatches again
// from the first. A hidden class draws its own colour muted, or the canvas background.
// @name Palette
// @group Colour
// @about A flat colour per class.
// @maps a class [categorical]
// @glyph name
// @picture steps "#de2d2d #2ebc4e #3462e0 #f0de32 #e032c8"
// @mode 1
// @input k
// @port k "Class" accepts categorical required
// @uniform swatches: u32 = 0 [0, 1]
// @control swatches choice("index palette", "your swatches") "Swatches" in "Swatches"
// @uniform classes: u32 = 8 [1, 64]
// @control classes stepper "Classes" in "Swatches"
// @uniform colours: list<vec3<f32>, 32> = [(0.00699541, 0.00699541, 0.009134059), (0.73046076, 0.026241222, 0.026241222), (0.027320892, 0.5028865, 0.07618538), (0.034339808, 0.122138776, 0.7454042), (0.8713671, 0.73046076, 0.031896032), (0.7454042, 0.034339808, 0.5647115), (0.029556835, 0.57758045, 0.7156935)]
// @control colours list "Colours" in "Swatches"
// @uniform shown: u32 = 4294967295 [0, 4294967295]
// @control shown flags("class 0", "class 1", "class 2", "class 3", "class 4", "class 5", "class 6", "class 7", "class 8") "Classes shown" in "Classes"
// @uniform hidden: u32 = 1 [0, 1]
// @control hidden choice("background", "muted") "Hidden classes" in "Classes"
// @uniform INVALID_OVERRIDE: u32 = 0 [0, 1]
// @uniform INVALID_COLOUR: vec3<f32> = (1.0, 0.0, 1.0)
// @control INVALID_OVERRIDE toggle "Override the invalid colour" in "Invalid"
// @control INVALID_COLOUR colour "Invalid colour" in "Invalid"
fn colour(ctx: Ctx) -> vec3<f32> {
    let x = ctx.inputs[0].x;
    if (!is_finite(x) || x < 0.0) {
        if (!is_finite(x)) { note_non_finite(); }
        return invalid_colour(uniforms.INVALID_OVERRIDE != 0u, uniforms.INVALID_COLOUR);
    }
    // A code is below 2^24, where f32 counts every whole number.
    let k = u32(min(x, 16777215.0));
    let count = uniforms.colours.count;
    var c = cat_palette(k % max(uniforms.classes, 1u), uniforms.classes);
    if (uniforms.swatches == 1u && count > 0u) { c = uniforms.colours.items[k % count].xyz; }
    if (cat_shown(k, uniforms.shown)) { return c; }
    if (uniforms.hidden == 1u) { return cat_mute(c); }
    return canvas_background();
}
