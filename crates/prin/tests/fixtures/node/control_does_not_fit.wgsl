// @name Control does not fit
// @uniform strength: f32 = 0.5 [0, 1]
// @uniform mode: u32 = 0 [0, 2]
// @control strength slider "Strength"
// @control mode colour "Mode"
fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(uniforms.strength); }
